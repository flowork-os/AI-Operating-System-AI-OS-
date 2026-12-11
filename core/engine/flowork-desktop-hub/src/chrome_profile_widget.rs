use crate::desktop_scene::{draw_centered_text, draw_text, viewport_transform};
use crate::ffi::*;
use crate::widget_geometry::{point_in_polygon, polygon_path, Point, QuadLayout};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::env;
use std::f64::consts::TAU;
use std::ffi::c_void;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const PANEL_WIDTH: f64 = 1085.0;
const PANEL_HEIGHT: f64 = 160.0;
const PROFILE_COLUMNS: usize = 14;
const PROFILE_PAGE_SIZE: usize = PROFILE_COLUMNS * 2;
const AVATAR_RADIUS: f64 = 18.0;
const PIN_RADIUS: f64 = 8.0;
const PREVIOUS_BUTTON: (f64, f64, f64, f64) = (850.0, 4.0, 32.0, 26.0);
const NEXT_BUTTON: (f64, f64, f64, f64) = (890.0, 4.0, 32.0, 26.0);
const DEFAULT_LAYOUT: QuadLayout = QuadLayout {
    width: PANEL_WIDTH,
    height: PANEL_HEIGHT,
    corners: [
        Point { x: 1410.0, y: 54.0 },
        Point { x: 2495.0, y: 54.0 },
        Point {
            x: 2495.0,
            y: 214.0,
        },
        Point {
            x: 1410.0,
            y: 214.0,
        },
    ],
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Open(usize),
    Pin(usize),
    Previous,
    Next,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ChromeProfile {
    directory: String,
    name: String,
}

#[derive(Default, serde::Deserialize, serde::Serialize)]
#[serde(default)]
struct WidgetSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    profile_directory: Option<String>,
    pinned_profiles: Vec<String>,
    layout: Option<QuadLayout>,
}

pub(crate) struct ChromeProfileWidget {
    settings_path: PathBuf,
    layout: QuadLayout,
    profiles: Vec<ChromeProfile>,
    pinned_profiles: HashSet<String>,
    current_page: usize,
    pressed: Option<Action>,
    hovered: Option<Action>,
}

impl ChromeProfileWidget {
    pub(crate) fn new() -> Result<Self, String> {
        let home = home_directory()?;
        let chrome_directory = home.join(".config/google-chrome");
        let settings_path = settings_path()?;
        let profiles = read_profiles(&chrome_directory)?;
        let settings = read_settings(&settings_path)?;
        let layout = settings.layout.unwrap_or(DEFAULT_LAYOUT).validate()?;
        let pinned_profiles = settings.pinned_profiles.into_iter().collect();
        Ok(Self {
            settings_path,
            layout,
            profiles,
            pinned_profiles,
            current_page: 0,
            pressed: None,
            hovered: None,
        })
    }

    pub(crate) fn fallback() -> Self {
        let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let chrome_directory = home.join(".config/google-chrome");
        let settings_path = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("flowork/chrome-profile-widget.json");
        let profiles = match read_profiles(&chrome_directory) {
            Ok(profiles) => profiles,
            Err(error) => {
                eprintln!("Could not list Chrome profiles: {error}");
                Vec::new()
            }
        };
        let settings = match read_settings(&settings_path) {
            Ok(settings) => settings,
            Err(error) => {
                eprintln!("Could not load Chrome profile widget settings: {error}");
                WidgetSettings::default()
            }
        };
        let layout = settings
            .layout
            .unwrap_or(DEFAULT_LAYOUT)
            .validate()
            .unwrap_or(DEFAULT_LAYOUT);
        Self {
            settings_path,
            layout,
            profiles,
            pinned_profiles: settings.pinned_profiles.into_iter().collect(),
            current_page: 0,
            pressed: None,
            hovered: None,
        }
    }

    pub(crate) fn input_rectangle(&self) -> (i32, i32, i32, i32) {
        self.layout.input_rectangle()
    }

    pub(crate) unsafe fn draw(&self, cr: *mut c_void, screen_w: i32, screen_h: i32) {
        cairo_save(cr);
        viewport_transform(screen_w, screen_h).apply(cr);
        polygon_path(cr, self.layout.corners);
        cairo_set_source_rgba(cr, 0.36, 0.82, 1.0, 0.52);
        cairo_set_line_width(cr, 1.2);
        cairo_stroke(cr);

        cairo_save(cr);
        polygon_path(cr, self.layout.corners);
        cairo_clip(cr);
        cairo_transform(cr, &self.layout.content_transform());
        draw_text(
            cr,
            "CHROME PROFILES",
            20.0,
            22.0,
            12.0,
            (0.32, 0.94, 1.0, 0.98),
            true,
        );
        draw_text(
            cr,
            &format!("{} available", self.profiles.len()),
            168.0,
            22.0,
            9.0,
            (0.72, 0.82, 0.92, 0.9),
            false,
        );
        if self.page_count() > 1 {
            draw_button(
                cr,
                PREVIOUS_BUTTON,
                "<",
                self.hovered == Some(Action::Previous) || self.pressed == Some(Action::Previous),
            );
            draw_button(
                cr,
                NEXT_BUTTON,
                ">",
                self.hovered == Some(Action::Next) || self.pressed == Some(Action::Next),
            );
            draw_centered_text(
                cr,
                &format!("{}/{}", self.current_page + 1, self.page_count()),
                940.0,
                21.0,
                8.0,
                (0.72, 0.82, 0.92, 0.9),
                false,
            );
        }

        let start = self.current_page * PROFILE_PAGE_SIZE;
        for (slot, profile_index) in
            (start..(start + PROFILE_PAGE_SIZE).min(self.profiles.len())).enumerate()
        {
            let profile = &self.profiles[profile_index];
            let (center_x, center_y) = avatar_position(slot);
            let pinned = self.pinned_profiles.contains(&profile.directory);
            draw_avatar(
                cr,
                profile,
                center_x,
                center_y,
                pinned,
                self.hovered == Some(Action::Open(profile_index))
                    || self.pressed == Some(Action::Open(profile_index)),
                self.hovered == Some(Action::Pin(profile_index))
                    || self.pressed == Some(Action::Pin(profile_index)),
            );
        }

        if self.profiles.is_empty() {
            draw_text(
                cr,
                "No Chrome profiles found",
                20.0,
                82.0,
                11.0,
                (0.82, 0.86, 0.92, 0.9),
                false,
            );
        } else {
            draw_text(
                cr,
                "Click a circle to open; its small badge toggles pin",
                20.0,
                151.0,
                8.0,
                (0.72, 0.82, 0.92, 0.82),
                false,
            );
        }
        cairo_restore(cr);
        cairo_restore(cr);
    }

    pub(crate) fn pointer_press(
        &mut self,
        button: u32,
        x: f64,
        y: f64,
        screen_w: i32,
        screen_h: i32,
    ) -> bool {
        if button != 1 {
            return false;
        }
        let pointer = logical_point(x, y, screen_w, screen_h);
        let local = point_in_polygon(self.layout.corners, pointer)
            .then(|| self.layout.local_point(pointer))
            .flatten();
        let action = local.and_then(|(local_x, local_y)| {
            action_at(local_x, local_y, &self.profiles, self.current_page)
        });
        if let Some(action) = action {
            self.pressed = Some(action);
            self.hovered = Some(action);
            return true;
        }
        false
    }

    pub(crate) fn pointer_motion(&mut self, x: f64, y: f64, screen_w: i32, screen_h: i32) -> bool {
        let pointer = logical_point(x, y, screen_w, screen_h);
        let hovered = point_in_polygon(self.layout.corners, pointer)
            .then(|| self.layout.local_point(pointer))
            .flatten()
            .and_then(|(local_x, local_y)| {
                action_at(local_x, local_y, &self.profiles, self.current_page)
            });
        let changed = self.hovered != hovered;
        self.hovered = hovered;
        changed
    }

    pub(crate) fn pointer_leave(&mut self) -> bool {
        let changed = self.hovered.take().is_some();
        self.pressed = None;
        changed
    }

    pub(crate) fn pointer_release(&mut self) -> Result<bool, String> {
        let Some(pressed) = self.pressed.take() else {
            return Ok(false);
        };
        if self.hovered != Some(pressed) {
            return Ok(true);
        }
        match pressed {
            Action::Open(index) => self.open_profile(index)?,
            Action::Pin(index) => self.toggle_pin(index)?,
            Action::Previous => {
                self.current_page = self.current_page.saturating_sub(1);
            }
            Action::Next => {
                self.current_page = (self.current_page + 1).min(self.page_count() - 1);
            }
        }
        Ok(true)
    }

    fn page_count(&self) -> usize {
        self.profiles.len().div_ceil(PROFILE_PAGE_SIZE).max(1)
    }

    fn toggle_pin(&mut self, index: usize) -> Result<(), String> {
        let profile = self
            .profiles
            .get(index)
            .ok_or_else(|| "The selected Chrome profile is no longer available".to_owned())?;
        let directory = profile.directory.clone();
        let was_pinned = self.pinned_profiles.remove(&directory);
        if !was_pinned {
            self.pinned_profiles.insert(directory.clone());
        }
        if let Err(error) = self.write_settings() {
            if was_pinned {
                self.pinned_profiles.insert(directory);
            } else {
                self.pinned_profiles.remove(&directory);
            }
            return Err(error);
        }
        Ok(())
    }

    fn open_profile(&self, index: usize) -> Result<(), String> {
        let profile = self
            .profiles
            .get(index)
            .ok_or_else(|| "The selected Chrome profile is no longer available".to_owned())?;
        Command::new("google-chrome")
            .arg(format!("--profile-directory={}", profile.directory))
            .spawn()
            .map_err(|error| format!("could not open Chrome profile: {error}"))?;
        Ok(())
    }

    fn write_settings(&self) -> Result<(), String> {
        write_settings(
            &self.settings_path,
            &WidgetSettings {
                profile_directory: None,
                pinned_profiles: {
                    let mut profiles = self.pinned_profiles.iter().cloned().collect::<Vec<_>>();
                    profiles.sort();
                    profiles
                },
                layout: Some(self.layout),
            },
        )
    }
}

fn home_directory() -> Result<PathBuf, String> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "could not determine the home directory for Chrome profiles".to_owned())
}

fn config_home() -> Result<PathBuf, String> {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| "could not determine Chrome profile widget settings directory".to_owned())
}

fn read_profiles(chrome_directory: &Path) -> Result<Vec<ChromeProfile>, String> {
    let local_state_path = chrome_directory.join("Local State");
    let contents = match fs::read(&local_state_path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(format!(
                "could not read Chrome profile metadata {}: {error}",
                local_state_path.display()
            ))
        }
    };
    let state: serde_json::Value = serde_json::from_slice(&contents).map_err(|error| {
        format!(
            "could not parse Chrome profile metadata {}: {error}",
            local_state_path.display()
        )
    })?;
    let info_cache = state
        .get("profile")
        .and_then(|profile| profile.get("info_cache"))
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| {
            format!(
                "Chrome profile metadata is missing profile.info_cache: {}",
                local_state_path.display()
            )
        })?;

    let mut profiles = Vec::new();
    for (directory, details) in info_cache {
        if !is_safe_profile_directory(directory)
            || directory == "System Profile"
            || directory == "Guest Profile"
        {
            continue;
        }
        match fs::metadata(chrome_directory.join(directory)) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!(
                    "could not inspect Chrome profile {}: {error}",
                    chrome_directory.join(directory).display()
                ))
            }
        }
        let name = details
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(directory)
            .replace(['\n', '\r'], " ");
        profiles.push(ChromeProfile {
            directory: directory.clone(),
            name,
        });
    }
    profiles.sort_by(|left, right| profile_order(&left.directory, &right.directory));
    Ok(profiles)
}

fn profile_order(left: &str, right: &str) -> Ordering {
    fn key(directory: &str) -> (u8, u32, &str) {
        if directory == "Default" {
            (0, 0, directory)
        } else if let Some(number) = directory
            .strip_prefix("Profile ")
            .and_then(|number| number.parse::<u32>().ok())
        {
            (1, number, directory)
        } else {
            (2, 0, directory)
        }
    }
    key(left).cmp(&key(right))
}

fn is_safe_profile_directory(directory: &str) -> bool {
    let mut components = Path::new(directory).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

fn settings_path() -> Result<PathBuf, String> {
    Ok(config_home()?.join("flowork/chrome-profile-widget.json"))
}

fn read_settings(path: &Path) -> Result<WidgetSettings, String> {
    let contents = match fs::read(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(WidgetSettings::default())
        }
        Err(error) => {
            return Err(format!(
                "could not read Chrome profile widget settings {}: {error}",
                path.display()
            ))
        }
    };
    let mut settings: WidgetSettings = serde_json::from_slice(&contents).map_err(|error| {
        format!(
            "could not parse Chrome profile widget settings {}: {error}",
            path.display()
        )
    })?;
    if let Some(directory) = settings.profile_directory.take() {
        settings.pinned_profiles.push(directory);
    }
    settings.pinned_profiles.sort();
    settings.pinned_profiles.dedup();
    if settings
        .pinned_profiles
        .iter()
        .any(|directory| !is_safe_profile_directory(directory))
    {
        return Err(format!(
            "Chrome profile widget settings contain an invalid profile directory: {}",
            path.display()
        ));
    }
    if let Some(layout) = settings.layout {
        settings.layout = Some(layout.validate()?);
    }
    Ok(settings)
}

fn write_settings(path: &Path, settings: &WidgetSettings) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| {
        format!(
            "invalid Chrome profile widget settings path: {}",
            path.display()
        )
    })?;
    fs::create_dir_all(parent).map_err(|error| {
        format!(
            "could not create Chrome profile widget settings directory {}: {error}",
            parent.display()
        )
    })?;
    let contents = serde_json::to_vec_pretty(settings)
        .map_err(|error| format!("could not serialize Chrome profile widget settings: {error}"))?;
    fs::write(path, contents).map_err(|error| {
        format!(
            "could not save Chrome profile widget settings {}: {error}",
            path.display()
        )
    })
}

fn action_at(x: f64, y: f64, profiles: &[ChromeProfile], current_page: usize) -> Option<Action> {
    if in_button(PREVIOUS_BUTTON, x, y) {
        return Some(Action::Previous);
    }
    if in_button(NEXT_BUTTON, x, y) {
        return Some(Action::Next);
    }
    let start = current_page * PROFILE_PAGE_SIZE;
    for (slot, profile_index) in
        (start..(start + PROFILE_PAGE_SIZE).min(profiles.len())).enumerate()
    {
        let (center_x, center_y) = avatar_position(slot);
        if distance_squared(x, y, center_x + 14.0, center_y - 14.0) <= PIN_RADIUS.powi(2) {
            return Some(Action::Pin(profile_index));
        }
        if distance_squared(x, y, center_x, center_y) <= AVATAR_RADIUS.powi(2) {
            return Some(Action::Open(profile_index));
        }
    }
    None
}

fn avatar_position(slot: usize) -> (f64, f64) {
    (
        34.0 + (slot % PROFILE_COLUMNS) as f64 * 75.0,
        if slot / PROFILE_COLUMNS == 0 {
            52.0
        } else {
            113.0
        },
    )
}

fn in_button((x, y, width, height): (f64, f64, f64, f64), point_x: f64, point_y: f64) -> bool {
    (x..=x + width).contains(&point_x) && (y..=y + height).contains(&point_y)
}

fn distance_squared(x: f64, y: f64, center_x: f64, center_y: f64) -> f64 {
    (x - center_x).powi(2) + (y - center_y).powi(2)
}

fn logical_point(x: f64, y: f64, screen_w: i32, screen_h: i32) -> Point {
    let transform = viewport_transform(screen_w, screen_h);
    Point {
        x: (x - transform.offset_x) / transform.scale,
        y: (y - transform.offset_y) / transform.scale,
    }
}

fn profile_initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|part| part.chars().find(|character| character.is_alphanumeric()))
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

fn profile_color(directory: &str) -> (f64, f64, f64) {
    let seed = directory.bytes().fold(0x811c_9dc5u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    let channel = |shift: u32| 0.34 + f64::from((seed >> shift) & 0xff) / 510.0;
    (channel(0), channel(8), channel(16))
}

fn short_name(name: &str) -> String {
    let mut characters = name.chars();
    let prefix = characters.by_ref().take(9).collect::<String>();
    if characters.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}

unsafe fn draw_avatar(
    cr: *mut c_void,
    profile: &ChromeProfile,
    center_x: f64,
    center_y: f64,
    pinned: bool,
    hovered: bool,
    pin_hovered: bool,
) {
    let (red, green, blue) = profile_color(&profile.directory);
    cairo_arc(cr, center_x, center_y, AVATAR_RADIUS, 0.0, TAU);
    cairo_set_source_rgba(cr, red, green, blue, if hovered { 0.9 } else { 0.58 });
    cairo_fill_preserve(cr);
    cairo_set_source_rgba(
        cr,
        if pinned { 1.0 } else { 0.68 },
        if pinned { 0.76 } else { 0.88 },
        if pinned { 0.26 } else { 1.0 },
        if hovered { 1.0 } else { 0.82 },
    );
    cairo_set_line_width(cr, if hovered || pinned { 2.2 } else { 1.0 });
    cairo_stroke(cr);
    draw_centered_text(
        cr,
        &profile_initials(&profile.name),
        center_x,
        center_y + 4.0,
        12.0,
        (0.98, 0.99, 1.0, 0.98),
        true,
    );
    draw_centered_text(
        cr,
        &short_name(&profile.name),
        center_x,
        center_y + AVATAR_RADIUS + 12.0,
        7.5,
        (0.88, 0.92, 0.98, 0.95),
        false,
    );

    cairo_arc(cr, center_x + 14.0, center_y - 14.0, PIN_RADIUS, 0.0, TAU);
    if pinned {
        cairo_set_source_rgba(cr, 1.0, 0.76, 0.22, 0.98);
        cairo_fill_preserve(cr);
    }
    cairo_set_source_rgba(
        cr,
        if pin_hovered { 1.0 } else { 0.7 },
        if pin_hovered { 0.78 } else { 0.86 },
        0.34,
        0.98,
    );
    cairo_set_line_width(cr, 1.2);
    cairo_stroke(cr);
    if pinned {
        draw_centered_text(
            cr,
            "P",
            center_x + 14.0,
            center_y - 11.3,
            7.0,
            (0.14, 0.16, 0.2, 1.0),
            true,
        );
    }
}

unsafe fn draw_button(
    cr: *mut c_void,
    (x, y, width, height): (f64, f64, f64, f64),
    label: &str,
    highlighted: bool,
) {
    if highlighted {
        cairo_rectangle(cr, x, y, width, height);
        cairo_set_source_rgba(cr, 0.2, 0.82, 1.0, 0.18);
        cairo_fill(cr);
    }
    cairo_rectangle(cr, x, y, width, height);
    cairo_set_source_rgba(cr, 0.48, 0.88, 1.0, if highlighted { 0.92 } else { 0.52 });
    cairo_set_line_width(cr, 1.1);
    cairo_stroke(cr);
    draw_centered_text(
        cr,
        label,
        x + width * 0.5,
        y + height * 0.66,
        8.0,
        (0.86, 0.96, 1.0, 0.98),
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn profile_catalog_is_safe_and_naturally_sorted() {
        let directory = test_directory();
        for profile in ["Default", "Profile 2", "Profile 10", "System Profile"] {
            fs::create_dir_all(directory.join(profile)).unwrap();
        }
        let local_state = serde_json::json!({
            "profile": {
                "info_cache": {
                    "Profile 10": {"name": "Ten"},
                    "Profile 2": {"name": "Two"},
                    "Default": {"name": "Main"},
                    "System Profile": {"name": "System"},
                    "Profile 3": {"name": "Missing"},
                    "../outside": {"name": "Unsafe"}
                }
            }
        });
        fs::write(
            directory.join("Local State"),
            serde_json::to_vec(&local_state).unwrap(),
        )
        .unwrap();

        let profiles = read_profiles(&directory).unwrap();
        assert_eq!(
            profiles
                .iter()
                .map(|profile| profile.directory.as_str())
                .collect::<Vec<_>>(),
            ["Default", "Profile 2", "Profile 10"]
        );
        assert_eq!(profiles[0].name, "Main");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn pinned_profiles_and_layout_settings_round_trip_safely() {
        let directory = test_directory();
        let path = directory.join("chrome-profile-widget.json");
        let settings = WidgetSettings {
            profile_directory: None,
            pinned_profiles: vec!["Default".to_owned(), "Profile 2".to_owned()],
            layout: Some(DEFAULT_LAYOUT),
        };
        write_settings(&path, &settings).unwrap();
        let loaded = read_settings(&path).unwrap();
        assert_eq!(loaded.pinned_profiles, settings.pinned_profiles);
        assert_eq!(loaded.layout, settings.layout);

        fs::write(&path, r#"{"pinned_profiles":["../outside"]}"#).unwrap();
        assert!(read_settings(&path).is_err());
        fs::write(
            &path,
            r#"{"pinned_profiles":["Default"],"position_locked":true}"#,
        )
        .unwrap();
        let legacy = read_settings(&path).unwrap();
        write_settings(&path, &legacy).unwrap();
        assert!(!fs::read_to_string(&path)
            .unwrap()
            .contains("position_locked"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn profiles_open_from_circles_and_toggle_pins() {
        let (mut widget, directory) = test_widget();
        let (center_x, center_y) = avatar_position(0);
        let press = widget.pointer_press(
            1,
            DEFAULT_LAYOUT.corners[0].x + center_x,
            DEFAULT_LAYOUT.corners[0].y + center_y,
            2560,
            1080,
        );
        assert!(press);
        assert_eq!(widget.pressed, Some(Action::Open(0)));
        widget.pointer_leave();

        let pin_x = DEFAULT_LAYOUT.corners[0].x + center_x + 14.0;
        let pin_y = DEFAULT_LAYOUT.corners[0].y + center_y - 14.0;
        assert!(widget.pointer_press(1, pin_x, pin_y, 2560, 1080));
        widget.pointer_motion(pin_x, pin_y, 2560, 1080);
        widget.pointer_release().unwrap();
        assert!(widget.pinned_profiles.contains("Default"));
        let saved = read_settings(&widget.settings_path).unwrap();
        assert_eq!(saved.pinned_profiles, ["Default"]);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn profile_circles_page_through_large_catalogs() {
        let profiles = (0..PROFILE_PAGE_SIZE + 1)
            .map(|index| ChromeProfile {
                directory: format!("Profile {index}"),
                name: format!("Profile {index}"),
            })
            .collect::<Vec<_>>();
        let (last_x, last_y) = avatar_position(PROFILE_PAGE_SIZE - 1);
        assert_eq!(
            action_at(last_x, last_y, &profiles, 0),
            Some(Action::Open(PROFILE_PAGE_SIZE - 1))
        );
        let (first_x, first_y) = avatar_position(0);
        assert_eq!(
            action_at(first_x, first_y, &profiles, 1),
            Some(Action::Open(PROFILE_PAGE_SIZE))
        );
    }

    #[test]
    fn profile_panel_position_is_fixed_after_setup() {
        let (mut widget, directory) = test_widget();
        let original = widget.layout;
        let start_x = DEFAULT_LAYOUT.corners[0].x + 500.0;
        let start_y = DEFAULT_LAYOUT.corners[0].y + 90.0;
        assert!(!widget.pointer_press(1, start_x, start_y, 2560, 1080));
        widget.pointer_motion(start_x + 30.0, start_y + 12.0, 2560, 1080);
        assert_eq!(widget.layout, original);
        fs::remove_dir_all(directory).unwrap();
    }

    fn test_widget() -> (ChromeProfileWidget, PathBuf) {
        let directory = test_directory();
        fs::create_dir_all(directory.join("Default")).unwrap();
        let settings_path = directory.join("chrome-profile-widget.json");
        (
            ChromeProfileWidget {
                settings_path,
                layout: DEFAULT_LAYOUT,
                profiles: vec![ChromeProfile {
                    directory: "Default".to_owned(),
                    name: "Main".to_owned(),
                }],
                pinned_profiles: HashSet::new(),
                current_page: 0,
                pressed: None,
                hovered: None,
            },
            directory,
        )
    }

    fn test_directory() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!(
            "flowork-chrome-profile-widget-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }
}
