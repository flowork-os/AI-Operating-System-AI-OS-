use crate::ffi::*;
use crate::github_trending::TrendingRepository;
use crate::state::{AgentActivity, NeuralState, NEURAL_STATE_MAX_AGE_SECONDS};
use crate::telemetry::{CryptoQuote, ProcessMetric, SystemMetrics};
use std::f64::consts::PI;
use std::ffi::{c_void, CString};
use std::time::SystemTime;

const OVERVIEW_WIDTH: f64 = 560.0;
const OVERVIEW_HEIGHT: f64 = 300.0;
const WALLPAPER_WIDTH: f64 = 2752.0;
const WALLPAPER_HEIGHT: f64 = 1536.0;
const TRENDING_REPOSITORY_LIMIT: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

const LEFT_PANEL_CORNERS: [[Point; 4]; 3] = [
    [
        Point { x: 422.1, y: 145.9 },
        Point { x: 898.0, y: 213.0 },
        Point { x: 898.0, y: 509.6 },
        Point { x: 422.1, y: 476.9 },
    ],
    [
        Point { x: 251.5, y: 519.5 },
        Point { x: 801.8, y: 563.5 },
        Point { x: 801.8, y: 948.9 },
        Point { x: 251.5, y: 982.3 },
    ],
    [
        Point {
            x: 423.0,
            y: 1023.1,
        },
        Point { x: 902.0, y: 990.5 },
        Point {
            x: 902.0,
            y: 1290.5,
        },
        Point {
            x: 423.0,
            y: 1357.8,
        },
    ],
];

const RIGHT_PANEL_CORNERS: [[Point; 4]; 3] = [
    [
        Point {
            x: 1883.7,
            y: 212.2,
        },
        Point {
            x: 2331.3,
            y: 145.0,
        },
        Point {
            x: 2331.3,
            y: 477.3,
        },
        Point {
            x: 1883.7,
            y: 508.8,
        },
    ],
    [
        Point {
            x: 1981.0,
            y: 557.6,
        },
        Point {
            x: 2529.5,
            y: 517.6,
        },
        Point {
            x: 2529.5,
            y: 983.7,
        },
        Point {
            x: 1981.0,
            y: 949.6,
        },
    ],
    [
        Point {
            x: 1885.0,
            y: 995.2,
        },
        Point {
            x: 2332.0,
            y: 1022.6,
        },
        Point {
            x: 2332.0,
            y: 1357.8,
        },
        Point {
            x: 1885.0,
            y: 1290.4,
        },
    ],
];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PanelGeometry {
    corners: [Point; 4],
    width: f64,
    height: f64,
}

impl PanelGeometry {
    fn new(corners: [Point; 4]) -> Self {
        let edge_length = |start: Point, end: Point| (end.x - start.x).hypot(end.y - start.y);
        Self {
            corners,
            width: edge_length(corners[0], corners[1]),
            height: edge_length(corners[0], corners[3]),
        }
    }

    fn content_rect(self) -> Rect {
        Rect {
            x: 0.0,
            y: 0.0,
            width: self.width,
            height: self.height,
        }
    }

    fn content_transform_at(self, vertical_fraction: f64) -> cairo_matrix_t {
        let [top_left, top_right, bottom_right, bottom_left] = self.corners;
        let vertical_fraction = vertical_fraction.clamp(0.0, 1.0);
        let left = Point {
            x: top_left.x + (bottom_left.x - top_left.x) * vertical_fraction,
            y: top_left.y + (bottom_left.y - top_left.y) * vertical_fraction,
        };
        let right = Point {
            x: top_right.x + (bottom_right.x - top_right.x) * vertical_fraction,
            y: top_right.y + (bottom_right.y - top_right.y) * vertical_fraction,
        };
        let vertical = Point {
            x: ((bottom_left.x - top_left.x) + (bottom_right.x - top_right.x)) * 0.5,
            y: ((bottom_left.y - top_left.y) + (bottom_right.y - top_right.y)) * 0.5,
        };
        let origin_y = vertical_fraction * self.height;
        cairo_matrix_t {
            xx: (right.x - left.x) / self.width,
            yx: (right.y - left.y) / self.width,
            xy: vertical.x / self.height,
            yy: vertical.y / self.height,
            x0: left.x - vertical.x / self.height * origin_y,
            y0: left.y - vertical.y / self.height * origin_y,
        }
    }

    fn point_at(self, across: f64, down: f64) -> Point {
        let [top_left, top_right, bottom_right, bottom_left] = self.corners;
        let top_weight = 1.0 - down;
        let left_weight = 1.0 - across;
        Point {
            x: top_left.x * left_weight * top_weight
                + top_right.x * across * top_weight
                + bottom_right.x * across * down
                + bottom_left.x * left_weight * down,
            y: top_left.y * left_weight * top_weight
                + top_right.y * across * top_weight
                + bottom_right.y * across * down
                + bottom_left.y * left_weight * down,
        }
    }

    fn inset_and_fit(self, width: f64, height: f64, scale: f64, margin: f64) -> Self {
        let center = Point {
            x: self.corners.iter().map(|point| point.x).sum::<f64>() * 0.25,
            y: self.corners.iter().map(|point| point.y).sum::<f64>() * 0.25,
        };
        let mut corners = self.corners.map(|point| Point {
            x: center.x + (point.x - center.x) * scale,
            y: center.y + (point.y - center.y) * scale,
        });
        let min_x = corners
            .iter()
            .map(|point| point.x)
            .fold(f64::INFINITY, f64::min);
        let max_x = corners
            .iter()
            .map(|point| point.x)
            .fold(f64::NEG_INFINITY, f64::max);
        let min_y = corners
            .iter()
            .map(|point| point.y)
            .fold(f64::INFINITY, f64::min);
        let max_y = corners
            .iter()
            .map(|point| point.y)
            .fold(f64::NEG_INFINITY, f64::max);
        let offset_x = if min_x < margin {
            margin - min_x
        } else if max_x > width - margin {
            width - margin - max_x
        } else {
            0.0
        };
        let offset_y = if min_y < margin {
            margin - min_y
        } else if max_y > height - margin {
            height - margin - max_y
        } else {
            0.0
        };
        corners.iter_mut().for_each(|point| {
            point.x += offset_x;
            point.y += offset_y;
        });
        Self::new(corners)
    }

    fn inner_anchor(self, left_side: bool) -> (f64, f64) {
        let [top_left, top_right, bottom_right, bottom_left] = self.corners;
        let (top, bottom) = if left_side {
            (top_right, bottom_right)
        } else {
            (top_left, bottom_left)
        };
        ((top.x + bottom.x) * 0.5, (top.y + bottom.y) * 0.5)
    }

    fn top(self) -> f64 {
        self.corners[0].y.min(self.corners[1].y)
    }

    fn bottom(self) -> f64 {
        self.corners[2].y.max(self.corners[3].y)
    }
}

#[derive(Clone, Copy, Debug)]
struct SceneLayout {
    center_x: f64,
    center_y: f64,
    core_scale: f64,
    left: [PanelGeometry; 3],
    right: [PanelGeometry; 3],
    left_depths: [f64; 3],
    right_depths: [f64; 3],
}

impl SceneLayout {
    fn new(screen_w: i32, screen_h: i32) -> Self {
        let width = screen_w.max(1) as f64;
        let height = screen_h.max(1) as f64;
        let wallpaper_scale = (width / WALLPAPER_WIDTH).max(height / WALLPAPER_HEIGHT);
        let offset_x = (width - WALLPAPER_WIDTH * wallpaper_scale) * 0.5;
        let offset_y = (height - WALLPAPER_HEIGHT * wallpaper_scale) * 0.5;
        let map_point = |point: Point| Point {
            x: point.x * wallpaper_scale + offset_x,
            y: point.y * wallpaper_scale + offset_y,
        };
        let fit_panel = |corners: [Point; 4], scale: f64| {
            PanelGeometry::new(corners.map(map_point)).inset_and_fit(width, height, scale, 56.0)
        };
        let left = [
            fit_panel(LEFT_PANEL_CORNERS[0], 0.70),
            fit_panel(LEFT_PANEL_CORNERS[1], 0.84),
            fit_panel(LEFT_PANEL_CORNERS[2], 0.70),
        ];
        let right = [
            fit_panel(RIGHT_PANEL_CORNERS[0], 0.82),
            fit_panel(RIGHT_PANEL_CORNERS[1], 0.84),
            fit_panel(RIGHT_PANEL_CORNERS[2], 0.70),
        ];
        let core_scale = (width / 2560.0).min(height / 1080.0);

        Self {
            center_x: width * 0.5,
            center_y: height * 0.5,
            core_scale,
            left,
            right,
            left_depths: [1.0; 3],
            right_depths: [1.0; 3],
        }
    }

    fn core_outer_radius(self) -> f64 {
        420.0 * self.core_scale
    }
}

const PANEL_TITLES: [&str; 6] = ["CPU", "RAM", "GPU", "STORAGE", "NETWORK", "SYSTEM HEALTH"];

struct PanelReadout {
    value: String,
    detail: String,
    history: [f64; 8],
    has_data: bool,
}

fn panel_readouts(metrics: &SystemMetrics) -> [PanelReadout; 6] {
    let cpu_temp = format_temperature(metrics.cpu_temperature_c);
    let cpu_frequency = metrics
        .cpu_frequency_mhz
        .map(|mhz| format!("{:.1} GHz", mhz as f64 / 1000.0))
        .unwrap_or_else(|| "freq N/A".into());
    let cpu = PanelReadout {
        value: format_percent(metrics.cpu_usage_percent),
        detail: format!(
            "{} · {} · {} threads",
            cpu_temp, cpu_frequency, metrics.cpu_threads
        ),
        history: metrics.history[0],
        has_data: metrics.cpu_usage_percent.is_some(),
    };

    let ram_used = format_gib(metrics.ram_used_bytes);
    let ram_total = format_gib(metrics.ram_total_bytes);
    let ram_available = format_gib(metrics.ram_available_bytes);
    let swap_used = format_gib(metrics.swap_used_bytes);
    let memory = PanelReadout {
        value: ram_used,
        detail: format!(
            "of {} GB · {} free · swap {}",
            ram_total, ram_available, swap_used
        ),
        history: metrics.history[1],
        has_data: metrics.ram_total_bytes.is_some(),
    };

    let gpu_detail = if metrics.gpu_integrated {
        "integrated · shared RAM".to_owned()
    } else {
        format!(
            "VRAM {} / {} GB · {}",
            format_gib(metrics.gpu_memory_used_bytes),
            format_gib(metrics.gpu_memory_total_bytes),
            format_temperature(metrics.gpu_temperature_c)
        )
    };
    let gpu = PanelReadout {
        value: format_percent(metrics.gpu_usage_percent),
        detail: gpu_detail,
        history: metrics.history[2],
        has_data: metrics.gpu_usage_percent.is_some(),
    };

    let storage_percent = percentage(metrics.storage_used_bytes, metrics.storage_total_bytes);
    let storage = PanelReadout {
        value: format_percent(storage_percent),
        detail: format!(
            "{} / {} GB · R {} · W {} · {}",
            format_gib(metrics.storage_used_bytes),
            format_gib(metrics.storage_total_bytes),
            format_rate(metrics.disk_read_bytes_per_second),
            format_rate(metrics.disk_write_bytes_per_second),
            format_temperature(metrics.storage_temperature_c)
        ),
        history: metrics.history[3],
        has_data: metrics.storage_total_bytes.is_some(),
    };

    let network_link = match metrics.network_connected {
        Some(true) => "link up",
        Some(false) => "link down",
        None => "link N/A",
    };
    let network = PanelReadout {
        value: format!(
            "RX {}",
            format_rate(metrics.network_receive_bytes_per_second)
        ),
        detail: format!(
            "TX {} · {}",
            format_rate(metrics.network_transmit_bytes_per_second),
            network_link
        ),
        history: metrics.history[4],
        has_data: metrics.network_receive_bytes_per_second.is_some()
            || metrics.network_transmit_bytes_per_second.is_some(),
    };

    let system = PanelReadout {
        value: format_uptime(metrics.uptime_seconds),
        detail: format!(
            "{} · fan {} · battery {}",
            cpu_temp,
            metrics
                .fan_rpm
                .map(|rpm| format!("{rpm} RPM"))
                .unwrap_or_else(|| "N/A".into()),
            metrics
                .battery_percent
                .map(|percent| format!("{percent:.0}%"))
                .unwrap_or_else(|| "N/A".into())
        ),
        history: metrics.history[5],
        has_data: metrics.uptime_seconds.is_some(),
    };

    [cpu, memory, gpu, storage, network, system]
}

fn format_percent(value: Option<f64>) -> String {
    value
        .map(|percent| format!("{percent:.0}%"))
        .unwrap_or_else(|| "N/A".into())
}

fn format_gib(value: Option<u64>) -> String {
    value
        .map(|bytes| format!("{:.1}", bytes as f64 / (1024.0 * 1024.0 * 1024.0)))
        .unwrap_or_else(|| "N/A".into())
}

fn format_temperature(value: Option<f64>) -> String {
    value
        .map(|celsius| format!("{celsius:.0} C"))
        .unwrap_or_else(|| "temp N/A".into())
}

fn format_rate(value: Option<f64>) -> String {
    value
        .map(|bytes_per_second| {
            if bytes_per_second >= 1024.0 * 1024.0 {
                format!("{:.1} MB/s", bytes_per_second / (1024.0 * 1024.0))
            } else {
                format!("{:.0} KB/s", bytes_per_second / 1024.0)
            }
        })
        .unwrap_or_else(|| "N/A".into())
}

fn format_uptime(value: Option<f64>) -> String {
    let Some(seconds) = value else {
        return "uptime N/A".into();
    };
    let total_minutes = (seconds / 60.0) as u64;
    let days = total_minutes / (60 * 24);
    let hours = (total_minutes / 60) % 24;
    if days > 0 {
        format!("UP {days}d {hours}h")
    } else {
        format!("UP {hours}h {}m", total_minutes % 60)
    }
}

fn percentage(used: Option<u64>, total: Option<u64>) -> Option<f64> {
    let used = used? as f64;
    let total = total? as f64;
    (total > 0.0).then_some((used / total * 100.0).clamp(0.0, 100.0))
}

pub unsafe fn render_scene(
    cr: *mut c_void,
    screen_w: i32,
    screen_h: i32,
    metrics: &SystemMetrics,
    activity: &NeuralState,
    github_trending: &[TrendingRepository],
    github_trending_error: Option<&str>,
    github_trending_updated_at: Option<SystemTime>,
    hovered_github_repo: Option<usize>,
    clicked_github_repo: Option<usize>,
    t: f64,
) {
    let layout = SceneLayout::new(screen_w, screen_h);
    let readouts = panel_readouts(metrics);
    render_connectors(cr, layout, t);

    for i in 0..3 {
        if i == 0 {
            draw_agent_activity(
                cr,
                layout.left[i],
                activity.agent_activity.as_ref(),
                layout.left_depths[i],
            );
        } else if i == 1 {
            draw_process_monitor(
                cr,
                layout.left[i],
                &metrics.processes,
                layout.left_depths[i],
                t,
            );
        } else {
            draw_github_trending(
                cr,
                layout.left[i],
                github_trending,
                github_trending_error,
                github_trending_updated_at,
                hovered_github_repo,
                clicked_github_repo,
                layout.left_depths[i],
                t,
            );
        }

        if i == 0 {
            draw_crypto_market(
                cr,
                layout.right[i],
                &metrics.crypto_quotes,
                metrics.crypto_updated_at,
                metrics.crypto_error.as_deref(),
                layout.right_depths[i],
                t,
            );
        } else if i == 1 {
            draw_system_overview(cr, layout.right[i], &readouts, layout.right_depths[i], t);
        } else {
            draw_telemetry_flow(cr, layout.right[i], activity, layout.right_depths[i], t);
        }
    }
}

unsafe fn render_connectors(cr: *mut c_void, layout: SceneLayout, t: f64) {
    cairo_save(cr);
    cairo_set_line_width(cr, 1.2);
    cairo_set_source_rgba(cr, 0.25, 0.78, 0.94, 0.24);

    for row in 0..3 {
        let accent = rgb_spectrum(t, row as f64 / 3.0);
        let left = layout.left[row];
        let right = layout.right[row];
        let (left_anchor, left_target) = connector_endpoints(left.inner_anchor(true), layout);
        let (right_anchor, right_target) = connector_endpoints(right.inner_anchor(false), layout);

        cairo_set_line_width(cr, 6.0);
        cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.07);
        cairo_move_to(cr, left_anchor.0, left_anchor.1);
        cairo_curve_to(
            cr,
            left_anchor.0 + (left_target.0 - left_anchor.0) * 0.34,
            left_anchor.1 + (left_target.1 - left_anchor.1) * 0.24 - 14.0,
            left_anchor.0 + (left_target.0 - left_anchor.0) * 0.72,
            left_anchor.1 + (left_target.1 - left_anchor.1) * 0.76 + 10.0,
            left_target.0,
            left_target.1,
        );
        cairo_move_to(cr, right_anchor.0, right_anchor.1);
        cairo_curve_to(
            cr,
            right_anchor.0 + (right_target.0 - right_anchor.0) * 0.34,
            right_anchor.1 + (right_target.1 - right_anchor.1) * 0.24 - 14.0,
            right_anchor.0 + (right_target.0 - right_anchor.0) * 0.72,
            right_anchor.1 + (right_target.1 - right_anchor.1) * 0.76 + 10.0,
            right_target.0,
            right_target.1,
        );
        cairo_stroke(cr);

        cairo_set_line_width(cr, 1.0);
        cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.44);
        cairo_move_to(cr, left_anchor.0, left_anchor.1);
        cairo_curve_to(
            cr,
            left_anchor.0 + (left_target.0 - left_anchor.0) * 0.34,
            left_anchor.1 + (left_target.1 - left_anchor.1) * 0.24 - 14.0,
            left_anchor.0 + (left_target.0 - left_anchor.0) * 0.72,
            left_anchor.1 + (left_target.1 - left_anchor.1) * 0.76 + 10.0,
            left_target.0,
            left_target.1,
        );
        cairo_move_to(cr, right_anchor.0, right_anchor.1);
        cairo_curve_to(
            cr,
            right_anchor.0 + (right_target.0 - right_anchor.0) * 0.34,
            right_anchor.1 + (right_target.1 - right_anchor.1) * 0.24 - 14.0,
            right_anchor.0 + (right_target.0 - right_anchor.0) * 0.72,
            right_anchor.1 + (right_target.1 - right_anchor.1) * 0.76 + 10.0,
            right_target.0,
            right_target.1,
        );
        cairo_stroke(cr);

        cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.96);
        cairo_arc(cr, left_anchor.0, left_anchor.1, 3.0, 0.0, 2.0 * PI);
        cairo_arc(cr, right_anchor.0, right_anchor.1, 3.0, 0.0, 2.0 * PI);
        cairo_fill(cr);
    }

    cairo_restore(cr);
}

unsafe fn draw_github_trending(
    cr: *mut c_void,
    panel: PanelGeometry,
    repositories: &[TrendingRepository],
    error: Option<&str>,
    updated_at: Option<SystemTime>,
    hovered_repo: Option<usize>,
    clicked_repo: Option<usize>,
    depth: f64,
    t: f64,
) {
    let rect = panel.content_rect();
    let font_scale = (rect.width / 320.0)
        .min(rect.height / 250.0)
        .clamp(0.65, 1.10);
    let inset = rect.width * 0.055;
    let radius = 9.0;
    let font = CString::new("sans-serif").unwrap();
    let mono_font = CString::new("monospace").unwrap();
    let heading = CString::new("GITHUB TRENDING").unwrap();
    let eyebrow = CString::new(github_trending_status(repositories, error, updated_at)).unwrap();
    let header_color = (0.18, 0.82, 0.96);

    draw_panel_backdrop(cr, panel, radius, depth, t, 0.34);

    cairo_save(cr);
    rounded_quad(cr, panel.corners, radius);
    cairo_clip(cr);
    cairo_transform(cr, &panel.content_transform_at(0.08));
    cairo_select_font_face(
        cr,
        font.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_BOLD,
    );
    cairo_set_font_size(cr, 14.0 * font_scale);
    cairo_set_source_rgba(cr, 0.88, 0.96, 1.0, 0.96 * depth);
    cairo_move_to(
        cr,
        rect.x + inset + 8.0 * font_scale,
        rect.y + 25.0 * font_scale,
    );
    cairo_show_text(cr, heading.as_ptr());

    cairo_set_font_size(cr, 7.8 * font_scale);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.98 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 44.0 * font_scale);
    cairo_show_text(cr, eyebrow.as_ptr());
    cairo_set_line_width(cr, 1.0);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.42 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 53.0 * font_scale);
    cairo_line_to(cr, rect.x + rect.width - inset, rect.y + 53.0 * font_scale);
    cairo_stroke(cr);
    cairo_restore(cr);

    let grid_x = rect.x + inset;
    let grid_width = rect.width - 2.0 * inset;
    if repositories.is_empty() {
        let message = if error.is_some() {
            "TRENDING FEED UNAVAILABLE"
        } else {
            "LOADING GITHUB TRENDING"
        };
        let message = CString::new(message).unwrap();
        let detail = CString::new(
            error
                .map(|value| bounded_activity_text(value, 38))
                .unwrap_or_else(|| "Fetching this week's top repositories".into()),
        )
        .unwrap_or_default();
        cairo_save(cr);
        rounded_quad(cr, panel.corners, radius);
        cairo_clip(cr);
        cairo_transform(cr, &panel.content_transform_at(0.52));
        cairo_select_font_face(
            cr,
            font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_BOLD,
        );
        cairo_set_font_size(cr, 9.0 * font_scale);
        cairo_set_source_rgba(cr, 0.86, 0.95, 1.0, 0.94 * depth);
        cairo_move_to(cr, grid_x + 6.0 * font_scale, rect.height * 0.43);
        cairo_show_text(cr, message.as_ptr());
        cairo_select_font_face(
            cr,
            font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_NORMAL,
        );
        cairo_set_font_size(cr, 7.0 * font_scale);
        cairo_set_source_rgba(cr, 0.76, 0.88, 0.96, 0.88 * depth);
        cairo_move_to(cr, grid_x + 6.0 * font_scale, rect.height * 0.52);
        cairo_show_text(cr, detail.as_ptr());
        cairo_restore(cr);
        return;
    }

    let row_top = rect.y + 58.0 * font_scale;
    let row_bottom = rect.y + rect.height - 9.0 * font_scale;
    let row_height = (row_bottom - row_top) / TRENDING_REPOSITORY_LIMIT as f64;
    for (index, repository) in repositories
        .iter()
        .take(TRENDING_REPOSITORY_LIMIT)
        .enumerate()
    {
        let row_y = row_top + index as f64 * row_height;
        let row_center = (row_y + row_height * 0.5) / rect.height;
        let is_hovered = hovered_repo == Some(index);
        let is_clicked = clicked_repo == Some(index);
        let pulse = (t * 14.0).sin() * 0.5 + 0.5;
        let row_accent = if is_clicked {
            (1.0, 0.82, 0.35)
        } else {
            header_color
        };
        let rank = CString::new(format!("{:02}", index + 1)).unwrap();
        let name =
            CString::new(bounded_activity_text(&repository.full_name, 42)).unwrap_or_default();
        let language = repository.language.as_deref().unwrap_or("OPEN SOURCE");
        let detail = CString::new(format!(
            "{}  ·  ★{}",
            bounded_activity_text(language, 16),
            format_star_count(repository.stars)
        ))
        .unwrap_or_default();

        cairo_save(cr);
        rounded_quad(cr, panel.corners, radius);
        cairo_clip(cr);
        cairo_transform(cr, &panel.content_transform_at(row_center));
        cairo_rectangle(
            cr,
            grid_x,
            row_y + 1.0 * font_scale,
            grid_width,
            row_height - 2.0 * font_scale,
        );
        cairo_set_source_rgba(
            cr,
            row_accent.0,
            row_accent.1,
            row_accent.2,
            (if is_clicked {
                0.15 + pulse * 0.12
            } else if is_hovered {
                0.10 + pulse * 0.07
            } else {
                0.045
            }) * depth,
        );
        cairo_fill_preserve(cr);
        cairo_set_line_width(
            cr,
            if is_clicked {
                (1.8 + pulse * 0.8) * font_scale
            } else if is_hovered {
                1.5 * font_scale
            } else {
                0.9 * font_scale
            },
        );
        cairo_set_source_rgba(
            cr,
            row_accent.0,
            row_accent.1,
            row_accent.2,
            (if is_clicked {
                0.74 + pulse * 0.24
            } else if is_hovered {
                0.72
            } else {
                0.18
            }) * depth,
        );
        cairo_stroke(cr);

        cairo_select_font_face(
            cr,
            mono_font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_BOLD,
        );
        cairo_set_font_size(cr, 8.2 * font_scale);
        cairo_set_source_rgba(cr, row_accent.0, row_accent.1, row_accent.2, 0.96 * depth);
        cairo_move_to(cr, grid_x + 4.0 * font_scale, row_y + row_height * 0.43);
        cairo_show_text(cr, rank.as_ptr());
        let name_alpha = if is_hovered || is_clicked { 1.0 } else { 0.96 };
        cairo_set_source_rgba(cr, 0.94, 0.99, 1.0, name_alpha * depth);
        cairo_move_to(cr, grid_x + 23.0 * font_scale, row_y + row_height * 0.43);
        cairo_show_text(cr, name.as_ptr());

        cairo_select_font_face(
            cr,
            font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_NORMAL,
        );
        cairo_set_font_size(cr, 6.8 * font_scale);
        cairo_set_source_rgba(cr, 0.70, 0.86, 0.94, 0.90 * depth);
        cairo_move_to(cr, grid_x + 23.0 * font_scale, row_y + row_height * 0.80);
        cairo_show_text(cr, detail.as_ptr());
        cairo_restore(cr);
    }
}

fn github_trending_status(
    repositories: &[TrendingRepository],
    error: Option<&str>,
    updated_at: Option<SystemTime>,
) -> String {
    if let Some(error) = error {
        let error = bounded_activity_text(error, 24);
        return if repositories.is_empty() {
            format!("FEED ERROR · {error}")
        } else {
            format!("STALE · {error}")
        };
    }
    let Some(updated_at) = updated_at else {
        return "NEW THIS WEEK · TOP STARS · CLICK TO OPEN".into();
    };
    let age_minutes = SystemTime::now()
        .duration_since(updated_at)
        .unwrap_or_default()
        .as_secs()
        / 60;
    format!("NEW THIS WEEK · UPDATED {age_minutes}M · CLICK TO OPEN")
}

fn format_star_count(stars: u64) -> String {
    if stars >= 1_000_000 {
        let tenths = stars.saturating_add(50_000) / 100_000;
        format!("{}.{:01}M", tenths / 10, tenths % 10)
    } else if stars >= 1_000 {
        let tenths = stars.saturating_add(50) / 100;
        format!("{}.{:01}K", tenths / 10, tenths % 10)
    } else {
        stars.to_string()
    }
}

fn trending_repo_row_quad(panel: PanelGeometry, index: usize) -> [Point; 4] {
    let rect = panel.content_rect();
    let font_scale = (rect.width / 320.0)
        .min(rect.height / 250.0)
        .clamp(0.65, 1.10);
    let top = (rect.y + 58.0 * font_scale) / rect.height;
    let bottom = (rect.y + rect.height - 9.0 * font_scale) / rect.height;
    let row_height = (bottom - top) / TRENDING_REPOSITORY_LIMIT as f64;
    let y0 = top + index as f64 * row_height;
    let y1 = y0 + row_height;
    [
        panel.point_at(0.04, y0),
        panel.point_at(0.96, y0),
        panel.point_at(0.96, y1),
        panel.point_at(0.04, y1),
    ]
}

fn point_in_quad(point: Point, quad: [Point; 4]) -> bool {
    let mut has_positive = false;
    let mut has_negative = false;
    for index in 0..quad.len() {
        let start = quad[index];
        let end = quad[(index + 1) % quad.len()];
        let cross =
            (end.x - start.x) * (point.y - start.y) - (end.y - start.y) * (point.x - start.x);
        has_positive |= cross > 0.0;
        has_negative |= cross < 0.0;
        if has_positive && has_negative {
            return false;
        }
    }
    true
}

pub fn github_trending_repo_at(
    screen_w: i32,
    screen_h: i32,
    x: f64,
    y: f64,
    repository_count: usize,
) -> Option<usize> {
    if x.is_finite() && y.is_finite() {
        let panel = SceneLayout::new(screen_w, screen_h).left[2];
        (0..repository_count.min(TRENDING_REPOSITORY_LIMIT))
            .find(|&index| point_in_quad(Point { x, y }, trending_repo_row_quad(panel, index)))
    } else {
        None
    }
}

pub fn github_trending_input_rectangles(
    screen_w: i32,
    screen_h: i32,
    repository_count: usize,
) -> Vec<XRectangle> {
    let panel = SceneLayout::new(screen_w, screen_h).left[2];
    (0..repository_count.min(TRENDING_REPOSITORY_LIMIT))
        .map(|index| {
            let quad = trending_repo_row_quad(panel, index);
            let min_x = quad
                .iter()
                .map(|point| point.x)
                .fold(f64::INFINITY, f64::min);
            let max_x = quad
                .iter()
                .map(|point| point.x)
                .fold(f64::NEG_INFINITY, f64::max);
            let min_y = quad
                .iter()
                .map(|point| point.y)
                .fold(f64::INFINITY, f64::min);
            let max_y = quad
                .iter()
                .map(|point| point.y)
                .fold(f64::NEG_INFINITY, f64::max);
            XRectangle {
                x: min_x.floor().clamp(i16::MIN as f64, i16::MAX as f64) as i16,
                y: min_y.floor().clamp(i16::MIN as f64, i16::MAX as f64) as i16,
                width: (max_x.ceil() - min_x.floor()).clamp(1.0, u16::MAX as f64) as u16,
                height: (max_y.ceil() - min_y.floor()).clamp(1.0, u16::MAX as f64) as u16,
            }
        })
        .collect()
}

unsafe fn draw_crypto_market(
    cr: *mut c_void,
    panel: PanelGeometry,
    quotes: &[CryptoQuote],
    updated_at: Option<SystemTime>,
    error: Option<&str>,
    depth: f64,
    t: f64,
) {
    let rect = panel.content_rect();
    let font_scale = (rect.width / 320.0)
        .min(rect.height / 250.0)
        .clamp(0.65, 1.10);
    let inset = rect.width * 0.055;
    let radius = 9.0;
    let font = CString::new("sans-serif").unwrap();
    let mono_font = CString::new("monospace").unwrap();
    let heading = CString::new("TOP 10 CRYPTO").unwrap();
    let eyebrow = CString::new(crypto_feed_status(quotes, updated_at, error)).unwrap();
    let header_color = (0.18, 0.82, 0.96);

    draw_panel_backdrop(cr, panel, radius, depth, t, 0.20);

    cairo_save(cr);
    rounded_quad(cr, panel.corners, radius);
    cairo_clip(cr);
    cairo_transform(cr, &panel.content_transform_at(0.08));
    cairo_select_font_face(
        cr,
        font.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_BOLD,
    );
    cairo_set_font_size(cr, 15.5 * font_scale);
    cairo_set_source_rgba(cr, 0.88, 0.96, 1.0, 0.96 * depth);
    cairo_move_to(
        cr,
        rect.x + inset + 8.0 * font_scale,
        rect.y + 26.0 * font_scale,
    );
    cairo_show_text(cr, heading.as_ptr());

    cairo_set_font_size(cr, 8.0 * font_scale);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.98 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 47.0 * font_scale);
    cairo_show_text(cr, eyebrow.as_ptr());
    cairo_set_line_width(cr, 1.0);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.42 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 57.0 * font_scale);
    cairo_line_to(cr, rect.x + rect.width - inset, rect.y + 57.0 * font_scale);
    cairo_stroke(cr);
    cairo_restore(cr);

    let grid_x = rect.x + inset;
    let grid_y = rect.y + 60.0 * font_scale;
    let grid_width = rect.width - 2.0 * inset;
    let grid_bottom = rect.y + rect.height - 8.0 * font_scale;
    let row_height = (grid_bottom - grid_y) / 10.0;

    if quotes.is_empty() {
        let message = if error.is_some() {
            "PRICE FEED UNAVAILABLE"
        } else {
            "FETCHING MARKET DATA"
        };
        let message = CString::new(message).unwrap();
        let detail = CString::new(
            error
                .map(|value| bounded_activity_text(value, 42))
                .unwrap_or_else(|| "Waiting for CoinPaprika".into()),
        )
        .unwrap();
        cairo_save(cr);
        rounded_quad(cr, panel.corners, radius);
        cairo_clip(cr);
        cairo_transform(cr, &panel.content_transform_at(0.52));
        cairo_select_font_face(
            cr,
            font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_BOLD,
        );
        cairo_set_font_size(cr, 9.0 * font_scale);
        cairo_set_source_rgba(cr, 0.86, 0.95, 1.0, 0.94 * depth);
        cairo_move_to(cr, grid_x + 8.0 * font_scale, grid_y + 9.0 * font_scale);
        cairo_show_text(cr, message.as_ptr());
        cairo_select_font_face(
            cr,
            font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_NORMAL,
        );
        cairo_set_font_size(cr, 7.0 * font_scale);
        cairo_set_source_rgba(cr, 0.76, 0.88, 0.96, 0.88 * depth);
        cairo_move_to(cr, grid_x + 8.0 * font_scale, grid_y + 25.0 * font_scale);
        cairo_show_text(cr, detail.as_ptr());
        cairo_restore(cr);
        return;
    }

    for (index, quote) in quotes.iter().take(10).enumerate() {
        let row_y = grid_y + index as f64 * row_height;
        let row_center = (row_y + row_height * 0.5) / rect.height;
        let line = CString::new(format!(
            "{:02} {:<5} {:>8} {:>10} {:>13}",
            quote.rank,
            bounded_activity_text(&quote.symbol.to_uppercase(), 5),
            format_24h_change(quote.change_24h_percent),
            format_usd_price(quote.price_usd),
            format_idr_price(quote.price_idr)
        ))
        .unwrap();

        cairo_save(cr);
        rounded_quad(cr, panel.corners, radius);
        cairo_clip(cr);
        cairo_transform(cr, &panel.content_transform_at(row_center));
        cairo_rectangle(
            cr,
            grid_x,
            row_y + 1.0 * font_scale,
            grid_width,
            row_height - 2.0 * font_scale,
        );
        cairo_set_source_rgba(
            cr,
            header_color.0,
            header_color.1,
            header_color.2,
            0.045 * depth,
        );
        cairo_fill_preserve(cr);
        cairo_set_line_width(cr, 0.9 * font_scale);
        cairo_set_source_rgba(
            cr,
            header_color.0,
            header_color.1,
            header_color.2,
            0.18 * depth,
        );
        cairo_stroke(cr);
        cairo_select_font_face(
            cr,
            mono_font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_BOLD,
        );
        cairo_set_font_size(cr, 9.2 * font_scale);
        cairo_set_source_rgba(cr, 0.90, 0.97, 1.0, 0.96 * depth);
        cairo_move_to(cr, grid_x + 5.0 * font_scale, row_y + row_height * 0.75);
        cairo_show_text(cr, line.as_ptr());
        cairo_restore(cr);
    }
}

fn crypto_feed_status(
    quotes: &[CryptoQuote],
    updated_at: Option<SystemTime>,
    error: Option<&str>,
) -> String {
    if let Some(error) = error {
        let error = bounded_activity_text(error, 24);
        return if quotes.is_empty() {
            format!("FEED ERROR · {error}")
        } else {
            format!("STALE · {error}")
        };
    }
    if quotes.len() != 10 {
        return "FETCHING · 24H CHANGE · NON-STABLE".into();
    }
    let Some(updated_at) = updated_at else {
        return "FETCHING · 24H CHANGE · NON-STABLE".into();
    };
    let age = SystemTime::now()
        .duration_since(updated_at)
        .unwrap_or_default()
        .as_secs();
    format!("UPDATED {age}S · 24H CHANGE · NON-STABLE")
}

fn format_24h_change(change: Option<f64>) -> String {
    let value = change
        .filter(|value| value.is_finite())
        .map(|value| format!("{value:+.2}%"))
        .unwrap_or_else(|| "N/A".into());
    format!("{value:>8}")
}

unsafe fn draw_telemetry_flow(
    cr: *mut c_void,
    panel: PanelGeometry,
    neural: &NeuralState,
    depth: f64,
    t: f64,
) {
    let rect = panel.content_rect();
    let font_scale = (rect.width / OVERVIEW_WIDTH)
        .min(rect.height / OVERVIEW_HEIGHT)
        .clamp(0.65, 1.0);
    let inset = rect.width * 0.055;
    let radius = 9.0;
    let font = CString::new("sans-serif").unwrap();
    let heading = CString::new("TELEMETRY TRANSFER").unwrap();
    let eyebrow = CString::new(format!(
        "AGENT > LOCAL SHM > HUD · {}",
        telemetry_receipt_status(neural)
    ))
    .unwrap();
    let header_color = rgb_spectrum(t, 0.72);

    draw_panel_backdrop(cr, panel, radius, depth, t, 0.38);

    cairo_save(cr);
    rounded_quad(cr, panel.corners, radius);
    cairo_clip(cr);
    cairo_transform(cr, &panel.content_transform_at(0.08));
    cairo_select_font_face(
        cr,
        font.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_BOLD,
    );
    cairo_set_font_size(cr, 14.0 * font_scale);
    cairo_set_source_rgba(cr, 0.84, 0.96, 1.0, 0.94 * depth);
    cairo_move_to(
        cr,
        rect.x + inset + 12.0 * font_scale,
        rect.y + 27.0 * font_scale,
    );
    cairo_show_text(cr, heading.as_ptr());

    cairo_set_font_size(cr, 8.0 * font_scale);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.96 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 48.0 * font_scale);
    cairo_show_text(cr, eyebrow.as_ptr());
    cairo_set_line_width(cr, 1.0);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.42 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 60.0 * font_scale);
    cairo_line_to(cr, rect.x + rect.width - inset, rect.y + 60.0 * font_scale);
    cairo_stroke(cr);
    cairo_restore(cr);

    let lines = telemetry_flow_lines(neural);
    let grid_x = rect.x + inset;
    let grid_y = rect.y + 72.0 * font_scale;
    let grid_width = rect.width - 2.0 * inset;
    let grid_bottom = rect.y + rect.height - 12.0 * font_scale;
    let row_height = (grid_bottom - grid_y) / lines.len() as f64;

    for (index, line) in lines.iter().enumerate() {
        let row_y = grid_y + index as f64 * row_height;
        let row_center = (row_y + row_height * 0.5) / rect.height;
        let line = CString::new(bounded_activity_text(line, 72)).unwrap_or_default();

        cairo_save(cr);
        rounded_quad(cr, panel.corners, radius);
        cairo_clip(cr);
        cairo_transform(cr, &panel.content_transform_at(row_center));
        cairo_rectangle(
            cr,
            grid_x,
            row_y + 2.0 * font_scale,
            grid_width,
            row_height - 4.0 * font_scale,
        );
        cairo_set_source_rgba(
            cr,
            header_color.0,
            header_color.1,
            header_color.2,
            0.045 * depth,
        );
        cairo_fill_preserve(cr);
        cairo_set_line_width(cr, 0.9 * font_scale);
        cairo_set_source_rgba(
            cr,
            header_color.0,
            header_color.1,
            header_color.2,
            0.20 * depth,
        );
        cairo_stroke(cr);

        cairo_select_font_face(
            cr,
            font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_BOLD,
        );
        cairo_set_font_size(cr, 9.5 * font_scale);
        cairo_set_source_rgba(cr, 0.90, 0.97, 1.0, 0.94 * depth);
        cairo_move_to(cr, grid_x + 9.0 * font_scale, row_y + row_height * 0.63);
        cairo_show_text(cr, line.as_ptr());
        cairo_restore(cr);
    }
}

fn telemetry_receipt_status(neural: &NeuralState) -> &'static str {
    if neural.payload_bytes.is_none() {
        return "WAITING";
    }
    match telemetry_age_seconds(neural.timestamp) {
        Some(age) if age as f64 <= NEURAL_STATE_MAX_AGE_SECONDS => "RECEIVED",
        _ => "STALE",
    }
}

fn telemetry_age_seconds(timestamp: Option<f64>) -> Option<u64> {
    let timestamp = timestamp.filter(|timestamp| timestamp.is_finite())?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_secs_f64();
    if timestamp > now + 5.0 {
        return None;
    }
    Some((now - timestamp).max(0.0) as u64)
}

fn telemetry_flow_lines(neural: &NeuralState) -> [String; 4] {
    let state = neural
        .state
        .as_deref()
        .map(str::to_uppercase)
        .unwrap_or_else(|| "UNKNOWN".into());
    let tool = neural
        .tool_name
        .as_deref()
        .filter(|tool| !tool.is_empty())
        .or_else(|| {
            neural
                .agent_activity
                .as_ref()
                .and_then(|activity| activity.tool_name.as_deref())
        })
        .unwrap_or("NONE");
    let status = neural
        .status
        .as_deref()
        .filter(|status| !status.is_empty())
        .or_else(|| {
            neural
                .agent_activity
                .as_ref()
                .and_then(|activity| activity.status.as_deref())
        })
        .unwrap_or("N/A");
    let bytes = neural
        .payload_bytes
        .map(|bytes| format!("{bytes} B"))
        .unwrap_or_else(|| "N/A".into());
    let age = telemetry_age_seconds(neural.timestamp)
        .map(|age| format!("{age}S"))
        .unwrap_or_else(|| "N/A".into());
    let duration = neural
        .duration_ms
        .map(|duration| format!("{duration} MS"))
        .unwrap_or_else(|| "N/A".into());
    let exit_code = neural
        .exit_code
        .map(|code| code.to_string())
        .unwrap_or_else(|| "N/A".into());
    let fields = telemetry_field_labels(neural);

    [
        format!(
            "EVENT: {} · TOOL: {}",
            bounded_activity_text(&state, 16),
            bounded_activity_text(tool, 24)
        ),
        format!(
            "STATUS: {} · EXIT: {} · DURATION: {}",
            bounded_activity_text(status, 12),
            exit_code,
            duration
        ),
        format!("PAYLOAD: {bytes} · AGE: {age}"),
        format!("FIELDS: {fields} · REDACTED"),
    ]
}

fn telemetry_field_labels(neural: &NeuralState) -> String {
    let mut fields = Vec::new();
    if neural.state.is_some() {
        fields.push("event");
    }
    if neural.tool_name.is_some() {
        fields.push("tool");
    }
    if neural.status.is_some() {
        fields.push("status");
    }
    if neural.timestamp.is_some() || neural.duration_ms.is_some() {
        fields.push("timing");
    }
    if neural.args.is_some() || neural.command.is_some() || neural.reason.is_some() {
        fields.push("context");
    }
    if neural.logs.is_some() {
        fields.push("logs");
    }
    if neural.exit_code.is_some() {
        fields.push("result");
    }
    if neural.agent_activity.is_some() {
        fields.push("activity");
    }
    if fields.is_empty() {
        "none".into()
    } else {
        fields.join("/")
    }
}

fn format_usd_price(price: f64) -> String {
    if price >= 1.0 {
        let cents = (price * 100.0).round() as u64;
        format!("${}.{:02}", grouped_integer(cents / 100, ','), cents % 100)
    } else if price >= 0.01 {
        format!("${price:.4}")
    } else if price >= 0.0001 {
        format!("${price:.6}")
    } else {
        format!("${price:.8}")
    }
}

fn format_idr_price(price: f64) -> String {
    format!("Rp{}", grouped_integer(price.round() as u64, '.'))
}

fn grouped_integer(value: u64, separator: char) -> String {
    let digits = value.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            formatted.push(separator);
        }
        formatted.push(digit);
    }
    formatted
}

unsafe fn draw_agent_activity(
    cr: *mut c_void,
    panel: PanelGeometry,
    activity: Option<&AgentActivity>,
    depth: f64,
) {
    let rect = panel.content_rect();
    let font_scale = (rect.width / 300.0)
        .min(rect.height / 175.0)
        .clamp(0.64, 1.0);
    let inset = rect.width * 0.06;
    let radius = 8.0;
    let eyebrow = CString::new(activity_eyebrow(activity)).unwrap();
    let heading = CString::new("AGENT ACTIVITY").unwrap();
    let font = CString::new("sans-serif").unwrap();
    let header_color = (0.18, 0.82, 0.96);

    draw_panel_backdrop(cr, panel, radius, depth, 0.0, 0.08);

    cairo_save(cr);
    rounded_quad(cr, panel.corners, radius);
    cairo_clip(cr);
    let transform = panel.content_transform_at(0.08);
    cairo_transform(cr, &transform);
    cairo_select_font_face(
        cr,
        font.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_BOLD,
    );
    cairo_set_font_size(cr, 12.0 * font_scale);
    cairo_set_source_rgba(cr, 0.88, 0.96, 1.0, 0.96 * depth);
    cairo_move_to(
        cr,
        rect.x + inset + 8.0 * font_scale,
        rect.y + 22.0 * font_scale,
    );
    cairo_show_text(cr, heading.as_ptr());

    cairo_set_font_size(cr, 7.5 * font_scale);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.98 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 40.0 * font_scale);
    cairo_show_text(cr, eyebrow.as_ptr());
    cairo_set_line_width(cr, 0.9 * font_scale);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.38 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 49.0 * font_scale);
    cairo_line_to(cr, rect.x + rect.width - inset, rect.y + 49.0 * font_scale);
    cairo_stroke(cr);
    cairo_restore(cr);

    let detail = activity
        .and_then(|activity| {
            activity
                .command
                .as_deref()
                .or(activity.tool_name.as_deref())
        })
        .unwrap_or("NO TOOL ACTIVITY YET");
    let detail = bounded_activity_text(detail, 38);
    let detail = CString::new(detail).unwrap_or_default();
    let logs = activity
        .and_then(|activity| activity.logs.as_deref())
        .unwrap_or_default();
    let text_x = rect.x + inset;
    let text_y = rect.y + 68.0 * font_scale;
    let row_height = 11.5 * font_scale;
    let center_y = (text_y - rect.y + row_height * 0.5) / rect.height;

    cairo_save(cr);
    rounded_quad(cr, panel.corners, radius);
    cairo_clip(cr);
    let transform = panel.content_transform_at(center_y);
    cairo_transform(cr, &transform);

    cairo_select_font_face(
        cr,
        font.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_BOLD,
    );
    cairo_set_font_size(cr, 8.2 * font_scale);
    cairo_set_source_rgba(cr, 0.86, 0.93, 1.0, 0.94 * depth);
    cairo_move_to(cr, text_x, text_y);
    cairo_show_text(cr, detail.as_ptr());

    cairo_select_font_face(
        cr,
        font.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_NORMAL,
    );
    cairo_set_font_size(cr, 7.5 * font_scale);
    if activity.is_none() {
        let line = CString::new("Waiting for the first tool call.").unwrap();
        cairo_set_source_rgba(cr, 0.70, 0.90, 1.0, 0.92 * depth);
        cairo_move_to(cr, text_x, text_y + 1.3 * row_height);
        cairo_show_text(cr, line.as_ptr());
    }
    for (index, line) in logs.iter().take(5).enumerate() {
        let line = bounded_activity_text(line, 54);
        let Ok(line) = CString::new(line) else {
            continue;
        };
        let baseline = text_y + (index as f64 + 1.3) * row_height;
        let color = if line.as_bytes().first() == Some(&b'-') {
            (1.0, 0.35, 0.40)
        } else if line.as_bytes().first() == Some(&b'+') {
            (0.32, 1.0, 0.58)
        } else {
            (0.70, 0.90, 1.0)
        };
        cairo_set_source_rgba(cr, color.0, color.1, color.2, 0.92 * depth);
        cairo_move_to(cr, text_x, baseline);
        cairo_show_text(cr, line.as_ptr());
    }
    cairo_restore(cr);
}

fn bounded_activity_text(text: &str, max_chars: usize) -> String {
    text.chars()
        .filter(|character| !character.is_control())
        .take(max_chars)
        .collect()
}

fn activity_eyebrow(activity: Option<&AgentActivity>) -> String {
    let Some(activity) = activity else {
        return "READY  /  IDLE".to_string();
    };
    let action = activity
        .action
        .as_deref()
        .filter(|action| !action.is_empty())
        .unwrap_or("TOOL")
        .to_uppercase();
    match activity.status.as_deref() {
        Some("running") => format!("{action}  /  RUNNING"),
        Some("done") => format!("LAST {action}"),
        Some("error") => format!("{action}  /  FAILED"),
        _ => "READY  /  IDLE".to_string(),
    }
}

unsafe fn draw_system_overview(
    cr: *mut c_void,
    panel: PanelGeometry,
    readouts: &[PanelReadout; 6],
    depth: f64,
    t: f64,
) {
    let rect = panel.content_rect();
    let font_scale = (rect.width / OVERVIEW_WIDTH)
        .min(rect.height / OVERVIEW_HEIGHT)
        .clamp(0.68, 1.0);
    let inset = rect.width * 0.055;
    let radius = 9.0;

    draw_panel_backdrop(cr, panel, radius, depth, t, 0.02);

    let font = CString::new("sans-serif").unwrap();
    let heading = CString::new("SYSTEM OVERVIEW").unwrap();
    let eyebrow = CString::new("LIVE TELEMETRY  /  2 SEC").unwrap();

    cairo_save(cr);
    rounded_quad(cr, panel.corners, radius);
    cairo_clip(cr);
    let transform = panel.content_transform_at(0.08);
    cairo_transform(cr, &transform);

    cairo_select_font_face(
        cr,
        font.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_BOLD,
    );
    cairo_set_font_size(cr, 14.0 * font_scale);
    cairo_set_source_rgba(cr, 0.84, 0.96, 1.0, 0.94);
    cairo_move_to(
        cr,
        rect.x + inset + 12.0 * font_scale,
        rect.y + 27.0 * font_scale,
    );
    cairo_show_text(cr, heading.as_ptr());

    let header_color = rgb_spectrum(t, 0.04);
    cairo_set_font_size(cr, 8.0 * font_scale);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.96 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 48.0 * font_scale);
    cairo_show_text(cr, eyebrow.as_ptr());

    cairo_set_line_width(cr, 1.0);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.42 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 60.0 * font_scale);
    cairo_line_to(cr, rect.x + rect.width - inset, rect.y + 60.0 * font_scale);
    cairo_stroke(cr);
    cairo_restore(cr);

    let gap = 12.0 * font_scale;
    let grid_x = rect.x + inset;
    let grid_y = rect.y + 72.0 * font_scale;
    let grid_bottom = rect.y + rect.height - 18.0 * font_scale;
    let cell_width = (rect.width - 2.0 * inset - gap) * 0.5;
    let row_height = (grid_bottom - grid_y) / 3.0;

    for row in 0..3 {
        let cell_y = grid_y + row as f64 * row_height;
        let row_center = (cell_y + row_height * 0.5) / rect.height;
        cairo_save(cr);
        rounded_quad(cr, panel.corners, radius);
        cairo_clip(cr);
        let transform = panel.content_transform_at(row_center);
        cairo_transform(cr, &transform);

        for column in 0..2 {
            let index = row * 2 + column;
            let readout = &readouts[index];
            let cell_x = grid_x + column as f64 * (cell_width + gap);
            let accent = rgb_spectrum(t, index as f64 / 6.0);
            let title = CString::new(PANEL_TITLES[index]).unwrap();
            let value = CString::new(readout.value.as_str()).unwrap();
            let detail = CString::new(readout.detail.as_str()).unwrap();

            cairo_rectangle(
                cr,
                cell_x,
                cell_y + 3.0 * font_scale,
                cell_width,
                row_height - 7.0 * font_scale,
            );
            cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.055 * depth);
            cairo_fill_preserve(cr);
            cairo_set_line_width(cr, 0.9 * font_scale);
            cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.26 * depth);
            cairo_stroke(cr);

            cairo_set_line_width(cr, 2.0 * font_scale);
            cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.88 * depth);
            cairo_move_to(cr, cell_x + 2.0 * font_scale, cell_y + 12.0 * font_scale);
            cairo_line_to(
                cr,
                cell_x + 2.0 * font_scale,
                cell_y + row_height - 16.0 * font_scale,
            );
            cairo_stroke(cr);

            cairo_set_font_size(cr, 8.0 * font_scale);
            cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.98 * depth);
            cairo_move_to(cr, cell_x + 10.0 * font_scale, cell_y + 17.0 * font_scale);
            cairo_show_text(cr, title.as_ptr());

            cairo_set_font_size(cr, 17.0 * font_scale);
            cairo_set_source_rgba(cr, 0.94, 0.98, 1.0, 0.98 * depth);
            cairo_move_to(cr, cell_x + 10.0 * font_scale, cell_y + row_height * 0.55);
            cairo_show_text(cr, value.as_ptr());

            cairo_set_font_size(cr, 7.5 * font_scale);
            cairo_set_source_rgba(cr, 0.78, 0.90, 1.0, 0.88 * depth);
            cairo_move_to(cr, cell_x + 10.0 * font_scale, cell_y + row_height * 0.80);
            cairo_show_text(cr, detail.as_ptr());

            if readout.has_data {
                let graph_width = (cell_width * 0.24).max(28.0 * font_scale);
                draw_sparkline(
                    cr,
                    &readout.history,
                    cell_x + cell_width - graph_width - 8.0 * font_scale,
                    cell_y + row_height * 0.27,
                    graph_width,
                    17.0 * font_scale,
                    accent,
                    depth,
                    font_scale,
                );
            }
        }

        cairo_restore(cr);
    }
}

unsafe fn draw_process_monitor(
    cr: *mut c_void,
    panel: PanelGeometry,
    processes: &[ProcessMetric],
    depth: f64,
    t: f64,
) {
    let rect = panel.content_rect();
    let font_scale = (rect.width / OVERVIEW_WIDTH)
        .min(rect.height / OVERVIEW_HEIGHT)
        .clamp(0.65, 1.0);
    let inset = rect.width * 0.055;
    let radius = 9.0;

    draw_panel_backdrop(cr, panel, radius, depth, t, 0.12);

    let font = CString::new("sans-serif").unwrap();
    let heading = CString::new("PROCESS MONITOR").unwrap();
    let eyebrow = CString::new("TOP PROCESSES  /  CPU + RAM").unwrap();

    cairo_save(cr);
    rounded_quad(cr, panel.corners, radius);
    cairo_clip(cr);
    let transform = panel.content_transform_at(0.08);
    cairo_transform(cr, &transform);

    cairo_select_font_face(
        cr,
        font.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_BOLD,
    );
    cairo_set_font_size(cr, 14.0 * font_scale);
    cairo_set_source_rgba(cr, 0.84, 0.96, 1.0, 0.94);
    cairo_move_to(
        cr,
        rect.x + inset + 12.0 * font_scale,
        rect.y + 27.0 * font_scale,
    );
    cairo_show_text(cr, heading.as_ptr());

    let header_color = rgb_spectrum(t, 0.54);
    cairo_set_font_size(cr, 8.0 * font_scale);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.96 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 48.0 * font_scale);
    cairo_show_text(cr, eyebrow.as_ptr());

    cairo_set_line_width(cr, 1.0);
    cairo_set_source_rgba(
        cr,
        header_color.0,
        header_color.1,
        header_color.2,
        0.42 * depth,
    );
    cairo_move_to(cr, rect.x + inset, rect.y + 60.0 * font_scale);
    cairo_line_to(cr, rect.x + rect.width - inset, rect.y + 60.0 * font_scale);
    cairo_stroke(cr);
    cairo_restore(cr);

    let grid_x = rect.x + inset;
    let grid_y = rect.y + 71.0 * font_scale;
    let grid_width = rect.width - 2.0 * inset;
    let grid_bottom = rect.y + rect.height - 11.0 * font_scale;
    let row_height = (grid_bottom - grid_y) / 5.0;

    if processes.is_empty() {
        let status = CString::new("PROCESS DATA UNAVAILABLE").unwrap();
        let transform = panel.content_transform_at(0.5);
        cairo_save(cr);
        rounded_quad(cr, panel.corners, radius);
        cairo_clip(cr);
        cairo_transform(cr, &transform);
        cairo_select_font_face(
            cr,
            font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_BOLD,
        );
        cairo_set_font_size(cr, 9.0 * font_scale);
        cairo_set_source_rgba(cr, 0.72, 0.84, 0.94, 0.82 * depth);
        cairo_move_to(cr, grid_x + 8.0 * font_scale, grid_y + row_height * 2.5);
        cairo_show_text(cr, status.as_ptr());
        cairo_restore(cr);
        return;
    }

    for (index, process) in processes.iter().take(5).enumerate() {
        let row_y = grid_y + index as f64 * row_height;
        let row_center = (row_y + row_height * 0.5) / rect.height;
        let accent = rgb_spectrum(t, index as f64 / 5.0 + 0.12);
        let rank = CString::new(format!("{:02}", index + 1)).unwrap();
        let name = CString::new(process.name.as_str()).unwrap();
        let detail = CString::new(format!(
            "PID {}   CPU {}   RAM {}",
            process.pid,
            format_process_cpu(process.cpu_percent),
            format_process_memory(process.memory_bytes)
        ))
        .unwrap();

        cairo_save(cr);
        rounded_quad(cr, panel.corners, radius);
        cairo_clip(cr);
        let transform = panel.content_transform_at(row_center);
        cairo_transform(cr, &transform);

        cairo_rectangle(
            cr,
            grid_x,
            row_y + 2.0 * font_scale,
            grid_width,
            row_height - 4.0 * font_scale,
        );
        cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.055 * depth);
        cairo_fill_preserve(cr);
        cairo_set_line_width(cr, 0.9 * font_scale);
        cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.26 * depth);
        cairo_stroke(cr);

        cairo_set_font_size(cr, 8.5 * font_scale);
        cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.98 * depth);
        cairo_move_to(cr, grid_x + 8.0 * font_scale, row_y + 18.0 * font_scale);
        cairo_show_text(cr, rank.as_ptr());

        cairo_select_font_face(
            cr,
            font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_BOLD,
        );
        cairo_set_font_size(cr, 10.0 * font_scale);
        cairo_set_source_rgba(cr, 0.94, 0.98, 1.0, 0.98 * depth);
        cairo_move_to(cr, grid_x + 32.0 * font_scale, row_y + 18.0 * font_scale);
        cairo_show_text(cr, name.as_ptr());

        cairo_select_font_face(
            cr,
            font.as_ptr(),
            CAIRO_FONT_SLANT_NORMAL,
            CAIRO_FONT_WEIGHT_NORMAL,
        );
        cairo_set_font_size(cr, 7.5 * font_scale);
        cairo_set_source_rgba(cr, 0.78, 0.90, 1.0, 0.88 * depth);
        cairo_move_to(cr, grid_x + 32.0 * font_scale, row_y + 32.0 * font_scale);
        cairo_show_text(cr, detail.as_ptr());

        let meter_x = grid_x + 9.0 * font_scale;
        let meter_y = row_y + row_height - 7.0 * font_scale;
        let meter_width = grid_width - 18.0 * font_scale;
        cairo_rectangle(cr, meter_x, meter_y, meter_width, 2.0 * font_scale);
        cairo_set_source_rgba(cr, 0.70, 0.84, 0.96, 0.13 * depth);
        cairo_fill(cr);
        if let Some(cpu_percent) = process.cpu_percent {
            cairo_rectangle(
                cr,
                meter_x,
                meter_y,
                meter_width * (cpu_percent.clamp(0.0, 100.0) / 100.0),
                2.0 * font_scale,
            );
            cairo_set_source_rgba(cr, accent.0, accent.1, accent.2, 0.82 * depth);
            cairo_fill(cr);
        }
        cairo_restore(cr);
    }
}

fn format_process_cpu(value: Option<f64>) -> String {
    value
        .map(|percent| format!("{percent:.0}%"))
        .unwrap_or_else(|| "N/A".into())
}

fn format_process_memory(value: Option<u64>) -> String {
    const MEBIBYTE: f64 = 1_048_576.0;
    const GIBIBYTE: f64 = 1_073_741_824.0;
    match value {
        Some(bytes) if bytes as f64 >= GIBIBYTE => {
            format!("{:.1}G", bytes as f64 / GIBIBYTE)
        }
        Some(bytes) => format!("{:.0}M", bytes as f64 / MEBIBYTE),
        None => "N/A".into(),
    }
}

unsafe fn draw_panel_backdrop(
    cr: *mut c_void,
    panel: PanelGeometry,
    radius: f64,
    depth: f64,
    t: f64,
    phase: f64,
) {
    let first = rgb_spectrum(t, phase);
    let second = rgb_spectrum(t, phase + 0.34);
    let third = rgb_spectrum(t, phase + 0.67);

    for (width, color, alpha) in [
        (20.0, first, 0.075),
        (9.0, second, 0.14),
        (2.4, first, 0.84),
    ] {
        rounded_quad(cr, panel.corners, radius);
        cairo_set_line_width(cr, width);
        cairo_set_source_rgba(cr, color.0, color.1, color.2, alpha * depth);
        cairo_stroke(cr);
    }

    rounded_quad(cr, panel.corners, radius);
    let start = panel.corners[0];
    let end = panel.corners[2];
    let glass = cairo_pattern_create_linear(start.x, start.y, end.x, end.y);
    cairo_pattern_add_color_stop_rgba(glass, 0.0, first.0, first.1, first.2, 0.13 * depth);
    cairo_pattern_add_color_stop_rgba(glass, 0.22, 0.014, 0.035, 0.072, 0.80 * depth);
    cairo_pattern_add_color_stop_rgba(glass, 0.56, second.0, second.1, second.2, 0.12 * depth);
    cairo_pattern_add_color_stop_rgba(glass, 1.0, third.0, third.1, third.2, 0.16 * depth);
    cairo_set_source(cr, glass);
    cairo_fill_preserve(cr);
    cairo_pattern_destroy(glass);
    cairo_set_line_width(cr, 1.35);
    cairo_set_source_rgba(cr, 0.82, 0.95, 1.0, 0.64 * depth);
    cairo_stroke(cr);

    let highlight_start = panel.point_at(0.06, 0.075);
    let highlight_end = panel.point_at(0.62, 0.075);
    let highlight = cairo_pattern_create_linear(
        highlight_start.x,
        highlight_start.y,
        highlight_end.x,
        highlight_end.y,
    );
    cairo_pattern_add_color_stop_rgba(highlight, 0.0, first.0, first.1, first.2, 0.98 * depth);
    cairo_pattern_add_color_stop_rgba(highlight, 0.55, second.0, second.1, second.2, 0.82 * depth);
    cairo_pattern_add_color_stop_rgba(highlight, 1.0, third.0, third.1, third.2, 0.05 * depth);
    cairo_set_source(cr, highlight);
    cairo_set_line_width(cr, 2.6);
    cairo_move_to(cr, highlight_start.x, highlight_start.y);
    cairo_line_to(cr, highlight_end.x, highlight_end.y);
    cairo_stroke(cr);
    cairo_pattern_destroy(highlight);
}

unsafe fn draw_sparkline(
    cr: *mut c_void,
    history: &[f64; 8],
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    color: (f64, f64, f64),
    depth: f64,
    scale: f64,
) {
    let point = |index: usize| {
        (
            x + width * index as f64 / (history.len() - 1) as f64,
            y + height * (1.0 - history[index].clamp(0.0, 1.0)),
        )
    };
    let first = point(0);

    cairo_move_to(cr, first.0, first.1);
    for index in 1..history.len() {
        let next = point(index);
        cairo_line_to(cr, next.0, next.1);
    }
    cairo_set_line_width(cr, 4.5 * scale);
    cairo_set_source_rgba(cr, color.0, color.1, color.2, 0.24 * depth);
    cairo_stroke_preserve(cr);
    cairo_set_line_width(cr, 1.35 * scale);
    cairo_set_source_rgba(cr, color.0, color.1, color.2, 0.98 * depth);
    cairo_stroke(cr);

    let last = point(history.len() - 1);
    cairo_arc(cr, last.0, last.1, 2.0 * scale, 0.0, 2.0 * PI);
    cairo_set_source_rgba(cr, 0.96, 1.0, 1.0, 0.98 * depth);
    cairo_fill(cr);
}

pub(crate) fn rgb_spectrum(time: f64, phase: f64) -> (f64, f64, f64) {
    let hue = (time * 0.035 + phase).rem_euclid(1.0) * 6.0;
    let sector = hue.floor() as usize;
    let ramp = 1.0 - (hue.rem_euclid(2.0) - 1.0).abs();
    match sector {
        0 => (1.0, ramp, 0.0),
        1 => (ramp, 1.0, 0.0),
        2 => (0.0, 1.0, ramp),
        3 => (0.0, ramp, 1.0),
        4 => (ramp, 0.0, 1.0),
        _ => (1.0, 0.0, ramp),
    }
}

unsafe fn rounded_quad(cr: *mut c_void, points: [Point; 4], radius: f64) {
    let mut incoming = [Point { x: 0.0, y: 0.0 }; 4];
    let mut outgoing = [Point { x: 0.0, y: 0.0 }; 4];

    for i in 0..4 {
        let previous = points[(i + 3) % 4];
        let current = points[i];
        let next = points[(i + 1) % 4];
        let before_length = (previous.x - current.x).hypot(previous.y - current.y);
        let after_length = (next.x - current.x).hypot(next.y - current.y);
        let cut = radius.min(before_length * 0.45).min(after_length * 0.45);
        incoming[i] = Point {
            x: current.x + (previous.x - current.x) * cut / before_length,
            y: current.y + (previous.y - current.y) * cut / before_length,
        };
        outgoing[i] = Point {
            x: current.x + (next.x - current.x) * cut / after_length,
            y: current.y + (next.y - current.y) * cut / after_length,
        };
    }

    cairo_move_to(cr, incoming[0].x, incoming[0].y);
    for i in 0..4 {
        let current = points[i];
        cairo_curve_to(
            cr,
            current.x,
            current.y,
            current.x,
            current.y,
            outgoing[i].x,
            outgoing[i].y,
        );
        let next = incoming[(i + 1) % 4];
        cairo_line_to(cr, next.x, next.y);
    }
    cairo_close_path(cr);
}

fn radial_intersection(point: (f64, f64), layout: SceneLayout, radius: f64) -> (f64, f64) {
    let dx = point.0 - layout.center_x;
    let dy = point.1 - layout.center_y;
    let distance = dx.hypot(dy);
    let scale = radius / distance;
    (layout.center_x + dx * scale, layout.center_y + dy * scale)
}

fn connector_endpoints(panel_anchor: (f64, f64), layout: SceneLayout) -> ((f64, f64), (f64, f64)) {
    let dx = layout.center_x - panel_anchor.0;
    let dy = layout.center_y - panel_anchor.1;
    let distance = dx.hypot(dy);
    let gap = 18.0 * layout.core_scale;
    let start = (
        panel_anchor.0 + dx / distance * gap,
        panel_anchor.1 + dy / distance * gap,
    );
    let end = radial_intersection(panel_anchor, layout, layout.core_outer_radius() + gap);
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::{
        activity_eyebrow, connector_endpoints, crypto_feed_status, format_24h_change,
        format_idr_price, format_star_count, format_usd_price, github_trending_input_rectangles,
        github_trending_repo_at, github_trending_status, rgb_spectrum, telemetry_flow_lines,
        telemetry_receipt_status, trending_repo_row_quad, Point, SceneLayout, OVERVIEW_HEIGHT,
        OVERVIEW_WIDTH,
    };
    use crate::state::{AgentActivity, NeuralState};
    use crate::telemetry::CryptoQuote;

    #[test]
    fn formats_crypto_prices_for_usd_and_idr() {
        assert_eq!(format_usd_price(44_687.8805), "$44,687.88");
        assert_eq!(format_usd_price(0.35), "$0.3500");
        assert_eq!(format_usd_price(0.00000123), "$0.00000123");
        assert_eq!(format_idr_price(821_619_424.7), "Rp821.619.425");
        assert_eq!(format_24h_change(Some(1.25)), "  +1.25%");
        assert_eq!(format_24h_change(Some(-0.5)), "  -0.50%");
        assert_eq!(format_24h_change(None), "     N/A");
    }

    #[test]
    fn formats_github_star_counts_compactly() {
        assert_eq!(format_star_count(875), "875");
        assert_eq!(format_star_count(12_400), "12.4K");
        assert_eq!(format_star_count(1_250_000), "1.3M");
    }

    #[test]
    fn github_trending_status_surfaces_feed_errors_and_cache_state() {
        assert_eq!(
            github_trending_status(&[], Some("HTTP 403 rate limit"), None),
            "FEED ERROR · HTTP 403 rate limit"
        );
        let repositories = [crate::github_trending::TrendingRepository {
            full_name: "owner/repo".into(),
            language: None,
            stars: 1,
        }];
        assert_eq!(
            github_trending_status(&repositories, Some("HTTP 403 rate limit"), None),
            "STALE · HTTP 403 rate limit"
        );
    }

    #[test]
    fn github_repo_click_targets_match_visible_rows_and_are_limited_to_loaded_items() {
        for (width, height) in [(2560, 1080), (1920, 1080), (1366, 768)] {
            let panel = SceneLayout::new(width, height).left[2];
            for index in 0..5 {
                let quad = trending_repo_row_quad(panel, index);
                let center = Point {
                    x: quad.iter().map(|point| point.x).sum::<f64>() / 4.0,
                    y: quad.iter().map(|point| point.y).sum::<f64>() / 4.0,
                };
                assert_eq!(
                    github_trending_repo_at(width, height, center.x, center.y, 5),
                    Some(index)
                );
            }

            let third_row = trending_repo_row_quad(panel, 2);
            let third_row_center = Point {
                x: third_row.iter().map(|point| point.x).sum::<f64>() / 4.0,
                y: third_row.iter().map(|point| point.y).sum::<f64>() / 4.0,
            };
            assert_eq!(
                github_trending_repo_at(width, height, third_row_center.x, third_row_center.y, 2),
                None
            );
            assert_eq!(github_trending_input_rectangles(width, height, 2).len(), 2);
        }
    }

    #[test]
    fn crypto_panel_marks_stale_data_after_a_feed_error() {
        let quotes = vec![CryptoQuote {
            rank: 1,
            symbol: "BTC".into(),
            name: "Bitcoin".into(),
            price_usd: 44_687.88,
            price_idr: 821_619_425.0,
            change_24h_percent: None,
        }];
        assert_eq!(
            crypto_feed_status(&quotes, None, Some("HTTP 429")),
            "STALE · HTTP 429"
        );
        assert_eq!(
            crypto_feed_status(&[], None, Some("HTTP 429")),
            "FEED ERROR · HTTP 429"
        );
    }

    #[test]
    fn telemetry_panel_reports_local_delivery_without_exposing_payload_values() {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        let neural = NeuralState {
            state: Some("tool_use".into()),
            tool_name: Some("read_file".into()),
            status: Some("running".into()),
            timestamp: Some(timestamp),
            command: Some("/private/source.rs".into()),
            args: Some(serde_json::json!({"secret": "private value"})),
            logs: Some(vec!["private log output".into()]),
            duration_ms: Some(42),
            exit_code: Some(0),
            payload_bytes: Some(256),
            ..NeuralState::default()
        };
        let lines = telemetry_flow_lines(&neural);

        assert_eq!(telemetry_receipt_status(&neural), "RECEIVED");
        assert!(lines[0].contains("TOOL: read_file"));
        assert!(lines[2].contains("256 B"));
        assert!(lines[3].contains("context/logs"));
        assert!(lines[3].ends_with("REDACTED"));
        assert!(!lines.iter().any(|line| {
            line.contains("/private/source.rs")
                || line.contains("private value")
                || line.contains("private log output")
        }));
        assert_eq!(telemetry_receipt_status(&NeuralState::default()), "WAITING");
        assert_eq!(
            telemetry_receipt_status(&NeuralState {
                timestamp: Some(1.0),
                payload_bytes: Some(256),
                ..NeuralState::default()
            }),
            "STALE"
        );
    }

    #[test]
    fn activity_panel_labels_idle_and_last_tool_status() {
        let mut last_read = AgentActivity {
            tool_name: None,
            action: Some("READ".into()),
            morphology: None,
            status: Some("running".into()),
            timestamp: None,
            command: None,
            logs: None,
        };

        assert_eq!(activity_eyebrow(None), "READY  /  IDLE");
        assert_eq!(activity_eyebrow(Some(&last_read)), "READ  /  RUNNING");
        last_read.status = Some("done".into());
        assert_eq!(activity_eyebrow(Some(&last_read)), "LAST READ");
    }

    #[test]
    fn panels_stay_inside_the_screen_with_edge_clearance() {
        for (width, height) in [(2560, 1080), (1920, 1080), (1366, 768)] {
            let layout = SceneLayout::new(width, height);
            for panel in layout.left.into_iter().chain(layout.right) {
                for corner in panel.corners {
                    assert!(corner.x >= 56.0 && corner.x <= width as f64 - 56.0);
                    assert!(corner.y >= 56.0 && corner.y <= height as f64 - 56.0);
                }
            }
        }
    }

    #[test]
    fn connector_threads_leave_gaps_at_panels_and_core() {
        let layout = SceneLayout::new(2560, 1080);
        let anchor = layout.left[1].inner_anchor(true);
        let (start, end) = connector_endpoints(anchor, layout);
        let start_gap = (start.0 - anchor.0).hypot(start.1 - anchor.1);
        let end_radius = (end.0 - layout.center_x).hypot(end.1 - layout.center_y);
        assert!((start_gap - 18.0).abs() < 1e-6);
        assert!((end_radius - layout.core_outer_radius() - 18.0).abs() < 1e-6);
    }

    #[test]
    fn overview_geometry_maps_to_the_right_center_wallpaper_panel() {
        let layout = SceneLayout::new(2560, 1080);
        let overview = layout.right[1];
        assert!(overview.corners[0].x > 1850.0);
        assert!(overview.corners[0].y > 350.0);
        assert!(overview.corners[1].x < 2340.0);
        assert!(overview.corners[1].y > 320.0);
        let center_x = overview.corners.iter().map(|point| point.x).sum::<f64>() * 0.25;
        let center_y = overview.corners.iter().map(|point| point.y).sum::<f64>() * 0.25;
        assert!((center_x - 2098.0).abs() < 2.0);
        assert!((center_y - 525.0).abs() < 2.0);
    }

    #[test]
    fn upper_right_frame_uses_the_wallpapers_shallower_bottom_tilt() {
        let layout = SceneLayout::new(2560, 1080);
        let upper_right = layout.right[0];
        let top_tilt = upper_right.corners[1].y - upper_right.corners[0].y;
        let bottom_tilt = upper_right.corners[2].y - upper_right.corners[3].y;
        assert!(top_tilt < 0.0);
        assert!(bottom_tilt < 0.0);
        assert!(top_tilt.abs() > bottom_tilt.abs());
    }

    #[test]
    fn left_center_frame_uses_the_wallpapers_opposing_edge_tilts() {
        let layout = SceneLayout::new(2560, 1080);
        let panel = layout.left[1];
        let top_tilt = panel.corners[1].y - panel.corners[0].y;
        let bottom_tilt = panel.corners[2].y - panel.corners[3].y;
        assert!(top_tilt > 0.0);
        assert!(bottom_tilt < 0.0);
    }

    #[test]
    fn core_has_clearance_from_panel_columns() {
        for (width, height) in [(2560, 1080), (1920, 1080), (1366, 768)] {
            let layout = SceneLayout::new(width, height);
            let left_edge = layout.left[1].corners[1].x;
            let right_edge = layout.right[1].corners[0].x;
            let core_left = layout.center_x - layout.core_outer_radius();
            let core_right = layout.center_x + layout.core_outer_radius();
            let left_gap = core_left - left_edge;
            let right_gap = right_edge - core_right;
            assert!(left_gap >= 0.0);
            assert!(right_gap >= 0.0);
        }
    }

    #[test]
    fn panel_content_transform_tracks_the_wallpaper_quadrilateral() {
        for (width, height) in [(2560, 1080), (1920, 1080), (1366, 768)] {
            let layout = SceneLayout::new(width, height);
            let overview = layout.right[1];
            for fraction in [0.0, 0.5, 1.0] {
                let matrix = overview.content_transform_at(fraction);
                let y = fraction * overview.height;
                let map = |x: f64| {
                    (
                        matrix.xx * x + matrix.xy * y + matrix.x0,
                        matrix.yx * x + matrix.yy * y + matrix.y0,
                    )
                };
                let left = map(0.0);
                let right = map(overview.width);
                let expected_left = overview.point_at(0.0, fraction);
                let expected_right = overview.point_at(1.0, fraction);
                assert!((left.0 - expected_left.x).abs() < 1e-6);
                assert!((left.1 - expected_left.y).abs() < 1e-6);
                assert!((right.0 - expected_right.x).abs() < 1e-6);
                assert!((right.1 - expected_right.y).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn overview_content_fits_the_wallpaper_frame() {
        let layout = SceneLayout::new(2560, 1080);
        let overview = layout.right[1];
        assert!(overview.width >= OVERVIEW_WIDTH * 0.68);
        assert!(overview.height >= OVERVIEW_HEIGHT * 0.68);
        assert!(layout.right[0].bottom() < overview.top());
        assert!(overview.bottom() < layout.right[2].top());
    }

    #[test]
    fn rgb_spectrum_reaches_red_green_and_blue() {
        assert_eq!(rgb_spectrum(0.0, 0.0), (1.0, 0.0, 0.0));
        assert_eq!(rgb_spectrum(0.0, 1.0 / 3.0), (0.0, 1.0, 0.0));
        assert_eq!(rgb_spectrum(0.0, 2.0 / 3.0), (0.0, 0.0, 1.0));
    }
}
