import gzip
import hashlib
import io
import json
import os
import sys
import tempfile
import unittest
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
from unittest import mock

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "bin"))

import flowork_sync_policy

updater_path = os.path.join(os.path.dirname(__file__), "..", "bin", "flowork-update")
updater_loader = SourceFileLoader("flowork_update", updater_path)
updater_spec = spec_from_loader("flowork_update", updater_loader)
flowork_update = module_from_spec(updater_spec)
updater_spec.loader.exec_module(flowork_update)

hydrator_path = os.path.join(os.path.dirname(__file__), "..", "bin", "flowork-hydrate")
hydrator_loader = SourceFileLoader("flowork_hydrate", hydrator_path)
hydrator_spec = spec_from_loader(hydrator_loader.name, hydrator_loader)
flowork_hydrate = module_from_spec(hydrator_spec)
hydrator_spec.loader.exec_module(flowork_hydrate)


class SyncPolicyTests(unittest.TestCase):
    def test_allows_managed_application_and_connector_files(self):
        self.assertFalse(flowork_sync_policy.is_excluded_repo_path("core/apps/new-app/main.py"))
        self.assertTrue(flowork_sync_policy.is_safe_target("/opt/floworkos/apps/new-app/main.py"))
        self.assertTrue(flowork_sync_policy.is_safe_target("/opt/floworkos/connector-rs/src/providers.rs"))

    def test_excludes_personal_data_credentials_and_runtime_data(self):
        excluded_paths = (
            "core/screenshots/session.png",
            "core/config/user_profile.json",
            "core/connector/data/vault.json",
            "core/connector/data/vault.clean.json",
            "core/connector/config/provider_credentials.json",
            "core/apps/example/.env.production",
            "core/apps/example/credentials.json",
            "core/apps/9router/data/token.json",
            "core/apps/9router/config/auth.json",
        )
        for path in excluded_paths:
            with self.subTest(path=path):
                self.assertTrue(flowork_sync_policy.is_excluded_repo_path(path))

        self.assertFalse(
            flowork_sync_policy.is_excluded_repo_path(
                "core/engine/flowork-desktop-hub/src/main.rs"
            )
        )
        self.assertFalse(flowork_sync_policy.is_safe_target("/opt/floworkos/screenshots/session.png"))
        self.assertFalse(flowork_sync_policy.is_safe_target("/opt/floworkos/config/user_profile.json"))
        self.assertFalse(flowork_sync_policy.is_safe_target("/home/alice/Documents/notes.txt"))

    def test_excludes_local_editor_and_telegram_launchers(self):
        excluded_paths = (
            "core/apps/Telegram/Telegram",
            "core/apps/Visual Code/code",
            "core/apps/VSCode/code",
            "core/apps/VSCode-linux-x64/code",
            "core/apps/flowcode/flowcode",
            "core/apps/flowcode.desktop",
            "core/share/golden/Desktop/code.desktop",
            "core/system/applications/code.desktop",
            "skel/Desktop/code.desktop",
            "skel/Desktop/flowcode.desktop",
            "skel/.local/share/applications/com.microsoft.VSCode.desktop",
            "packages/apt-sources/sources.list.d/vscode.list",
            "core/system/bin/code",
            "core/system/bin/flowcode",
            "core/system/bin/telegram",
            "core/system/bin/bun",
            "system/bin/code",
            "system/bin/telegram",
            "system/bin/bun",
        )
        for path in excluded_paths:
            with self.subTest(path=path):
                self.assertTrue(flowork_sync_policy.is_excluded_repo_path(path))

        for target in (
            "/usr/local/bin/code",
            "/usr/local/bin/flowcode",
            "/usr/local/bin/telegram",
            "/usr/local/bin/bun",
            "/usr/share/applications/code.desktop",
            "/usr/share/applications/com.microsoft.VSCode.desktop",
            "/usr/share/applications/telegram.desktop",
        ):
            with self.subTest(target=target):
                self.assertFalse(flowork_sync_policy.is_safe_target(target))

        self.assertFalse(flowork_sync_policy.is_excluded_repo_path("core/apps/9router.desktop"))

    def test_rejects_targets_outside_managed_system_roots(self):
        for target in ("/etc/passwd", "/home/alice/Downloads/file", "/tmp/payload"):
            with self.subTest(target=target):
                self.assertFalse(flowork_sync_policy.is_safe_target(target))

    def test_rejects_escaping_symlinks(self):
        self.assertFalse(
            flowork_sync_policy.is_safe_symlink_target(
                "/opt/floworkos/bin/example",
                "../../../../etc/passwd",
            )
        )
        self.assertFalse(
            flowork_sync_policy.is_safe_symlink_target(
                "/opt/floworkos/bin/example",
                "/home/alice/Pictures/private.png",
            )
        )

    def test_manifest_validation_rejects_private_and_unmanaged_targets(self):
        invalid_manifests = (
            {
                "files": {
                    "core/config/user_profile.json": {
                        "target": "/opt/floworkos/config/user_profile.json"
                    }
                }
            },
            {
                "files": {
                    "core/apps/example/payload": {"target": "/etc/passwd"}
                }
            },
            {
                "symlinks": {
                    "core/apps/example/link": {
                        "target": "/opt/floworkos/apps/example/link",
                        "link_target": "../../../../etc/passwd",
                    }
                }
            },
        )
        for manifest in invalid_manifests:
            with self.subTest(manifest=manifest):
                with self.assertRaises(ValueError):
                    flowork_update.validate_manifest_targets(manifest)

    def test_manifest_validation_accepts_managed_paths(self):
        flowork_update.validate_manifest_targets(
            {
                "files": {
                    "core/apps/example/main.py": {
                        "target": "/opt/floworkos/apps/example/main.py"
                    }
                }
            }
        )

    def test_public_github_download_requests_do_not_add_authorization(self):
        manifest_request = flowork_update.urllib.request.Request(
            "https://raw.githubusercontent.com/owner/repo/main/manifest.json"
        )
        git_request = flowork_update.urllib.request.Request(
            "https://github.com/owner/repo.git/info/refs"
        )
        self.assertIsNone(manifest_request.get_header("Authorization"))
        self.assertIsNone(git_request.get_header("Authorization"))

    def test_remote_manifest_refuses_unpinned_mutable_fallback(self):
        with mock.patch.object(flowork_update.urllib.request, "urlopen") as urlopen:
            with self.assertRaisesRegex(RuntimeError, "unpinned"):
                flowork_update.load_manifest()
        urlopen.assert_not_called()

    def test_remote_manifest_and_asset_base_are_pinned_to_current_commit(self):
        head_sha = "a" * 40
        payload = gzip.compress(json.dumps({
            "files": {},
            "symlinks": {},
            "raw_base_url": "https://example.invalid/old-project",
        }).encode("utf-8"))
        with mock.patch.object(
            flowork_update.urllib.request,
            "urlopen",
            return_value=io.BytesIO(payload),
        ) as urlopen:
            manifest = flowork_update.load_manifest(head_sha=head_sha)

        request = urlopen.call_args.args[0]
        self.assertIn(head_sha, request.full_url)
        self.assertEqual(manifest["commit"], head_sha)
        self.assertEqual(
            manifest["raw_base_url"],
            f"https://raw.githubusercontent.com/flowork-os/AI-Operating-System-AI-OS-/{head_sha}",
        )

    def test_hydrator_refuses_to_continue_without_release_checksums(self):
        with mock.patch.object(
            flowork_hydrate.urllib.request,
            "urlopen",
            side_effect=flowork_hydrate.urllib.error.URLError("offline"),
        ):
            with self.assertRaisesRegex(RuntimeError, "current release checksums"):
                flowork_hydrate.fetch_expected_checksums()

    def test_stale_cleanup_only_selects_unchanged_previously_managed_files(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            target = os.path.join(temp_dir, "obsolete.py")
            state_path = os.path.join(temp_dir, "managed.json")
            legacy_manifest_path = os.path.join(temp_dir, "legacy-manifest.json")
            with open(target, "wb") as f:
                f.write(b"Flowork-managed file")
            digest = hashlib.sha256(b"Flowork-managed file").hexdigest()

            with (
                mock.patch.object(flowork_update, "OTA_STATE_PATH", state_path),
                mock.patch.object(flowork_update, "LEGACY_MANIFEST_PATH", legacy_manifest_path),
                mock.patch.object(flowork_update, "is_safe_target", return_value=True),
            ):
                self.assertEqual(
                    flowork_update.compute_stale_targets({"files": {}, "symlinks": {}}),
                    [],
                )
                flowork_update.write_managed_state({
                    "schema_version": 1,
                    "files": {
                        "core/bin/obsolete.py": {"target": target, "sha256": digest},
                    },
                    "symlinks": {},
                })
                stale = flowork_update.compute_stale_targets({"files": {}, "symlinks": {}})
                self.assertEqual([item["target"] for item in stale], [target])

                with open(target, "wb") as f:
                    f.write(b"local modification")
                stale = flowork_update.compute_stale_targets({"files": {}, "symlinks": {}})
                self.assertEqual(stale, [])

    def test_existing_installed_manifest_migrates_to_legacy_inventory(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            target = os.path.join(temp_dir, "obsolete.py")
            state_path = os.path.join(temp_dir, "managed.json")
            legacy_manifest_path = os.path.join(temp_dir, "legacy-manifest.json")
            content = b"previously installed content"
            with open(target, "wb") as f:
                f.write(content)
            with open(legacy_manifest_path, "w", encoding="utf-8") as f:
                json.dump({
                    "manifest_id": "previous-install",
                    "files": {
                        "core/bin/obsolete.py": {
                            "target": target,
                            "sha256": hashlib.sha256(content).hexdigest(),
                        },
                    },
                    "symlinks": {},
                }, f)

            with (
                mock.patch.object(flowork_update, "OTA_STATE_PATH", state_path),
                mock.patch.object(flowork_update, "LEGACY_MANIFEST_PATH", legacy_manifest_path),
                mock.patch.object(flowork_update, "is_safe_target", return_value=True),
            ):
                migrated = flowork_update.load_managed_state()
                stale = flowork_update.compute_stale_targets({"files": {}, "symlinks": {}})

                with open(target, "wb") as f:
                    f.write(b"locally modified")
                preserved = flowork_update.compute_stale_targets({"files": {}, "symlinks": {}})

            self.assertEqual(migrated["manifest_id"], "previous-install")
            self.assertEqual([item["target"] for item in stale], [target])
            self.assertEqual(preserved, [])
            self.assertFalse(os.path.exists(state_path))

    def test_stale_delete_is_backed_up_and_rollback_restores_it(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            target = os.path.join(temp_dir, "obsolete.py")
            state_path = os.path.join(temp_dir, "managed.json")
            legacy_manifest_path = os.path.join(temp_dir, "legacy-manifest.json")
            backup_root = os.path.join(temp_dir, "backups")
            os.makedirs(backup_root)
            content = b"old managed content"
            with open(target, "wb") as f:
                f.write(content)

            state = {
                "schema_version": 1,
                "files": {
                    "core/bin/obsolete.py": {
                        "target": target,
                        "sha256": hashlib.sha256(content).hexdigest(),
                    },
                },
                "symlinks": {},
            }
            current_manifest = {"files": {}, "symlinks": {}, "commit": "new"}

            with (
                mock.patch.object(flowork_update, "OTA_STATE_PATH", state_path),
                mock.patch.object(flowork_update, "LEGACY_MANIFEST_PATH", legacy_manifest_path),
                mock.patch.object(flowork_update, "resolve_backup_root", return_value=backup_root),
                mock.patch.object(flowork_update, "is_safe_target", return_value=True),
            ):
                flowork_update.write_managed_state(state)
                stale = flowork_update.compute_stale_targets(current_manifest)
                result = flowork_update.apply_delta(
                    current_manifest,
                    [],
                    to_delete=stale,
                )
                self.assertFalse(os.path.exists(target))
                flowork_update.save_managed_state(current_manifest)

                rollback = flowork_update.rollback_latest()
                restored_state = flowork_update.load_managed_state()

            self.assertEqual(result["deleted"], 1)
            self.assertEqual(rollback["restored"], 1)
            with open(target, "rb") as f:
                self.assertEqual(f.read(), content)
            self.assertEqual(restored_state, state)

    def test_partial_update_failure_restores_files_created_and_replaced_so_far(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            created_target = os.path.join(temp_dir, "new.py")
            existing_target = os.path.join(temp_dir, "existing.py")
            state_path = os.path.join(temp_dir, "managed.json")
            legacy_manifest_path = os.path.join(temp_dir, "legacy-manifest.json")
            backup_root = os.path.join(temp_dir, "backups")
            os.makedirs(backup_root)
            original_content = b"original"
            new_content = b"new file"
            with open(existing_target, "wb") as f:
                f.write(original_content)

            previous_state = {
                "schema_version": 1,
                "files": {
                    "core/bin/existing.py": {
                        "target": existing_target,
                        "sha256": hashlib.sha256(original_content).hexdigest(),
                    },
                },
                "symlinks": {},
            }
            changed = [
                {
                    "type": "file",
                    "rel": "core/bin/new.py",
                    "target": created_target,
                    "meta": {
                        "sha256": hashlib.sha256(new_content).hexdigest(),
                        "mode": "644",
                    },
                },
                {
                    "type": "file",
                    "rel": "core/bin/existing.py",
                    "target": existing_target,
                    "meta": {
                        "sha256": hashlib.sha256(b"replacement").hexdigest(),
                        "mode": "644",
                    },
                },
            ]

            with (
                mock.patch.object(flowork_update, "OTA_STATE_PATH", state_path),
                mock.patch.object(flowork_update, "LEGACY_MANIFEST_PATH", legacy_manifest_path),
                mock.patch.object(flowork_update, "resolve_backup_root", return_value=backup_root),
                mock.patch.object(flowork_update, "is_safe_target", return_value=True),
                mock.patch.object(
                    flowork_update.urllib.request,
                    "urlopen",
                    side_effect=[io.BytesIO(new_content), OSError("network unavailable")],
                ),
            ):
                flowork_update.write_managed_state(previous_state)
                with self.assertRaisesRegex(OSError, "network unavailable"):
                    flowork_update.apply_delta(
                        {"files": {}, "symlinks": {}, "raw_base_url": "https://example.invalid"},
                        changed,
                    )
                restored_state = flowork_update.load_managed_state()

            self.assertFalse(os.path.exists(created_target))
            with open(existing_target, "rb") as f:
                self.assertEqual(f.read(), original_content)
            self.assertEqual(restored_state, previous_state)


if __name__ == "__main__":
    unittest.main()
