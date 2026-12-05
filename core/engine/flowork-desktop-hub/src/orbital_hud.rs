// 👑 FLOWORK OS — SOVEREIGN DESKTOP ENGINE (FLOWORKOS.COM)
// Contributor: floworkos@gmail.com
use crate::ffi::*;
use crate::state::EngineState;
use std::f64::consts::PI;
use std::ffi::{c_void, CString};
use std::process::Command;

pub struct OrbitalNode {
    pub id: usize,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub command: &'static str,
    pub icon_symbol: &'static str,
    pub color_rgb: (f64, f64, f64),
}

pub const ORBITAL_NODES: [OrbitalNode; 8] = [
    OrbitalNode {
        id: 0,
        title: "VOCAL MASTER",
        subtitle: "Headless DSP -14 LUFS",
        command: "/opt/floworkos/bin/flowork-vocal-master",
        icon_symbol: "MIC",
        color_rgb: (0.00, 1.00, 0.83),
    },
    OrbitalNode {
        id: 1,
        title: "TRACK SPLIT",
        subtitle: "Acoustic Silence Slicer",
        command: "/opt/floworkos/bin/flowork-track-split",
        icon_symbol: "SPLIT",
        color_rgb: (0.00, 0.75, 1.00),
    },
    OrbitalNode {
        id: 2,
        title: "STEM SPLIT",
        subtitle: "Demucs Vocal/Music DSP",
        command: "/opt/floworkos/bin/flowork-stem-split",
        icon_symbol: "STEM",
        color_rgb: (0.35, 0.55, 1.00),
    },
    OrbitalNode {
        id: 3,
        title: "SUNO 59S",
        subtitle: "Speed-Up Bypass Suite",
        command: "/opt/floworkos/bin/flowork-suno-speedup",
        icon_symbol: "SUNO",
        color_rgb: (0.75, 0.35, 1.00),
    },
    OrbitalNode {
        id: 4,
        title: "SUNO COVER",
        subtitle: "Cover Mastering Studio",
        command: "/opt/floworkos/bin/flowork-suno-cover",
        icon_symbol: "COV",
        color_rgb: (1.00, 0.30, 0.65),
    },
    OrbitalNode {
        id: 5,
        title: "BG REMOVE",
        subtitle: "Neural Matting Engine",
        command: "/opt/floworkos/bin/flowork-bg-remove",
        icon_symbol: "MAT",
        color_rgb: (1.00, 0.60, 0.15),
    },
    OrbitalNode {
        id: 6,
        title: "TITLE GEN",
        subtitle: "Autonomous SEO Stems",
        command: "/opt/floworkos/bin/flowork-title-gen",
        icon_symbol: "SEO",
        color_rgb: (0.25, 0.95, 0.50),
    },
    OrbitalNode {
        id: 7,
        title: "4K RENDER",
        subtitle: "Lossless Upscaler",
        command: "/opt/floworkos/bin/flowork-render-4k",
        icon_symbol: "4K",
        color_rgb: (0.00, 0.90, 1.00),
    },
];

pub unsafe fn render_orbital_hud(cr: *mut c_void, state: &EngineState) {
    let cx = state.cx;
    let cy = state.cy;
    let r_orbit = state.r_orbit;
    let base_spin = state.spin_angle;

    // 1. Orbital Ring Guide Line
    cairo_save(cr);
    cairo_set_source_rgba(cr, 0.00, 1.00, 0.83, 0.22);
    cairo_set_line_width(cr, 1.2);
    let dashes: [f64; 2] = [8.0, 12.0];
    cairo_set_dash(cr, dashes.as_ptr(), 2, 0.0);
    cairo_arc(cr, cx, cy, r_orbit, 0.0, 2.0 * PI);
    cairo_stroke(cr);
    cairo_restore(cr);

    // 2. Render 8 Satellite Nodes
    let font_sans = CString::new("Sans").unwrap();
    cairo_select_font_face(cr, font_sans.as_ptr(), CAIRO_FONT_SLANT_NORMAL, CAIRO_FONT_WEIGHT_BOLD);

    for (i, node) in ORBITAL_NODES.iter().enumerate() {
        let angle = base_spin + (i as f64) * (2.0 * PI / 8.0);
        let nx = cx + angle.cos() * r_orbit;
        let ny = cy + angle.sin() * r_orbit;
        let is_hovered = state.active_hover_node == Some(i);

        let r_node = if is_hovered { 40.0 } else { 34.0 };

        cairo_save(cr);
        cairo_translate(cr, nx, ny);

        // Node frosted disk
        cairo_set_source_rgba(cr, 0.008, 0.018, 0.035, if is_hovered { 0.92 } else { 0.75 });
        cairo_arc(cr, 0.0, 0.0, r_node, 0.0, 2.0 * PI);
        cairo_fill(cr);

        // Node border
        let (r, g, b) = node.color_rgb;
        let border_alpha = if is_hovered { 1.00 } else { 0.60 };
        cairo_set_source_rgba(cr, r, g, b, border_alpha);
        cairo_set_line_width(cr, if is_hovered { 2.5 } else { 1.6 });
        cairo_arc(cr, 0.0, 0.0, r_node, 0.0, 2.0 * PI);
        cairo_stroke(cr);

        // Concentric inner ring on hover
        if is_hovered {
            cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.45);
            cairo_set_line_width(cr, 1.0);
            cairo_arc(cr, 0.0, 0.0, r_node - 5.0, 0.0, 2.0 * PI);
            cairo_stroke(cr);
        }

        // Icon symbol
        cairo_set_font_size(cr, if is_hovered { 13.0 } else { 11.0 });
        cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, if is_hovered { 1.0 } else { 0.85 });
        let mut ext = cairo_text_extents_t {
            x_bearing: 0.0, y_bearing: 0.0, width: 0.0, height: 0.0, x_advance: 0.0, y_advance: 0.0,
        };
        let icon_c = CString::new(node.icon_symbol).unwrap();
        cairo_text_extents(cr, icon_c.as_ptr(), &mut ext);
        cairo_move_to(cr, -ext.width * 0.5, ext.height * 0.35);
        cairo_show_text(cr, icon_c.as_ptr());

        // Hover text banner below node
        if is_hovered {
            cairo_set_font_size(cr, 11.0);
            let title_c = CString::new(node.title).unwrap();
            cairo_text_extents(cr, title_c.as_ptr(), &mut ext);

            let tag_w = ext.width + 16.0;
            let tag_h = 22.0;
            let tag_y = r_node + 8.0;

            cairo_set_source_rgba(cr, 0.005, 0.010, 0.020, 0.90);
            cairo_rectangle(cr, -tag_w * 0.5, tag_y, tag_w, tag_h);
            cairo_fill(cr);

            cairo_set_source_rgba(cr, r, g, b, 0.85);
            cairo_set_line_width(cr, 1.0);
            cairo_rectangle(cr, -tag_w * 0.5, tag_y, tag_w, tag_h);
            cairo_stroke(cr);

            cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.95);
            cairo_move_to(cr, -ext.width * 0.5, tag_y + 15.0);
            cairo_show_text(cr, title_c.as_ptr());
        }

        cairo_restore(cr);
    }
}

pub fn hit_test_node(cx: f64, cy: f64, r_orbit: f64, spin_angle: f64, mx: f64, my: f64) -> Option<usize> {
    for (i, _) in ORBITAL_NODES.iter().enumerate() {
        let angle = spin_angle + (i as f64) * (2.0 * PI / 8.0);
        let nx = cx + angle.cos() * r_orbit;
        let ny = cy + angle.sin() * r_orbit;
        let dist = ((mx - nx).powi(2) + (my - ny).powi(2)).sqrt();
        if dist <= 38.0 {
            return Some(i);
        }
    }
    None
}

pub fn launch_node_command(index: usize) {
    if let Some(node) = ORBITAL_NODES.get(index) {
        let cmd = node.command;
        println!("🚀 Launching Orbital Node {}: {} ({})", index, node.title, cmd);
        let _ = Command::new("sh")
            .arg("-c")
            .arg(format!("{} &", cmd))
            .spawn();
    }
}
