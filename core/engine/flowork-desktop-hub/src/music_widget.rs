use crate::desktop_scene::{draw_centered_text, draw_text, viewport_transform};
use crate::ffi::*;
use crate::widget_geometry::{point_in_polygon, polygon_path, Point, QuadLayout};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

const DEFAULT_LAYOUT: WidgetLayout = WidgetLayout {
    width: 512.0,
    height: 260.0,
    volume: 100.0,
    looping: false,
    corners: [
        Point {
            x: 1737.0,
            y: 744.0,
        },
        Point {
            x: 2249.0,
            y: 744.0,
        },
        Point {
            x: 2249.0,
            y: 1004.0,
        },
        Point {
            x: 1737.0,
            y: 1004.0,
        },
    ],
};
const MIN_WIDTH: f64 = 300.0;
const MIN_HEIGHT: f64 = 260.0;
const MAX_WIDTH: f64 = 900.0;
const MAX_HEIGHT: f64 = 650.0;
const IPC_TIMEOUT: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum WidgetShape {
    Box,
    Parallelogram,
    Concave,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
struct WidgetLayout {
    width: f64,
    height: f64,
    #[serde(default = "default_volume")]
    volume: f64,
    #[serde(default)]
    looping: bool,
    corners: [Point; 4],
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default)]
struct LegacyWidgetLayout {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    rotation: f64,
    shape: WidgetShape,
}

impl Default for LegacyWidgetLayout {
    fn default() -> Self {
        Self {
            x: DEFAULT_LAYOUT.corners[0].x,
            y: DEFAULT_LAYOUT.corners[0].y,
            width: DEFAULT_LAYOUT.width,
            height: DEFAULT_LAYOUT.height,
            rotation: 0.0,
            shape: WidgetShape::Box,
        }
    }
}

impl Default for WidgetLayout {
    fn default() -> Self {
        DEFAULT_LAYOUT
    }
}

impl WidgetLayout {
    fn validate(self) -> Result<Self, String> {
        if !self.volume.is_finite() {
            return Err("widget layout contains a non-finite value".to_owned());
        }
        if !(MIN_WIDTH..=MAX_WIDTH).contains(&self.width)
            || !(MIN_HEIGHT..=MAX_HEIGHT).contains(&self.height)
            || !(0.0..=100.0).contains(&self.volume)
        {
            return Err("widget layout is outside the desktop bounds".to_owned());
        }
        self.geometry().validate()?;
        Ok(self)
    }

    fn from_saved_json(contents: &[u8]) -> Result<Self, serde_json::Error> {
        let value: Value = serde_json::from_slice(contents)?;
        if value.get("corners").is_some() {
            serde_json::from_value(value)
        } else {
            let legacy: LegacyWidgetLayout = serde_json::from_value(value)?;
            Ok(legacy.into_layout())
        }
    }

    fn input_rectangle(self) -> (i32, i32, i32, i32) {
        self.geometry().input_rectangle()
    }

    fn content_transform(self) -> cairo_matrix_t {
        self.geometry().content_transform()
    }

    fn geometry(self) -> QuadLayout {
        QuadLayout {
            width: self.width,
            height: self.height,
            corners: self.corners,
        }
    }

    #[cfg(test)]
    fn point_from_local(self, x: f64, y: f64) -> Point {
        self.geometry().point_from_local(x, y)
    }

    fn local_point(self, point: Point) -> Option<(f64, f64)> {
        self.geometry().local_point(point)
    }
}

impl LegacyWidgetLayout {
    fn into_layout(self) -> WidgetLayout {
        let slant = (self.width * 0.12).min(28.0);
        let mut corners = match self.shape {
            WidgetShape::Box | WidgetShape::Concave => [
                Point {
                    x: self.x,
                    y: self.y,
                },
                Point {
                    x: self.x + self.width,
                    y: self.y,
                },
                Point {
                    x: self.x + self.width,
                    y: self.y + self.height,
                },
                Point {
                    x: self.x,
                    y: self.y + self.height,
                },
            ],
            WidgetShape::Parallelogram => [
                Point {
                    x: self.x + slant,
                    y: self.y,
                },
                Point {
                    x: self.x + self.width,
                    y: self.y,
                },
                Point {
                    x: self.x + self.width - slant,
                    y: self.y + self.height,
                },
                Point {
                    x: self.x,
                    y: self.y + self.height,
                },
            ],
        };
        let center = Point {
            x: self.x + self.width * 0.5,
            y: self.y + self.height * 0.5,
        };
        let radians = self.rotation.to_radians();
        for point in &mut corners {
            let dx = point.x - center.x;
            let dy = point.y - center.y;
            *point = Point {
                x: center.x + dx * radians.cos() - dy * radians.sin(),
                y: center.y + dx * radians.sin() + dy * radians.cos(),
            };
        }
        WidgetLayout {
            width: self.width,
            height: self.height,
            volume: DEFAULT_LAYOUT.volume,
            looping: DEFAULT_LAYOUT.looping,
            corners,
        }
    }
}

fn default_volume() -> f64 {
    DEFAULT_LAYOUT.volume
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    ChooseFolder,
    Previous,
    TogglePlayback,
    Next,
    Progress,
    Volume,
    Loop,
}

fn transport_control_if_loaded(control: Control, loaded_track: bool) -> Option<Control> {
    loaded_track.then_some(control)
}

#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Rect {
    fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x <= self.x + self.width && y <= self.y + self.height
    }
}

pub(crate) struct MusicWidget {
    layout: WidgetLayout,
    config_path: Option<PathBuf>,
    hovered: Option<Control>,
    volume_dragging: bool,
    picker: Option<Receiver<Result<Option<PathBuf>, String>>>,
    player: Option<Child>,
    socket_path: Option<PathBuf>,
    loaded_track: bool,
    title: String,
    artist: String,
    playing: bool,
    position: f64,
    duration: f64,
    visualizer_phase: f64,
    queued_tracks: usize,
    last_player_error: Option<String>,
}

impl Default for MusicWidget {
    fn default() -> Self {
        Self {
            layout: DEFAULT_LAYOUT,
            config_path: None,
            hovered: None,
            volume_dragging: false,
            picker: None,
            player: None,
            socket_path: None,
            loaded_track: false,
            title: String::new(),
            artist: String::new(),
            playing: false,
            position: 0.0,
            duration: 0.0,
            visualizer_phase: 0.0,
            queued_tracks: 0,
            last_player_error: None,
        }
    }
}

impl MusicWidget {
    pub(crate) fn new() -> Result<Self, String> {
        let config_path = config_path()?;
        let layout = match fs::read(&config_path) {
            Ok(contents) => WidgetLayout::from_saved_json(&contents)
                .map_err(|error| format!("could not parse {}: {error}", config_path.display()))?
                .validate()?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => DEFAULT_LAYOUT,
            Err(error) => return Err(format!("could not read {}: {error}", config_path.display())),
        };
        let mut widget = Self {
            layout,
            config_path: Some(config_path),
            ..Self::default()
        };
        widget.attach_existing_player()?;
        Ok(widget)
    }

    pub(crate) fn input_rectangle(&self) -> (i32, i32, i32, i32) {
        self.layout.input_rectangle()
    }

    pub(crate) unsafe fn draw(&self, cr: *mut std::ffi::c_void, screen_w: i32, screen_h: i32) {
        cairo_save(cr);
        viewport_transform(screen_w, screen_h).apply(cr);
        cairo_save(cr);
        polygon_path(cr, self.layout.corners);
        cairo_clip(cr);
        cairo_transform(cr, &self.layout.content_transform());
        draw_player_contents(self, cr);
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

        let point = self.logical_point(x, y, screen_w, screen_h);
        if !point_in_polygon(self.layout.corners, point) {
            return Ok((false, false));
        }
        let Some((local_x, local_y)) = self.layout.local_point(point) else {
            return Ok((false, false));
        };

        match self.control_at(local_x, local_y) {
            Some(Control::ChooseFolder) => self.start_folder_picker()?,
            Some(Control::Loop) => self.toggle_looping()?,
            Some(Control::Volume) => {
                self.set_volume(volume_at(self.layout.width, local_x))?;
                self.volume_dragging = true;
            }
            Some(control @ (Control::TogglePlayback | Control::Previous | Control::Next)) => {
                if let Some(control) = transport_control_if_loaded(control, self.loaded_track) {
                    match control {
                        Control::TogglePlayback => {
                            self.send_player_command(json!(["cycle", "pause"]))?;
                            self.playing = !self.playing;
                        }
                        Control::Previous => self.previous_track()?,
                        Control::Next => self.next_track()?,
                        _ => {}
                    }
                }
            }
            Some(Control::Progress) if self.loaded_track && self.duration > 0.0 => {
                let progress = progress_rect(self.layout.width, self.layout.height);
                let percent = ((local_x - progress.x) / progress.width).clamp(0.0, 1.0) * 100.0;
                self.send_player_command(json!(["seek", percent, "absolute-percent"]))?;
                self.position = self.duration * percent / 100.0;
            }
            Some(Control::Progress) => {}
            None => return Ok((false, false)),
        }
        Ok((true, false))
    }

    fn previous_track(&self) -> Result<(), String> {
        if self.position > 4.0 {
            return self.send_player_command(json!(["seek", 0, "absolute"]));
        }
        let socket_path = self
            .socket_path
            .as_ref()
            .ok_or_else(|| "music player is not running".to_owned())?;
        let position = get_property(socket_path, "playlist-pos")?
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        if position > 0 {
            self.send_player_command(json!(["playlist-prev", "weak"]))
        } else if self.layout.looping {
            let count = get_property(socket_path, "playlist-count")?
                .and_then(|value| value.as_u64())
                .unwrap_or(0);
            if count > 0 {
                self.send_player_command(json!(["playlist-play-index", count - 1]))
            } else {
                self.send_player_command(json!(["seek", 0, "absolute"]))
            }
        } else {
            self.send_player_command(json!(["seek", 0, "absolute"]))
        }
    }

    fn next_track(&self) -> Result<(), String> {
        let socket_path = self
            .socket_path
            .as_ref()
            .ok_or_else(|| "music player is not running".to_owned())?;
        let position = get_property(socket_path, "playlist-pos")?.and_then(|value| value.as_u64());
        let count = get_property(socket_path, "playlist-count")?.and_then(|value| value.as_u64());
        match position.zip(count) {
            Some((position, count)) if position + 1 < count => {
                self.send_player_command(json!(["playlist-next", "weak"]))
            }
            Some((_, count)) if self.layout.looping && count > 0 => {
                self.send_player_command(json!(["playlist-play-index", 0]))
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn pointer_motion(
        &mut self,
        x: f64,
        y: f64,
        screen_w: i32,
        screen_h: i32,
    ) -> Result<(bool, bool), String> {
        let mut volume_changed = false;
        if self.volume_dragging {
            let pointer = self.logical_point(x, y, screen_w, screen_h);
            if let Some((local_x, _)) = self.layout.local_point(pointer) {
                if local_x.is_finite() {
                    match self.set_volume(volume_at(self.layout.width, local_x)) {
                        Ok(changed) => volume_changed = changed,
                        Err(error) => {
                            self.volume_dragging = false;
                            return Err(error);
                        }
                    }
                }
            }
        }

        let next_hover = if !self.volume_dragging {
            let point = self.logical_point(x, y, screen_w, screen_h);
            if point_in_polygon(self.layout.corners, point) {
                self.layout
                    .local_point(point)
                    .and_then(|(local_x, local_y)| self.control_at(local_x, local_y))
            } else {
                None
            }
        } else {
            None
        };
        let redraw = volume_changed || self.hovered != next_hover;
        self.hovered = next_hover;
        Ok((redraw, false))
    }

    pub(crate) fn pointer_release(&mut self) -> Result<bool, String> {
        if self.volume_dragging {
            self.volume_dragging = false;
            self.save_layout()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub(crate) fn pointer_leave(&mut self) -> bool {
        self.hovered.take().is_some()
    }

    pub(crate) fn animation_tick(&mut self) -> bool {
        if !self.loaded_track || !self.playing {
            return false;
        }
        self.visualizer_phase = (self.visualizer_phase + 0.34) % std::f64::consts::TAU;
        true
    }

    pub(crate) fn refresh(&mut self) -> (bool, Option<String>) {
        let mut changed = false;
        if let Some(receiver) = self.picker.as_ref() {
            match receiver.try_recv() {
                Ok(Ok(Some(path))) => {
                    self.picker = None;
                    match self.load_folder(path) {
                        Ok(()) => changed = true,
                        Err(error) => return (true, Some(error)),
                    }
                }
                Ok(Ok(None)) => {
                    self.picker = None;
                    changed = true;
                }
                Ok(Err(error)) => {
                    self.picker = None;
                    return (true, Some(error));
                }
                Err(TryRecvError::Disconnected) => {
                    self.picker = None;
                    return (
                        true,
                        Some("music folder picker stopped before returning a result".to_owned()),
                    );
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        if let Some(player) = self.player.as_mut() {
            match player.try_wait() {
                Ok(Some(status)) => {
                    self.player = None;
                    self.socket_path = None;
                    self.loaded_track = false;
                    self.title.clear();
                    self.artist.clear();
                    self.playing = false;
                    self.position = 0.0;
                    self.duration = 0.0;
                    self.queued_tracks = 0;
                    changed = true;
                    return (
                        changed,
                        Some(format!("music player exited unexpectedly with {status}")),
                    );
                }
                Ok(None) => {}
                Err(error) => {
                    return (
                        changed,
                        Some(format!("could not inspect mpv process: {error}")),
                    )
                }
            }
        }

        if !self.loaded_track {
            return (changed, None);
        }
        let Some(socket_path) = self.socket_path.as_ref() else {
            return (changed, None);
        };

        let before = (
            self.title.clone(),
            self.artist.clone(),
            self.playing,
            self.position,
            self.duration,
            self.queued_tracks,
            self.layout.volume,
            self.layout.looping,
        );
        let result = (|| {
            if let Some(value) = get_property(socket_path, "media-title")? {
                if let Some(title) = value.as_str().filter(|title| !title.is_empty()) {
                    self.title = title.to_owned();
                }
            }
            if let Some(value) = get_property(socket_path, "metadata/by-key/artist")? {
                if let Some(artist) = value.as_str().filter(|artist| !artist.is_empty()) {
                    self.artist = artist.to_owned();
                }
            }
            if let Some(value) = get_property(socket_path, "pause")? {
                if let Some(paused) = value.as_bool() {
                    self.playing = !paused;
                }
            }
            if let Some(value) = get_property(socket_path, "time-pos")? {
                if let Some(position) = value.as_f64() {
                    self.position = position.max(0.0);
                }
            }
            if let Some(value) = get_property(socket_path, "duration")? {
                if let Some(duration) = value.as_f64() {
                    self.duration = duration.max(0.0);
                }
            }
            if let Some(value) = get_property(socket_path, "volume")? {
                if let Some(volume) = value.as_f64() {
                    self.layout.volume = volume.clamp(0.0, 100.0);
                }
            }
            if let Some(value) = get_property(socket_path, "loop-playlist")? {
                self.layout.looping = loop_is_enabled(&value);
            }
            if let Some(value) = get_property(socket_path, "playlist-count")? {
                if let Some(count) = value.as_u64() {
                    self.queued_tracks = count as usize;
                }
            }
            Ok::<(), String>(())
        })();

        match result {
            Ok(()) => {
                self.last_player_error = None;
                let after = (
                    self.title.clone(),
                    self.artist.clone(),
                    self.playing,
                    self.position,
                    self.duration,
                    self.queued_tracks,
                    self.layout.volume,
                    self.layout.looping,
                );
                (changed || before != after, None)
            }
            Err(error) => {
                let report = (self.last_player_error.as_deref() != Some(error.as_str()))
                    .then(|| error.clone());
                self.last_player_error = Some(error);
                (changed, report)
            }
        }
    }

    fn logical_point(&self, x: f64, y: f64, screen_w: i32, screen_h: i32) -> Point {
        if !x.is_finite() || !y.is_finite() {
            return Point {
                x: f64::NAN,
                y: f64::NAN,
            };
        }
        let viewport = viewport_transform(screen_w, screen_h);
        Point {
            x: (x - viewport.offset_x) / viewport.scale,
            y: (y - viewport.offset_y) / viewport.scale,
        }
    }

    fn control_at(&self, x: f64, y: f64) -> Option<Control> {
        if folder_rect(self.layout.width).contains(x, y) {
            Some(Control::ChooseFolder)
        } else if loop_rect(self.layout.width).contains(x, y) {
            Some(Control::Loop)
        } else if volume_rect(self.layout.width)
            .expand(8.0, 10.0)
            .contains(x, y)
        {
            Some(Control::Volume)
        } else if previous_rect(self.layout.width, self.layout.height).contains(x, y) {
            Some(Control::Previous)
        } else if play_rect(self.layout.width, self.layout.height).contains(x, y) {
            Some(Control::TogglePlayback)
        } else if next_rect(self.layout.width, self.layout.height).contains(x, y) {
            Some(Control::Next)
        } else if progress_rect(self.layout.width, self.layout.height)
            .expand(8.0, 11.0)
            .contains(x, y)
        {
            Some(Control::Progress)
        } else {
            None
        }
    }

    fn start_folder_picker(&mut self) -> Result<(), String> {
        if self.picker.is_some() {
            return Ok(());
        }
        let (sender, receiver) = mpsc::channel();
        thread::Builder::new()
            .name("flowork-music-picker".to_owned())
            .spawn(move || {
                let result = choose_music_folder();
                let _ = sender.send(result);
            })
            .map_err(|error| format!("could not start music folder picker: {error}"))?;
        self.picker = Some(receiver);
        Ok(())
    }

    fn set_volume(&mut self, volume: f64) -> Result<bool, String> {
        let volume = volume.round().clamp(0.0, 100.0);
        if (self.layout.volume - volume).abs() < f64::EPSILON {
            return Ok(false);
        }
        if self.socket_path.is_some() {
            self.send_player_command(json!(["set_property", "volume", volume]))?;
        }
        self.layout.volume = volume;
        Ok(true)
    }

    fn toggle_looping(&mut self) -> Result<(), String> {
        let looping = !self.layout.looping;
        if self.socket_path.is_some() {
            self.send_player_command(json!([
                "set_property",
                "loop-playlist",
                if looping { "inf" } else { "no" }
            ]))?;
        }
        self.layout.looping = looping;
        self.save_layout()
    }

    fn load_folder(&mut self, folder: PathBuf) -> Result<(), String> {
        let tracks = audio_files_in_folder(&folder)?;
        let encoded_tracks = tracks
            .iter()
            .map(|path| {
                path.to_str()
                    .ok_or_else(|| "mpv requires UTF-8 music file paths".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;

        self.ensure_player()?;
        self.send_player_command(json!(["set_property", "volume", self.layout.volume]))?;
        self.send_player_command(json!([
            "set_property",
            "loop-playlist",
            if self.layout.looping { "inf" } else { "no" }
        ]))?;
        for (index, path) in encoded_tracks.iter().enumerate() {
            self.send_player_command(json!([
                "loadfile",
                path,
                if index == 0 { "replace" } else { "append" }
            ]))?;
        }
        self.loaded_track = true;
        self.title = tracks[0]
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.artist = "LOCAL AUDIO".to_owned();
        self.playing = true;
        self.position = 0.0;
        self.duration = 0.0;
        self.queued_tracks = tracks.len();
        self.last_player_error = None;
        Ok(())
    }

    fn attach_existing_player(&mut self) -> Result<(), String> {
        self.attach_player_at(runtime_socket_path()?)
    }

    fn attach_player_at(&mut self, socket_path: PathBuf) -> Result<(), String> {
        match UnixStream::connect(&socket_path) {
            Ok(stream) => drop(stream),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(())
            }
            Err(error) => {
                return Err(format!(
                    "could not connect to the existing music player: {error}"
                ))
            }
        }
        let count = get_property(&socket_path, "playlist-count")?
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        self.socket_path = Some(socket_path);
        self.queued_tracks = count as usize;
        if count == 0 {
            return Ok(());
        }
        self.loaded_track = true;
        self.title = "CURRENT TRACK".to_owned();
        self.artist = "LOCAL AUDIO".to_owned();
        let (_, error) = self.refresh();
        if let Some(error) = error {
            return Err(error);
        }
        Ok(())
    }

    fn ensure_player(&mut self) -> Result<(), String> {
        if let Some(player) = self.player.as_mut() {
            if player
                .try_wait()
                .map_err(|error| format!("could not inspect mpv process: {error}"))?
                .is_none()
            {
                return Ok(());
            }
            self.player = None;
            self.socket_path = None;
        }

        let socket_path = runtime_socket_path()?;
        if UnixStream::connect(&socket_path).is_ok() {
            self.socket_path = Some(socket_path);
            return Ok(());
        }
        if let Ok(metadata) = fs::symlink_metadata(&socket_path) {
            if metadata.file_type().is_socket() {
                fs::remove_file(&socket_path).map_err(|error| {
                    format!(
                        "could not remove stale music player socket {}: {error}",
                        socket_path.display()
                    )
                })?;
            }
        }

        let mut child = Command::new("/usr/bin/mpv")
            .arg("--no-config")
            .arg("--idle=yes")
            .arg("--no-video")
            .arg("--no-terminal")
            .arg("--force-window=no")
            .arg(format!("--input-ipc-server={}", socket_path.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("could not start mpv: {error}"))?;

        for _ in 0..40 {
            if UnixStream::connect(&socket_path).is_ok() {
                self.socket_path = Some(socket_path);
                self.player = Some(child);
                return Ok(());
            }
            if let Some(status) = child
                .try_wait()
                .map_err(|error| format!("could not inspect mpv process: {error}"))?
            {
                return Err(format!(
                    "mpv exited before opening its IPC socket: {status}"
                ));
            }
            thread::sleep(Duration::from_millis(50));
        }

        child.kill().map_err(|error| {
            format!("mpv did not open its IPC socket and could not stop it: {error}")
        })?;
        let _ = child.wait();
        Err("mpv did not open its IPC socket within two seconds".to_owned())
    }

    fn send_player_command(&self, command: Value) -> Result<(), String> {
        let socket_path = self
            .socket_path
            .as_ref()
            .ok_or_else(|| "music player is not running".to_owned())?;
        run_command(socket_path, command)
    }

    fn save_layout(&self) -> Result<(), String> {
        let path = self
            .config_path
            .as_ref()
            .ok_or_else(|| "music widget settings path is unavailable".to_owned())?;
        self.layout.validate()?;
        let parent = path
            .parent()
            .ok_or_else(|| format!("invalid settings path: {}", path.display()))?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
        let temporary_path = path.with_extension("json.tmp");
        let serialized = serde_json::to_vec_pretty(&self.layout)
            .map_err(|error| format!("could not serialize music widget settings: {error}"))?;
        fs::write(&temporary_path, serialized)
            .map_err(|error| format!("could not write {}: {error}", temporary_path.display()))?;
        fs::rename(&temporary_path, path)
            .map_err(|error| format!("could not save {}: {error}", path.display()))
    }
}

impl Rect {
    fn expand(self, horizontal: f64, vertical: f64) -> Self {
        Self {
            x: self.x - horizontal,
            y: self.y - vertical,
            width: self.width + horizontal * 2.0,
            height: self.height + vertical * 2.0,
        }
    }
}

fn config_path() -> Result<PathBuf, String> {
    let base = if let Some(path) = env::var_os("XDG_CONFIG_HOME") {
        PathBuf::from(path)
    } else if let Some(home) = env::var_os("HOME") {
        PathBuf::from(home).join(".config")
    } else {
        return Err("neither XDG_CONFIG_HOME nor HOME is available".to_owned());
    };
    Ok(base
        .join("floworkos")
        .join("widgets")
        .join("music-player.json"))
}

fn runtime_socket_path() -> Result<PathBuf, String> {
    let runtime_dir = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| "XDG_RUNTIME_DIR is not available for the music player".to_owned())?;
    if !runtime_dir.is_dir() {
        return Err(format!(
            "music player runtime directory is unavailable: {}",
            runtime_dir.display()
        ));
    }
    Ok(runtime_dir.join("flowork-music-widget.sock"))
}

fn choose_music_folder() -> Result<Option<PathBuf>, String> {
    let output = Command::new("zenity")
        .arg("--file-selection")
        .arg("--directory")
        .arg("--title=Choose music folder")
        .output()
        .map_err(|error| format!("could not open music folder picker: {error}"))?;
    if output.status.success() {
        let mut path = output.stdout;
        if path.last() == Some(&b'\n') {
            path.pop();
        }
        if path.is_empty() {
            return Ok(None);
        }
        Ok(Some(PathBuf::from(std::ffi::OsString::from_vec(path))))
    } else if output.status.code() == Some(1) {
        Ok(None)
    } else {
        Err(format!(
            "music folder picker exited with status {}",
            output.status
        ))
    }
}

fn is_supported_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "wma"
            )
        })
}

fn audio_files_in_folder(folder: &Path) -> Result<Vec<PathBuf>, String> {
    if !folder.is_dir() {
        return Err(format!("music folder is unavailable: {}", folder.display()));
    }
    let mut tracks = fs::read_dir(folder)
        .map_err(|error| format!("could not read {}: {error}", folder.display()))?
        .map(|entry| {
            entry
                .map(|entry| entry.path())
                .map_err(|error| format!("could not read music folder entry: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    tracks.retain(|path| path.is_file() && is_supported_audio_file(path));
    tracks.sort();
    if tracks.is_empty() {
        return Err(format!(
            "no supported audio files were found in {}",
            folder.display()
        ));
    }
    Ok(tracks)
}

fn loop_is_enabled(value: &Value) -> bool {
    value
        .as_bool()
        .unwrap_or_else(|| value.as_str() == Some("inf"))
}

fn ipc_request(socket_path: &Path, command: Value) -> Result<Value, String> {
    let stream = UnixStream::connect(socket_path)
        .map_err(|error| format!("could not connect to mpv: {error}"))?;
    stream
        .set_read_timeout(Some(IPC_TIMEOUT))
        .map_err(|error| format!("could not set mpv IPC timeout: {error}"))?;
    stream
        .set_write_timeout(Some(IPC_TIMEOUT))
        .map_err(|error| format!("could not set mpv IPC timeout: {error}"))?;

    let mut stream = stream;
    let request = json!({"command": command, "request_id": 1});
    serde_json::to_writer(&mut stream, &request)
        .map_err(|error| format!("could not encode mpv command: {error}"))?;
    stream
        .write_all(b"\n")
        .map_err(|error| format!("could not send mpv command: {error}"))?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        let bytes = reader
            .read_line(&mut line)
            .map_err(|error| format!("could not read mpv response: {error}"))?;
        if bytes == 0 {
            return Err("mpv closed its IPC connection without a response".to_owned());
        }
        let response: Value = serde_json::from_str(&line)
            .map_err(|error| format!("could not parse mpv response: {error}"))?;
        if response.get("request_id").and_then(Value::as_u64) != Some(1) {
            continue;
        }
        return Ok(response);
    }
}

fn run_command(socket_path: &Path, command: Value) -> Result<(), String> {
    let response = ipc_request(socket_path, command)?;
    match response.get("error").and_then(Value::as_str) {
        Some("success") => Ok(()),
        Some(error) => Err(format!("mpv rejected command: {error}")),
        None => Err("mpv returned a response without a status".to_owned()),
    }
}

fn get_property(socket_path: &Path, name: &str) -> Result<Option<Value>, String> {
    let response = ipc_request(socket_path, json!(["get_property", name]))?;
    match response.get("error").and_then(Value::as_str) {
        Some("success") => Ok(response.get("data").cloned()),
        Some("property unavailable" | "property not found") => Ok(None),
        Some(error) => Err(format!("mpv could not read {name}: {error}")),
        None => Err("mpv returned a property response without a status".to_owned()),
    }
}

fn folder_rect(width: f64) -> Rect {
    Rect {
        x: width - 140.0,
        y: 12.0,
        width: 126.0,
        height: 31.0,
    }
}

fn volume_rect(width: f64) -> Rect {
    Rect {
        x: 68.0,
        y: 58.0,
        width: (width - 196.0).max(1.0),
        height: 6.0,
    }
}

fn loop_rect(width: f64) -> Rect {
    Rect {
        x: width - 76.0,
        y: 52.0,
        width: 64.0,
        height: 24.0,
    }
}

fn volume_at(width: f64, x: f64) -> f64 {
    let slider = volume_rect(width);
    ((x - slider.x) / slider.width * 100.0)
        .clamp(0.0, 100.0)
        .round()
}

fn previous_rect(width: f64, height: f64) -> Rect {
    Rect {
        x: width * 0.5 - 82.0,
        y: height - 79.0,
        width: 42.0,
        height: 42.0,
    }
}

fn play_rect(width: f64, height: f64) -> Rect {
    Rect {
        x: width * 0.5 - 27.0,
        y: height - 84.0,
        width: 54.0,
        height: 54.0,
    }
}

fn next_rect(width: f64, height: f64) -> Rect {
    Rect {
        x: width * 0.5 + 40.0,
        y: height - 79.0,
        width: 42.0,
        height: 42.0,
    }
}

fn progress_rect(width: f64, height: f64) -> Rect {
    Rect {
        x: 22.0,
        y: height * 0.62,
        width: (width - 44.0).max(1.0),
        height: 5.0,
    }
}

unsafe fn draw_player_contents(widget: &MusicWidget, cr: *mut std::ffi::c_void) {
    let width = widget.layout.width;
    let height = widget.layout.height;
    let cyan = (0.42, 0.89, 1.0, 0.95);
    let white = (0.9, 0.96, 1.0, 0.94);
    let muted = (0.63, 0.74, 0.8, 0.82);

    draw_text(cr, "FLOWORK  /  MUSIC", 20.0, 31.0, 12.0, cyan, true);
    draw_rect_button(
        cr,
        folder_rect(width),
        "CHOOSE FOLDER",
        widget.hovered == Some(Control::ChooseFolder),
    );
    draw_text(cr, "VOL", 20.0, 69.0, 9.0, muted, true);
    draw_volume_slider(cr, volume_rect(width), widget.layout.volume, widget.hovered);
    draw_text(
        cr,
        &format!("{:.0}%", widget.layout.volume),
        volume_rect(width).x + volume_rect(width).width + 8.0,
        69.0,
        9.0,
        muted,
        true,
    );
    draw_rect_button(
        cr,
        loop_rect(width),
        if widget.layout.looping {
            "LOOP ON"
        } else {
            "LOOP OFF"
        },
        widget.hovered == Some(Control::Loop),
    );

    let center_x = 78.0;
    let center_y = height * 0.4;
    cairo_new_path(cr);
    cairo_arc(cr, center_x, center_y, 49.0, 0.0, std::f64::consts::TAU);
    cairo_set_source_rgba(cr, 0.035, 0.14, 0.19, 0.95);
    cairo_fill_preserve(cr);
    cairo_set_line_width(cr, 1.5);
    cairo_set_source_rgba(cr, 0.28, 0.82, 0.96, 0.9);
    cairo_stroke(cr);
    for radius in [38.0, 28.0] {
        cairo_new_path(cr);
        cairo_arc(cr, center_x, center_y, radius, 0.0, std::f64::consts::TAU);
        cairo_set_line_width(cr, 1.0);
        cairo_set_source_rgba(cr, 0.42, 0.78, 0.86, 0.28);
        cairo_stroke(cr);
    }
    cairo_new_path(cr);
    cairo_arc(cr, center_x, center_y, 16.0, 0.0, std::f64::consts::TAU);
    cairo_set_source_rgba(cr, 0.18, 0.68, 0.84, 0.92);
    cairo_fill(cr);
    for index in 0..19 {
        let envelope = (1.0 - (index as f64 - 9.0).abs() / 11.0).max(0.12);
        let activity = if widget.playing {
            0.5 + 0.5 * (widget.visualizer_phase + index as f64 * 0.79).sin()
        } else {
            0.08
        };
        let bar_height = (5.0 + activity * 23.0) * envelope;
        let x = center_x - 44.0 + index as f64 * 4.8;
        let y = center_y + 37.0 - bar_height;
        cairo_rectangle(cr, x, y, 3.2, bar_height);
        cairo_set_source_rgba(
            cr,
            0.35,
            0.87,
            0.98,
            if widget.playing { 0.95 } else { 0.52 },
        );
        cairo_fill(cr);
    }

    let info_x = 145.0;
    let title = if widget.loaded_track {
        &widget.title
    } else {
        "No track selected"
    };
    let artist = if widget.loaded_track {
        &widget.artist
    } else {
        "Choose a local audio file"
    };
    let fitted_title = fit_text(cr, title, width - info_x - 20.0, 20.0, true);
    let fitted_artist = fit_text(cr, artist, width - info_x - 20.0, 12.0, false);
    draw_text(cr, &fitted_title, info_x, center_y - 4.0, 20.0, white, true);
    draw_text(
        cr,
        &fitted_artist,
        info_x,
        center_y + 20.0,
        12.0,
        muted,
        false,
    );
    let status = if widget.loaded_track {
        if widget.playing {
            "PLAYING"
        } else {
            "PAUSED"
        }
    } else if widget.picker.is_some() {
        "OPENING MUSIC FOLDER"
    } else {
        "READY"
    };
    draw_text(cr, status, info_x, center_y + 44.0, 10.0, cyan, true);

    let progress = progress_rect(width, height);
    cairo_rectangle(cr, progress.x, progress.y, progress.width, progress.height);
    cairo_set_source_rgba(cr, 0.78, 0.9, 0.96, 0.18);
    cairo_fill(cr);
    let ratio = if widget.duration > 0.0 {
        (widget.position / widget.duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    cairo_rectangle(
        cr,
        progress.x,
        progress.y,
        (progress.width * ratio).max(if ratio > 0.0 { 2.0 } else { 0.0 }),
        progress.height,
    );
    cairo_set_source_rgba(cr, 0.34, 0.84, 0.98, 0.95);
    cairo_fill(cr);

    let time_y = progress.y + 22.0;
    draw_text(
        cr,
        &format_time(widget.position),
        progress.x,
        time_y,
        10.0,
        muted,
        false,
    );
    let remaining = format_remaining_time(widget.position, widget.duration);
    let time_width = text_width(cr, &remaining, 10.0, false);
    draw_text(
        cr,
        &remaining,
        progress.x + progress.width - time_width,
        time_y,
        10.0,
        muted,
        false,
    );

    draw_transport_button(
        cr,
        previous_rect(width, height),
        Control::Previous,
        widget.hovered,
        widget.playing,
    );
    draw_transport_button(
        cr,
        play_rect(width, height),
        Control::TogglePlayback,
        widget.hovered,
        widget.playing,
    );
    draw_transport_button(
        cr,
        next_rect(width, height),
        Control::Next,
        widget.hovered,
        widget.playing,
    );
    let queue_text = if widget.queued_tracks > 1 {
        format!("{} TRACKS IN FOLDER", widget.queued_tracks)
    } else {
        "MPV AUDIO ENGINE".to_owned()
    };
    draw_centered_text(
        cr,
        &queue_text,
        width * 0.5,
        height - 13.0,
        9.0,
        muted,
        true,
    );
}

unsafe fn draw_volume_slider(
    cr: *mut std::ffi::c_void,
    rect: Rect,
    volume: f64,
    hovered: Option<Control>,
) {
    let active = hovered == Some(Control::Volume);
    cairo_rectangle(cr, rect.x, rect.y, rect.width, rect.height);
    cairo_set_source_rgba(cr, 0.78, 0.9, 0.96, 0.22);
    cairo_fill(cr);
    cairo_rectangle(
        cr,
        rect.x,
        rect.y,
        rect.width * (volume / 100.0).clamp(0.0, 1.0),
        rect.height,
    );
    cairo_set_source_rgba(cr, 0.34, 0.84, 0.98, 0.95);
    cairo_fill(cr);
    cairo_new_path(cr);
    cairo_arc(
        cr,
        rect.x + rect.width * (volume / 100.0).clamp(0.0, 1.0),
        rect.y + rect.height * 0.5,
        if active { 6.0 } else { 4.5 },
        0.0,
        std::f64::consts::TAU,
    );
    cairo_set_source_rgba(cr, 0.8, 0.96, 1.0, 1.0);
    cairo_fill(cr);
}

unsafe fn draw_rect_button(cr: *mut std::ffi::c_void, rect: Rect, label: &str, hovered: bool) {
    cairo_rectangle(cr, rect.x, rect.y, rect.width, rect.height);
    cairo_set_source_rgba(
        cr,
        0.06,
        if hovered { 0.43 } else { 0.25 },
        if hovered { 0.56 } else { 0.34 },
        0.82,
    );
    cairo_fill_preserve(cr);
    cairo_set_line_width(cr, 1.0);
    cairo_set_source_rgba(cr, 0.34, 0.85, 0.97, if hovered { 0.98 } else { 0.58 });
    cairo_stroke(cr);
    draw_centered_text(
        cr,
        label,
        rect.x + rect.width * 0.5,
        rect.y + rect.height * 0.5 + 4.0,
        9.0,
        (0.88, 0.96, 1.0, 0.96),
        true,
    );
}

unsafe fn draw_transport_button(
    cr: *mut std::ffi::c_void,
    rect: Rect,
    control: Control,
    hovered: Option<Control>,
    playing: bool,
) {
    let radius = if control == Control::TogglePlayback {
        23.0
    } else {
        17.0
    };
    let center_x = rect.x + rect.width * 0.5;
    let center_y = rect.y + rect.height * 0.5;
    let active = hovered == Some(control);
    cairo_new_path(cr);
    cairo_arc(cr, center_x, center_y, radius, 0.0, std::f64::consts::TAU);
    cairo_set_source_rgba(
        cr,
        0.04,
        if active { 0.42 } else { 0.25 },
        if active { 0.57 } else { 0.38 },
        if control == Control::TogglePlayback {
            0.95
        } else {
            0.72
        },
    );
    cairo_fill_preserve(cr);
    cairo_set_line_width(cr, 1.2);
    cairo_set_source_rgba(cr, 0.36, 0.86, 0.98, if active { 1.0 } else { 0.68 });
    cairo_stroke(cr);

    match control {
        Control::TogglePlayback if playing => {
            cairo_rectangle(cr, center_x - 6.0, center_y - 8.0, 4.0, 16.0);
            cairo_rectangle(cr, center_x + 2.0, center_y - 8.0, 4.0, 16.0);
        }
        Control::TogglePlayback => {
            cairo_move_to(cr, center_x - 5.0, center_y - 9.0);
            cairo_line_to(cr, center_x + 9.0, center_y);
            cairo_line_to(cr, center_x - 5.0, center_y + 9.0);
            cairo_close_path(cr);
        }
        Control::Previous => {
            cairo_rectangle(cr, center_x - 9.0, center_y - 8.0, 2.0, 16.0);
            cairo_move_to(cr, center_x + 7.0, center_y - 8.0);
            cairo_line_to(cr, center_x - 4.0, center_y);
            cairo_line_to(cr, center_x + 7.0, center_y + 8.0);
            cairo_close_path(cr);
        }
        Control::Next => {
            cairo_rectangle(cr, center_x + 7.0, center_y - 8.0, 2.0, 16.0);
            cairo_move_to(cr, center_x - 7.0, center_y - 8.0);
            cairo_line_to(cr, center_x + 4.0, center_y);
            cairo_line_to(cr, center_x - 7.0, center_y + 8.0);
            cairo_close_path(cr);
        }
        _ => {}
    }
    cairo_set_source_rgba(cr, 0.82, 0.96, 1.0, 0.98);
    cairo_fill(cr);
}

fn text_width(cr: *mut std::ffi::c_void, value: &str, size: f64, bold: bool) -> f64 {
    let font = std::ffi::CString::new("Sans").expect("font name is valid");
    let text = std::ffi::CString::new(value.replace('\0', " ")).expect("text contains no nul");
    unsafe {
        cairo_select_font_face(
            cr,
            font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            if bold {
                CAIRO_FONT_WEIGHT_BOLD
            } else {
                CAIRO_FONT_WEIGHT_NORMAL
            },
        );
        cairo_set_font_size(cr, size.max(1.0));
        let mut extents = cairo_text_extents_t {
            x_bearing: 0.0,
            y_bearing: 0.0,
            width: 0.0,
            height: 0.0,
            x_advance: 0.0,
            y_advance: 0.0,
        };
        cairo_text_extents(cr, text.as_ptr(), &mut extents);
        extents.width
    }
}

fn fit_text(
    cr: *mut std::ffi::c_void,
    value: &str,
    max_width: f64,
    size: f64,
    bold: bool,
) -> String {
    if text_width(cr, value, size, bold) <= max_width {
        return value.to_owned();
    }
    let mut fitted = value.to_owned();
    while !fitted.is_empty() && text_width(cr, &format!("{fitted}…"), size, bold) > max_width {
        fitted.pop();
    }
    format!("{fitted}…")
}

fn format_time(seconds: f64) -> String {
    let total = if seconds.is_finite() {
        seconds.max(0.0).floor() as u64
    } else {
        0
    };
    format!("{:02}:{:02}", total / 60, total % 60)
}

fn format_remaining_time(position: f64, duration: f64) -> String {
    if !duration.is_finite() || duration <= 0.0 {
        return "--:--".to_owned();
    }
    let position = if position.is_finite() {
        position.max(0.0)
    } else {
        0.0
    };
    format!("-{}", format_time((duration - position).max(0.0)))
}

#[cfg(test)]
mod tests {
    use super::{
        audio_files_in_folder, format_remaining_time, format_time, loop_rect, next_rect, play_rect,
        point_in_polygon, previous_rect, transport_control_if_loaded, volume_rect, Control,
        MusicWidget, Point, WidgetLayout, DEFAULT_LAYOUT,
    };
    use serde_json::{json, Value};
    use std::fs;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn mock_mpv(
        socket_path: PathBuf,
        connection_count: usize,
    ) -> (thread::JoinHandle<()>, Arc<Mutex<Vec<Value>>>) {
        let listener = UnixListener::bind(socket_path).expect("bind mock mpv socket");
        let commands = Arc::new(Mutex::new(Vec::new()));
        let thread_commands = Arc::clone(&commands);
        let worker = thread::spawn(move || {
            for _ in 0..connection_count {
                let (mut stream, _) = listener.accept().expect("accept mock mpv request");
                let mut line = String::new();
                if BufReader::new(&stream)
                    .read_line(&mut line)
                    .expect("read mock mpv request")
                    == 0
                {
                    continue;
                }
                let request: Value = serde_json::from_str(&line).expect("parse mock mpv request");
                let command = request["command"].clone();
                let response = if command[0] == "get_property" {
                    let property = command[1].as_str().expect("property name");
                    if property == "metadata/by-key/artist" {
                        json!({
                            "request_id": request["request_id"].clone(),
                            "error": "property not found",
                        })
                    } else {
                        let value = match property {
                            "playlist-count" => json!(3),
                            "playlist-pos" => json!(0),
                            "media-title" => json!("Restored song"),
                            "pause" => json!(false),
                            "time-pos" => json!(12.5),
                            "duration" => json!(180.0),
                            "volume" => json!(64.0),
                            "loop-playlist" => json!(false),
                            _ => Value::Null,
                        };
                        json!({
                            "request_id": request["request_id"].clone(),
                            "error": "success",
                            "data": value,
                        })
                    }
                } else {
                    thread_commands
                        .lock()
                        .expect("lock mock command list")
                        .push(command);
                    json!({
                        "request_id": request["request_id"].clone(),
                        "error": "success",
                    })
                };
                serde_json::to_writer(&mut stream, &response).expect("write mock response");
                stream.write_all(b"\n").expect("finish mock response");
            }
        });
        (worker, commands)
    }

    fn click_control(widget: &mut MusicWidget, rect: super::Rect) {
        let point = widget
            .layout
            .point_from_local(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
        assert_eq!(
            widget
                .pointer_press(1, point.x, point.y, 2560, 1080)
                .expect("music transport control"),
            (true, false)
        );
    }

    #[test]
    fn default_player_layout_fits_under_crypto_and_folder_widgets() {
        assert_eq!(DEFAULT_LAYOUT.input_rectangle(), (1737, 744, 512, 260));
        assert!(DEFAULT_LAYOUT.validate().is_ok());
    }

    #[test]
    fn transport_controls_do_not_request_a_folder_without_a_track() {
        for control in [Control::Previous, Control::TogglePlayback, Control::Next] {
            assert_eq!(transport_control_if_loaded(control, false), None);
            assert_eq!(transport_control_if_loaded(control, true), Some(control));
        }
    }

    #[test]
    fn arbitrary_concave_quad_hit_testing_works() {
        let corners = [
            Point { x: 0.0, y: 0.0 },
            Point { x: 100.0, y: 0.0 },
            Point { x: 40.0, y: 40.0 },
            Point { x: 0.0, y: 100.0 },
        ];
        assert!(point_in_polygon(corners, Point { x: 35.0, y: 30.0 }));
        assert!(!point_in_polygon(corners, Point { x: 80.0, y: 30.0 }));
    }

    #[test]
    fn legacy_layout_is_loaded_as_saved_corners() {
        let legacy = br#"{
            "x": 1323.14453125,
            "y": 406.51171875,
            "width": 397.22265625,
            "height": 327.4140625,
            "rotation": 0.0,
            "shape": "concave"
        }"#;
        let layout = WidgetLayout::from_saved_json(legacy).unwrap();
        assert_eq!(
            layout.corners[0],
            Point {
                x: 1323.14453125,
                y: 406.51171875
            }
        );
        assert_eq!(
            layout.corners[2],
            Point {
                x: 1720.3671875,
                y: 733.92578125
            }
        );
        assert!(layout.validate().is_ok());
    }

    #[test]
    fn layout_serializes_and_validates() {
        let mut layout = DEFAULT_LAYOUT;
        layout.corners[2] = Point {
            x: 1490.0,
            y: 450.0,
        };
        let encoded = serde_json::to_vec(&layout).unwrap();
        let decoded = WidgetLayout::from_saved_json(&encoded).unwrap();
        assert_eq!(decoded, layout);
        assert!(decoded.validate().is_ok());
    }

    #[test]
    fn track_time_is_formatted() {
        assert_eq!(format_time(65.0), "01:05");
        assert_eq!(format_time(3661.0), "61:01");
    }

    #[test]
    fn remaining_time_counts_down_and_waits_for_a_duration() {
        assert_eq!(format_remaining_time(12.5, 180.0), "-02:47");
        assert_eq!(format_remaining_time(180.0, 180.0), "-00:00");
        assert_eq!(format_remaining_time(0.0, 0.0), "--:--");
    }

    #[test]
    fn reattaches_to_existing_mpv_and_transport_buttons_stay_connected() {
        let directory = std::env::temp_dir().join(format!(
            "flowork-music-reattach-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).expect("temporary socket directory");
        let socket_path = directory.join("mpv.sock");
        let (worker, commands) = mock_mpv(socket_path.clone(), 15);
        let mut widget = MusicWidget::default();
        widget
            .attach_player_at(socket_path.clone())
            .expect("attach to existing mpv");

        assert!(widget.loaded_track);
        assert!(widget.playing);
        assert_eq!(widget.title, "Restored song");
        assert_eq!(widget.artist, "LOCAL AUDIO");
        assert_eq!(widget.position, 12.5);
        assert_eq!(widget.duration, 180.0);
        assert_eq!(widget.queued_tracks, 3);
        assert!(widget.animation_tick());

        let width = widget.layout.width;
        let height = widget.layout.height;
        click_control(&mut widget, play_rect(width, height));
        assert!(!widget.playing);
        assert!(!widget.animation_tick());
        click_control(&mut widget, next_rect(width, height));
        click_control(&mut widget, previous_rect(width, height));
        assert!(widget.picker.is_none());

        worker.join().expect("mock mpv worker");
        assert_eq!(
            *commands.lock().expect("mock command list"),
            [
                json!(["cycle", "pause"]),
                json!(["playlist-next", "weak"]),
                json!(["seek", 0, "absolute"]),
            ]
        );
        fs::remove_file(socket_path).expect("remove mock socket");
        fs::remove_dir(directory).expect("remove temporary directory");
    }

    #[test]
    fn folder_selection_lists_supported_audio_files_in_order() {
        let directory =
            std::env::temp_dir().join(format!("flowork-music-folder-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        for name in ["track-b.MP3", "notes.txt", "track-a.wav"] {
            fs::write(directory.join(name), []).unwrap();
        }
        let tracks = audio_files_in_folder(&directory).unwrap();
        let names = tracks
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(names, ["track-a.wav", "track-b.MP3"]);
        for name in ["track-b.MP3", "notes.txt", "track-a.wav"] {
            fs::remove_file(directory.join(name)).unwrap();
        }
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn volume_slider_and_loop_toggle_persist_settings() {
        let directory = std::env::temp_dir().join(format!(
            "flowork-music-settings-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let config_path = directory.join("music-player.json");
        let mut widget = MusicWidget::default();
        widget.config_path = Some(config_path.clone());

        let slider = volume_rect(widget.layout.width);
        let start = widget.layout.point_from_local(
            slider.x + slider.width * 0.3,
            slider.y + slider.height * 0.5,
        );
        widget
            .pointer_press(1, start.x, start.y, 2560, 1080)
            .unwrap();
        let target = widget.layout.point_from_local(
            slider.x + slider.width * 0.65,
            slider.y + slider.height * 0.5,
        );
        widget
            .pointer_motion(target.x, target.y, 2560, 1080)
            .unwrap();
        widget.pointer_release().unwrap();
        assert_eq!(widget.layout.volume, 65.0);

        let loop_button = loop_rect(widget.layout.width);
        let point = widget.layout.point_from_local(
            loop_button.x + loop_button.width * 0.5,
            loop_button.y + loop_button.height * 0.5,
        );
        widget
            .pointer_press(1, point.x, point.y, 2560, 1080)
            .unwrap();
        assert!(widget.layout.looping);

        let saved = WidgetLayout::from_saved_json(&fs::read(&config_path).unwrap()).unwrap();
        assert_eq!(saved.volume, 65.0);
        assert!(saved.looping);
        fs::remove_file(config_path).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn music_player_position_is_locked_and_right_click_has_no_edit_action() {
        let mut widget = MusicWidget::default();
        let original_layout = widget.layout;
        let blank_area = original_layout.point_from_local(original_layout.width * 0.5, 120.0);
        assert_eq!(
            widget
                .pointer_press(3, blank_area.x, blank_area.y, 2560, 1080)
                .unwrap(),
            (false, false)
        );
        assert_eq!(
            widget
                .pointer_press(1, blank_area.x, blank_area.y, 2560, 1080)
                .unwrap(),
            (false, false)
        );
        assert_eq!(
            widget
                .pointer_motion(blank_area.x + 24.0, blank_area.y + 18.0, 2560, 1080)
                .unwrap(),
            (false, false)
        );
        assert!(!widget.pointer_release().unwrap());
        assert_eq!(widget.layout, original_layout);
        assert_eq!(widget.input_rectangle(), original_layout.input_rectangle());
    }
}
