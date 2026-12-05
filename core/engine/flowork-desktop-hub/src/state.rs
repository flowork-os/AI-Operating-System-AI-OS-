// 👑 FLOWORK OS — SOVEREIGN DESKTOP ENGINE (FLOWORKOS.COM)
// Contributor: floworkos@gmail.com
use crate::github_trending::TrendingRepository;
use crate::telemetry::SystemMetrics;
use serde::Deserialize;
use std::fs;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const NEURAL_STATE_MAX_AGE_SECONDS: f64 = 120.0;
pub const IDLE_REDRAW_INTERVAL: Duration = Duration::from_secs(2);
const LOW_END_MEMORY_THRESHOLD_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const LOW_END_MAX_CPU_THREADS: usize = 4;

pub fn idle_redraw_due(last_redraw: Option<Instant>, now: Instant) -> bool {
    match last_redraw {
        Some(last_redraw) => now.duration_since(last_redraw) >= IDLE_REDRAW_INTERVAL,
        None => true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PerformanceProfile {
    Standard,
    LowEnd,
}

impl PerformanceProfile {
    fn detect() -> Self {
        let cpu_threads = std::thread::available_parallelism().map_or(1, usize::from);
        let total_memory_bytes = crate::telemetry::total_memory_bytes();
        Self::for_hardware(cpu_threads, total_memory_bytes)
    }

    fn for_hardware(cpu_threads: usize, total_memory_bytes: Option<u64>) -> Self {
        if cpu_threads <= LOW_END_MAX_CPU_THREADS
            || total_memory_bytes.is_some_and(|bytes| bytes <= LOW_END_MEMORY_THRESHOLD_BYTES)
        {
            Self::LowEnd
        } else {
            Self::Standard
        }
    }

    fn active_tick_interval_ms(self) -> u32 {
        match self {
            Self::Standard => 100,
            Self::LowEnd => 200,
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct AgentActivity {
    pub tool_name: Option<String>,
    pub action: Option<String>,
    pub morphology: Option<String>,
    pub status: Option<String>,
    pub timestamp: Option<f64>,
    pub command: Option<String>,
    pub logs: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NeuralState {
    pub state: Option<String>,
    pub tool_name: Option<String>,
    pub action: Option<String>,
    pub reason: Option<String>,
    pub morphology: Option<String>,
    pub amplitude: Option<f64>,
    pub status: Option<String>,
    pub timestamp: Option<f64>,
    pub command: Option<String>,
    pub args: Option<serde_json::Value>,
    pub logs: Option<Vec<String>>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub agent_activity: Option<AgentActivity>,
    #[serde(skip)]
    pub payload_bytes: Option<usize>,
}

impl Default for NeuralState {
    fn default() -> Self {
        Self {
            state: Some("idle".into()),
            tool_name: None,
            action: None,
            reason: None,
            morphology: None,
            amplitude: Some(0.0),
            status: Some("ready".into()),
            timestamp: None,
            command: None,
            args: None,
            logs: None,
            exit_code: None,
            duration_ms: None,
            agent_activity: None,
            payload_bytes: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AudioSpectrum {
    pub bands: Option<Vec<f64>>,
    pub rms: Option<f64>,
    pub peak: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct ThemePalette {
    pub name: String,
    pub primary: (f64, f64, f64),
    pub secondary: (f64, f64, f64),
    pub accent: (f64, f64, f64),
    pub core_glow: (f64, f64, f64),
    pub bg_top: (f64, f64, f64),
    pub bg_bottom: (f64, f64, f64),
}

impl ThemePalette {
    pub fn oceanic() -> Self {
        Self {
            name: "oceanic-core".into(),
            primary: (0.00, 1.00, 0.83), // Electric oceanic cyan (#00ffd5)
            secondary: (0.00, 0.55, 1.00), // Deep royal cyan/blue (#008cff)
            accent: (0.35, 1.00, 0.95),  // Hyper-bright cyan highlight
            core_glow: (0.00, 0.90, 1.00), // Core inner reactor glow
            bg_top: (0.016, 0.024, 0.043), // Deep midnight obsidian top
            bg_bottom: (0.008, 0.012, 0.024), // Obsidian bottom
        }
    }
}

pub struct EngineState {
    pub screen_w: i32,
    pub screen_h: i32,
    pub cx: f64,
    pub cy: f64,
    pub t: f64,
    pub delta_t: f64,
    pub neural: NeuralState,
    pub system_metrics: SystemMetrics,
    telemetry_receiver: Receiver<SystemMetrics>,
    telemetry_disconnected: bool,
    pub github_trending: Vec<TrendingRepository>,
    pub github_trending_error: Option<String>,
    pub github_trending_updated_at: Option<SystemTime>,
    github_trending_receiver: Receiver<Result<Vec<TrendingRepository>, String>>,
    github_trending_disconnected: bool,
    pub hovered_github_repo: Option<usize>,
    pub github_click_feedback: Option<(usize, Instant)>,
    pub spectrum: Vec<f64>,
    pub subtitle_text: String,
    pub subtitle_alpha: f64,
    pub theme: ThemePalette,
    pub is_idle: bool,
    performance_profile: PerformanceProfile,
    pub r_orbit: f64,
    pub target_r_orbit: f64,
    pub spin_angle: f64,
    pub spin_velocity: f64,
    pub active_hover_node: Option<usize>,
    pub wallpaper_surface: *mut std::ffi::c_void,
    pub wallpaper_w: i32,
    pub wallpaper_h: i32,
}

impl EngineState {
    pub fn tick_interval_ms(&self) -> u32 {
        if self.is_idle {
            200
        } else {
            self.performance_profile.active_tick_interval_ms()
        }
    }

    pub fn new(
        w: i32,
        h: i32,
        telemetry_receiver: Receiver<SystemMetrics>,
        github_trending_receiver: Receiver<Result<Vec<TrendingRepository>, String>>,
    ) -> Self {
        let mut wp_surf = std::ptr::null_mut();
        let mut wp_w = 1920;
        let mut wp_h = 1080;

        let path_str = "/opt/floworkos/theme/flowork-quantum-wallpaper.png";
        if std::path::Path::new(path_str).exists() {
            if let Ok(c_path) = std::ffi::CString::new(path_str) {
                let surf =
                    unsafe { crate::ffi::cairo_image_surface_create_from_png(c_path.as_ptr()) };
                if !surf.is_null() {
                    wp_w = unsafe { crate::ffi::cairo_image_surface_get_width(surf) };
                    wp_h = unsafe { crate::ffi::cairo_image_surface_get_height(surf) };
                    wp_surf = surf;
                }
            }
        }

        Self {
            screen_w: w,
            screen_h: h,
            cx: w as f64 * 0.5,
            cy: h as f64 * 0.5,
            t: 0.0,
            delta_t: 0.016,
            neural: NeuralState::default(),
            system_metrics: SystemMetrics::default(),
            telemetry_receiver,
            telemetry_disconnected: false,
            github_trending: Vec::new(),
            github_trending_error: None,
            github_trending_updated_at: None,
            github_trending_receiver,
            github_trending_disconnected: false,
            hovered_github_repo: None,
            github_click_feedback: None,
            spectrum: vec![0.0; 24],
            subtitle_text: String::new(),
            subtitle_alpha: 0.0,
            theme: ThemePalette::oceanic(),
            is_idle: true,
            performance_profile: PerformanceProfile::detect(),
            r_orbit: 170.0,
            target_r_orbit: 170.0,
            spin_angle: 0.0,
            spin_velocity: 0.0,
            active_hover_node: None,
            wallpaper_surface: wp_surf,
            wallpaper_w: wp_w,
            wallpaper_h: wp_h,
        }
    }

    pub fn poll_ipc(&mut self) {
        loop {
            match self.github_trending_receiver.try_recv() {
                Ok(Ok(repositories)) => {
                    self.github_trending = repositories;
                    self.github_trending_updated_at = Some(SystemTime::now());
                    self.github_trending_error = None;
                }
                Ok(Err(error)) => self.github_trending_error = Some(error),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if !self.github_trending_disconnected {
                        eprintln!("GitHub Trending feed worker disconnected.");
                        self.github_trending_disconnected = true;
                    }
                    break;
                }
            }
        }

        loop {
            match self.telemetry_receiver.try_recv() {
                Ok(metrics) => self.system_metrics = metrics,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if !self.telemetry_disconnected {
                        eprintln!("System telemetry sampler disconnected.");
                        self.telemetry_disconnected = true;
                    }
                    break;
                }
            }
        }

        // 1. Poll /dev/shm/flowork-neural-state.json
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(f64::INFINITY, |duration| duration.as_secs_f64());
        if let Ok(data) = fs::read_to_string("/dev/shm/flowork-neural-state.json") {
            if let Ok(mut state) = serde_json::from_str::<NeuralState>(&data) {
                state.payload_bytes = Some(data.len());
                if neural_state_is_fresh(state.timestamp, now) {
                    if let Some(ref r) = state.reason {
                        if !r.is_empty() && r != &self.subtitle_text {
                            self.subtitle_text = r.clone();
                            self.subtitle_alpha = 1.0;
                        }
                    }
                    self.neural = state;
                } else {
                    self.neural = expire_neural_state(state);
                }
            }
        }

        // 2. Poll /dev/shm/flowork-audio-spectrum.json
        if let Ok(data) = fs::read_to_string("/dev/shm/flowork-audio-spectrum.json") {
            if let Ok(spec) = serde_json::from_str::<AudioSpectrum>(&data) {
                if let Some(bands) = spec.bands {
                    for (i, &b) in bands.iter().take(24).enumerate() {
                        if i < self.spectrum.len() {
                            // Smooth easing
                            self.spectrum[i] = self.spectrum[i] * 0.7 + b * 0.3;
                        }
                    }
                }
            }
        }

        // 3. Subtitle fade out
        if self.subtitle_alpha > 0.0 {
            self.subtitle_alpha = (self.subtitle_alpha - 0.008).max(0.0);
        }

        self.refresh_animation_activity(Instant::now());
    }

    fn refresh_animation_activity(&mut self, now: Instant) {
        self.github_click_feedback = self
            .github_click_feedback
            .filter(|(_, deadline)| now < *deadline);

        let has_activity = neural_state_is_active(&self.neural)
            || self.subtitle_alpha > 0.05
            || self.spectrum.iter().any(|&v| v > 0.08)
            || self.active_hover_node.is_some()
            || self.hovered_github_repo.is_some()
            || self.github_click_feedback.is_some();
        self.is_idle = !has_activity;

        // 5. Orbital physics decay
        self.r_orbit += (self.target_r_orbit - self.r_orbit) * 0.12;
        self.spin_angle += self.spin_velocity;
        self.spin_velocity *= 0.94;
        if self.spin_velocity.abs() < 0.0001 {
            self.spin_velocity = 0.0;
        }
    }
}

fn expire_neural_state(state: NeuralState) -> NeuralState {
    NeuralState {
        agent_activity: state.agent_activity,
        timestamp: state.timestamp,
        payload_bytes: state.payload_bytes,
        ..NeuralState::default()
    }
}

fn neural_state_is_fresh(timestamp: Option<f64>, now: f64) -> bool {
    timestamp.is_some_and(|timestamp| {
        timestamp.is_finite()
            && now.is_finite()
            && timestamp <= now + 5.0
            && now - timestamp <= NEURAL_STATE_MAX_AGE_SECONDS
    })
}

fn neural_state_is_active(neural: &NeuralState) -> bool {
    let state = neural.state.as_deref().unwrap_or("idle");
    state != "idle" && !(state == "tool_use" && neural.status.as_deref() != Some("running"))
}

#[cfg(test)]
mod tests {
    use super::{
        expire_neural_state, idle_redraw_due, neural_state_is_active, neural_state_is_fresh,
        AgentActivity, EngineState, NeuralState, PerformanceProfile, SystemMetrics,
        IDLE_REDRAW_INTERVAL,
    };
    use crate::github_trending::TrendingRepository;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn empty_metrics_receiver() -> mpsc::Receiver<SystemMetrics> {
        let (_, receiver) = mpsc::channel();
        receiver
    }

    fn empty_github_trending_receiver() -> mpsc::Receiver<Result<Vec<TrendingRepository>, String>> {
        let (_, receiver) = mpsc::channel();
        receiver
    }

    #[test]
    fn idle_tick_runs_five_times_per_second() {
        let state = EngineState::new(
            1,
            1,
            empty_metrics_receiver(),
            empty_github_trending_receiver(),
        );
        assert_eq!(state.tick_interval_ms(), 200);
    }

    #[test]
    fn active_tick_runs_ten_times_per_second() {
        let mut state = EngineState::new(
            1,
            1,
            empty_metrics_receiver(),
            empty_github_trending_receiver(),
        );
        state.performance_profile = PerformanceProfile::Standard;
        state.is_idle = false;
        assert_eq!(state.tick_interval_ms(), 100);
    }

    #[test]
    fn low_end_profile_caps_active_refresh_at_five_fps() {
        let mut state = EngineState::new(
            1,
            1,
            empty_metrics_receiver(),
            empty_github_trending_receiver(),
        );
        state.performance_profile = PerformanceProfile::LowEnd;
        state.is_idle = false;
        assert_eq!(state.tick_interval_ms(), 200);
    }

    #[test]
    fn low_end_profile_detects_older_cpus_or_limited_memory() {
        let memory_bytes = 16 * 1024 * 1024 * 1024;
        assert_eq!(
            PerformanceProfile::for_hardware(2, Some(memory_bytes)),
            PerformanceProfile::LowEnd
        );
        assert_eq!(
            PerformanceProfile::for_hardware(8, Some(4 * 1024 * 1024 * 1024)),
            PerformanceProfile::LowEnd
        );
        assert_eq!(
            PerformanceProfile::for_hardware(8, Some(memory_bytes)),
            PerformanceProfile::Standard
        );
    }

    #[test]
    fn idle_redraw_is_throttled_to_two_seconds() {
        let last_redraw = Instant::now();

        assert!(!idle_redraw_due(
            Some(last_redraw),
            last_redraw + IDLE_REDRAW_INTERVAL - Duration::from_millis(1)
        ));
        assert!(idle_redraw_due(
            Some(last_redraw),
            last_redraw + IDLE_REDRAW_INTERVAL
        ));
        assert!(idle_redraw_due(None, last_redraw));
    }

    #[test]
    fn polling_applies_github_trending_results() {
        let (sender, receiver) = mpsc::channel();
        let mut state = EngineState::new(1, 1, empty_metrics_receiver(), receiver);
        let repositories = vec![TrendingRepository {
            full_name: "owner/repo".into(),
            language: Some("Rust".into()),
            stars: 123,
        }];
        sender.send(Ok(repositories.clone())).unwrap();

        state.poll_ipc();

        assert_eq!(state.github_trending, repositories);
        assert!(state.github_trending_updated_at.is_some());
        assert_eq!(state.github_trending_error, None);
    }

    #[test]
    fn github_hover_and_click_feedback_keep_animation_responsive() {
        let mut state = EngineState::new(
            1,
            1,
            empty_metrics_receiver(),
            empty_github_trending_receiver(),
        );
        state.hovered_github_repo = Some(0);
        state.refresh_animation_activity(Instant::now());
        assert_eq!(state.tick_interval_ms(), 100);

        state.hovered_github_repo = None;
        state.github_click_feedback = Some((0, Instant::now() + Duration::from_secs(1)));
        state.refresh_animation_activity(Instant::now());
        assert_eq!(state.tick_interval_ms(), 100);

        state.github_click_feedback = Some((0, Instant::now() - Duration::from_secs(1)));
        state.refresh_animation_activity(Instant::now());
        assert_eq!(state.tick_interval_ms(), 200);
        assert_eq!(state.github_click_feedback, None);
    }

    #[test]
    fn finished_tool_is_not_kept_active() {
        let state = NeuralState {
            state: Some("tool_use".into()),
            status: Some("done".into()),
            ..NeuralState::default()
        };
        assert!(!neural_state_is_active(&state));
    }

    #[test]
    fn stale_neural_state_is_expired() {
        assert!(neural_state_is_fresh(Some(95.0), 100.0));
        assert!(!neural_state_is_fresh(Some(0.0), 121.0));
        assert!(!neural_state_is_fresh(None, 100.0));
    }

    #[test]
    fn expiring_neural_state_keeps_last_tool_preview() {
        let activity = AgentActivity {
            tool_name: Some("view_file".into()),
            action: Some("READ".into()),
            morphology: Some("morph-laser".into()),
            status: Some("done".into()),
            timestamp: Some(1.0),
            command: Some("main.rs".into()),
            logs: Some(vec!["fn main() {}".into()]),
        };
        let expired = expire_neural_state(NeuralState {
            state: Some("tool_use".into()),
            timestamp: Some(1.0),
            agent_activity: Some(activity.clone()),
            payload_bytes: Some(256),
            ..NeuralState::default()
        });

        assert_eq!(expired.state.as_deref(), Some("idle"));
        assert_eq!(expired.agent_activity, Some(activity));
        assert_eq!(expired.timestamp, Some(1.0));
        assert_eq!(expired.payload_bytes, Some(256));
    }
}
