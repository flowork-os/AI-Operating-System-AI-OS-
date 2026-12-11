# Flowork Shutdown Timer

Native Rust GTK 3 application and detached timer worker for Flowork OS.

The GUI starts with **Shutdown** selected and includes a dedicated minimize
control. Closing or minimizing the window does not stop an armed countdown.
Reopening the app reads `/run/user/<uid>/flowork_power_timer.json` and resumes
the countdown display. The worker accepts `--daemon <target_timestamp> <action>`;
`--abort` requests cancellation.

Build and test from the repository root:

```sh
cargo test --manifest-path core/engine/shutdown_timer/Cargo.toml
cargo build --release --manifest-path core/engine/shutdown_timer/Cargo.toml
```

Power actions are issued only by an armed timer reaching its target. Tests do
not invoke `systemctl` or start a countdown.
