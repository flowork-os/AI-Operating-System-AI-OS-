// FLOWORK OS - SOVEREIGN SHUTDOWN TIMER (floworkos.com)
// Contributor: floworkos@gmail.com

use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box as GtkBox, Button, ComboBoxText, CssProvider, HeaderBar,
    IconSize, Label, Orientation, SpinButton, StyleContext,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const APP_ID: &str = "com.floworkos.ShutdownTimer";
const STATE_FILE: &str = "flowork_power_timer.json";
const ABORT_FILE: &str = "flowork_power_timer.abort";
const LOCK_FILE: &str = "flowork_power_timer.lock";
const UI_CSS: &str = "
window { background-color: #0b1220; color: #e8eef8; }
headerbar { background-color: #101a2b; color: #f4f7fc; border-bottom: 1px solid #263852; }
headerbar button { background: transparent; color: #b7c8df; border: 0; }
headerbar button:hover { background-color: #1c2a40; color: #ffffff; }
.content { background-color: #0b1220; }
.eyebrow { color: #77c8ff; font-size: 11px; font-weight: bold; }
.headline { color: #f4f7fc; font-size: 27px; font-weight: bold; }
.description { color: #9bacc3; font-size: 13px; }
.section-title { color: #dce8f8; font-size: 14px; font-weight: bold; }
.field { background-color: #111d2f; color: #f4f7fc; border: 1px solid #2b3d58; border-radius: 9px; padding: 8px; }
.preset { background-color: #14243a; color: #c8d8ec; border: 1px solid #2b3d58; border-radius: 9px; padding: 8px 12px; }
.preset:hover { background-color: #1b3551; }
.primary { background-image: none; background-color: #147cbb; color: #ffffff; border: 1px solid #259cda; border-radius: 11px; padding: 11px; font-weight: bold; }
.primary:hover { background-color: #1893d5; }
.secondary { background-image: none; background-color: #18263a; color: #d9e5f4; border: 1px solid #344962; border-radius: 10px; padding: 9px; }
.secondary:hover { background-color: #223751; }
.countdown { color: #77d7ff; font-size: 42px; font-weight: bold; }
.action-name { color: #f4f7fc; font-size: 20px; font-weight: bold; }
.status { color: #9bacc3; font-size: 12px; }
";

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    #[default]
    Shutdown,
    Restart,
    Sleep,
}

impl Action {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "shutdown" => Ok(Self::Shutdown),
            "restart" => Ok(Self::Restart),
            "sleep" => Ok(Self::Sleep),
            _ => Err(format!("Unsupported power action: {value}")),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Shutdown => "shutdown",
            Self::Restart => "restart",
            Self::Sleep => "sleep",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Shutdown => "Shutdown",
            Self::Restart => "Restart",
            Self::Sleep => "Sleep",
        }
    }

    fn systemctl_action(self) -> &'static str {
        match self {
            Self::Shutdown => "poweroff",
            Self::Restart => "reboot",
            Self::Sleep => "suspend",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct TimerState {
    target_timestamp: u64,
    action: Action,
    pid: u32,
    started_at: u64,
    completed: bool,
    error: Option<String>,
}

#[derive(Clone, Debug)]
struct RuntimePaths {
    state: PathBuf,
    abort: PathBuf,
    lock: PathBuf,
}

impl RuntimePaths {
    fn for_directory(directory: &Path) -> Self {
        Self {
            state: directory.join(STATE_FILE),
            abort: directory.join(ABORT_FILE),
            lock: directory.join(LOCK_FILE),
        }
    }

    fn current_user() -> Self {
        let uid = unsafe { libc::getuid() };
        Self::for_directory(Path::new(&format!("/run/user/{uid}")))
    }
}

#[derive(Clone)]
struct UiState {
    paths: RuntimePaths,
    setup_panel: GtkBox,
    active_panel: GtkBox,
    setup_status: Label,
    active_title: Label,
    countdown: Label,
    active_action: Label,
    active_message: Label,
    abort_button: Button,
    dismiss_button: Button,
}

impl UiState {
    fn refresh(&self) {
        match read_state(&self.paths) {
            Ok(None) => {
                self.active_panel.hide();
                self.setup_panel.show();
                self.setup_status.set_text("");
            }
            Ok(Some(state)) if state.completed => {
                self.setup_panel.hide();
                self.active_panel.show_all();
                self.active_title.set_text("POWER TIMER FAILED");
                self.countdown.set_text("DONE");
                self.active_action.set_text(state.action.label());
                self.active_message
                    .set_text(state.error.as_deref().unwrap_or("The timer completed."));
                self.abort_button.hide();
                self.dismiss_button.show();
            }
            Ok(Some(state)) if !daemon_matches(&state) => {
                self.setup_panel.hide();
                self.active_panel.show_all();
                self.active_title.set_text("TIMER WORKER NOT RUNNING");
                self.countdown.set_text("INACTIVE");
                self.active_action.set_text(state.action.label());
                self.active_message.set_text(
                    "No power action will run. Dismiss this stale timer state before scheduling another countdown.",
                );
                self.abort_button.hide();
                self.dismiss_button.show();
            }
            Ok(Some(state)) => {
                self.setup_panel.hide();
                self.active_panel.show_all();
                self.active_title
                    .set_text("POWER TIMER RUNNING IN BACKGROUND");
                let now = match unix_time() {
                    Ok(now) => now,
                    Err(error) => {
                        self.active_message
                            .set_text(&format!("Could not read system clock: {error}"));
                        return;
                    }
                };
                self.countdown.set_text(&format_remaining(
                    state.target_timestamp.saturating_sub(now),
                ));
                self.active_action.set_text(state.action.label());
                self.active_message
                    .set_text("This countdown continues if you close or minimize this window.");
                self.abort_button.show();
                self.dismiss_button.hide();
            }
            Err(error) => {
                self.active_panel.hide();
                self.setup_panel.show();
                self.setup_status
                    .set_text(&format!("Could not read timer state: {error}"));
            }
        }
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("flowork-shutdown-timer: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let paths = RuntimePaths::current_user();

    match arguments.as_slice() {
        [] => launch_gui(paths),
        [flag, timestamp, action] if flag == "--daemon" => {
            let target = timestamp
                .parse::<u64>()
                .map_err(|error| format!("Invalid target timestamp: {error}"))?;
            let action = Action::parse(action)?;
            daemon_worker(&paths, target, action)
        }
        [flag] if flag == "--abort" => abort_timer(&paths),
        [flag] if flag == "--help" || flag == "-h" => {
            println!("Usage: flowork-shutdown-timer [--daemon TARGET_TIMESTAMP ACTION | --abort]");
            Ok(())
        }
        _ => Err("Invalid arguments. Use --help for usage.".to_owned()),
    }
}

fn launch_gui(paths: RuntimePaths) -> Result<(), String> {
    let application = Application::new(Some(APP_ID), Default::default());
    application.connect_activate(move |application| build_window(application, paths.clone()));
    let _ = application.run();
    Ok(())
}

fn build_window(application: &Application, paths: RuntimePaths) {
    install_css();

    let window = ApplicationWindow::new(application);
    window.set_title("Shutdown Timer");
    window.set_default_size(470, 560);

    let header = HeaderBar::new();
    header.set_title(Some("Shutdown Timer"));
    header.set_show_close_button(false);
    let minimize = Button::from_icon_name(Some("window-minimize-symbolic"), IconSize::Button);
    minimize.set_tooltip_text(Some("Minimize"));
    let close = Button::from_icon_name(Some("window-close-symbolic"), IconSize::Button);
    close.set_tooltip_text(Some("Close"));
    header.pack_end(&close);
    header.pack_end(&minimize);
    window.set_titlebar(Some(&header));

    let root = GtkBox::new(Orientation::Vertical, 0);
    root.style_context().add_class("content");
    let content = GtkBox::new(Orientation::Vertical, 18);
    content.set_margin_top(28);
    content.set_margin_bottom(24);
    content.set_margin_start(26);
    content.set_margin_end(26);
    root.pack_start(&content, true, true, 0);

    let eyebrow = Label::new(Some("FLOWORKOS.COM  /  POWER CONTROL"));
    eyebrow.set_xalign(0.0);
    eyebrow.style_context().add_class("eyebrow");
    content.pack_start(&eyebrow, false, false, 0);

    let headline = Label::new(Some("Schedule a power action"));
    headline.set_xalign(0.0);
    headline.style_context().add_class("headline");
    content.pack_start(&headline, false, false, 0);

    let description = Label::new(Some(
        "Set a countdown. It keeps running while this window is closed or minimized.",
    ));
    description.set_xalign(0.0);
    description.set_line_wrap(true);
    description.style_context().add_class("description");
    content.pack_start(&description, false, false, 0);

    let setup_panel = GtkBox::new(Orientation::Vertical, 16);
    content.pack_start(&setup_panel, true, true, 8);

    let duration_title = Label::new(Some("COUNTDOWN"));
    duration_title.set_xalign(0.0);
    duration_title.style_context().add_class("section-title");
    setup_panel.pack_start(&duration_title, false, false, 0);

    let duration_row = GtkBox::new(Orientation::Horizontal, 10);
    let duration = SpinButton::with_range(1.0, 10080.0, 1.0);
    duration.set_value(60.0);
    duration.set_numeric(true);
    duration.style_context().add_class("field");
    duration_row.pack_start(&duration, true, true, 0);
    let unit = ComboBoxText::new();
    unit.append(Some("minutes"), "Minutes");
    unit.append(Some("hours"), "Hours");
    unit.set_active_id(Some("minutes"));
    unit.style_context().add_class("field");
    duration_row.pack_start(&unit, false, false, 0);
    setup_panel.pack_start(&duration_row, false, false, 0);

    let presets = GtkBox::new(Orientation::Horizontal, 8);
    for (label, minutes) in [
        ("15 min", 15.0),
        ("30 min", 30.0),
        ("1 hour", 60.0),
        ("2 hours", 120.0),
    ] {
        let preset = Button::with_label(label);
        preset.style_context().add_class("preset");
        let duration = duration.clone();
        let unit = unit.clone();
        preset.connect_clicked(move |_| {
            duration.set_value(minutes);
            unit.set_active_id(Some("minutes"));
        });
        presets.pack_start(&preset, true, true, 0);
    }
    setup_panel.pack_start(&presets, false, false, 0);

    let action_title = Label::new(Some("ACTION"));
    action_title.set_xalign(0.0);
    action_title.style_context().add_class("section-title");
    setup_panel.pack_start(&action_title, false, false, 0);
    let action = ComboBoxText::new();
    action.append(Some(Action::Shutdown.id()), Action::Shutdown.label());
    action.append(Some(Action::Restart.id()), Action::Restart.label());
    action.append(Some(Action::Sleep.id()), Action::Sleep.label());
    action.set_active_id(Some(Action::default().id()));
    action.style_context().add_class("field");
    setup_panel.pack_start(&action, false, false, 0);

    let start_button = Button::with_label("START COUNTDOWN");
    start_button.style_context().add_class("primary");
    setup_panel.pack_start(&start_button, false, false, 6);
    let setup_status = Label::new(None);
    setup_status.set_xalign(0.0);
    setup_status.set_line_wrap(true);
    setup_status.style_context().add_class("status");
    setup_panel.pack_start(&setup_status, false, false, 0);

    let active_panel = GtkBox::new(Orientation::Vertical, 16);
    active_panel.style_context().add_class("content");
    active_panel.set_halign(gtk::Align::Center);
    active_panel.set_valign(gtk::Align::Center);
    let active_title = Label::new(Some("POWER TIMER RUNNING IN BACKGROUND"));
    active_title.style_context().add_class("eyebrow");
    active_panel.pack_start(&active_title, false, false, 0);
    let countdown = Label::new(Some("00:00"));
    countdown.style_context().add_class("countdown");
    active_panel.pack_start(&countdown, false, false, 0);
    let active_action = Label::new(Some(Action::default().label()));
    active_action.style_context().add_class("action-name");
    active_panel.pack_start(&active_action, false, false, 0);
    let active_message = Label::new(None);
    active_message.set_line_wrap(true);
    active_message.set_justify(gtk::Justification::Center);
    active_message.style_context().add_class("status");
    active_panel.pack_start(&active_message, false, false, 0);
    let abort_button = Button::with_label("ABORT TIMER");
    abort_button.style_context().add_class("secondary");
    active_panel.pack_start(&abort_button, false, false, 0);
    let dismiss_button = Button::with_label("DISMISS");
    dismiss_button.style_context().add_class("secondary");
    active_panel.pack_start(&dismiss_button, false, false, 0);
    content.pack_start(&active_panel, true, true, 0);

    window.add(&root);

    let ui = UiState {
        paths: paths.clone(),
        setup_panel,
        active_panel,
        setup_status,
        active_title,
        countdown,
        active_action,
        active_message,
        abort_button: abort_button.clone(),
        dismiss_button: dismiss_button.clone(),
    };

    let paths_for_start = paths.clone();
    let status_for_start = ui.setup_status.clone();
    let ui_for_start = ui.clone();
    start_button.connect_clicked(move |_| {
        let amount = duration.value_as_int().max(1) as u64;
        let multiplier = match unit.active_id().as_deref() {
            Some("hours") => 3600,
            _ => 60,
        };
        let Some(seconds) = amount.checked_mul(multiplier) else {
            status_for_start.set_text("The selected countdown is too large.");
            return;
        };
        let action = match action.active_id() {
            Some(value) => match Action::parse(value.as_str()) {
                Ok(action) => action,
                Err(error) => {
                    status_for_start.set_text(&error);
                    return;
                }
            },
            None => {
                status_for_start.set_text("Select a power action before starting.");
                return;
            }
        };
        let target = match unix_time().and_then(|now| {
            now.checked_add(seconds)
                .ok_or_else(|| "The selected countdown is too large.".to_owned())
        }) {
            Ok(target) => target,
            Err(error) => {
                status_for_start.set_text(&error);
                return;
            }
        };

        match schedule_timer(&paths_for_start, target, action) {
            Ok(()) => {
                status_for_start.set_text("Countdown started in the background.");
                ui_for_start.refresh();
            }
            Err(error) => status_for_start.set_text(&format!("Could not start timer: {error}")),
        }
    });

    let ui_for_abort = ui.clone();
    abort_button.connect_clicked(move |_| match abort_timer(&ui_for_abort.paths) {
        Ok(()) => ui_for_abort
            .active_message
            .set_text("Abort requested. The timer worker is stopping."),
        Err(error) => ui_for_abort
            .active_message
            .set_text(&format!("Could not abort timer: {error}")),
    });

    let ui_for_dismiss = ui.clone();
    dismiss_button.connect_clicked(move |_| match clear_inactive_state(&ui_for_dismiss.paths) {
        Ok(()) => ui_for_dismiss.refresh(),
        Err(error) => ui_for_dismiss
            .active_message
            .set_text(&format!("Could not clear timer status: {error}")),
    });

    let window_for_minimize = window.clone();
    minimize.connect_clicked(move |_| window_for_minimize.iconify());
    let window_for_close = window.clone();
    close.connect_clicked(move |_| window_for_close.close());

    window.show_all();
    ui.refresh();
    let ui_for_tick = ui.clone();
    let refresh_source = glib::timeout_add_seconds_local(1, move || {
        ui_for_tick.refresh();
        glib::ControlFlow::Continue
    });
    let refresh_source = Rc::new(RefCell::new(Some(refresh_source)));
    let source_for_destroy = Rc::clone(&refresh_source);
    window.connect_destroy(move |_| {
        if let Some(source) = source_for_destroy.borrow_mut().take() {
            source.remove();
        }
    });
    window.resize(470, 560);
}

fn install_css() {
    let provider = CssProvider::new();
    if let Err(error) = provider.load_from_data(UI_CSS.as_bytes()) {
        eprintln!("Could not load Shutdown Timer styles: {error}");
        return;
    }
    if let Some(screen) = gtk::gdk::Screen::default() {
        StyleContext::add_provider_for_screen(
            &screen,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

fn schedule_timer(paths: &RuntimePaths, target: u64, action: Action) -> Result<(), String> {
    if let Some(state) = read_state(paths)? {
        if !state.completed && daemon_matches(&state) {
            return Err("A countdown is already active.".to_owned());
        }
        clear_inactive_state(paths)?;
    }
    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not locate application executable: {error}"))?;
    let mut command = Command::new(executable);
    command
        .arg("--daemon")
        .arg(target.to_string())
        .arg(action.id())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.process_group(0);
    command
        .spawn()
        .map_err(|error| format!("Could not launch timer worker: {error}"))?;
    Ok(())
}

fn daemon_worker(paths: &RuntimePaths, target: u64, action: Action) -> Result<(), String> {
    let now = unix_time()?;
    if target <= now {
        return Err("The target timestamp must be in the future.".to_owned());
    }
    let _worker_lock = acquire_worker_lock(paths)?;
    if let Some(existing) = read_state(paths)? {
        if !existing.completed && daemon_matches(&existing) {
            return Err("A countdown is already active.".to_owned());
        }
        remove_if_exists(&paths.state)?;
        remove_if_exists(&paths.abort)?;
    }

    let state = TimerState {
        target_timestamp: target,
        action,
        pid: std::process::id(),
        started_at: now,
        completed: false,
        error: None,
    };
    write_state(paths, &state)?;

    loop {
        if abort_requested(paths, state.pid)? {
            remove_if_exists(&paths.abort)?;
            remove_if_exists(&paths.state)?;
            return Ok(());
        }
        let now = unix_time()?;
        if now >= target {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }

    if abort_requested(paths, state.pid)? {
        remove_if_exists(&paths.abort)?;
        remove_if_exists(&paths.state)?;
        return Ok(());
    }

    match execute_action(action) {
        Ok(()) => remove_if_exists(&paths.state),
        Err(error) => {
            let failed = TimerState {
                completed: true,
                error: Some(error.clone()),
                ..state
            };
            write_state(paths, &failed)?;
            Err(error)
        }
    }
}

fn acquire_worker_lock(paths: &RuntimePaths) -> Result<std::fs::File, String> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(&paths.lock)
        .map_err(|error| format!("Could not open timer lock: {error}"))?;
    let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if result == 0 {
        return Ok(file);
    }

    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::EWOULDBLOCK) {
        Err("A countdown is already active.".to_owned())
    } else {
        Err(format!("Could not lock timer worker: {error}"))
    }
}

fn execute_action(action: Action) -> Result<(), String> {
    let systemctl_action = action.systemctl_action();
    let direct = Command::new("systemctl").arg(systemctl_action).status();
    if direct.as_ref().is_ok_and(|status| status.success()) {
        return Ok(());
    }
    let direct_error = match direct {
        Ok(status) => format!("systemctl exited with {status}"),
        Err(error) => format!("systemctl could not start: {error}"),
    };

    let fallback = Command::new("sudo")
        .args(["-n", "systemctl", systemctl_action])
        .status();
    match fallback {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!(
            "{direct_error}; sudo -n systemctl {systemctl_action} exited with {status}"
        )),
        Err(error) => Err(format!(
            "{direct_error}; sudo fallback could not start: {error}"
        )),
    }
}

fn abort_timer(paths: &RuntimePaths) -> Result<(), String> {
    let Some(state) = read_state(paths)? else {
        return Err("No active countdown was found.".to_owned());
    };
    if state.completed {
        return Err("The countdown has already completed.".to_owned());
    }
    if !daemon_matches(&state) {
        remove_if_exists(&paths.state)?;
        remove_if_exists(&paths.abort)?;
        return Err("The timer worker is no longer running; stale state was cleared.".to_owned());
    }

    let mut marker = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(&paths.abort)
        .map_err(|error| format!("Could not create abort request: {error}"))?;
    writeln!(marker, "{}", state.pid)
        .map_err(|error| format!("Could not write abort request: {error}"))?;
    marker
        .sync_all()
        .map_err(|error| format!("Could not persist abort request: {error}"))?;
    Ok(())
}

fn abort_requested(paths: &RuntimePaths, expected_pid: u32) -> Result<bool, String> {
    match fs::read_to_string(&paths.abort) {
        Ok(contents) => Ok(contents.trim() == expected_pid.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Could not read abort request: {error}")),
    }
}

fn daemon_matches(state: &TimerState) -> bool {
    let command_line = match fs::read(format!("/proc/{}/cmdline", state.pid)) {
        Ok(command_line) => command_line,
        Err(_) => return false,
    };
    let arguments: Vec<&[u8]> = command_line
        .split(|byte| *byte == 0)
        .filter(|argument| !argument.is_empty())
        .collect();
    let target = state.target_timestamp.to_string();
    arguments.len() >= 4
        && arguments[1] == b"--daemon"
        && arguments[2] == target.as_bytes()
        && arguments[3] == state.action.id().as_bytes()
}

fn clear_inactive_state(paths: &RuntimePaths) -> Result<(), String> {
    if let Some(state) = read_state(paths)? {
        if !state.completed && daemon_matches(&state) {
            return Err("An active countdown cannot be dismissed.".to_owned());
        }
        remove_if_exists(&paths.state)?;
    }
    remove_if_exists(&paths.abort)
}

fn read_state(paths: &RuntimePaths) -> Result<Option<TimerState>, String> {
    read_state_file(&paths.state)
}

fn read_state_file(path: &Path) -> Result<Option<TimerState>, String> {
    match fs::read(path) {
        Ok(contents) => serde_json::from_slice(&contents)
            .map(Some)
            .map_err(|error| format!("Invalid timer state at {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Could not read {}: {error}", path.display())),
    }
}

fn write_state(paths: &RuntimePaths, state: &TimerState) -> Result<(), String> {
    write_state_file(&paths.state, state)
}

fn write_state_file(path: &Path, state: &TimerState) -> Result<(), String> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("System clock is invalid: {error}"))?
        .as_nanos();
    let temporary_path = path.with_extension(format!("{}.{}.tmp", std::process::id(), nonce));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temporary_path)
        .map_err(|error| format!("Could not create timer state: {error}"))?;
    if let Err(error) = serde_json::to_writer(&mut file, state) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!("Could not serialize timer state: {error}"));
    }
    if let Err(error) = file.sync_all() {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!("Could not persist timer state: {error}"));
    }
    fs::rename(&temporary_path, path)
        .map_err(|error| format!("Could not publish timer state: {error}"))
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Could not remove {}: {error}", path.display())),
    }
}

fn unix_time() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|error| format!("System clock is before the Unix epoch: {error}"))
}

fn format_remaining(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_is_the_default_action_and_maps_to_poweroff() {
        let action = Action::default();
        assert_eq!(action, Action::Shutdown);
        assert_eq!(action.id(), "shutdown");
        assert_eq!(action.systemctl_action(), "poweroff");
    }

    #[test]
    fn supported_actions_map_to_expected_systemctl_commands() {
        assert_eq!(
            Action::parse("restart").unwrap().systemctl_action(),
            "reboot"
        );
        assert_eq!(
            Action::parse("sleep").unwrap().systemctl_action(),
            "suspend"
        );
        assert!(Action::parse("hibernate").is_err());
    }

    #[test]
    fn countdown_display_formats_minutes_and_hours() {
        assert_eq!(format_remaining(59), "00:59");
        assert_eq!(format_remaining(3600), "01:00:00");
        assert_eq!(format_remaining(3661), "01:01:01");
    }

    #[test]
    fn timer_state_round_trips_through_private_atomic_file() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "flowork-shutdown-timer-test-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let paths = RuntimePaths::for_directory(&directory);
        let expected = TimerState {
            target_timestamp: 1_800_000_000,
            action: Action::Shutdown,
            pid: std::process::id(),
            started_at: 1_799_999_900,
            completed: false,
            error: None,
        };

        write_state(&paths, &expected).unwrap();
        assert_eq!(read_state(&paths).unwrap(), Some(expected));

        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn abort_request_stops_worker_before_any_power_action() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "flowork-shutdown-timer-abort-test-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let paths = RuntimePaths::for_directory(&directory);
        let worker_paths = paths.clone();
        let target = unix_time().unwrap() + 3600;

        let worker = thread::spawn(move || daemon_worker(&worker_paths, target, Action::Shutdown));
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(state) = read_state(&paths).unwrap() {
                assert!(daemon_worker(&paths, target + 1, Action::Restart).is_err());
                fs::write(&paths.abort, state.pid.to_string()).unwrap();
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timer worker did not publish its state"
            );
            thread::sleep(Duration::from_millis(10));
        }

        worker.join().unwrap().unwrap();
        assert_eq!(read_state(&paths).unwrap(), None);
        assert!(!paths.abort.exists());
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn stale_timer_state_can_be_cleared_without_running_power_action() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "flowork-shutdown-timer-stale-test-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let paths = RuntimePaths::for_directory(&directory);
        let now = unix_time().unwrap();
        let stale = TimerState {
            target_timestamp: now + 3600,
            action: Action::Shutdown,
            pid: std::process::id(),
            started_at: now,
            completed: false,
            error: None,
        };
        write_state(&paths, &stale).unwrap();

        clear_inactive_state(&paths).unwrap();

        assert_eq!(read_state(&paths).unwrap(), None);
        fs::remove_dir_all(&directory).unwrap();
    }
}
