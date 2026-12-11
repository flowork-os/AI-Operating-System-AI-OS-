#![allow(non_camel_case_types)]

mod desktop_scene;
mod ffi;
mod network_status;
mod tengah_scene;

use ffi::*;
use network_status::NetworkMetrics;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::OnceLock;

struct DesktopState {
    screen_w: i32,
    screen_h: i32,
    metrics: NetworkMetrics,
    network_receiver: Receiver<NetworkMetrics>,
    hovered_tengah_layer: Option<usize>,
    input_region_initialized: bool,
    network_disconnected_reported: bool,
}

static mut GLOBAL_STATE: *mut DesktopState = ptr::null_mut();
static NATIVE_WAYLAND: AtomicBool = AtomicBool::new(false);
static INPUT_REGION_ERROR_REPORTED: OnceLock<()> = OnceLock::new();

fn report_input_region_error(message: &'static str) {
    let _ = INPUT_REGION_ERROR_REPORTED.get_or_init(|| eprintln!("{message}"));
}

fn pointer_event_coordinates(x: f64, y: f64, x_root: f64, y_root: f64) -> (f64, f64) {
    if NATIVE_WAYLAND.load(Ordering::SeqCst) {
        (x, y)
    } else {
        (x_root, y_root)
    }
}

unsafe extern "C" fn on_draw(widget: *mut c_void, cr: *mut c_void, _data: *mut c_void) -> c_int {
    if GLOBAL_STATE.is_null() {
        return 0;
    }
    let state = &*GLOBAL_STATE;
    cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
    cairo_paint(cr);
    cairo_set_operator(cr, CAIRO_OPERATOR_OVER);

    let mut window_x = 0;
    let mut window_y = 0;
    gtk_window_get_position(widget, &mut window_x, &mut window_y);
    cairo_save(cr);
    cairo_translate(cr, -(window_x as f64), -(window_y as f64));
    desktop_scene::render_scene(
        cr,
        state.screen_w,
        state.screen_h,
        &state.metrics,
        state.hovered_tengah_layer,
    );
    cairo_restore(cr);
    0
}

unsafe extern "C" fn on_pointer_motion(
    widget: *mut c_void,
    event: *mut GdkEventMotion,
    _data: *mut c_void,
) -> c_int {
    if event.is_null() || GLOBAL_STATE.is_null() {
        return 0;
    }
    let event = *event;
    let (x, y) = pointer_event_coordinates(event.x, event.y, event.x_root, event.y_root);
    let state = &mut *GLOBAL_STATE;
    let hovered = tengah_scene::hover_target(x, y, state.screen_w, state.screen_h);
    if state.hovered_tengah_layer != hovered {
        state.hovered_tengah_layer = hovered;
        gtk_widget_queue_draw(widget);
    }
    1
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
    if state.hovered_tengah_layer.take().is_some() {
        gtk_widget_queue_draw(widget);
    }
    1
}

unsafe fn configure_desktop_overlay_input_region(
    widget: *mut c_void,
    screen_w: i32,
    screen_h: i32,
) -> bool {
    let gdk_window = gtk_widget_get_window(widget);
    let display = gdk_display_get_default();
    if gdk_window.is_null() || display.is_null() {
        report_input_region_error(
            "Cannot configure desktop interaction region: desktop window is unavailable.",
        );
        return false;
    }

    let native_wayland = NATIVE_WAYLAND.load(Ordering::SeqCst);
    let mut window_x = 0;
    let mut window_y = 0;
    if !native_wayland && gdk_window_get_origin(gdk_window, &mut window_x, &mut window_y) == 0 {
        report_input_region_error(
            "Cannot configure desktop interaction region: window origin is unavailable.",
        );
        return false;
    }

    let viewport = desktop_scene::viewport_transform(screen_w, screen_h);
    let to_i16 = |value: f64| value.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16;
    let to_u16 = |value: f64| value.ceil().clamp(1.0, u16::MAX as f64) as u16;
    let rectangles = tengah_scene::input_rectangles()
        .into_iter()
        .map(|(x, y, width, height)| XRectangle {
            x: to_i16(viewport.offset_x + x as f64 * viewport.scale - window_x as f64),
            y: to_i16(viewport.offset_y + y as f64 * viewport.scale - window_y as f64),
            width: to_u16(width as f64 * viewport.scale),
            height: to_u16(height as f64 * viewport.scale),
        })
        .collect::<Vec<_>>();

    if native_wayland {
        let region = cairo_region_create();
        if region.is_null() {
            report_input_region_error(
                "Cannot configure desktop interaction region: Cairo region is unavailable.",
            );
            return false;
        }
        for rectangle in &rectangles {
            let rectangle = cairo_rectangle_int_t {
                x: rectangle.x as c_int,
                y: rectangle.y as c_int,
                width: rectangle.width as c_int,
                height: rectangle.height as c_int,
            };
            if cairo_region_union_rectangle(region, &rectangle) != 0 {
                cairo_region_destroy(region);
                report_input_region_error(
                    "Cannot configure desktop interaction region: Cairo rejected a region.",
                );
                return false;
            }
        }
        gdk_window_input_shape_combine_region(gdk_window, region, 0, 0);
        cairo_region_destroy(region);
        return true;
    }

    if rectangles.len() > c_int::MAX as usize {
        report_input_region_error(
            "Cannot configure desktop interaction region: too many artwork regions.",
        );
        return false;
    }
    let xdisplay = gdk_x11_display_get_xdisplay(display);
    if xdisplay.is_null() {
        report_input_region_error(
            "Cannot configure desktop interaction region: X11 display is unavailable.",
        );
        return false;
    }
    let xid = gdk_x11_window_get_xid(gdk_window);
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
    true
}

unsafe extern "C" fn on_refresh(user_data: *mut c_void) -> c_int {
    if GLOBAL_STATE.is_null() {
        return 0;
    }
    let state = &mut *GLOBAL_STATE;
    if !state.input_region_initialized && !user_data.is_null() {
        state.input_region_initialized =
            configure_desktop_overlay_input_region(user_data, state.screen_w, state.screen_h);
    }

    let mut changed = false;
    loop {
        match state.network_receiver.try_recv() {
            Ok(metrics) => {
                state.metrics = metrics;
                changed = true;
            }
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                if !state.network_disconnected_reported {
                    eprintln!("Desktop network sampler disconnected.");
                    state.network_disconnected_reported = true;
                }
                break;
            }
        }
    }
    if changed && !user_data.is_null() {
        gtk_widget_queue_draw(user_data);
    }
    1
}

unsafe fn configure_wayland_layer_shell(window: *mut c_void) -> Result<(), String> {
    const LAYER_BOTTOM: c_int = 1;
    const EDGE_LEFT: c_int = 0;
    const EDGE_RIGHT: c_int = 1;
    const EDGE_TOP: c_int = 2;
    const EDGE_BOTTOM: c_int = 3;

    let library_name = CString::new("libgtk-layer-shell.so.0").expect("library name is valid");
    let library = libc::dlopen(library_name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
    if library.is_null() {
        let error = libc::dlerror();
        let detail = if error.is_null() {
            "unknown loader error".to_owned()
        } else {
            CStr::from_ptr(error).to_string_lossy().into_owned()
        };
        return Err(format!("GTK layer-shell could not be loaded: {detail}"));
    }

    macro_rules! layer_shell_symbol {
        ($name:literal, $kind:ty) => {{
            let name = CString::new($name).expect("symbol name is valid");
            let symbol = libc::dlsym(library, name.as_ptr());
            if symbol.is_null() {
                return Err(format!("GTK layer-shell symbol {} is unavailable", $name));
            }
            std::mem::transmute::<*mut c_void, $kind>(symbol)
        }};
    }

    type IsSupported = unsafe extern "C" fn() -> c_int;
    type InitForWindow = unsafe extern "C" fn(*mut c_void);
    type SetLayer = unsafe extern "C" fn(*mut c_void, c_int);
    type SetAnchor = unsafe extern "C" fn(*mut c_void, c_int, c_int);
    type SetKeyboardInteractivity = unsafe extern "C" fn(*mut c_void, c_int);
    type SetExclusiveZone = unsafe extern "C" fn(*mut c_void, c_int);
    type SetNamespace = unsafe extern "C" fn(*mut c_void, *const c_char);

    let is_supported: IsSupported = layer_shell_symbol!("gtk_layer_is_supported", IsSupported);
    if is_supported() == 0 {
        return Err("the compositor does not support GTK layer-shell".to_owned());
    }
    let init_for_window: InitForWindow =
        layer_shell_symbol!("gtk_layer_init_for_window", InitForWindow);
    let set_layer: SetLayer = layer_shell_symbol!("gtk_layer_set_layer", SetLayer);
    let set_anchor: SetAnchor = layer_shell_symbol!("gtk_layer_set_anchor", SetAnchor);
    let set_keyboard_interactivity: SetKeyboardInteractivity = layer_shell_symbol!(
        "gtk_layer_set_keyboard_interactivity",
        SetKeyboardInteractivity
    );
    let set_exclusive_zone: SetExclusiveZone =
        layer_shell_symbol!("gtk_layer_set_exclusive_zone", SetExclusiveZone);
    let set_namespace: SetNamespace = layer_shell_symbol!("gtk_layer_set_namespace", SetNamespace);

    init_for_window(window);
    set_layer(window, LAYER_BOTTOM);
    for edge in [EDGE_LEFT, EDGE_RIGHT, EDGE_TOP, EDGE_BOTTOM] {
        set_anchor(window, edge, 1);
    }
    set_keyboard_interactivity(window, 0);
    set_exclusive_zone(window, 0);
    let namespace = CString::new("flowork-desktop").expect("layer namespace is valid");
    set_namespace(window, namespace.as_ptr());
    Ok(())
}

fn main() {
    println!("Flowork Niri desktop layer (Rust)");

    unsafe {
        gtk_init(ptr::null_mut(), ptr::null_mut());
        let display = gdk_display_get_default();
        if display.is_null() {
            eprintln!("Unable to acquire the GDK display.");
            return;
        }
        let display_name = gdk_display_get_name(display);
        if display_name.is_null() {
            eprintln!("GDK display name is unavailable.");
            return;
        }
        let native_wayland = CStr::from_ptr(display_name)
            .to_bytes()
            .starts_with(b"wayland");
        NATIVE_WAYLAND.store(native_wayland, Ordering::SeqCst);

        let screen = gdk_screen_get_default();
        if screen.is_null() {
            eprintln!("Unable to acquire the default GDK screen.");
            return;
        }
        let screen_w = gdk_screen_get_width(screen);
        let screen_h = gdk_screen_get_height(screen);
        let state = Box::new(DesktopState {
            screen_w,
            screen_h,
            metrics: NetworkMetrics::default(),
            network_receiver: network_status::start_local_sampler(),
            hovered_tengah_layer: None,
            input_region_initialized: false,
            network_disconnected_reported: false,
        });
        GLOBAL_STATE = Box::into_raw(state);

        let window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
        if native_wayland {
            if let Err(error) = configure_wayland_layer_shell(window) {
                eprintln!("Unable to place desktop layer on Niri: {error}");
                return;
            }
        }
        let title = CString::new("Flowork Niri Desktop").expect("window title is valid");
        gtk_window_set_title(window, title.as_ptr());
        gtk_window_set_default_size(window, screen_w, screen_h);
        gtk_window_set_decorated(window, 0);
        gtk_widget_set_app_paintable(window, 1);
        gtk_window_set_skip_taskbar_hint(window, 1);
        gtk_window_set_skip_pager_hint(window, 1);
        gtk_window_set_accept_focus(window, 0);
        if !native_wayland {
            gtk_window_set_keep_below(window, 1);
            gtk_window_set_type_hint(window, GDK_WINDOW_TYPE_HINT_DESKTOP);
            gtk_window_stick(window);
        }

        let visual = gdk_screen_get_rgba_visual(screen);
        if !visual.is_null() {
            gtk_widget_set_visual(window, visual);
        }

        let draw_signal = CString::new("draw").expect("signal name is valid");
        g_signal_connect_data(
            window,
            draw_signal.as_ptr(),
            Some(std::mem::transmute(on_draw as *const ())),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        );
        gtk_widget_add_events(window, GDK_POINTER_MOTION_MASK | GDK_LEAVE_NOTIFY_MASK);
        let motion_signal = CString::new("motion-notify-event").expect("signal name is valid");
        g_signal_connect_data(
            window,
            motion_signal.as_ptr(),
            Some(std::mem::transmute(on_pointer_motion as *const ())),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        );
        let leave_signal = CString::new("leave-notify-event").expect("signal name is valid");
        g_signal_connect_data(
            window,
            leave_signal.as_ptr(),
            Some(std::mem::transmute(on_pointer_leave as *const ())),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        );

        gtk_widget_show_all(window);
        if let Some(state) = GLOBAL_STATE.as_mut() {
            state.input_region_initialized =
                configure_desktop_overlay_input_region(window, screen_w, screen_h);
        }
        g_timeout_add(1000, Some(on_refresh), window);
        gtk_main();
    }
}
