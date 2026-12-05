// 👑 FLOWORK OS — SOVEREIGN DESKTOP ENGINE (FLOWORKOS.COM)
// Contributor: floworkos@gmail.com
#![allow(dead_code)]
#![allow(non_camel_case_types)]

mod ffi;
mod reactor;
mod scene;
mod spectrum;
mod state;
mod telemetry;
mod terminal_streams;

use ffi::*;
use spectrum::*;
use state::*;

use std::env;
use std::ffi::{c_int, c_void, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

static mut GLOBAL_STATE: *mut EngineState = ptr::null_mut();
static mut MAIN_WINDOW: *mut c_void = ptr::null_mut();
static RUNNING: AtomicBool = AtomicBool::new(true);

unsafe extern "C" fn on_draw(widget: *mut c_void, cr: *mut c_void, _data: *mut c_void) -> c_int {
    if GLOBAL_STATE.is_null() {
        return 0;
    }
    let state = &*GLOBAL_STATE;

    // Keep the configured desktop wallpaper visible beneath this transparent overlay.
    cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
    cairo_paint(cr);
    cairo_set_operator(cr, CAIRO_OPERATOR_OVER);

    let mut window_x = 0;
    let mut window_y = 0;
    gtk_window_get_position(widget, &mut window_x, &mut window_y);
    cairo_save(cr);
    cairo_translate(cr, -(window_x as f64), -(window_y as f64));
    scene::render_scene(
        cr,
        state.screen_w,
        state.screen_h,
        &state.system_metrics,
        &state.neural,
        state.t,
    );
    reactor::render_mrflow_holographic_core(
        cr,
        state.screen_w as f64 * 0.5,
        state.screen_h as f64 * 0.5,
        state.t,
        state.neural.amplitude.unwrap_or(0.0),
    );

    // The separate HUD owns terminal overlays.
    if state.spectrum.iter().any(|&band| band > 0.015) {
        render_bottom_spectrum(cr, state);
    }
    render_voice_subtitle(cr, state);
    cairo_restore(cr);

    0
}

static mut LAST_TICK: Option<Instant> = None;

unsafe extern "C" fn on_animation_tick(user_data: *mut c_void) -> c_int {
    if !RUNNING.load(Ordering::SeqCst) || GLOBAL_STATE.is_null() {
        return 0;
    }
    let state = &mut *GLOBAL_STATE;

    let now = Instant::now();
    let dt = if let Some(last) = LAST_TICK {
        now.duration_since(last).as_secs_f64()
    } else {
        0.050
    };
    LAST_TICK = Some(now);

    state.t += dt;
    state.delta_t = dt;

    // Poll IPC telemetry (/dev/shm)
    state.poll_ipc();

    // Redraw window
    if !user_data.is_null() {
        gtk_widget_queue_draw(user_data);
    }

    g_timeout_add(
        state.frame_interval_ms(),
        Some(on_animation_tick),
        user_data,
    );
    0
}

fn main() {
    println!("👑 FLOWORK OS — SOVEREIGN DESKTOP LIVING MOTION ENGINE (PURE RUST)");
    println!("floworkos.com - Contributor: floworkos@gmail.com");

    let _args: Vec<String> = env::args().collect();

    unsafe {
        gtk_init(ptr::null_mut(), ptr::null_mut());

        let screen = gdk_screen_get_default();
        if screen.is_null() {
            eprintln!("❌ Error: Failed to acquire GDK default screen.");
            return;
        }

        let sw = gdk_screen_get_width(screen);
        let sh = gdk_screen_get_height(screen);
        println!("🖥️ Screen Resolution Detected: {}x{}", sw, sh);

        let telemetry_receiver = telemetry::start_sampler();
        let state = Box::new(EngineState::new(sw, sh, telemetry_receiver));
        GLOBAL_STATE = Box::into_raw(state);

        let window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
        MAIN_WINDOW = window;

        let title_c = CString::new("Flowork Living Motion Ambient Engine").unwrap();
        gtk_window_set_title(window, title_c.as_ptr());
        gtk_window_set_default_size(window, sw, sh);
        gtk_window_set_decorated(window, 0);
        gtk_widget_set_app_paintable(window, 1);
        gtk_window_set_skip_taskbar_hint(window, 1);
        gtk_window_set_skip_pager_hint(window, 1);
        gtk_window_set_accept_focus(window, 0);
        gtk_window_set_keep_below(window, 1);
        gtk_window_set_type_hint(window, GDK_WINDOW_TYPE_HINT_DESKTOP);
        gtk_window_stick(window);

        // RGBA visual for crystal transparency
        let visual = gdk_screen_get_rgba_visual(screen);
        if !visual.is_null() {
            gtk_widget_set_visual(window, visual);
        }

        // Draw signal
        let draw_signal = CString::new("draw").unwrap();
        g_signal_connect_data(
            window,
            draw_signal.as_ptr(),
            Some(std::mem::transmute(on_draw as *const ())),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        );

        // Start at the idle refresh rate; activity raises it automatically.
        g_timeout_add(200, Some(on_animation_tick), window);

        gtk_widget_show_all(window);
        println!("✨ Flowork Living Motion Engine running in pure Rust.");

        gtk_main();
    }
}
