use crate::desktop_scene::{draw_centered_text, draw_text, viewport_transform};
use crate::ffi::*;
use crate::widget_geometry::{point_in_polygon, polygon_path, Point, QuadLayout};
use serde::{Deserialize, Serialize};
use std::env;
use std::ffi::{c_void, CString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const MIN_WIDTH: f64 = 860.0;
const MAX_WIDTH: f64 = 1500.0;
const MIN_HEIGHT: f64 = 120.0;
const MAX_HEIGHT: f64 = 320.0;
const ART_PANEL_WIDTH: f64 = 970.0;
const ART_PANEL_HEIGHT: f64 = 228.0;
const ART_PREVIEW_X: f64 = 65.0;
const ART_PREVIEW_Y: f64 = 49.0;
const ART_PREVIEW_WIDTH: f64 = 132.0;
const ART_PREVIEW_HEIGHT: f64 = 64.0;
const MIN_PREVIEW_WIDTH: f64 = 72.0;
const MIN_PREVIEW_HEIGHT: f64 = 36.0;
const MIN_PREVIEW_EDGE_LENGTH: f64 = 12.0;
const MIN_PREVIEW_AREA: f64 = 900.0;
const DEFAULT_CONTRAST: f64 = 0.24;
const MAX_CONTRAST: f64 = 1.0;
const ART_CONTRAST_SLIDER_X: f64 = 381.0;
const ART_CONTRAST_SLIDER_Y: f64 = 165.0;
const ART_CONTRAST_SLIDER_WIDTH: f64 = 270.0;
const ART_CONTRAST_MOVE_AREA_WIDTH: f64 = 38.0;
const MIN_CONTRAST_TRACK_LENGTH: f64 = 100.0;
const CONTRAST_MOVE_AREA_GAP: f64 = 31.0;
const LEGACY_MAX_CONTRAST: f64 = 0.6;

const DEFAULT_LAYOUT: QuadLayout = QuadLayout {
    width: 1120.0,
    height: 160.0,
    corners: [
        Point { x: 55.0, y: 54.0 },
        Point { x: 1175.0, y: 54.0 },
        Point {
            x: 1175.0,
            y: 214.0,
        },
        Point { x: 55.0, y: 214.0 },
    ],
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Previous,
    Next,
    Shuffle,
    Choose,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct ElementOffsets {
    preview: Point,
    preview_size: PreviewSize,
    preview_corners: Option<[Point; 4]>,
    contrast: Point,
    contrast_track: Option<ContrastTrack>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
struct PreviewSize {
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
struct ContrastTrack {
    start: Point,
    end: Point,
}

impl Default for ElementOffsets {
    fn default() -> Self {
        Self {
            preview: Point { x: 0.0, y: 0.0 },
            preview_size: PreviewSize {
                width: ART_PREVIEW_WIDTH,
                height: ART_PREVIEW_HEIGHT,
            },
            preview_corners: None,
            contrast: Point { x: 0.0, y: 0.0 },
            contrast_track: None,
        }
    }
}

impl ElementOffsets {
    fn preview_quad(self) -> [Point; 4] {
        self.preview_corners.unwrap_or_else(|| {
            let left = ART_PREVIEW_X + self.preview.x;
            let top = ART_PREVIEW_Y + self.preview.y;
            [
                Point { x: left, y: top },
                Point {
                    x: left + self.preview_size.width,
                    y: top,
                },
                Point {
                    x: left + self.preview_size.width,
                    y: top + self.preview_size.height,
                },
                Point {
                    x: left,
                    y: top + self.preview_size.height,
                },
            ]
        })
    }

    fn contrast_track(self) -> ContrastTrack {
        self.contrast_track.unwrap_or_else(|| {
            let start = Point {
                x: ART_CONTRAST_SLIDER_X + self.contrast.x,
                y: ART_CONTRAST_SLIDER_Y + self.contrast.y,
            };
            ContrastTrack {
                start,
                end: Point {
                    x: start.x + ART_CONTRAST_SLIDER_WIDTH,
                    y: start.y,
                },
            }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MovableElement {
    Preview,
    Contrast,
}

pub(crate) struct WallpaperWidget {
    layout: QuadLayout,
    wallpapers: Vec<PathBuf>,
    current_wallpaper: Option<PathBuf>,
    preview_pixbuf: Option<usize>,
    panel_surface: Option<usize>,
    contrast: f64,
    contrast_settings_path: Option<PathBuf>,
    contrast_dragging: bool,
    contrast_dirty: bool,
    element_offsets: ElementOffsets,
    pressed_control: Option<Control>,
    hovered_control: Option<Control>,
}

impl WallpaperWidget {
    pub(crate) fn new() -> Result<Self, String> {
        let layout = read_layout(&config_path()?)?;
        let contrast_settings_path = contrast_config_path()?;
        let contrast = read_contrast(&contrast_settings_path)?;
        let element_settings_path = elements_config_path()?;
        let element_offsets = read_element_offsets(&element_settings_path)?;
        let wallpapers = read_wallpaper_presets(&wallpapers_directory())?;
        let current_wallpaper = read_current_wallpaper()?;
        Ok(Self::with_state(
            layout,
            wallpapers,
            current_wallpaper,
            contrast,
            Some(contrast_settings_path),
            element_offsets,
        ))
    }

    pub(crate) fn fallback() -> Self {
        let layout = match config_path() {
            Ok(path) => match read_layout(&path) {
                Ok(layout) => layout,
                Err(error) => {
                    eprintln!("Could not load wallpaper widget position: {error}");
                    DEFAULT_LAYOUT
                }
            },
            Err(error) => {
                eprintln!("Could not locate wallpaper widget settings: {error}");
                DEFAULT_LAYOUT
            }
        };
        let (contrast, contrast_settings_path) = match contrast_config_path() {
            Ok(path) => match read_contrast(&path) {
                Ok(contrast) => (contrast, Some(path)),
                Err(error) => {
                    eprintln!("Could not load wallpaper contrast setting: {error}");
                    (DEFAULT_CONTRAST, Some(path))
                }
            },
            Err(error) => {
                eprintln!("Could not locate wallpaper contrast setting: {error}");
                (DEFAULT_CONTRAST, None)
            }
        };
        let element_offsets = match elements_config_path() {
            Ok(path) => match read_element_offsets(&path) {
                Ok(offsets) => offsets,
                Err(error) => {
                    eprintln!("Could not load wallpaper widget component positions: {error}");
                    ElementOffsets::default()
                }
            },
            Err(error) => {
                eprintln!("Could not locate wallpaper widget component settings: {error}");
                ElementOffsets::default()
            }
        };
        let wallpapers = match read_wallpaper_presets(&wallpapers_directory()) {
            Ok(wallpapers) => wallpapers,
            Err(error) => {
                eprintln!("Could not list wallpaper presets: {error}");
                Vec::new()
            }
        };
        let current_wallpaper = match read_current_wallpaper() {
            Ok(wallpaper) => wallpaper,
            Err(error) => {
                eprintln!("Could not read the selected wallpaper: {error}");
                None
            }
        };
        Self::with_state(
            layout,
            wallpapers,
            current_wallpaper,
            contrast,
            contrast_settings_path,
            element_offsets,
        )
    }

    fn with_state(
        layout: QuadLayout,
        wallpapers: Vec<PathBuf>,
        current_wallpaper: Option<PathBuf>,
        contrast: f64,
        contrast_settings_path: Option<PathBuf>,
        element_offsets: ElementOffsets,
    ) -> Self {
        let mut widget = Self {
            layout,
            wallpapers,
            current_wallpaper: None,
            preview_pixbuf: None,
            panel_surface: load_wallpaper_art("widgets/pasin-wallpaper-panel.png"),
            contrast,
            contrast_settings_path,
            contrast_dragging: false,
            contrast_dirty: false,
            element_offsets,
            pressed_control: None,
            hovered_control: None,
        };
        widget.set_current_wallpaper(current_wallpaper);
        widget
    }

    pub(crate) fn input_rectangle(&self) -> (i32, i32, i32, i32) {
        self.layout.input_rectangle()
    }

    pub(crate) unsafe fn draw_wallpaper_tint(&self, cr: *mut c_void) {
        if self.contrast > 0.0 {
            cairo_save(cr);
            cairo_set_source_rgba(cr, 0.11, 0.075, 0.34, self.contrast);
            cairo_paint(cr);
            cairo_restore(cr);
        }
    }

    pub(crate) unsafe fn draw(&self, cr: *mut c_void, screen_w: i32, screen_h: i32) {
        cairo_save(cr);
        viewport_transform(screen_w, screen_h).apply(cr);
        cairo_save(cr);
        polygon_path(cr, self.layout.corners);
        cairo_clip(cr);
        cairo_transform(cr, &self.layout.content_transform());

        if let Some(panel) = self.panel_surface {
            draw_preview(
                cr,
                self.preview_pixbuf,
                self.layout.width,
                self.layout.height,
                self.element_offsets.preview_quad(),
            );
            draw_contrast_slider(
                cr,
                self.contrast,
                self.contrast_dragging,
                self.layout.width,
                self.layout.height,
                self.element_offsets.contrast_track(),
            );
            draw_scaled_surface(
                cr,
                panel,
                0.0,
                0.0,
                self.layout.width,
                self.layout.height,
                ART_PANEL_WIDTH,
                ART_PANEL_HEIGHT,
            );
            for control in [
                Control::Previous,
                Control::Next,
                Control::Shuffle,
                Control::Choose,
            ] {
                if self.hovered_control == Some(control) || self.pressed_control == Some(control) {
                    draw_control_highlight(
                        cr,
                        control_bounds(control, self.layout.width, self.layout.height),
                    );
                }
            }
        } else {
            draw_preview(
                cr,
                self.preview_pixbuf,
                self.layout.width,
                self.layout.height,
                self.element_offsets.preview_quad(),
            );
            draw_text(
                cr,
                "WALLPAPER",
                220.0,
                40.0,
                15.0,
                (0.32, 0.94, 1.0, 0.98),
                true,
            );
            for control in [
                Control::Previous,
                Control::Next,
                Control::Shuffle,
                Control::Choose,
            ] {
                let (x, y, width, height, label) =
                    control_bounds(control, self.layout.width, self.layout.height);
                draw_button(
                    cr,
                    x,
                    y,
                    width,
                    height,
                    label,
                    self.hovered_control == Some(control) || self.pressed_control == Some(control),
                );
            }

            draw_text(
                cr,
                "GLASS SHIELD",
                220.0,
                126.0,
                9.0,
                (0.72, 0.58, 0.9, 0.94),
                true,
            );
            draw_contrast_slider(
                cr,
                self.contrast,
                self.contrast_dragging,
                self.layout.width,
                self.layout.height,
                self.element_offsets.contrast_track(),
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
    ) -> Result<(bool, bool), String> {
        if button != 1 {
            return Ok((false, false));
        }
        let pointer = logical_point(x, y, screen_w, screen_h);
        let inside = point_in_polygon(self.layout.corners, pointer);
        if !inside {
            return Ok((false, false));
        }

        let Some((local_x, local_y)) = self.layout.local_point(pointer) else {
            return Ok((false, false));
        };
        if let Some(control) = control_at(local_x, local_y, self.layout.width, self.layout.height) {
            self.pressed_control = Some(control);
            self.hovered_control = Some(control);
            return Ok((true, false));
        }
        let track = self.element_offsets.contrast_track();
        if contrast_slider_contains(
            local_x,
            local_y,
            self.layout.width,
            self.layout.height,
            track,
        ) {
            self.contrast_dragging = true;
            self.contrast_dirty = false;
            self.update_contrast(
                local_x,
                local_y,
                self.layout.width,
                self.layout.height,
                track,
            );
            return Ok((true, false));
        }

        Ok((true, false))
    }

    pub(crate) fn pointer_motion(
        &mut self,
        x: f64,
        y: f64,
        screen_w: i32,
        screen_h: i32,
    ) -> (bool, bool) {
        let pointer = logical_point(x, y, screen_w, screen_h);
        if self.contrast_dragging {
            let Some((local_x, local_y)) = self.layout.local_point(pointer) else {
                return (false, false);
            };
            return (
                self.update_contrast(
                    local_x,
                    local_y,
                    self.layout.width,
                    self.layout.height,
                    self.element_offsets.contrast_track(),
                ),
                false,
            );
        }
        let inside = point_in_polygon(self.layout.corners, pointer);
        let local = inside.then(|| self.layout.local_point(pointer)).flatten();
        let next_hovered = local.and_then(|(local_x, local_y)| {
            control_at(local_x, local_y, self.layout.width, self.layout.height)
        });
        let changed = self.hovered_control != next_hovered;
        self.hovered_control = next_hovered;
        (changed, false)
    }

    pub(crate) fn pointer_leave(&mut self) -> bool {
        if self.contrast_dragging {
            return false;
        }
        let control_changed = self.hovered_control.take().is_some();
        control_changed
    }

    pub(crate) fn pointer_release(&mut self) -> Result<bool, String> {
        if self.contrast_dragging {
            self.contrast_dragging = false;
            if self.contrast_dirty {
                self.save_contrast()?;
                self.contrast_dirty = false;
            }
            return Ok(true);
        }
        if let Some(control) = self.pressed_control.take() {
            if self.hovered_control == Some(control) {
                self.activate(control)?;
            }
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn refresh(&mut self) -> (bool, Option<String>) {
        match read_current_wallpaper() {
            Ok(wallpaper) => {
                if self.current_wallpaper == wallpaper {
                    return (false, None);
                }
                self.set_current_wallpaper(wallpaper);
                (true, None)
            }
            Err(error) => (false, Some(error)),
        }
    }

    fn activate(&mut self, control: Control) -> Result<(), String> {
        match control {
            Control::Previous => self.select_relative(-1),
            Control::Next => self.select_relative(1),
            Control::Shuffle => self.select_random(),
            Control::Choose => self.choose_wallpaper(),
        }
    }

    fn select_relative(&mut self, delta: isize) -> Result<(), String> {
        if self.wallpapers.is_empty() {
            return Err("No built-in wallpaper presets were found".to_owned());
        }
        let len = self.wallpapers.len();
        let current = self.current_wallpaper.as_ref().and_then(|path| {
            self.wallpapers
                .iter()
                .position(|candidate| candidate == path)
        });
        let index = relative_index(current, delta, len);
        self.apply_wallpaper(self.wallpapers[index].clone())
    }

    fn select_random(&mut self) -> Result<(), String> {
        if self.wallpapers.is_empty() {
            return Err("No built-in wallpaper presets were found".to_owned());
        }
        let len = self.wallpapers.len();
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as usize;
        let current = self.current_wallpaper.as_ref().and_then(|path| {
            self.wallpapers
                .iter()
                .position(|candidate| candidate == path)
        });
        let mut index = seed % len;
        if len > 1 && current == Some(index) {
            index = (index + 1) % len;
        }
        self.apply_wallpaper(self.wallpapers[index].clone())
    }

    fn apply_wallpaper(&mut self, wallpaper: PathBuf) -> Result<(), String> {
        if !wallpaper.is_file() {
            return Err(format!("Wallpaper does not exist: {}", wallpaper.display()));
        }
        let backend = wallpaper_backend_path()?;
        let error_path = wallpaper.clone();
        thread::Builder::new()
            .name("flowork-wallpaper-apply".to_owned())
            .spawn(move || {
                let mut command = Command::new("python3");
                command.arg(backend);
                command.arg(if is_niri_session() {
                    "--niri-apply"
                } else {
                    "--apply"
                });
                match command.arg(&wallpaper).status() {
                    Ok(status) if status.success() => {}
                    Ok(status) => eprintln!(
                        "Wallpaper backend exited with {status} while applying {}",
                        wallpaper.display()
                    ),
                    Err(error) => {
                        eprintln!("Could not apply wallpaper {}: {error}", wallpaper.display())
                    }
                }
            })
            .map_err(|error| format!("could not start wallpaper apply worker: {error}"))?;
        self.set_current_wallpaper(Some(error_path));
        Ok(())
    }

    fn choose_wallpaper(&mut self) -> Result<(), String> {
        let Some(source) = choose_wallpaper_file()? else {
            return Ok(());
        };
        let wallpaper = copy_custom_wallpaper(&source)?;
        self.apply_wallpaper(wallpaper)
    }

    fn update_contrast(
        &mut self,
        local_x: f64,
        local_y: f64,
        width: f64,
        height: f64,
        track: ContrastTrack,
    ) -> bool {
        let point = local_to_artwork(local_x, local_y, width, height);
        let dx = track.end.x - track.start.x;
        let dy = track.end.y - track.start.y;
        let length_squared = dx * dx + dy * dy;
        let progress = (((point.x - track.start.x) * dx + (point.y - track.start.y) * dy)
            / length_squared)
            .clamp(0.0, 1.0);
        let next = progress * MAX_CONTRAST;
        if (next - self.contrast).abs() < f64::EPSILON {
            return false;
        }
        self.contrast = next;
        self.contrast_dirty = true;
        true
    }

    fn save_contrast(&self) -> Result<(), String> {
        let path = self
            .contrast_settings_path
            .as_ref()
            .ok_or_else(|| "wallpaper contrast settings path is unavailable".to_owned())?;
        let parent = path
            .parent()
            .ok_or_else(|| format!("invalid contrast settings path: {}", path.display()))?;
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "could not create wallpaper settings directory {}: {error}",
                parent.display()
            )
        })?;
        let contents = serde_json::to_vec_pretty(&self.contrast)
            .map_err(|error| format!("could not serialize wallpaper contrast: {error}"))?;
        fs::write(path, contents).map_err(|error| {
            format!(
                "could not save wallpaper contrast settings {}: {error}",
                path.display()
            )
        })
    }

    fn set_current_wallpaper(&mut self, wallpaper: Option<PathBuf>) {
        if self.current_wallpaper == wallpaper {
            return;
        }
        if let Some(pixbuf) = self.preview_pixbuf.take() {
            unsafe { g_object_unref(pixbuf as *mut c_void) };
        }
        self.preview_pixbuf = wallpaper.as_deref().and_then(load_preview);
        self.current_wallpaper = wallpaper;
    }
}

impl Drop for WallpaperWidget {
    fn drop(&mut self) {
        if let Some(pixbuf) = self.preview_pixbuf.take() {
            unsafe { g_object_unref(pixbuf as *mut c_void) };
        }
        for surface in [self.panel_surface.take()].into_iter().flatten() {
            unsafe { cairo_surface_destroy(surface as *mut c_void) };
        }
    }
}

fn config_path() -> Result<PathBuf, String> {
    let config_home = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| "could not determine wallpaper widget settings directory".to_owned())?;
    Ok(config_home.join("flowork").join("wallpaper-widget.json"))
}

fn contrast_config_path() -> Result<PathBuf, String> {
    config_path().map(|path| path.with_file_name("wallpaper-widget-contrast.json"))
}

fn elements_config_path() -> Result<PathBuf, String> {
    config_path().map(|path| path.with_file_name("wallpaper-widget-elements.json"))
}

fn read_element_offsets(path: &Path) -> Result<ElementOffsets, String> {
    let offsets = match fs::read(path) {
        Ok(contents) => serde_json::from_slice::<ElementOffsets>(&contents).map_err(|error| {
            format!(
                "could not parse wallpaper component settings {}: {error}",
                path.display()
            )
        })?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => ElementOffsets::default(),
        Err(error) => {
            return Err(format!(
                "could not read wallpaper component settings {}: {error}",
                path.display()
            ))
        }
    };
    validate_element_offsets(offsets)?;
    Ok(offsets)
}

fn validate_element_offsets(offsets: ElementOffsets) -> Result<(), String> {
    if !offsets.preview_size.width.is_finite()
        || !offsets.preview_size.height.is_finite()
        || !offsets.preview.x.is_finite()
        || !offsets.preview.y.is_finite()
        || offsets.preview_size.width < MIN_PREVIEW_WIDTH
        || offsets.preview_size.height < MIN_PREVIEW_HEIGHT
        || offsets.preview_size.width > ART_PANEL_WIDTH
        || offsets.preview_size.height > ART_PANEL_HEIGHT
    {
        return Err("wallpaper preview size is outside the supported range".to_owned());
    }
    if offsets.preview_corners.is_none()
        && clamp_element_offset(
            MovableElement::Preview,
            offsets.preview,
            offsets.preview_size,
        ) != offsets.preview
    {
        return Err("wallpaper component position is outside the panel".to_owned());
    }
    if !valid_preview_quad(offsets.preview_quad()) {
        return Err("wallpaper preview corners are invalid or outside the panel".to_owned());
    }
    let contrast_position_invalid = match offsets.contrast_track {
        Some(track) => !valid_contrast_track(track),
        None => {
            clamp_element_offset(
                MovableElement::Contrast,
                offsets.contrast,
                offsets.preview_size,
            ) != offsets.contrast
        }
    };
    if !offsets.contrast.x.is_finite()
        || !offsets.contrast.y.is_finite()
        || contrast_position_invalid
    {
        return Err("wallpaper component position is outside the panel".to_owned());
    }
    Ok(())
}

fn load_wallpaper_art(filename: &str) -> Option<usize> {
    match crate::desktop_scene::load_flowork_skin_surface(&format!("tengah-desktop/{filename}")) {
        Ok(surface) => Some(surface),
        Err(error) => {
            eprintln!("Could not load wallpaper widget artwork {filename}: {error}");
            None
        }
    }
}

fn read_contrast(path: &Path) -> Result<f64, String> {
    let contents = match fs::read(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(DEFAULT_CONTRAST),
        Err(error) => {
            return Err(format!(
                "could not read wallpaper contrast settings {}: {error}",
                path.display()
            ))
        }
    };
    let contrast: f64 = serde_json::from_slice(&contents).map_err(|error| {
        format!(
            "could not parse wallpaper contrast settings {}: {error}",
            path.display()
        )
    })?;
    if !contrast.is_finite() || !(0.0..=MAX_CONTRAST).contains(&contrast) {
        return Err(format!(
            "wallpaper contrast setting must be between 0 and {MAX_CONTRAST}"
        ));
    }
    if (contrast - LEGACY_MAX_CONTRAST).abs() <= f64::EPSILON {
        Ok(MAX_CONTRAST)
    } else {
        Ok(contrast)
    }
}

fn validate_layout(layout: QuadLayout) -> Result<(), String> {
    layout.validate()?;
    if !(MIN_WIDTH..=MAX_WIDTH).contains(&layout.width)
        || !(MIN_HEIGHT..=MAX_HEIGHT).contains(&layout.height)
    {
        return Err("wallpaper widget layout is outside the supported size".to_owned());
    }
    Ok(())
}

fn read_layout(path: &Path) -> Result<QuadLayout, String> {
    let layout = match fs::read(path) {
        Ok(contents) => serde_json::from_slice::<QuadLayout>(&contents).map_err(|error| {
            format!(
                "could not parse wallpaper widget settings {}: {error}",
                path.display()
            )
        })?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => DEFAULT_LAYOUT,
        Err(error) => {
            return Err(format!(
                "could not read wallpaper widget settings {}: {error}",
                path.display()
            ))
        }
    };
    validate_layout(layout)?;
    Ok(layout)
}

fn theme_directory() -> PathBuf {
    let installed = PathBuf::from("/opt/floworkos/theme");
    if installed.is_dir() {
        installed
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../theme")
    }
}

fn wallpapers_directory() -> PathBuf {
    theme_directory().join("wallpapers")
}

fn wallpaper_backend_path() -> Result<PathBuf, String> {
    let path = theme_directory().join("flowork-wallpaper-settings.py");
    path.is_file()
        .then_some(path.clone())
        .ok_or_else(|| format!("wallpaper backend is missing: {}", path.display()))
}

fn read_wallpaper_presets(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(format!(
                "could not read wallpaper directory {}: {error}",
                directory.display()
            ))
        }
    };
    let mut wallpapers = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            format!(
                "could not read an entry in wallpaper directory {}: {error}",
                directory.display()
            )
        })?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_uppercase();
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if name.starts_with("FLOWORK_BG_")
            && matches!(
                extension.as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "gif" | "svg"
            )
            && path.is_file()
        {
            wallpapers.push(path);
        }
    }
    wallpapers.sort_by_key(|path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
    });
    Ok(wallpapers)
}

fn read_current_wallpaper() -> Result<Option<PathBuf>, String> {
    let mut config_paths = Vec::new();
    if let Some(home) = env::var_os("HOME") {
        if is_niri_session() {
            config_paths.push(PathBuf::from(&home).join(".config/niri/wallpaper.conf"));
        }
        config_paths.push(PathBuf::from(home).join(".config/flowork/wallpaper.conf"));
    }
    if let Some(config_home) = env::var_os("XDG_CONFIG_HOME") {
        let xdg_path = PathBuf::from(config_home).join("flowork/wallpaper.conf");
        if !config_paths.contains(&xdg_path) {
            config_paths.push(xdg_path);
        }
    }
    config_paths.push(theme_directory().join("current-wallpaper.path"));

    for path in config_paths {
        match read_current_path(&path) {
            Ok(Some(wallpaper)) if wallpaper.is_file() => return Ok(Some(wallpaper)),
            Ok(_) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

fn is_niri_session() -> bool {
    env::var_os("NIRI_SOCKET").is_some()
        || env::var("XDG_CURRENT_DESKTOP")
            .map(|desktop| {
                desktop
                    .split(':')
                    .any(|entry| entry.eq_ignore_ascii_case("niri"))
            })
            .unwrap_or(false)
}

fn choose_wallpaper_file() -> Result<Option<PathBuf>, String> {
    let output = Command::new("zenity")
        .arg("--file-selection")
        .arg("--title=Choose wallpaper image")
        .arg("--file-filter=Images | *.png *.jpg *.jpeg *.webp *.gif *.svg")
        .arg("--file-filter=All files | *")
        .output()
        .map_err(|error| format!("could not open wallpaper image picker: {error}"))?;
    if output.status.code() == Some(1) {
        return Ok(None);
    }
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "wallpaper image picker failed with {}: {}",
            output.status,
            detail.trim()
        ));
    }
    let selected = String::from_utf8(output.stdout)
        .map_err(|error| format!("wallpaper image path is not valid UTF-8: {error}"))?;
    let selected = selected.trim_end_matches(|character| character == '\n' || character == '\r');
    if selected.is_empty() {
        return Err("wallpaper image picker returned an empty path".to_owned());
    }
    Ok(Some(PathBuf::from(selected)))
}

fn copy_custom_wallpaper(source: &Path) -> Result<PathBuf, String> {
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "could not determine the Pictures directory".to_owned())?;
    copy_custom_wallpaper_to(source, &home.join("Pictures"))
}

fn copy_custom_wallpaper_to(source: &Path, pictures: &Path) -> Result<PathBuf, String> {
    if !source.is_file() {
        return Err(format!(
            "wallpaper image does not exist: {}",
            source.display()
        ));
    }
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default();
    if !matches!(
        extension.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "svg"
    ) {
        return Err(format!(
            "unsupported wallpaper image format: {}",
            source.display()
        ));
    }

    fs::create_dir_all(&pictures).map_err(|error| {
        format!(
            "could not create wallpaper image directory {}: {error}",
            pictures.display()
        )
    })?;
    let source = fs::canonicalize(source)
        .map_err(|error| format!("could not resolve wallpaper image path: {error}"))?;
    let pictures = fs::canonicalize(pictures)
        .map_err(|error| format!("could not resolve Pictures directory: {error}"))?;
    if source.starts_with(&pictures) {
        return Ok(source);
    }

    let filename = source
        .file_name()
        .ok_or_else(|| "wallpaper image has no filename".to_owned())?;
    let mut destination = pictures.join(filename);
    if destination.exists() {
        let stem = source.file_stem().unwrap_or_default().to_string_lossy();
        let extension = source
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default();
        let suffix = if extension.is_empty() {
            String::new()
        } else {
            format!(".{extension}")
        };
        let mut index = 1u32;
        loop {
            let filename = format!("{stem} ({index}){suffix}");
            let candidate = pictures.join(filename);
            if !candidate.exists() {
                destination = candidate;
                break;
            }
            index = index
                .checked_add(1)
                .ok_or_else(|| "could not choose a unique wallpaper filename".to_owned())?;
        }
    }
    fs::copy(&source, &destination).map_err(|error| {
        format!(
            "could not copy wallpaper image to {}: {error}",
            destination.display()
        )
    })?;
    Ok(destination)
}

fn read_current_path(path: &Path) -> Result<Option<PathBuf>, String> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "could not read selected wallpaper path {}: {error}",
                path.display()
            ))
        }
    };
    let value = contents
        .lines()
        .find_map(|line| line.strip_prefix("current="))
        .or_else(|| contents.lines().next())
        .unwrap_or_default()
        .trim();
    if value.is_empty() {
        return Ok(None);
    }
    let value = value.strip_prefix("file://").unwrap_or(value);
    Ok(Some(PathBuf::from(value)))
}

fn load_preview(path: &Path) -> Option<usize> {
    let filename = match CString::new(path.to_string_lossy().as_bytes()) {
        Ok(filename) => filename,
        Err(error) => {
            eprintln!("Invalid wallpaper preview path {}: {error}", path.display());
            return None;
        }
    };
    let pixbuf = unsafe {
        gdk_pixbuf_new_from_file_at_scale(
            filename.as_ptr(),
            (ART_PREVIEW_WIDTH * 2.0) as i32,
            (ART_PREVIEW_HEIGHT * 2.0) as i32,
            1,
            ptr::null_mut(),
        )
    };
    if pixbuf.is_null() {
        eprintln!("Could not load wallpaper preview: {}", path.display());
        None
    } else {
        Some(pixbuf as usize)
    }
}

fn quad_bounds(corners: [Point; 4]) -> (f64, f64, f64, f64) {
    let min_x = corners
        .iter()
        .map(|point| point.x)
        .fold(f64::INFINITY, f64::min);
    let min_y = corners
        .iter()
        .map(|point| point.y)
        .fold(f64::INFINITY, f64::min);
    let max_x = corners
        .iter()
        .map(|point| point.x)
        .fold(f64::NEG_INFINITY, f64::max);
    let max_y = corners
        .iter()
        .map(|point| point.y)
        .fold(f64::NEG_INFINITY, f64::max);
    (min_x, min_y, max_x - min_x, max_y - min_y)
}

fn valid_preview_quad(corners: [Point; 4]) -> bool {
    if corners.iter().any(|point| {
        !point.x.is_finite()
            || !point.y.is_finite()
            || !(0.0..=ART_PANEL_WIDTH).contains(&point.x)
            || !(0.0..=ART_PANEL_HEIGHT).contains(&point.y)
    }) {
        return false;
    }

    let (_, _, bounds_width, bounds_height) = quad_bounds(corners);
    if bounds_width < MIN_PREVIEW_WIDTH || bounds_height < MIN_PREVIEW_HEIGHT {
        return false;
    }

    let mut twice_area = 0.0;
    for index in 0..4 {
        let current = corners[index];
        let next = corners[(index + 1) % 4];
        let following = corners[(index + 2) % 4];
        let edge_x = next.x - current.x;
        let edge_y = next.y - current.y;
        let next_x = following.x - next.x;
        let next_y = following.y - next.y;
        let cross = edge_x * next_y - edge_y * next_x;
        let edge_length = edge_x.hypot(edge_y);
        if cross <= 1.0e-3 || edge_length < MIN_PREVIEW_EDGE_LENGTH {
            return false;
        }
        twice_area += current.x * next.y - next.x * current.y;
    }
    twice_area.abs() >= MIN_PREVIEW_AREA * 2.0
}

fn cover_crop_geometry(
    source_width: f64,
    source_height: f64,
    destination_width: f64,
    destination_height: f64,
) -> Option<(f64, f64, f64, f64, f64)> {
    if !source_width.is_finite()
        || !source_height.is_finite()
        || !destination_width.is_finite()
        || !destination_height.is_finite()
        || source_width <= 0.0
        || source_height <= 0.0
        || destination_width <= 0.0
        || destination_height <= 0.0
    {
        return None;
    }

    let scale = (destination_width / source_width).max(destination_height / source_height);
    let crop_width = destination_width / scale;
    let crop_height = destination_height / scale;
    Some((
        scale,
        (source_width - crop_width) / 2.0,
        (source_height - crop_height) / 2.0,
        crop_width,
        crop_height,
    ))
}

fn control_bounds(control: Control, width: f64, height: f64) -> (f64, f64, f64, f64, &'static str) {
    let scale_x = width / ART_PANEL_WIDTH;
    let scale_y = height / ART_PANEL_HEIGHT;
    match control {
        Control::Previous => (
            225.0 * scale_x,
            126.0 * scale_y,
            42.0 * scale_x,
            45.0 * scale_y,
            "<",
        ),
        Control::Next => (
            269.0 * scale_x,
            126.0 * scale_y,
            42.0 * scale_x,
            45.0 * scale_y,
            ">",
        ),
        Control::Shuffle => (
            443.0 * scale_x,
            92.0 * scale_y,
            132.0 * scale_x,
            52.0 * scale_y,
            "SHUFFLE",
        ),
        Control::Choose => (
            798.0 * scale_x,
            103.0 * scale_y,
            124.0 * scale_x,
            54.0 * scale_y,
            "UPLOAD",
        ),
    }
}

fn contrast_element_artwork_bounds(track: ContrastTrack) -> (f64, f64, f64, f64) {
    (
        track.start.x.min(track.end.x) - 9.0,
        track.start.y.min(track.end.y) - 9.0,
        track.start.x.max(track.end.x) + 9.0,
        track.start.y.max(track.end.y) + 9.0,
    )
}

fn contrast_slider_bounds(width: f64, height: f64, track: ContrastTrack) -> (Point, Point) {
    (
        artwork_to_local(track.start, width, height),
        artwork_to_local(track.end, width, height),
    )
}

fn valid_contrast_track(track: ContrastTrack) -> bool {
    let points = [track.start, track.end];
    if points
        .iter()
        .any(|point| !point.x.is_finite() || !point.y.is_finite())
    {
        return false;
    }
    let length = (track.end.x - track.start.x).hypot(track.end.y - track.start.y);
    if !(MIN_CONTRAST_TRACK_LENGTH..=ART_PANEL_WIDTH).contains(&length) {
        return false;
    }
    let (left, top, right, bottom) = contrast_element_artwork_bounds(track);
    left >= 0.0 && top >= 0.0 && right <= ART_PANEL_WIDTH && bottom <= ART_PANEL_HEIGHT
}

fn element_bounds_in_artwork(
    element: MovableElement,
    preview_size: PreviewSize,
) -> (f64, f64, f64, f64) {
    match element {
        MovableElement::Preview => (
            ART_PREVIEW_X,
            ART_PREVIEW_Y,
            preview_size.width,
            preview_size.height,
        ),
        MovableElement::Contrast => (
            ART_CONTRAST_SLIDER_X,
            ART_CONTRAST_SLIDER_Y - 12.0,
            ART_CONTRAST_SLIDER_WIDTH + CONTRAST_MOVE_AREA_GAP + ART_CONTRAST_MOVE_AREA_WIDTH,
            24.0,
        ),
    }
}

fn clamp_element_offset(
    element: MovableElement,
    offset: Point,
    preview_size: PreviewSize,
) -> Point {
    let (x, y, width, height) = element_bounds_in_artwork(element, preview_size);
    Point {
        x: offset.x.clamp(-x, ART_PANEL_WIDTH - x - width),
        y: offset.y.clamp(-y, ART_PANEL_HEIGHT - y - height),
    }
}

fn local_to_artwork(x: f64, y: f64, width: f64, height: f64) -> Point {
    Point {
        x: x * ART_PANEL_WIDTH / width,
        y: y * ART_PANEL_HEIGHT / height,
    }
}

fn contrast_slider_contains(x: f64, y: f64, width: f64, height: f64, track: ContrastTrack) -> bool {
    let point = local_to_artwork(x, y, width, height);
    let dx = track.end.x - track.start.x;
    let dy = track.end.y - track.start.y;
    let length = dx.hypot(dy);
    let projection =
        ((point.x - track.start.x) * dx + (point.y - track.start.y) * dy) / (length * length);
    if !(-12.0 / length..=1.0 + 12.0 / length).contains(&projection) {
        return false;
    }
    let closest = Point {
        x: track.start.x + projection.clamp(0.0, 1.0) * dx,
        y: track.start.y + projection.clamp(0.0, 1.0) * dy,
    };
    (point.x - closest.x).hypot(point.y - closest.y) <= 10.0
}

fn artwork_to_local(point: Point, width: f64, height: f64) -> Point {
    Point {
        x: point.x * width / ART_PANEL_WIDTH,
        y: point.y * height / ART_PANEL_HEIGHT,
    }
}

fn bilinear_point(corners: [Point; 4], u: f64, v: f64) -> Point {
    let top_left = corners[0];
    let top_right = corners[1];
    let bottom_right = corners[2];
    let bottom_left = corners[3];
    Point {
        x: top_left.x * (1.0 - u) * (1.0 - v)
            + top_right.x * u * (1.0 - v)
            + bottom_right.x * u * v
            + bottom_left.x * (1.0 - u) * v,
        y: top_left.y * (1.0 - u) * (1.0 - v)
            + top_right.y * u * (1.0 - v)
            + bottom_right.y * u * v
            + bottom_left.y * (1.0 - u) * v,
    }
}

fn triangle_transform(source: [Point; 3], destination: [Point; 3]) -> Option<cairo_matrix_t> {
    let source_x1 = source[1].x - source[0].x;
    let source_y1 = source[1].y - source[0].y;
    let source_x2 = source[2].x - source[0].x;
    let source_y2 = source[2].y - source[0].y;
    let determinant = source_x1 * source_y2 - source_x2 * source_y1;
    if determinant.abs() < f64::EPSILON {
        return None;
    }

    let destination_x1 = destination[1].x - destination[0].x;
    let destination_y1 = destination[1].y - destination[0].y;
    let destination_x2 = destination[2].x - destination[0].x;
    let destination_y2 = destination[2].y - destination[0].y;
    let xx = (destination_x1 * source_y2 - destination_x2 * source_y1) / determinant;
    let xy = (source_x1 * destination_x2 - source_x2 * destination_x1) / determinant;
    let yx = (destination_y1 * source_y2 - destination_y2 * source_y1) / determinant;
    let yy = (source_x1 * destination_y2 - source_x2 * destination_y1) / determinant;
    Some(cairo_matrix_t {
        xx,
        yx,
        xy,
        yy,
        x0: destination[0].x - xx * source[0].x - xy * source[0].y,
        y0: destination[0].y - yx * source[0].x - yy * source[0].y,
    })
}

unsafe fn draw_preview_triangle(
    cr: *mut c_void,
    pixbuf: *mut c_void,
    source: [Point; 3],
    destination: [Point; 3],
) {
    let Some(transform) = triangle_transform(source, destination) else {
        return;
    };
    cairo_save(cr);
    cairo_new_path(cr);
    cairo_move_to(cr, destination[0].x, destination[0].y);
    cairo_line_to(cr, destination[1].x, destination[1].y);
    cairo_line_to(cr, destination[2].x, destination[2].y);
    cairo_close_path(cr);
    cairo_clip(cr);
    cairo_transform(cr, &transform);
    gdk_cairo_set_source_pixbuf(cr, pixbuf, 0.0, 0.0);
    cairo_paint(cr);
    cairo_restore(cr);
}

unsafe fn draw_preview(
    cr: *mut c_void,
    preview_pixbuf: Option<usize>,
    width: f64,
    height: f64,
    corners: [Point; 4],
) {
    let local_corners = corners.map(|point| artwork_to_local(point, width, height));
    let image_geometry = preview_pixbuf.and_then(|value| {
        let pixbuf = value as *mut c_void;
        let source_width = gdk_pixbuf_get_width(pixbuf) as f64;
        let source_height = gdk_pixbuf_get_height(pixbuf) as f64;
        let (_, _, bounds_width, bounds_height) = quad_bounds(corners);
        cover_crop_geometry(source_width, source_height, bounds_width, bounds_height).map(
            |(_, crop_x, crop_y, crop_width, crop_height)| {
                (pixbuf, crop_x, crop_y, crop_width, crop_height)
            },
        )
    });
    if let Some((pixbuf, crop_x, crop_y, crop_width, crop_height)) = image_geometry {
        let columns = 8;
        let rows = 4;

        cairo_save(cr);
        cairo_new_path(cr);
        cairo_move_to(cr, local_corners[0].x, local_corners[0].y);
        for corner in &local_corners[1..] {
            cairo_line_to(cr, corner.x, corner.y);
        }
        cairo_close_path(cr);
        cairo_clip(cr);

        for row in 0..rows {
            let v0 = row as f64 / rows as f64;
            let v1 = (row + 1) as f64 / rows as f64;
            for column in 0..columns {
                let u0 = column as f64 / columns as f64;
                let u1 = (column + 1) as f64 / columns as f64;
                let source = [
                    Point {
                        x: crop_x + crop_width * u0,
                        y: crop_y + crop_height * v0,
                    },
                    Point {
                        x: crop_x + crop_width * u1,
                        y: crop_y + crop_height * v0,
                    },
                    Point {
                        x: crop_x + crop_width * u1,
                        y: crop_y + crop_height * v1,
                    },
                    Point {
                        x: crop_x + crop_width * u0,
                        y: crop_y + crop_height * v1,
                    },
                ];
                let destination = [
                    artwork_to_local(bilinear_point(corners, u0, v0), width, height),
                    artwork_to_local(bilinear_point(corners, u1, v0), width, height),
                    artwork_to_local(bilinear_point(corners, u1, v1), width, height),
                    artwork_to_local(bilinear_point(corners, u0, v1), width, height),
                ];
                draw_preview_triangle(
                    cr,
                    pixbuf,
                    [source[0], source[1], source[2]],
                    [destination[0], destination[1], destination[2]],
                );
                draw_preview_triangle(
                    cr,
                    pixbuf,
                    [source[0], source[2], source[3]],
                    [destination[0], destination[2], destination[3]],
                );
            }
        }
        cairo_restore(cr);
    } else {
        let (x, y, bounds_width, bounds_height) = quad_bounds(corners);
        draw_text(
            cr,
            "NO PREVIEW",
            (x + bounds_width * 0.26) * width / ART_PANEL_WIDTH,
            (y + bounds_height * 0.55) * height / ART_PANEL_HEIGHT,
            11.0,
            (0.66, 0.84, 0.9, 0.8),
            true,
        );
    }
    cairo_new_path(cr);
    cairo_move_to(cr, local_corners[0].x, local_corners[0].y);
    for corner in &local_corners[1..] {
        cairo_line_to(cr, corner.x, corner.y);
    }
    cairo_close_path(cr);
    cairo_set_source_rgba(cr, 0.42, 0.9, 1.0, 0.62);
    cairo_set_line_width(cr, 1.4);
    cairo_stroke(cr);
}

unsafe fn draw_button(
    cr: *mut c_void,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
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
        y + height * 0.64,
        10.0,
        (0.78, 0.95, 1.0, 0.98),
        true,
    );
}

unsafe fn draw_contrast_slider(
    cr: *mut c_void,
    contrast: f64,
    dragging: bool,
    width: f64,
    height: f64,
    track: ContrastTrack,
) {
    let progress = (contrast / MAX_CONTRAST).clamp(0.0, 1.0);
    let (start, end) = contrast_slider_bounds(width, height, track);
    let progress_point = Point {
        x: start.x + (end.x - start.x) * progress,
        y: start.y + (end.y - start.y) * progress,
    };
    cairo_move_to(cr, start.x, start.y);
    cairo_line_to(cr, end.x, end.y);
    cairo_set_source_rgba(cr, 0.18, 0.26, 0.55, 0.85);
    cairo_set_line_width(cr, 4.0);
    cairo_stroke(cr);
    cairo_move_to(cr, start.x, start.y);
    cairo_line_to(cr, progress_point.x, progress_point.y);
    cairo_set_source_rgba(cr, 0.34, 0.55, 1.0, 0.98);
    cairo_set_line_width(cr, 4.0);
    cairo_stroke(cr);
    cairo_arc(
        cr,
        progress_point.x,
        progress_point.y,
        if dragging { 8.0 } else { 6.0 },
        0.0,
        std::f64::consts::TAU,
    );
    cairo_set_source_rgba(cr, 0.82, 0.88, 1.0, 1.0);
    cairo_fill(cr);
}

unsafe fn draw_control_highlight(cr: *mut c_void, bounds: (f64, f64, f64, f64, &'static str)) {
    let (x, y, width, height, _) = bounds;
    cairo_rectangle(cr, x, y, width, height);
    cairo_set_source_rgba(cr, 0.26, 0.48, 1.0, 0.22);
    cairo_fill(cr);
}

unsafe fn draw_scaled_surface(
    cr: *mut c_void,
    surface: usize,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    source_width: f64,
    source_height: f64,
) {
    cairo_save(cr);
    cairo_translate(cr, x, y);
    cairo_scale(cr, width / source_width, height / source_height);
    cairo_set_source_surface(cr, surface as *mut c_void, 0.0, 0.0);
    cairo_paint(cr);
    cairo_restore(cr);
}

fn control_at(x: f64, y: f64, width: f64, height: f64) -> Option<Control> {
    [
        Control::Previous,
        Control::Next,
        Control::Shuffle,
        Control::Choose,
    ]
    .into_iter()
    .find(|control| {
        let (left, top, button_width, button_height, _) = control_bounds(*control, width, height);
        (left..=left + button_width).contains(&x) && (top..=top + button_height).contains(&y)
    })
}

fn logical_point(x: f64, y: f64, screen_w: i32, screen_h: i32) -> Point {
    let transform = viewport_transform(screen_w, screen_h);
    Point {
        x: (x - transform.offset_x) / transform.scale,
        y: (y - transform.offset_y) / transform.scale,
    }
}

fn relative_index(current: Option<usize>, delta: isize, len: usize) -> usize {
    match current {
        Some(index) => (index as isize + delta).rem_euclid(len as isize) as usize,
        None if delta < 0 => len - 1,
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_is_valid_and_sits_in_the_left_top_area() {
        assert!(DEFAULT_LAYOUT.validate().is_ok());
        assert!(DEFAULT_LAYOUT.corners[0].x < 100.0);
        assert!(DEFAULT_LAYOUT.corners[0].y < 100.0);
        assert!(DEFAULT_LAYOUT.width >= 1000.0);
        assert_eq!(
            WallpaperWidget::with_state(
                DEFAULT_LAYOUT,
                Vec::new(),
                None,
                DEFAULT_CONTRAST,
                None,
                ElementOffsets::default(),
            )
            .layout,
            DEFAULT_LAYOUT
        );
    }

    #[test]
    fn preview_cover_crop_fills_and_centers_landscape_and_portrait_images() {
        let size = ElementOffsets::default().preview_size;
        for (source_width, source_height) in [(360.0, 152.0), (140.0, 224.0)] {
            let (scale, crop_x, crop_y, crop_width, crop_height) =
                cover_crop_geometry(source_width, source_height, size.width, size.height).unwrap();

            assert!((crop_width * scale - size.width).abs() < 1e-9);
            assert!((crop_height * scale - size.height).abs() < 1e-9);
            assert!((crop_x - (source_width - crop_width) / 2.0).abs() < 1e-9);
            assert!((crop_y - (source_height - crop_height) / 2.0).abs() < 1e-9);
        }

        assert!(cover_crop_geometry(0.0, 64.0, size.width, size.height,).is_none());
    }

    #[test]
    fn preset_catalog_only_returns_supported_flowork_wallpapers() {
        let directory = test_directory("catalog");
        fs::write(directory.join("FLOWORK_BG_1.jpeg"), b"image").unwrap();
        fs::write(directory.join("flowork_bg_2.PNG"), b"image").unwrap();
        fs::write(directory.join("custom.png"), b"image").unwrap();
        fs::write(directory.join("FLOWORK_BG_3.txt"), b"not an image").unwrap();

        let wallpapers = read_wallpaper_presets(&directory).unwrap();
        assert_eq!(wallpapers.len(), 2);
        assert!(wallpapers[0].file_name().unwrap() < wallpapers[1].file_name().unwrap());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn current_wallpaper_config_preserves_equals_in_paths() {
        let directory = test_directory("config");
        let wallpaper = directory.join("my=wallpaper.jpeg");
        fs::write(&wallpaper, b"image").unwrap();
        let config = directory.join("wallpaper.conf");
        fs::write(&config, format!("current={}\n", wallpaper.display())).unwrap();

        assert_eq!(read_current_path(&config).unwrap(), Some(wallpaper));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn wallpaper_navigation_wraps_and_defaults_to_first_or_last() {
        assert_eq!(relative_index(Some(2), 1, 3), 0);
        assert_eq!(relative_index(Some(0), -1, 3), 2);
        assert_eq!(relative_index(None, 1, 3), 0);
        assert_eq!(relative_index(None, -1, 3), 2);
    }

    #[test]
    fn control_hit_regions_follow_the_cropped_pasin_artwork() {
        let art_to_layout = |x: f64, y: f64| {
            (
                x * DEFAULT_LAYOUT.width / ART_PANEL_WIDTH,
                y * DEFAULT_LAYOUT.height / ART_PANEL_HEIGHT,
            )
        };

        for (control, art_point) in [
            (Control::Previous, (246.0, 148.0)),
            (Control::Next, (290.0, 148.0)),
            (Control::Shuffle, (509.0, 118.0)),
            (Control::Choose, (860.0, 130.0)),
        ] {
            let (x, y) = art_to_layout(art_point.0, art_point.1);
            assert_eq!(
                control_at(x, y, DEFAULT_LAYOUT.width, DEFAULT_LAYOUT.height),
                Some(control)
            );
        }

        let (slider_x, slider_y) = art_to_layout(500.0, 165.0);
        assert!(contrast_slider_contains(
            slider_x,
            slider_y,
            DEFAULT_LAYOUT.width,
            DEFAULT_LAYOUT.height,
            ElementOffsets::default().contrast_track(),
        ));
    }

    #[test]
    fn contrast_slider_persists_its_value_without_moving_the_widget() {
        let directory = test_directory("contrast");
        let settings_path = directory.join("wallpaper-widget-contrast.json");
        let mut widget = WallpaperWidget::with_state(
            DEFAULT_LAYOUT,
            Vec::new(),
            None,
            DEFAULT_CONTRAST,
            Some(settings_path.clone()),
            ElementOffsets::default(),
        );
        let original_layout = widget.layout;
        let (slider_start, slider_end) = contrast_slider_bounds(
            DEFAULT_LAYOUT.width,
            DEFAULT_LAYOUT.height,
            ElementOffsets::default().contrast_track(),
        );
        let start = DEFAULT_LAYOUT.point_from_local(
            slider_start.x + (slider_end.x - slider_start.x) * 0.3,
            slider_start.y + (slider_end.y - slider_start.y) * 0.3,
        );
        let end = DEFAULT_LAYOUT.point_from_local(slider_end.x, slider_end.y);

        assert_eq!(
            widget.pointer_press(1, start.x, start.y, 2560, 1080),
            Ok((true, false))
        );
        assert_eq!(
            widget.pointer_motion(end.x, end.y, 2560, 1080),
            (true, false)
        );
        assert_eq!(widget.pointer_release(), Ok(true));
        assert!((read_contrast(&settings_path).unwrap() - 1.0).abs() < 1e-12);
        assert_eq!(widget.layout, original_layout);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn contrast_track_geometry_remains_valid() {
        let track = ElementOffsets::default().contrast_track();
        assert!(valid_contrast_track(track));
        assert!(!valid_contrast_track(ContrastTrack {
            start: Point { x: 381.0, y: 165.0 },
            end: Point { x: 400.0, y: 165.0 },
        }));
        assert!(!valid_contrast_track(ContrastTrack {
            start: Point { x: 900.0, y: 165.0 },
            end: Point {
                x: 1050.0,
                y: 165.0
            },
        }));
    }

    #[test]
    fn preview_and_contrast_track_positions_are_locked() {
        let directory = test_directory("locked-components");
        let settings_path = directory.join("wallpaper-widget-elements.json");
        let mut widget = WallpaperWidget::with_state(
            DEFAULT_LAYOUT,
            Vec::new(),
            None,
            DEFAULT_CONTRAST,
            None,
            ElementOffsets::default(),
        );
        let original_track = widget.element_offsets.contrast_track();

        let (preview_x, preview_y, preview_width, preview_height) =
            quad_bounds(widget.element_offsets.preview_quad());
        let preview_start_local = artwork_to_local(
            Point {
                x: preview_x + preview_width / 2.0,
                y: preview_y + preview_height / 2.0,
            },
            DEFAULT_LAYOUT.width,
            DEFAULT_LAYOUT.height,
        );
        let preview_start =
            DEFAULT_LAYOUT.point_from_local(preview_start_local.x, preview_start_local.y);
        let preview_end = DEFAULT_LAYOUT
            .point_from_local(preview_start_local.x + 20.0, preview_start_local.y + 10.0);
        let locked_preview = widget.element_offsets.preview_quad();

        assert_eq!(
            widget.pointer_press(1, preview_start.x, preview_start.y, 2560, 1080),
            Ok((true, false))
        );
        assert_eq!(
            widget.pointer_motion(preview_end.x, preview_end.y, 2560, 1080),
            (false, false)
        );
        assert_eq!(widget.pointer_release(), Ok(false));
        assert_eq!(widget.element_offsets.preview_quad(), locked_preview);
        assert_eq!(widget.element_offsets.contrast, Point { x: 0.0, y: 0.0 });

        let old_drag_start = artwork_to_local(
            Point { x: 700.0, y: 165.0 },
            DEFAULT_LAYOUT.width,
            DEFAULT_LAYOUT.height,
        );
        let old_drag_end =
            DEFAULT_LAYOUT.point_from_local(old_drag_start.x + 18.0, old_drag_start.y + 9.0);
        let old_drag_start = DEFAULT_LAYOUT.point_from_local(old_drag_start.x, old_drag_start.y);
        assert_eq!(
            widget.pointer_press(1, old_drag_start.x, old_drag_start.y, 2560, 1080),
            Ok((true, false))
        );
        assert_eq!(
            widget.pointer_motion(old_drag_end.x, old_drag_end.y, 2560, 1080),
            (false, false)
        );
        assert_eq!(widget.pointer_release(), Ok(false));
        assert_eq!(widget.element_offsets.preview_quad(), locked_preview);
        assert_eq!(widget.element_offsets.contrast_track(), original_track);
        assert_eq!(widget.contrast, DEFAULT_CONTRAST);
        assert_eq!(widget.layout, DEFAULT_LAYOUT);
        assert!(!settings_path.exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn saved_preview_parallelogram_is_valid_and_preserved() {
        let corners = [
            Point { x: 85.0, y: 58.0 },
            Point { x: 205.0, y: 68.0 },
            Point { x: 195.0, y: 128.0 },
            Point { x: 75.0, y: 118.0 },
        ];
        let offsets = ElementOffsets {
            preview_corners: Some(corners),
            ..ElementOffsets::default()
        };
        assert!(valid_preview_quad(corners));
        assert!(validate_element_offsets(offsets).is_ok());
        assert_eq!(offsets.preview_quad(), corners);

        assert_point_near(
            Point {
                x: corners[1].x - corners[0].x,
                y: corners[1].y - corners[0].y,
            },
            Point {
                x: corners[2].x - corners[3].x,
                y: corners[2].y - corners[3].y,
            },
        );
        assert_point_near(
            Point {
                x: corners[3].x - corners[0].x,
                y: corners[3].y - corners[0].y,
            },
            Point {
                x: corners[2].x - corners[1].x,
                y: corners[2].y - corners[1].y,
            },
        );
        assert!(!valid_preview_quad([
            Point { x: -1.0, y: 0.0 },
            corners[1],
            corners[2],
            corners[3],
        ]));
        assert!(!valid_preview_quad([
            corners[0], corners[2], corners[1], corners[3],
        ]));
    }

    #[test]
    fn triangle_transform_maps_image_vertices_to_preview_vertices() {
        let source = [
            Point { x: 0.0, y: 0.0 },
            Point { x: 1.0, y: 0.0 },
            Point { x: 0.0, y: 1.0 },
        ];
        let destination = [
            Point { x: 4.0, y: 7.0 },
            Point { x: 8.0, y: 9.0 },
            Point { x: 2.0, y: 13.0 },
        ];
        let transform = triangle_transform(source, destination).unwrap();
        for (source, expected) in source.into_iter().zip(destination) {
            let actual = Point {
                x: transform.xx * source.x + transform.xy * source.y + transform.x0,
                y: transform.yx * source.x + transform.yy * source.y + transform.y0,
            };
            assert_point_near(actual, expected);
        }
    }

    #[test]
    fn old_component_settings_load_with_a_rectangular_preview() {
        let directory = test_directory("legacy-component-settings");
        let settings_path = directory.join("wallpaper-widget-elements.json");
        fs::write(
            &settings_path,
            br#"{"preview":{"x":12.0,"y":8.0},"contrast":{"x":4.0,"y":2.0}}"#,
        )
        .unwrap();

        let offsets = read_element_offsets(&settings_path).unwrap();
        assert_eq!(offsets.preview_corners, None);
        assert_eq!(offsets.contrast_track, None);
        assert_point_near(offsets.preview_quad()[0], Point { x: 77.0, y: 57.0 });
        assert_point_near(offsets.preview_quad()[2], Point { x: 209.0, y: 121.0 });
        assert!(validate_element_offsets(ElementOffsets {
            contrast: Point { x: 40.0, y: 0.0 },
            ..ElementOffsets::default()
        })
        .is_ok());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn movable_components_remain_inside_the_panel() {
        for element in [MovableElement::Preview, MovableElement::Contrast] {
            let offset = clamp_element_offset(
                element,
                Point {
                    x: 10_000.0,
                    y: 10_000.0,
                },
                ElementOffsets::default().preview_size,
            );
            let bounds = element_bounds_in_artwork(element, ElementOffsets::default().preview_size);
            assert!(bounds.0 + offset.x + bounds.2 <= ART_PANEL_WIDTH);
            assert!(bounds.1 + offset.y + bounds.3 <= ART_PANEL_HEIGHT);
            assert!(validate_element_offsets({
                let mut offsets = ElementOffsets::default();
                match element {
                    MovableElement::Preview => offsets.preview = offset,
                    MovableElement::Contrast => offsets.contrast = offset,
                }
                offsets
            })
            .is_ok());
        }
    }

    #[test]
    fn legacy_max_contrast_maps_to_the_new_full_range() {
        let directory = test_directory("legacy-contrast");
        let settings_path = directory.join("wallpaper-widget-contrast.json");
        fs::write(&settings_path, b"0.6").unwrap();

        assert_eq!(read_contrast(&settings_path).unwrap(), MAX_CONTRAST);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn widget_position_is_locked_against_body_and_corner_drags() {
        let directory = test_directory("locked-layout");
        let settings_path = directory.join("wallpaper-widget.json");
        let locked_layout = QuadLayout {
            width: DEFAULT_LAYOUT.width,
            height: DEFAULT_LAYOUT.height,
            corners: [
                Point { x: 300.0, y: 240.0 },
                Point {
                    x: 1180.0,
                    y: 240.0,
                },
                Point {
                    x: 1180.0,
                    y: 430.0,
                },
                Point { x: 300.0, y: 380.0 },
            ],
        };
        fs::write(&settings_path, serde_json::to_vec(&locked_layout).unwrap()).unwrap();
        let mut widget = WallpaperWidget::with_state(
            read_layout(&settings_path).unwrap(),
            Vec::new(),
            None,
            DEFAULT_CONTRAST,
            None,
            ElementOffsets::default(),
        );

        for start in [
            locked_layout.point_from_local(1100.0, 140.0),
            locked_layout.corners[0],
            locked_layout.corners[1],
            locked_layout.corners[2],
            locked_layout.corners[3],
        ] {
            let end = Point {
                x: start.x + 8.0,
                y: start.y + 6.0,
            };
            assert_eq!(
                widget.pointer_press(1, start.x, start.y, 2560, 1080),
                Ok((true, false))
            );
            assert_eq!(widget.pointer_motion(end.x, end.y, 2560, 1080).1, false);
            assert_eq!(widget.pointer_release(), Ok(false));
            assert_eq!(widget.layout, locked_layout);
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn uploaded_wallpaper_is_copied_to_pictures_without_overwriting_files() {
        let directory = test_directory("upload");
        let source = directory.join("source");
        let pictures = directory.join("Pictures");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("sunset.png"), b"new wallpaper").unwrap();
        fs::create_dir_all(&pictures).unwrap();
        fs::write(pictures.join("sunset.png"), b"existing picture").unwrap();

        let saved = copy_custom_wallpaper_to(&source.join("sunset.png"), &pictures).unwrap();
        assert_eq!(saved.file_name().unwrap(), "sunset (1).png");
        assert_eq!(fs::read(&saved).unwrap(), b"new wallpaper");
        assert_eq!(
            fs::read(pictures.join("sunset.png")).unwrap(),
            b"existing picture"
        );
        fs::remove_dir_all(directory).unwrap();
    }

    fn test_directory(name: &str) -> PathBuf {
        let path = env::temp_dir().join(format!(
            "flowork-wallpaper-widget-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn assert_point_near(actual: Point, expected: Point) {
        assert!((actual.x - expected.x).abs() < 1e-8);
        assert!((actual.y - expected.y).abs() < 1e-8);
    }
}
