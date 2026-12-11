use crate::ffi::*;
use crate::network_status::NetworkMetrics;
use std::f64::consts::PI;
use std::ffi::{c_void, CStr, CString};
use std::path::{Path, PathBuf};

const REFERENCE_WIDTH: f64 = 2560.0;
const REFERENCE_HEIGHT: f64 = 1080.0;
const NETWORK_CARD: (f64, f64, f64, f64) = (1910.0, 270.0, 146.0, 108.0);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportTransform {
    pub scale: f64,
    pub offset_x: f64,
    pub offset_y: f64,
}

impl ViewportTransform {
    pub unsafe fn apply(self, cr: *mut c_void) {
        cairo_translate(cr, self.offset_x, self.offset_y);
        cairo_scale(cr, self.scale, self.scale);
    }
}

pub fn viewport_transform(screen_w: i32, screen_h: i32) -> ViewportTransform {
    let width = screen_w.max(1) as f64;
    let height = screen_h.max(1) as f64;
    let scale = (width / REFERENCE_WIDTH).min(height / REFERENCE_HEIGHT);
    ViewportTransform {
        scale,
        offset_x: (width - REFERENCE_WIDTH * scale) * 0.5,
        offset_y: (height - REFERENCE_HEIGHT * scale) * 0.5,
    }
}

pub(crate) fn load_flowork_asset_manifest<T: serde::de::DeserializeOwned>(
    filename: &str,
) -> Result<T, String> {
    let path = flowork_asset_path(filename)?;
    let contents = std::fs::read_to_string(&path)
        .map_err(|error| format!("could not read {}: {error}", path.display()))?;
    serde_json::from_str(&contents)
        .map_err(|error| format!("could not parse {}: {error}", path.display()))
}

pub(crate) fn load_flowork_skin_surface(filename: &str) -> Result<usize, String> {
    let path = flowork_asset_path(filename)?;
    let path_string = path.to_string_lossy();
    let path_cstring = CString::new(path_string.as_bytes())
        .map_err(|error| format!("invalid asset path: {error}"))?;
    let surface = unsafe { cairo_image_surface_create_from_png(path_cstring.as_ptr()) };
    if surface.is_null() {
        return Err(format!(
            "Cairo returned a null surface for {}",
            path.display()
        ));
    }
    let status = unsafe { cairo_surface_status(surface) };
    if status != 0 {
        let status_message = unsafe {
            let message = cairo_status_to_string(status);
            if message.is_null() {
                "unknown Cairo status".to_owned()
            } else {
                CStr::from_ptr(message).to_string_lossy().into_owned()
            }
        };
        unsafe { cairo_surface_destroy(surface) };
        return Err(format!("{}: {status_message}", path.display()));
    }
    Ok(surface as usize)
}

fn flowork_asset_path(filename: &str) -> Result<PathBuf, String> {
    let asset_paths = [
        Path::new("/opt/floworkos/engine/flowork-desktop-hub/assets").join(filename),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(filename),
    ];
    asset_paths
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| format!("asset file was not found: {filename}"))
}

pub(crate) unsafe fn render_scene(
    cr: *mut c_void,
    screen_w: i32,
    screen_h: i32,
    metrics: &NetworkMetrics,
    hovered_tengah_layer: Option<usize>,
) {
    cairo_save(cr);
    cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
    cairo_paint(cr);
    cairo_set_operator(cr, CAIRO_OPERATOR_OVER);
    viewport_transform(screen_w, screen_h).apply(cr);
    crate::tengah_scene::draw_layers(cr, hovered_tengah_layer);
    draw_network_card(cr, metrics);
    cairo_restore(cr);
}

unsafe fn draw_network_card(cr: *mut c_void, metrics: &NetworkMetrics) {
    let (x, y, width, _) = NETWORK_CARD;
    draw_centered_text(
        cr,
        "Network / Bandwidth",
        x + width * 0.5,
        y + 23.0,
        8.5,
        (0.86, 0.97, 0.89, 0.96),
        false,
    );
    let status = match metrics.connected {
        Some(true) => "Connected",
        Some(false) => "Offline",
        None => "N/A",
    };
    let status_color = if metrics.connected == Some(false) {
        (1.0, 0.62, 0.32, 0.96)
    } else if metrics.connected == Some(true) {
        (0.48, 0.98, 0.68, 0.96)
    } else {
        (0.7, 0.82, 0.76, 0.88)
    };
    cairo_new_path(cr);
    cairo_arc(cr, x + 21.0, y + 50.0, 2.0, 0.0, 2.0 * PI);
    cairo_set_source_rgba(
        cr,
        status_color.0,
        status_color.1,
        status_color.2,
        status_color.3,
    );
    cairo_fill(cr);
    draw_text(cr, status, x + 27.0, y + 53.0, 8.0, status_color, false);

    let receive = metrics.receive_bytes_per_second;
    draw_text(
        cr,
        &format!("RX {}", format_rate(receive)),
        x + 18.0,
        y + 73.0,
        8.5,
        (0.88, 0.96, 0.9, 0.96),
        true,
    );
    draw_card_sparkline(
        cr,
        x + width - 48.0,
        y + 64.0,
        37.0,
        8.0,
        rate_fraction(receive),
        (0.29, 0.88, 0.98),
    );

    let transmit = metrics.transmit_bytes_per_second;
    draw_text(
        cr,
        &format!("TX {}", format_rate(transmit)),
        x + 18.0,
        y + 93.0,
        8.5,
        (0.88, 0.96, 0.9, 0.96),
        true,
    );
    draw_card_sparkline(
        cr,
        x + width - 48.0,
        y + 84.0,
        37.0,
        8.0,
        rate_fraction(transmit),
        (0.97, 0.64, 0.31),
    );
}

unsafe fn draw_card_sparkline(
    cr: *mut c_void,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    level: f64,
    color: (f64, f64, f64),
) {
    let amplitude = 1.2 + level.clamp(0.0, 1.0) * 2.0;
    cairo_new_path(cr);
    for sample in 0..=18 {
        let phase = sample as f64 / 18.0;
        let px = x + width * phase;
        let wave = (phase * 4.0 * PI).sin() * 0.64 + (phase * 8.0 * PI).sin() * 0.16;
        let py = y + height * 0.5 + wave * amplitude;
        if sample == 0 {
            cairo_move_to(cr, px, py);
        } else {
            cairo_line_to(cr, px, py);
        }
    }
    cairo_set_line_width(cr, 2.4);
    cairo_set_source_rgba(cr, color.0, color.1, color.2, 0.18);
    cairo_stroke_preserve(cr);
    cairo_set_line_width(cr, 0.9);
    cairo_set_source_rgba(cr, color.0, color.1, color.2, 0.88);
    cairo_stroke(cr);
}

fn format_rate(bytes_per_second: Option<f64>) -> String {
    let Some(rate) = bytes_per_second.filter(|rate| rate.is_finite() && *rate >= 0.0) else {
        return "N/A".to_owned();
    };
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut value = rate;
    let mut unit = 0;
    while value >= 1024.0 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let formatted = if unit == 0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    format!("{formatted} {}/s", units[unit])
}

fn rate_fraction(rate: Option<f64>) -> f64 {
    rate.filter(|rate| rate.is_finite() && *rate >= 0.0)
        .map(|rate| rate / (rate + 512.0 * 1024.0))
        .unwrap_or(0.0)
}

unsafe fn draw_text(
    cr: *mut c_void,
    value: &str,
    x: f64,
    y: f64,
    size: f64,
    color: (f64, f64, f64, f64),
    bold: bool,
) {
    let font = CString::new("Sans").expect("font name is valid");
    let text = CString::new(value.replace('\0', " ")).expect("text contains no nul");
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
    cairo_set_source_rgba(cr, color.0, color.1, color.2, color.3);
    cairo_move_to(cr, x, y);
    cairo_show_text(cr, text.as_ptr());
    cairo_new_path(cr);
}

pub(crate) unsafe fn draw_centered_text(
    cr: *mut c_void,
    value: &str,
    center_x: f64,
    y: f64,
    size: f64,
    color: (f64, f64, f64, f64),
    bold: bool,
) {
    let font = CString::new("Sans").expect("font name is valid");
    let text = CString::new(value.replace('\0', " ")).expect("text contains no nul");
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
    draw_text(
        cr,
        value,
        center_x - (extents.x_bearing + extents.width * 0.5),
        y,
        size,
        color,
        bold,
    );
}
