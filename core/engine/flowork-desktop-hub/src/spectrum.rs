// 👑 FLOWORK OS — SOVEREIGN DESKTOP ENGINE (FLOWORKOS.COM)
// Contributor: floworkos@gmail.com
use crate::ffi::*;
use crate::state::EngineState;
use std::ffi::{c_void, CString};

pub unsafe fn render_bottom_spectrum(cr: *mut c_void, state: &EngineState) {
    let w = state.screen_w as f64;
    let h = state.screen_h as f64;
    let num_bars = 200;
    let bar_width = 4.0;
    let gap = 8.0;
    let total_width = (num_bars as f64) * (bar_width + gap) - gap;
    let start_x = (w - total_width) * 0.5;
    let base_y = h - 4.0;
    let last_band = state.spectrum.len().saturating_sub(1);

    cairo_save(cr);
    cairo_set_line_width(cr, 1.2);
    cairo_set_source_rgba(cr, 0.0, 0.9, 1.0, 0.08);
    cairo_move_to(cr, start_x - 30.0, base_y);
    cairo_line_to(cr, start_x + total_width + 30.0, base_y);
    cairo_stroke(cr);

    for i in 0..num_bars {
        let x = start_x + (i as f64) * (bar_width + gap);
        let band_pos = i as f64 * last_band as f64 / (num_bars - 1) as f64;
        let lower = band_pos.floor() as usize;
        let upper = (lower + 1).min(last_band);
        let blend = band_pos - lower as f64;
        let low_value = state.spectrum.get(lower).copied().unwrap_or(0.0);
        let high_value = state.spectrum.get(upper).copied().unwrap_or(low_value);
        let spec_val = (low_value + (high_value - low_value) * blend).clamp(0.0, 1.0);
        let height = (spec_val * 280.0).clamp(1.0, 280.0);
        let center = 1.0
            - (i as f64 - (num_bars as f64 - 1.0) * 0.5).abs() / ((num_bars as f64 - 1.0) * 0.5);
        let green = 0.62 + 0.38 * center;
        let blue = 0.75 + 0.25 * (1.0 - center);

        cairo_set_source_rgba(cr, 0.0, green, blue, 0.24 + 0.20 * center);
        cairo_rectangle(cr, x, base_y - height, bar_width, height);
        cairo_fill_preserve(cr);
        cairo_set_line_width(cr, 0.7);
        cairo_set_source_rgba(cr, 0.7, 0.95, 1.0, 0.08 + 0.08 * center);
        cairo_stroke(cr);
    }

    cairo_restore(cr);
}

pub unsafe fn render_voice_subtitle(cr: *mut c_void, state: &EngineState) {
    if state.subtitle_alpha <= 0.01 || state.subtitle_text.is_empty() {
        return;
    }

    let w = state.screen_w as f64;
    let h = state.screen_h as f64;
    let text = &state.subtitle_text;

    cairo_save(cr);

    let font_sans = CString::new("Sans").unwrap();
    cairo_select_font_face(
        cr,
        font_sans.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_NORMAL,
    );
    cairo_set_font_size(cr, 13.0);

    let mut extents = cairo_text_extents_t {
        x_bearing: 0.0,
        y_bearing: 0.0,
        width: 0.0,
        height: 0.0,
        x_advance: 0.0,
        y_advance: 0.0,
    };
    let text_c = CString::new(text.as_str()).unwrap_or_else(|_| CString::new("...").unwrap());
    cairo_text_extents(cr, text_c.as_ptr(), &mut extents);

    let pad_x = 24.0;
    let pill_w = (extents.width + pad_x * 2.0).min(w - 120.0);
    let pill_h = 36.0;
    let pill_x = (w - pill_w) * 0.5;
    let pill_y = h - 120.0;

    // Translucent glass capsule
    cairo_set_source_rgba(cr, 0.008, 0.016, 0.032, 0.75 * state.subtitle_alpha);
    cairo_rectangle(cr, pill_x, pill_y, pill_w, pill_h);
    cairo_fill(cr);

    cairo_set_line_width(cr, 1.2);
    cairo_set_source_rgba(cr, 0.00, 1.00, 0.83, 0.65 * state.subtitle_alpha);
    cairo_rectangle(cr, pill_x, pill_y, pill_w, pill_h);
    cairo_stroke(cr);

    // Text rendering
    cairo_set_source_rgba(cr, 0.85, 0.95, 1.00, 0.95 * state.subtitle_alpha);
    let tx = pill_x + (pill_w - extents.width) * 0.5;
    let ty = pill_y + 23.0;
    cairo_move_to(cr, tx, ty);
    cairo_show_text(cr, text_c.as_ptr());

    cairo_restore(cr);
}
