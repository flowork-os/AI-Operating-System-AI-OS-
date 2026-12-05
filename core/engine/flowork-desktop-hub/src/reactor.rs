// 👑 FLOWORK OS — SOVEREIGN DESKTOP ENGINE (FLOWORKOS.COM)
// Contributor: floworkos@gmail.com
use crate::ffi::*;
use crate::scene::rgb_spectrum;
use std::f64::consts::PI;
use std::ffi::c_void;

pub unsafe fn render_ambient_arc_reactor(cr: *mut c_void, t: f64) {
    cairo_save(cr);
    cairo_translate(cr, 960.0, 540.0);
    let red = rgb_spectrum(t, 0.0);
    let green = rgb_spectrum(t, 1.0 / 3.0);
    let blue = rgb_spectrum(t, 2.0 / 3.0);

    // 1. Outer dashed ring 1 (radius 255)
    cairo_save(cr);
    cairo_rotate(cr, t * 0.4);
    cairo_set_source_rgba(cr, red.0, red.1, red.2, 0.76);
    cairo_set_line_width(cr, 2.0);
    let dashes1: [f64; 4] = [24.0, 14.0, 6.0, 14.0];
    cairo_set_dash(cr, dashes1.as_ptr(), 4, 0.0);
    cairo_arc(cr, 0.0, 0.0, 255.0, 0.0, 2.0 * PI);
    cairo_stroke(cr);
    cairo_restore(cr);

    // 2. Outer dashed ring 2 (radius 235)
    cairo_save(cr);
    cairo_rotate(cr, -t * 0.5);
    cairo_set_source_rgba(cr, blue.0, blue.1, blue.2, 0.72);
    cairo_set_line_width(cr, 2.0);
    let dashes2: [f64; 2] = [80.0, 40.0];
    cairo_set_dash(cr, dashes2.as_ptr(), 2, 0.0);
    cairo_arc(cr, 0.0, 0.0, 235.0, 0.0, 2.0 * PI);
    cairo_stroke(cr);
    cairo_restore(cr);

    // 3. Thick high-energy spinning power arcs (radius 195)
    cairo_save(cr);
    cairo_rotate(cr, t * 1.5);
    cairo_set_line_width(cr, 9.0);
    cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND);

    // Arc 1 - RGB cycle
    cairo_set_source_rgba(cr, red.0, red.1, red.2, 0.98);
    cairo_arc(cr, 0.0, 0.0, 195.0, 0.2, 2.4);
    cairo_stroke(cr);

    // Arc 2 - Complementary RGB phase
    cairo_set_source_rgba(cr, green.0, green.1, green.2, 0.98);
    cairo_arc(cr, 0.0, 0.0, 195.0, 3.3, 5.5);
    cairo_stroke(cr);
    cairo_restore(cr);

    // 4. Middle counter-rotating dashed ring (radius 145)
    cairo_save(cr);
    cairo_rotate(cr, -t * 1.8);
    cairo_set_source_rgba(cr, blue.0, blue.1, blue.2, 0.92);
    cairo_set_line_width(cr, 7.0);
    let dashes3: [f64; 2] = [90.0, 45.0];
    cairo_set_dash(cr, dashes3.as_ptr(), 2, 0.0);
    cairo_arc(cr, 0.0, 0.0, 145.0, 0.0, 2.0 * PI);
    cairo_stroke(cr);
    cairo_restore(cr);

    // 5. Inner counter-rotating ring (radius 98)
    cairo_save(cr);
    cairo_rotate(cr, t * 2.2);
    cairo_set_source_rgba(cr, green.0, green.1, green.2, 0.88);
    cairo_set_line_width(cr, 4.0);
    let dashes4: [f64; 2] = [45.0, 25.0];
    cairo_set_dash(cr, dashes4.as_ptr(), 2, 0.0);
    cairo_arc(cr, 0.0, 0.0, 98.0, 0.0, 2.0 * PI);
    cairo_stroke(cr);
    cairo_restore(cr);

    // 6. Pulsing Center Oceanic Reactor Orb (radius 42 and 15)
    let pulse = 1.0 + 0.08 * (t * 3.5).sin();
    let r_orb = 42.0 * pulse;

    cairo_set_source_rgba(cr, 0.02, 0.06, 0.1, 0.95);
    cairo_arc(cr, 0.0, 0.0, r_orb, 0.0, 2.0 * PI);
    cairo_fill_preserve(cr);

    cairo_set_source_rgba(cr, red.0, red.1, red.2, 0.98);
    cairo_set_line_width(cr, 3.0);
    cairo_stroke(cr);

    // Glowing center core eye
    cairo_set_source_rgba(cr, blue.0, blue.1, blue.2, 0.96);
    cairo_arc(cr, 0.0, 0.0, 15.0 * pulse, 0.0, 2.0 * PI);
    cairo_fill(cr);

    cairo_restore(cr);
}

pub unsafe fn render_mrflow_holographic_core(
    cr: *mut c_void,
    cx: f64,
    cy: f64,
    t: f64,
    amplitude: f64,
) {
    let scale = screen_scale(cx, cy).clamp(0.3, 1.0);
    let amp = amplitude.clamp(0.0, 1.0);
    let pulse = 1.0 + 0.06 * amp + 0.012 * (t * 2.0).sin();
    let outer_radius = 420.0 * scale;
    let inner_radius = 92.0 * scale * pulse;
    let rgb_green = rgb_spectrum(t, 1.0 / 3.0);
    let rgb_blue = rgb_spectrum(t, 2.0 / 3.0);
    let solar_cyan = (0.46, 0.82, 1.0);
    let solar_blue = (0.18, 0.42, 1.0);
    let solar_gold = (1.0, 0.68, 0.34);
    let solar_violet = (0.72, 0.30, 1.0);

    cairo_save(cr);

    let backing = cairo_pattern_create_radial(cx, cy, 8.0, cx, cy, outer_radius);
    cairo_pattern_add_color_stop_rgba(backing, 0.0, solar_cyan.0, solar_cyan.1, solar_cyan.2, 0.22);
    cairo_pattern_add_color_stop_rgba(
        backing,
        0.50,
        solar_violet.0,
        solar_violet.1,
        solar_violet.2,
        0.15,
    );
    cairo_pattern_add_color_stop_rgba(
        backing,
        0.78,
        solar_gold.0,
        solar_gold.1,
        solar_gold.2,
        0.10,
    );
    cairo_pattern_add_color_stop_rgba(backing, 1.0, 0.0, 0.0, 0.0, 0.0);
    cairo_set_source(cr, backing);
    cairo_arc(cr, cx, cy, outer_radius, 0.0, 2.0 * PI);
    cairo_fill(cr);
    cairo_pattern_destroy(backing);

    let plasma = cairo_pattern_create_radial(cx, cy, 18.0 * scale, cx, cy, 300.0 * scale);
    cairo_pattern_add_color_stop_rgba(plasma, 0.0, solar_cyan.0, solar_cyan.1, solar_cyan.2, 0.48);
    cairo_pattern_add_color_stop_rgba(
        plasma,
        0.34,
        solar_violet.0,
        solar_violet.1,
        solar_violet.2,
        0.34,
    );
    cairo_pattern_add_color_stop_rgba(plasma, 0.72, solar_gold.0, solar_gold.1, solar_gold.2, 0.22);
    cairo_pattern_add_color_stop_rgba(plasma, 1.0, 0.0, 0.0, 0.0, 0.0);
    cairo_set_source(cr, plasma);
    cairo_arc(cr, cx, cy, 300.0 * scale, 0.0, 2.0 * PI);
    cairo_fill(cr);
    cairo_pattern_destroy(plasma);

    cairo_set_source_rgba(cr, rgb_blue.0, rgb_blue.1, rgb_blue.2, 0.58);
    let outer_dashes: [f64; 2] = [3.0 * scale, 12.0 * scale];
    cairo_set_dash(cr, outer_dashes.as_ptr(), 2, 0.0);
    cairo_set_line_width(cr, 1.5 * scale);
    cairo_arc(cr, cx, cy, outer_radius * 0.98, 0.0, 2.0 * PI);
    cairo_stroke(cr);

    cairo_set_source_rgba(cr, rgb_green.0, rgb_green.1, rgb_green.2, 0.70);
    let middle_dashes: [f64; 2] = [42.0 * scale, 18.0 * scale];
    cairo_set_dash(cr, middle_dashes.as_ptr(), 2, 0.0);
    cairo_set_line_width(cr, 2.0 * scale);
    cairo_arc(cr, cx, cy, 300.0 * scale, 0.0, 2.0 * PI);
    cairo_stroke(cr);

    cairo_set_dash(cr, std::ptr::null(), 0, 0.0);
    cairo_set_line_width(cr, 3.0 * scale);
    for sector in 0..4 {
        let start = sector as f64 * (PI / 2.0) + 0.18;
        let color = rgb_spectrum(t, sector as f64 / 4.0);
        cairo_set_source_rgba(cr, color.0, color.1, color.2, 0.92);
        cairo_arc(cr, cx, cy, 210.0 * scale, start, start + 0.55);
        cairo_stroke(cr);
    }

    for tick in 0..36 {
        let phase = tick as f64;
        let angle = phase * (2.0 * PI / 36.0) + (phase * 1.7).sin() * 0.012;
        let major = tick % 5 == 0;
        let drift = (phase * 2.1).sin() * 3.0;
        let r1 = (if major { 378.0 } else { 388.0 } + drift) * scale;
        let r2 = (if major { 414.0 } else { 400.0 } - drift) * scale;
        cairo_set_line_width(cr, if major { 2.0 } else { 1.0 } * scale);
        cairo_move_to(cr, cx + r1 * angle.cos(), cy + r1 * angle.sin());
        cairo_line_to(cr, cx + r2 * angle.cos(), cy + r2 * angle.sin());
        let tick_color = rgb_spectrum(t, phase / 36.0);
        cairo_set_source_rgba(
            cr,
            tick_color.0,
            tick_color.1,
            tick_color.2,
            if major { 0.96 } else { 0.72 },
        );
        cairo_stroke(cr);
    }

    cairo_set_source_rgba(cr, 0.01, 0.04, 0.08, 0.48);
    cairo_arc(cr, cx, cy, 188.0 * scale, 0.0, 2.0 * PI);
    cairo_fill(cr);

    let sun_radius = 184.0 * scale;
    let glow = cairo_pattern_create_radial(cx, cy, 1.0, cx, cy, sun_radius);
    cairo_pattern_add_color_stop_rgba(glow, 0.0, 1.0, 1.0, 1.0, 1.0);
    cairo_pattern_add_color_stop_rgba(glow, 0.18, 1.0, 0.98, 0.88, 1.0);
    cairo_pattern_add_color_stop_rgba(glow, 0.42, solar_cyan.0, solar_cyan.1, solar_cyan.2, 0.94);
    cairo_pattern_add_color_stop_rgba(glow, 0.70, solar_blue.0, solar_blue.1, solar_blue.2, 0.68);
    cairo_pattern_add_color_stop_rgba(glow, 0.88, solar_gold.0, solar_gold.1, solar_gold.2, 0.38);
    cairo_pattern_add_color_stop_rgba(glow, 1.0, 0.0, 0.0, 0.0, 0.0);
    cairo_set_source(cr, glow);
    cairo_arc(cr, cx, cy, sun_radius, 0.0, 2.0 * PI);
    cairo_fill(cr);
    cairo_pattern_destroy(glow);

    let photosphere_radius = 82.0 * scale * pulse;
    let photosphere = cairo_pattern_create_radial(cx, cy, 1.0, cx, cy, photosphere_radius);
    cairo_pattern_add_color_stop_rgba(photosphere, 0.0, 1.0, 1.0, 1.0, 1.0);
    cairo_pattern_add_color_stop_rgba(photosphere, 0.34, 0.88, 0.98, 1.0, 1.0);
    cairo_pattern_add_color_stop_rgba(
        photosphere,
        0.72,
        solar_cyan.0,
        solar_cyan.1,
        solar_cyan.2,
        1.0,
    );
    cairo_pattern_add_color_stop_rgba(
        photosphere,
        1.0,
        solar_gold.0,
        solar_gold.1,
        solar_gold.2,
        0.96,
    );
    cairo_set_source(cr, photosphere);
    cairo_arc(cr, cx, cy, photosphere_radius, 0.0, 2.0 * PI);
    cairo_fill(cr);
    cairo_pattern_destroy(photosphere);

    cairo_set_line_width(cr, 1.4 * scale);
    cairo_set_source_rgba(cr, solar_violet.0, solar_violet.1, solar_violet.2, 0.62);
    cairo_arc(cr, cx, cy, sun_radius * 0.98, 0.0, 2.0 * PI);
    cairo_stroke(cr);

    cairo_set_line_width(cr, 2.6 * scale + amp);
    cairo_set_source_rgba(cr, solar_cyan.0, solar_cyan.1, solar_cyan.2, 1.0);
    cairo_arc(cr, cx, cy, inner_radius, 0.0, 2.0 * PI);
    cairo_stroke(cr);

    for flare in 0..32 {
        let angle = flare as f64 * (2.0 * PI / 32.0);
        let inner = (102.0 + (flare as f64 * 1.3).sin() * 5.0) * scale;
        let outer = (132.0 + (flare as f64 * 1.9).sin() * 16.0) * scale;
        cairo_move_to(cr, cx + inner * angle.cos(), cy + inner * angle.sin());
        cairo_line_to(cr, cx + outer * angle.cos(), cy + outer * angle.sin());
        let color = if flare % 3 == 0 {
            solar_gold
        } else if flare % 2 == 0 {
            solar_cyan
        } else {
            solar_blue
        };
        cairo_set_line_width(cr, if flare % 4 == 0 { 1.8 } else { 1.0 } * scale);
        cairo_set_source_rgba(cr, color.0, color.1, color.2, 0.70);
        cairo_stroke(cr);
    }

    let font = std::ffi::CString::new("monospace").unwrap();
    let brand = std::ffi::CString::new("FLOWORK CORE").unwrap();
    cairo_select_font_face(
        cr,
        font.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_BOLD,
    );
    cairo_set_font_size(cr, 10.0 * scale);
    cairo_set_source_rgba(cr, 0.02, 0.08, 0.16, 0.96);
    cairo_move_to(cr, cx - 42.0 * scale, cy + 4.0 * scale);
    cairo_show_text(cr, brand.as_ptr());

    cairo_restore(cr);
}

fn screen_scale(cx: f64, cy: f64) -> f64 {
    (cx * 2.0 / 2560.0).min(cy * 2.0 / 1080.0)
}
