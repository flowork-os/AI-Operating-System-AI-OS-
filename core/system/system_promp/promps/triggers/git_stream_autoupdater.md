# CONTENT-ADDRESSABLE DELTA OTA & SMART HTTP UPDATER

## 1. Context & Activation Scope
Applies when maintaining `flowork-update`, `flowork-manifest-gen`, `github_update_watch`, `version.json`, systemd update units, or `upload-flowork-os.sh` OTA channels.

## 2. Mandatory Behavioral Invariants
- COMMIT-PINNED CDN FETCH: Resolve live upstream `HEAD` via Git Smart HTTP (`info/refs?service=git-upload-pack`) first to eliminate Fastly CDN skew, then fetch `manifest.json.gz` and delta payloads strictly from `raw.githubusercontent.com/{repo}/{head_sha}/...`.
- FAIL-CLOSED CURRENT MAIN: Resolve `refs/heads/main` only. If its SHA cannot be read, defer the automatic update; never fall back to mutable `raw/.../main` content.
- URL-ENCODED CDN PATHS: Encode raw CDN file paths via `urllib.parse.quote(rel_path, safe='/')` to prevent premature URL fragment truncation on paths with `#` or special characters.
- DECOUPLED ASSET HYDRATION: Coordinate heavy runtime subsystems (>500MB) via `flowork-hydrate` pulling verified release zstd archives, keeping the core git delta manifest lightweight and fast.
- ATOMIC INSTALL & RESTORE: Verify SHA-256 checksums, back up existing targets, and replace files through sibling temporary files and `os.replace` (`ETXTBSY`-safe for active daemons). Explicit rollback restores the latest OTA backup; do not claim post-update health checks unless implemented.
- ZOMBIE FILE CLEANUP: Persist the last applied Flowork-managed manifest inventory. On legacy installs, seed it once from the valid installed manifest; delete only files absent from the new manifest that still match the recorded file checksum or symlink target. Preserve modified and untracked files, and never broadly prune when no valid prior inventory exists.
- SURGICAL RELOAD & OFFLINE DEFERRAL: Reload systemd managers only when their unit files changed. If upstream cannot be resolved, defer the update and report a non-zero status so systemd logs the failure and the next timer can retry.
- PASSWORDLESS & DEV-MODE GUARD: Enforce `/etc/sudoers.d/flowork-updater`, polkit rules, and immediate Exit Code 0 inhibition whenever `flowork.dev` exists or `FLOWORK_ENV=dev`.
- HOST-REPO PARITY: Keep `/etc/skel`, `/opt/floworkos`, `/usr/local/bin`, and `upload-flowork-os.sh` aligned; exclude transient runtime files (`.pid`, `.last_alert`, `.state.json`, `foundry_test_result.json`, `test_config.json`).

## 3. Strict Prohibitions
- Never concatenate raw unencoded file paths containing `#`, `?`, or spaces into raw CDN download URLs.
- Never fetch mutable `raw/.../main` URLs when an exact commit SHA is resolved.
- Never overwrite files in `flowork.dev` environments or prompt for passwords on background timers.
- Never restart unrelated daemons or active busy AI turns during background `--auto`.
