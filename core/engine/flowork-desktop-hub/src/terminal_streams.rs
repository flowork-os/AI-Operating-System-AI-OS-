// 👑 FLOWORK OS — SOVEREIGN DESKTOP ENGINE (FLOWORKOS.COM)
// Contributor: floworkos@gmail.com
use crate::ffi::*;
use std::ffi::{c_void, CString};

pub struct TerminalLine {
    pub is_dim: bool,
    pub text: &'static str,
    pub y_offset: f64,
}

pub const LEFT_STREAM_LINES: &[TerminalLine] = &[
    TerminalLine {
        is_dim: false,
        text: "MR.FLOW // SOVEREIGN ENGINE",
        y_offset: 20.0,
    },
    TerminalLine {
        is_dim: true,
        text: "INIT_RING: DRM_KMS DIRECT OK",
        y_offset: 45.0,
    },
    TerminalLine {
        is_dim: false,
        text: "UINPUT_CORE: SYNTHETIC HID READY",
        y_offset: 70.0,
    },
    TerminalLine {
        is_dim: true,
        text: "LANDLOCK_LSM: ACTIVE RESTRICTED",
        y_offset: 95.0,
    },
    TerminalLine {
        is_dim: false,
        text: "EUST_KERNEL: MEMORY_SAFE_RUST",
        y_offset: 120.0,
    },
    TerminalLine {
        is_dim: true,
        text: "CGROUP_V2: SYSTEMD ROOT GUARD",
        y_offset: 145.0,
    },
    TerminalLine {
        is_dim: false,
        text: "FLOW_FS: TEMPORAL SNAPSHOT OK",
        y_offset: 170.0,
    },
    TerminalLine {
        is_dim: true,
        text: "FPS_LIMIT: 60Hz RUNTIME FLUID",
        y_offset: 195.0,
    },
    TerminalLine {
        is_dim: false,
        text: "DMA_BUFFER: 0ms SHM RING OK",
        y_offset: 220.0,
    },
    TerminalLine {
        is_dim: true,
        text: "SENTINEL: AUDIT LOG VALIDATED",
        y_offset: 245.0,
    },
    TerminalLine {
        is_dim: false,
        text: "NITRO_PURGE: RESIDUE PURIFIED",
        y_offset: 270.0,
    },
    TerminalLine {
        is_dim: true,
        text: "CPU_STALL_PSI: 0.00% CLEAN",
        y_offset: 295.0,
    },
    TerminalLine {
        is_dim: false,
        text: "IPC_BRIDGE: SHM NEURAL PUMP",
        y_offset: 320.0,
    },
    TerminalLine {
        is_dim: true,
        text: "SOVEREIGN STATUS: OPERATIONAL",
        y_offset: 345.0,
    },
];

pub const RIGHT_STREAM_LINES: &[TerminalLine] = &[
    TerminalLine {
        is_dim: false,
        text: "NET_MATRIX // PACKET_TRACE",
        y_offset: 20.0,
    },
    TerminalLine {
        is_dim: true,
        text: "SOCKET: UNIX://DEV/SHM/FLOW",
        y_offset: 45.0,
    },
    TerminalLine {
        is_dim: false,
        text: "CONDUIT: STREAM TX/RX LINK",
        y_offset: 70.0,
    },
    TerminalLine {
        is_dim: true,
        text: "CIPHER: ED25519 ATTESTATION",
        y_offset: 95.0,
    },
    TerminalLine {
        is_dim: false,
        text: "FLOWORKOS.COM: DISTRO CLOUD",
        y_offset: 120.0,
    },
    TerminalLine {
        is_dim: true,
        text: "NODE_ORBIT: 8 ENGINES LOADED",
        y_offset: 145.0,
    },
    TerminalLine {
        is_dim: false,
        text: "DSP_LUFS: -14 EBU R128 SYNC",
        y_offset: 170.0,
    },
    TerminalLine {
        is_dim: true,
        text: "STEM_SPLIT: DEMUCS MATRIX ON",
        y_offset: 195.0,
    },
    TerminalLine {
        is_dim: false,
        text: "TAROT_ORACLE: QUANTUM FLUX",
        y_offset: 220.0,
    },
    TerminalLine {
        is_dim: true,
        text: "ROLLBACK_GUI: CHECKPOINT V2",
        y_offset: 245.0,
    },
    TerminalLine {
        is_dim: false,
        text: "APP_MANAGER: SANDBOX ENFORCE",
        y_offset: 270.0,
    },
    TerminalLine {
        is_dim: true,
        text: "CHRONO_GUARD: SHUTDOWN ARMED",
        y_offset: 295.0,
    },
    TerminalLine {
        is_dim: false,
        text: "DAEMON_SUPERVISOR: ACTIVE OK",
        y_offset: 320.0,
    },
    TerminalLine {
        is_dim: true,
        text: "TELEMETRY_LINK: 100% VERIFIED",
        y_offset: 345.0,
    },
];

pub unsafe fn render_ambient_terminal_streams(cr: *mut c_void, t: f64) {
    let font_mono = CString::new("monospace").unwrap();
    cairo_select_font_face(
        cr,
        font_mono.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        CAIRO_FONT_WEIGHT_NORMAL,
    );
    cairo_set_font_size(cr, 11.0);

    // Left Terminal: (115, 295, 330, 410)
    cairo_save(cr);
    cairo_rectangle(cr, 115.0, 295.0, 330.0, 410.0);
    cairo_clip(cr);

    let scroll_y_left = (t * 85.0) % 360.0;
    for line in LEFT_STREAM_LINES {
        let draw_y = 315.0 + line.y_offset - scroll_y_left;
        if draw_y >= 285.0 && draw_y <= 720.0 {
            if line.is_dim {
                cairo_set_source_rgba(cr, 0.10, 0.54, 0.60, 0.65);
            } else {
                cairo_set_source_rgba(cr, 0.22, 0.95, 0.82, 0.90);
            }
            cairo_move_to(cr, 125.0, draw_y);
            let c_txt = CString::new(line.text).unwrap();
            cairo_show_text(cr, c_txt.as_ptr());
        }
    }
    cairo_restore(cr);

    // Right Terminal: (1475, 295, 330, 410)
    cairo_save(cr);
    cairo_rectangle(cr, 1475.0, 295.0, 330.0, 410.0);
    cairo_clip(cr);

    let scroll_y_right = (t * 70.0) % 360.0;
    for line in RIGHT_STREAM_LINES {
        let draw_y = 315.0 + line.y_offset - scroll_y_right;
        if draw_y >= 285.0 && draw_y <= 720.0 {
            if line.is_dim {
                cairo_set_source_rgba(cr, 0.10, 0.54, 0.60, 0.65);
            } else {
                cairo_set_source_rgba(cr, 0.22, 0.95, 0.82, 0.90);
            }
            cairo_move_to(cr, 1485.0, draw_y);
            let c_txt = CString::new(line.text).unwrap();
            cairo_show_text(cr, c_txt.as_ptr());
        }
    }
    cairo_restore(cr);
}
