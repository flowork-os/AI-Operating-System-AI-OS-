// 👑 FLOWORK OS — SOVEREIGN DESKTOP ENGINE (FLOWORKOS.COM)
// Contributor: floworkos@gmail.com
#![allow(dead_code)]
#![allow(non_camel_case_types)]

mod ffi;
mod github_trending;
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
use std::process::Command;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static mut GLOBAL_STATE: *mut EngineState = ptr::null_mut();
static mut MAIN_WINDOW: *mut c_void = ptr::null_mut();
static mut LAST_REPO_INPUT_COUNT: Option<usize> = None;
static mut LAST_IDLE_REDRAW: Option<Instant> = None;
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
        &state.github_trending,
        state.github_trending_error.as_deref(),
        state.github_trending_updated_at,
        state.hovered_github_repo,
        state
            .github_click_feedback
            .filter(|(_, deadline)| Instant::now() < *deadline)
            .map(|(index, _)| index),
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

unsafe fn configure_github_input_region(
    widget: *mut c_void,
    repository_count: usize,
    screen_w: i32,
    screen_h: i32,
) {
    let gdk_window = gtk_widget_get_window(widget);
    let display = gdk_display_get_default();
    if gdk_window.is_null() || display.is_null() {
        eprintln!("Cannot configure GitHub Trending clicks: desktop window is unavailable.");
        return;
    }
    let xdisplay = gdk_x11_display_get_xdisplay(display);
    if xdisplay.is_null() {
        eprintln!("Cannot configure GitHub Trending clicks: X11 display is unavailable.");
        return;
    }
    let xid = gdk_x11_window_get_xid(gdk_window);
    let mut window_x = 0;
    let mut window_y = 0;
    gtk_window_get_position(widget, &mut window_x, &mut window_y);
    let mut rectangles =
        scene::github_trending_input_rectangles(screen_w, screen_h, repository_count);
    for rectangle in &mut rectangles {
        rectangle.x = rectangle.x.saturating_sub(window_x as i16);
        rectangle.y = rectangle.y.saturating_sub(window_y as i16);
    }
    XShapeCombineRectangles(
        xdisplay,
        xid,
        SHAPE_INPUT,
        0,
        0,
        rectangles.as_ptr(),
        rectangles.len() as c_int,
        SHAPE_SET,
        UNSORTED,
    );
    XFlush(xdisplay);
}

unsafe extern "C" fn on_button_press(
    widget: *mut c_void,
    event: *mut GdkEventButton,
    _data: *mut c_void,
) -> c_int {
    if event.is_null() || GLOBAL_STATE.is_null() {
        return 0;
    }
    let event = &*event;
    if event.button != 1 {
        return 0;
    }
    let state = &mut *GLOBAL_STATE;
    let mut window_x = 0;
    let mut window_y = 0;
    gtk_window_get_position(widget, &mut window_x, &mut window_y);
    let repo_index = scene::github_trending_repo_at(
        state.screen_w,
        state.screen_h,
        event.x + window_x as f64,
        event.y + window_y as f64,
        state.github_trending.len(),
    );
    let Some(repo_index) = repo_index else {
        return 0;
    };
    let Some(url) = state
        .github_trending
        .get(repo_index)
        .and_then(|repository| repository.github_url())
    else {
        eprintln!("Refusing to open invalid GitHub repository path.");
        return 1;
    };
    state.github_click_feedback = Some((repo_index, Instant::now() + Duration::from_millis(650)));
    gtk_widget_queue_draw(widget);
    if let Err(error) = Command::new("xdg-open").arg(url).spawn() {
        eprintln!("Failed to open GitHub repository: {error}");
    }
    1
}

unsafe extern "C" fn on_pointer_motion(
    widget: *mut c_void,
    event: *mut GdkEventMotion,
    _data: *mut c_void,
) -> c_int {
    if event.is_null() || GLOBAL_STATE.is_null() {
        return 0;
    }
    let event = &*event;
    let mut window_x = 0;
    let mut window_y = 0;
    gtk_window_get_position(widget, &mut window_x, &mut window_y);
    let state = &mut *GLOBAL_STATE;
    let hovered_repo = scene::github_trending_repo_at(
        state.screen_w,
        state.screen_h,
        event.x + window_x as f64,
        event.y + window_y as f64,
        state.github_trending.len(),
    );
    if state.hovered_github_repo != hovered_repo {
        state.hovered_github_repo = hovered_repo;
        gtk_widget_queue_draw(widget);
    }
    0
}

unsafe extern "C" fn on_pointer_leave(
    widget: *mut c_void,
    _event: *mut c_void,
    _data: *mut c_void,
) -> c_int {
    if GLOBAL_STATE.is_null() {
        return 0;
    }
    let state = &mut *GLOBAL_STATE;
    if state.hovered_github_repo.take().is_some() {
        gtk_widget_queue_draw(widget);
    }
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

    // Poll IPC telemetry (/dev/shm)
    state.poll_ipc();
    if state.is_idle {
        state.delta_t = 0.0;
    } else {
        state.t += dt;
        state.delta_t = dt;
    }

    let repo_count = state.github_trending.len().min(5);
    if LAST_REPO_INPUT_COUNT != Some(repo_count) {
        configure_github_input_region(user_data, repo_count, state.screen_w, state.screen_h);
        LAST_REPO_INPUT_COUNT = Some(repo_count);
    }

    let should_redraw = if state.is_idle {
        if idle_redraw_due(LAST_IDLE_REDRAW, now) {
            LAST_IDLE_REDRAW = Some(now);
            true
        } else {
            false
        }
    } else {
        LAST_IDLE_REDRAW = None;
        true
    };

    if should_redraw && !user_data.is_null() {
        gtk_widget_queue_draw(user_data);
    }

    g_timeout_add(
        state.tick_interval_ms(),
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
        let github_trending_receiver = github_trending::start_fetcher();
        let state = Box::new(EngineState::new(
            sw,
            sh,
            telemetry_receiver,
            github_trending_receiver,
        ));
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

        gtk_widget_add_events(
            window,
            GDK_BUTTON_PRESS_MASK | GDK_POINTER_MOTION_MASK | GDK_LEAVE_NOTIFY_MASK,
        );
        let click_signal = CString::new("button-press-event").unwrap();
        g_signal_connect_data(
            window,
            click_signal.as_ptr(),
            Some(std::mem::transmute(on_button_press as *const ())),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        );
        let motion_signal = CString::new("motion-notify-event").unwrap();
        g_signal_connect_data(
            window,
            motion_signal.as_ptr(),
            Some(std::mem::transmute(on_pointer_motion as *const ())),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        );
        let leave_signal = CString::new("leave-notify-event").unwrap();
        g_signal_connect_data(
            window,
            leave_signal.as_ptr(),
            Some(std::mem::transmute(on_pointer_leave as *const ())),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        );

        // Start at the idle refresh rate; activity raises it automatically.
        g_timeout_add(200, Some(on_animation_tick), window);

        gtk_widget_show_all(window);
        configure_github_input_region(window, 0, sw, sh);
        LAST_REPO_INPUT_COUNT = Some(0);
        println!("✨ Flowork Living Motion Engine running in pure Rust.");

        gtk_main();
    }
}
