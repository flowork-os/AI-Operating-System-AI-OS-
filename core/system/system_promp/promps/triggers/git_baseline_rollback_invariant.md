# CURRENT UPSTREAM SNAPSHOT RESTORE INVARIANTS

## 1. Context & Activation Scope
Active when invoking `flowork-rollback`, resetting git history, creating repository releases, or recovering system state from upstream GitHub.

## 2. Mandatory Behavioral Invariants
- **Current Main Only**: OTA and automatic restore MUST use a freshly fetched `origin/main` commit. Never select GitHub releases, historical tags, local tags, or stale remote-tracking refs as an automatic target.
- **Fail Closed**: If fetching `origin/main` or resolving its commit fails, stop without changing the repository or system files.
- **Atomic Repository & System Alignment**: Restore the fetched current commit and sync `/core/`, `/skel/`, and `/system/bin/` to `/opt/floworkos/`, `/etc/skel/`, and `/usr/local/bin/`.
- **Protected User Data**: User secrets (`token`, `vault.json`), configuration (`flowork.dev`), chat history, and heavy AI model runtimes (`/opt/floworkos/runtime/`) must remain excluded from overwrite during rollback.
- **Service Rejuvenation**: After files are restored, restart essential desktop user services (`flowork-center-reactor-hud.service`) with zero zombie processes.

## 3. Strict Prohibitions
- Never restore a historical release/tag through `flowork-rollback`.
- Never overwrite `/opt/floworkos/runtime/` during rollback.
- Never hardcode personal username paths in rollback scripts.
