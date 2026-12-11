# FloworkOS Engineering Doctrine

FloworkOS is a stable operating system. Engineering work should reduce runtime and maintenance cost without destabilizing working behavior. Rust is the default direction for core services, daemons, and desktop integrations; reducing Python dependency is a long-term goal, not a reason for unmeasured rewrites.

## Rust-first, measured migration

- Prefer Rust for new core components and hot paths. Add Python only when an existing ecosystem or integration requirement justifies it.
- Before porting a stable component, identify its Python/runtime cost and define comparable CPU, memory, startup, or idle measurements.
- Migrate incrementally: map callers and packaging, preserve behavior with focused tests, keep changes reversible, and compare the Rust result against the baseline.
- Avoid one-to-one translation or blanket rewrites. Keep Python where it is the lower-risk integration boundary until evidence supports replacing it.

## Stability and project conventions

- Read `ARCHITECT.md` and the relevant subsystem documentation before architectural changes. Preserve existing behavior, service contracts, installation paths, and packaging references.
- Respect components and files explicitly marked protected in the architecture or source. Do not broaden a task into unrelated cleanup.
- Verify changes with the narrowest relevant tests and builds. For GUI changes, verify the live result visually when possible.
- Update directly affected architecture, user documentation, and package manifests when a change requires it.

## Update and recovery boundaries

- Distinguish recovery scopes: `flowork-update --rollback` restores files backed up by the latest OTA delta; `flowork-rollback` restores a whole-system release baseline; `flowork-timemachine` reverts a workspace/session turn; `flowfs-rollback` is documented for per-file or per-turn workspace checkpoints.
- `flowork-snapshot create --path <app>` captures an app path, but its CLI has no restore command. Do not present it alone as a working app-rollback flow.
- Check caller/command contracts before relying on recovery: the rollback desktop entry passes `--gui`, which the current `flowork-rollback` parser rejects; self-healing passes snapshot tags to that same release-baseline tool.
- Verify updater modes before calling them safe: `flowork-update --auto --dry-run` currently still updates version metadata and reloads services; if HEAD lookup fails, manifest resolution can fall back to mutable `main`.
- `flowork-timemachine` Git rollback runs `git clean -fd`, while its `git stash create` snapshot does not capture untracked files. Its caller starts snapshots asynchronously, so completion is not confirmed before proceeding.
- For Git publication, use `flowork-upload --dry-run` before upload and compare its mirror plan with the requested changes. If it would delete repository-only source/tests or pull in unrelated runtime state, do not run it; publish a scoped commit instead. Heavy runtime assets and ISO releases use the separate release-asset workflows; never read or expose credential contents.

## Release cadence through V1.0.0

- Accumulate fixes into the `RILIS V.1.0.0` release until the user confirms the system is stable. Do not publish intermediate pushes; when explicitly asked to publish, use one Flowork-standard push with the release comment/message exactly `RILIS V.1.0.0`.
- This release plan is not standing permission to push. Publish only after an explicit user request and after the standard dry-run and leak checks.

These are repository engineering preferences; they do not override higher-priority safety requirements or the user's explicit scope for a task.
