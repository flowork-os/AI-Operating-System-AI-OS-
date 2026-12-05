use serde::Deserialize;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const HISTORY_LEN: usize = 8;
const TOP_PROCESS_COUNT: usize = 5;
const CRYPTO_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const MAX_CRYPTO_RESPONSE_BYTES: u64 = 256 * 1024;
const COINPAPRIKA_TICKERS_URL: &str =
    "https://api.coinpaprika.com/v1/tickers?quotes=USD,IDR&limit=50";

#[derive(Clone, Debug, Default)]
pub struct SystemMetrics {
    pub cpu_usage_percent: Option<f64>,
    pub cpu_frequency_mhz: Option<u64>,
    pub cpu_temperature_c: Option<f64>,
    pub cpu_threads: usize,
    pub ram_used_bytes: Option<u64>,
    pub ram_total_bytes: Option<u64>,
    pub ram_available_bytes: Option<u64>,
    pub swap_used_bytes: Option<u64>,
    pub swap_total_bytes: Option<u64>,
    pub gpu_usage_percent: Option<f64>,
    pub gpu_memory_used_bytes: Option<u64>,
    pub gpu_memory_total_bytes: Option<u64>,
    pub gpu_temperature_c: Option<f64>,
    pub gpu_integrated: bool,
    pub storage_used_bytes: Option<u64>,
    pub storage_total_bytes: Option<u64>,
    pub storage_temperature_c: Option<f64>,
    pub disk_read_bytes_per_second: Option<f64>,
    pub disk_write_bytes_per_second: Option<f64>,
    pub network_receive_bytes_per_second: Option<f64>,
    pub network_transmit_bytes_per_second: Option<f64>,
    pub network_connected: Option<bool>,
    pub uptime_seconds: Option<f64>,
    pub fan_rpm: Option<u64>,
    pub battery_percent: Option<f64>,
    pub history: [[f64; HISTORY_LEN]; 6],
    pub processes: Vec<ProcessMetric>,
    pub crypto_quotes: Vec<CryptoQuote>,
    pub crypto_updated_at: Option<SystemTime>,
    pub crypto_error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ProcessMetric {
    pub pid: u32,
    pub name: String,
    pub cpu_percent: Option<f64>,
    pub memory_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CryptoQuote {
    pub rank: u32,
    pub symbol: String,
    pub name: String,
    pub price_usd: f64,
    pub price_idr: f64,
    pub change_24h_percent: Option<f64>,
}

#[derive(Deserialize)]
struct CoinPaprikaTicker {
    rank: u32,
    symbol: String,
    name: String,
    quotes: CoinPaprikaQuotes,
}

#[derive(Deserialize)]
struct CoinPaprikaQuotes {
    #[serde(rename = "USD")]
    usd: CoinPaprikaPrice,
    #[serde(rename = "IDR")]
    idr: CoinPaprikaPrice,
}

#[derive(Deserialize)]
struct CoinPaprikaPrice {
    price: f64,
    percent_change_24h: Option<f64>,
}

#[derive(Clone, Copy)]
struct CpuTimes {
    total: u64,
    idle: u64,
}

#[derive(Clone, Copy, Default)]
struct GpuSnapshot {
    usage_percent: Option<f64>,
    memory_used_bytes: Option<u64>,
    memory_total_bytes: Option<u64>,
    temperature_c: Option<f64>,
    integrated: bool,
}

struct Sampler {
    last_sample: Option<Instant>,
    previous_cpu: Option<CpuTimes>,
    previous_disk: Option<(u64, u64)>,
    previous_network: Option<(u64, u64)>,
    previous_gpu_busy_ns: Option<u64>,
    history: [[f64; HISTORY_LEN]; 6],
    nvidia_smi_available: bool,
    cpu_threads: usize,
    previous_process_ticks: HashMap<u32, u64>,
    crypto_receiver: Receiver<Result<Vec<CryptoQuote>, String>>,
    crypto_quotes: Vec<CryptoQuote>,
    crypto_updated_at: Option<SystemTime>,
    crypto_error: Option<String>,
    crypto_disconnected: bool,
}

impl Sampler {
    fn new(crypto_receiver: Receiver<Result<Vec<CryptoQuote>, String>>) -> Self {
        Self {
            last_sample: None,
            previous_cpu: None,
            previous_disk: None,
            previous_network: None,
            previous_gpu_busy_ns: None,
            history: [[0.0; HISTORY_LEN]; 6],
            nvidia_smi_available: program_in_path("nvidia-smi"),
            cpu_threads: thread::available_parallelism().map_or(1, usize::from),
            previous_process_ticks: HashMap::new(),
            crypto_receiver,
            crypto_quotes: Vec::new(),
            crypto_updated_at: None,
            crypto_error: None,
            crypto_disconnected: false,
        }
    }

    fn sample(&mut self) -> SystemMetrics {
        let now = Instant::now();
        let elapsed = self
            .last_sample
            .replace(now)
            .map(|previous| now.duration_since(previous).as_secs_f64())
            .unwrap_or_default();

        loop {
            match self.crypto_receiver.try_recv() {
                Ok(Ok(quotes)) => {
                    self.crypto_quotes = quotes;
                    self.crypto_updated_at = Some(SystemTime::now());
                    self.crypto_error = None;
                }
                Ok(Err(error)) => self.crypto_error = Some(error),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if !self.crypto_disconnected {
                        self.crypto_error = Some("Price feed worker disconnected".into());
                        eprintln!("Crypto price feed worker disconnected.");
                        self.crypto_disconnected = true;
                    }
                    break;
                }
            }
        }

        let cpu_times = read_cpu_times();
        let total_cpu_delta = self
            .previous_cpu
            .zip(cpu_times)
            .and_then(|(previous, current)| current.total.checked_sub(previous.total))
            .filter(|delta| *delta > 0);
        let cpu_usage_percent = self
            .previous_cpu
            .zip(cpu_times)
            .and_then(|(previous, current)| cpu_usage(previous, current));
        self.previous_cpu = cpu_times;

        let disk_counters = read_disk_counters();
        let disk_rates = rate_pair(self.previous_disk, disk_counters, elapsed, 512.0);
        self.previous_disk = disk_counters;

        let network_counters = read_network_counters();
        let network_rates = rate_pair(self.previous_network, network_counters, elapsed, 1.0);
        self.previous_network = network_counters;

        let gpu = self.read_gpu(elapsed);
        let (
            ram_used_bytes,
            ram_total_bytes,
            ram_available_bytes,
            swap_used_bytes,
            swap_total_bytes,
        ) = read_memory();
        let processes = read_process_metrics(
            &mut self.previous_process_ticks,
            total_cpu_delta,
            self.cpu_threads,
            ram_total_bytes,
        );
        let (storage_used_bytes, storage_total_bytes) = root_storage();
        let storage_temperature_c =
            read_hwmon_temperature(&["nvme", "ssd"], &["composite", "sensor", "temp"]);
        let disk_read_bytes_per_second = disk_rates.map(|rates| rates.0);
        let disk_write_bytes_per_second = disk_rates.map(|rates| rates.1);
        let network_receive_bytes_per_second = network_rates.map(|rates| rates.0);
        let network_transmit_bytes_per_second = network_rates.map(|rates| rates.1);
        let cpu_temperature_c = read_cpu_temperature();

        push_history(
            &mut self.history[0],
            cpu_usage_percent.unwrap_or_default() / 100.0,
        );
        push_history(
            &mut self.history[1],
            percentage(ram_used_bytes, ram_total_bytes).unwrap_or_default() / 100.0,
        );
        push_history(
            &mut self.history[2],
            gpu.usage_percent.unwrap_or_default() / 100.0,
        );
        push_history(
            &mut self.history[3],
            (disk_read_bytes_per_second.unwrap_or_default()
                + disk_write_bytes_per_second.unwrap_or_default())
                / (200.0 * 1024.0 * 1024.0),
        );
        push_history(
            &mut self.history[4],
            (network_receive_bytes_per_second.unwrap_or_default()
                + network_transmit_bytes_per_second.unwrap_or_default())
                / (50.0 * 1024.0 * 1024.0),
        );
        push_history(
            &mut self.history[5],
            cpu_temperature_c.unwrap_or_default() / 100.0,
        );

        SystemMetrics {
            cpu_usage_percent,
            cpu_frequency_mhz: read_cpu_frequency(),
            cpu_temperature_c,
            cpu_threads: self.cpu_threads,
            ram_used_bytes,
            ram_total_bytes,
            ram_available_bytes,
            swap_used_bytes,
            swap_total_bytes,
            gpu_usage_percent: gpu.usage_percent,
            gpu_memory_used_bytes: gpu.memory_used_bytes,
            gpu_memory_total_bytes: gpu.memory_total_bytes,
            gpu_temperature_c: gpu.temperature_c,
            gpu_integrated: gpu.integrated,
            storage_used_bytes,
            storage_total_bytes,
            storage_temperature_c,
            disk_read_bytes_per_second,
            disk_write_bytes_per_second,
            network_receive_bytes_per_second,
            network_transmit_bytes_per_second,
            network_connected: network_connected(),
            uptime_seconds: read_uptime(),
            fan_rpm: read_fan_rpm(),
            battery_percent: read_battery_percent(),
            history: self.history,
            processes,
            crypto_quotes: self.crypto_quotes.clone(),
            crypto_updated_at: self.crypto_updated_at,
            crypto_error: self.crypto_error.clone(),
        }
    }

    fn read_gpu(&mut self, elapsed: f64) -> GpuSnapshot {
        if self.nvidia_smi_available {
            if let Some(gpu) = read_nvidia_smi() {
                self.previous_gpu_busy_ns = None;
                return gpu;
            }
        }

        let mut gpu = read_drm_gpu();
        if gpu.usage_percent.is_none() {
            if let Some(current_busy) = read_gpu_engine_busy() {
                gpu.usage_percent = self
                    .previous_gpu_busy_ns
                    .zip(Some(current_busy))
                    .and_then(|(previous, current)| busy_percentage(previous, current, elapsed));
                self.previous_gpu_busy_ns = Some(current_busy);
            } else {
                self.previous_gpu_busy_ns = None;
            }
        }
        if gpu.temperature_c.is_none() && !gpu.integrated {
            gpu.temperature_c = read_gpu_temperature();
        }
        gpu
    }
}

pub fn start_sampler() -> Receiver<SystemMetrics> {
    let crypto_receiver = start_crypto_fetcher();
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("flowork-system-telemetry".into())
        .spawn(move || {
            let mut sampler = Sampler::new(crypto_receiver);
            loop {
                if sender.send(sampler.sample()).is_err() {
                    break;
                }
                thread::sleep(Duration::from_secs(2));
            }
        })
        .expect("Failed to start the Flowork system telemetry sampler");
    receiver
}

fn start_crypto_fetcher() -> Receiver<Result<Vec<CryptoQuote>, String>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("flowork-crypto-prices".into())
        .spawn(move || loop {
            if sender.send(fetch_crypto_quotes()).is_err() {
                break;
            }
            thread::sleep(CRYPTO_REFRESH_INTERVAL);
        })
        .expect("Failed to start the Flowork crypto price feed");
    receiver
}

fn program_in_path(program: &str) -> bool {
    env::var_os("PATH")
        .as_deref()
        .map(env::split_paths)
        .into_iter()
        .flatten()
        .any(|directory| directory.join(program).is_file())
}

fn fetch_crypto_quotes() -> Result<Vec<CryptoQuote>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(8))
        .user_agent("FloworkDesktopHub/0.1.0")
        .build();
    let response = agent
        .get(COINPAPRIKA_TICKERS_URL)
        .call()
        .map_err(|error| format!("CoinPaprika request failed: {error}"))?;

    let mut body = String::new();
    response
        .into_reader()
        .take(MAX_CRYPTO_RESPONSE_BYTES + 1)
        .read_to_string(&mut body)
        .map_err(|error| format!("CoinPaprika response read failed: {error}"))?;
    if body.len() as u64 > MAX_CRYPTO_RESPONSE_BYTES {
        return Err("CoinPaprika response exceeded the size limit".into());
    }

    parse_crypto_quotes(&body)
}

fn parse_crypto_quotes(body: &str) -> Result<Vec<CryptoQuote>, String> {
    let mut tickers: Vec<CoinPaprikaTicker> = serde_json::from_str(body)
        .map_err(|error| format!("CoinPaprika response was invalid: {error}"))?;
    tickers.sort_by_key(|ticker| ticker.rank);
    let mut quotes = Vec::with_capacity(10);
    for ticker in tickers {
        if is_stablecoin(&ticker.symbol, &ticker.name) {
            continue;
        }
        let price_usd = ticker.quotes.usd.price;
        let price_idr = ticker.quotes.idr.price;
        let change_24h_percent = ticker.quotes.usd.percent_change_24h;
        if !price_usd.is_finite() || price_usd <= 0.0 || !price_idr.is_finite() || price_idr <= 0.0
        {
            return Err(format!("Invalid price for {}", ticker.symbol));
        }
        if change_24h_percent.is_some_and(|change| !change.is_finite()) {
            return Err(format!("Invalid 24-hour change for {}", ticker.symbol));
        }
        quotes.push(CryptoQuote {
            rank: ticker.rank,
            symbol: ticker.symbol,
            name: ticker.name,
            price_usd,
            price_idr,
            change_24h_percent,
        });
        if quotes.len() == 10 {
            break;
        }
    }
    if quotes.len() != 10 {
        return Err(format!(
            "Price feed returned {} non-stable assets; expected 10",
            quotes.len()
        ));
    }
    Ok(quotes)
}

fn is_stablecoin(symbol: &str, name: &str) -> bool {
    let symbol = symbol.to_ascii_uppercase();
    let name = name.to_ascii_lowercase();
    symbol.contains("USD")
        || name.contains("usd")
        || name.contains("stablecoin")
        || matches!(
            symbol.as_str(),
            "DAI"
                | "FRAX"
                | "MIM"
                | "GHO"
                | "UST"
                | "USTC"
                | "EURC"
                | "EURS"
                | "EURT"
                | "EURI"
                | "EUROC"
                | "EURCV"
                | "XSGD"
                | "IDRT"
                | "JPYC"
                | "GYEN"
                | "BRZ"
                | "TRYB"
                | "ZARP"
                | "AUDD"
                | "CADC"
                | "GBPT"
                | "VCHF"
        )
}

fn read_cpu_times() -> Option<CpuTimes> {
    parse_cpu_times(&fs::read_to_string("/proc/stat").ok()?)
}

struct ProcessSnapshot {
    pid: u32,
    name: String,
    cpu_ticks: u64,
    memory_bytes: Option<u64>,
}

fn read_process_metrics(
    previous_ticks: &mut HashMap<u32, u64>,
    total_cpu_delta: Option<u64>,
    cpu_threads: usize,
    ram_total_bytes: Option<u64>,
) -> Vec<ProcessMetric> {
    let snapshots = read_process_snapshots();
    let mut current_ticks = HashMap::with_capacity(snapshots.len());
    let mut processes = snapshots
        .into_iter()
        .map(|snapshot| {
            let cpu_percent = process_cpu_percentage(
                previous_ticks.get(&snapshot.pid).copied(),
                snapshot.cpu_ticks,
                total_cpu_delta,
                cpu_threads,
            );
            current_ticks.insert(snapshot.pid, snapshot.cpu_ticks);
            ProcessMetric {
                pid: snapshot.pid,
                name: snapshot.name,
                cpu_percent,
                memory_bytes: snapshot.memory_bytes,
            }
        })
        .collect::<Vec<_>>();
    *previous_ticks = current_ticks;

    prioritize_processes(&mut processes, ram_total_bytes);
    processes
}

fn prioritize_processes(processes: &mut Vec<ProcessMetric>, ram_total_bytes: Option<u64>) {
    processes.sort_by(|left, right| {
        let score = |process: &ProcessMetric| {
            process.cpu_percent.unwrap_or_default()
                + percentage(process.memory_bytes, ram_total_bytes).unwrap_or_default()
        };
        score(right)
            .partial_cmp(&score(left))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    processes.truncate(TOP_PROCESS_COUNT);
}

fn read_process_snapshots() -> Vec<ProcessSnapshot> {
    let Ok(process_directories) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    process_directories
        .flatten()
        .filter_map(|entry| {
            let directory = entry.path();
            let directory_pid = entry.file_name().to_string_lossy().parse::<u32>().ok()?;
            let stat = fs::read_to_string(directory.join("stat")).ok()?;
            let (pid, name, cpu_ticks) = parse_process_stat(&stat)?;
            if pid != directory_pid {
                return None;
            }
            let memory_bytes = fs::read_to_string(directory.join("status"))
                .ok()
                .and_then(|status| parse_process_rss(&status));
            Some(ProcessSnapshot {
                pid,
                name,
                cpu_ticks,
                memory_bytes,
            })
        })
        .collect()
}

fn parse_process_stat(contents: &str) -> Option<(u32, String, u64)> {
    let name_start = contents.find('(')?;
    let name_end = contents.rfind(')')?;
    if name_end <= name_start {
        return None;
    }
    let pid = contents[..name_start].trim().parse::<u32>().ok()?;
    let fields = contents[name_end + 1..]
        .split_whitespace()
        .collect::<Vec<_>>();
    let user_ticks = fields.get(11)?.parse::<u64>().ok()?;
    let system_ticks = fields.get(12)?.parse::<u64>().ok()?;
    let name = contents[name_start + 1..name_end]
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    Some((pid, name, user_ticks.saturating_add(system_ticks)))
}

fn parse_process_rss(contents: &str) -> Option<u64> {
    contents.lines().find_map(|line| {
        let value = line.strip_prefix("VmRSS:")?;
        let kibibytes = value.split_whitespace().next()?.parse::<u64>().ok()?;
        Some(kibibytes.saturating_mul(1024))
    })
}

fn process_cpu_percentage(
    previous_ticks: Option<u64>,
    current_ticks: u64,
    total_cpu_delta: Option<u64>,
    cpu_threads: usize,
) -> Option<f64> {
    let process_delta = current_ticks.checked_sub(previous_ticks?)?;
    let total_delta = total_cpu_delta.filter(|delta| *delta > 0)?;
    let thread_count = cpu_threads.max(1) as f64;
    Some(
        (process_delta as f64 / total_delta as f64 * thread_count * 100.0)
            .clamp(0.0, thread_count * 100.0),
    )
}

fn parse_cpu_times(contents: &str) -> Option<CpuTimes> {
    let mut fields = contents.lines().next()?.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let values = fields
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if values.len() < 4 {
        return None;
    }
    Some(CpuTimes {
        total: values.iter().take(8).sum(),
        idle: values[3] + values.get(4).copied().unwrap_or_default(),
    })
}

fn cpu_usage(previous: CpuTimes, current: CpuTimes) -> Option<f64> {
    let total_delta = current.total.checked_sub(previous.total)?;
    let idle_delta = current.idle.checked_sub(previous.idle)?;
    if total_delta == 0 {
        return None;
    }
    Some(((total_delta - idle_delta.min(total_delta)) as f64 / total_delta as f64) * 100.0)
}

fn read_memory() -> (
    Option<u64>,
    Option<u64>,
    Option<u64>,
    Option<u64>,
    Option<u64>,
) {
    let Ok(contents) = fs::read_to_string("/proc/meminfo") else {
        return (None, None, None, None, None);
    };
    parse_memory(&contents)
}

pub(crate) fn total_memory_bytes() -> Option<u64> {
    let contents = fs::read_to_string("/proc/meminfo").ok()?;
    parse_memory(&contents).1
}

fn parse_memory(
    contents: &str,
) -> (
    Option<u64>,
    Option<u64>,
    Option<u64>,
    Option<u64>,
    Option<u64>,
) {
    let mut total = None;
    let mut available = None;
    let mut swap_total = None;
    let mut swap_free = None;
    for line in contents.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let Some(kibibytes) = value
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok())
        else {
            continue;
        };
        let bytes = kibibytes.saturating_mul(1024);
        match key {
            "MemTotal" => total = Some(bytes),
            "MemAvailable" => available = Some(bytes),
            "SwapTotal" => swap_total = Some(bytes),
            "SwapFree" => swap_free = Some(bytes),
            _ => {}
        }
    }
    let used = total
        .zip(available)
        .map(|(total, available)| total.saturating_sub(available));
    let swap_used = swap_total
        .zip(swap_free)
        .map(|(total, free)| total.saturating_sub(free));
    (used, total, available, swap_used, swap_total)
}

fn read_cpu_frequency() -> Option<u64> {
    [
        "/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq",
        "/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_cur_freq",
    ]
    .iter()
    .find_map(|path| fs::read_to_string(path).ok()?.trim().parse::<u64>().ok())
    .map(|kilohertz| kilohertz / 1000)
}

fn read_cpu_temperature() -> Option<f64> {
    let sensor_temp = read_hwmon_temperature(
        &["coretemp", "k10temp", "zenpower", "cpu"],
        &["package", "tctl", "tdie", "cpu"],
    );
    sensor_temp.or_else(|| read_thermal_temperature())
}

fn read_gpu_temperature() -> Option<f64> {
    read_hwmon_temperature(&["amdgpu", "nouveau", "gpu"], &["edge", "junction", "gpu"])
}

fn read_hwmon_temperature(preferred_names: &[&str], preferred_labels: &[&str]) -> Option<f64> {
    let mut preferred = None;
    let mut fallback = None;
    for sensor in fs::read_dir("/sys/class/hwmon").ok()?.flatten() {
        let directory = sensor.path();
        let name = fs::read_to_string(directory.join("name"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let Ok(inputs) = fs::read_dir(&directory) else {
            continue;
        };
        for input in inputs.flatten() {
            let file_name = input.file_name();
            let file_name = file_name.to_string_lossy();
            if !file_name.starts_with("temp") || !file_name.ends_with("_input") {
                continue;
            }
            let Some(raw) = fs::read_to_string(input.path())
                .ok()
                .and_then(|value| value.trim().parse::<i64>().ok())
            else {
                continue;
            };
            let Some(value) = millidegrees_to_celsius(raw) else {
                continue;
            };
            let label_file = file_name.trim_end_matches("_input").to_owned() + "_label";
            let label = fs::read_to_string(directory.join(label_file))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            let preferred_name = preferred_names.iter().any(|needle| name.contains(needle));
            let preferred_label = preferred_labels.iter().any(|needle| label.contains(needle));
            if preferred_name && preferred_label {
                if label.contains("package") || label.contains("tctl") || label.contains("tdie") {
                    return Some(value);
                }
                preferred = Some(preferred.unwrap_or(value).max(value));
            } else if fallback.is_none() && preferred_name {
                fallback = Some(value);
            }
        }
    }
    preferred.or(fallback)
}

fn read_thermal_temperature() -> Option<f64> {
    let mut fallback = None;
    for zone in fs::read_dir("/sys/class/thermal").ok()?.flatten() {
        let directory = zone.path();
        let sensor_type = fs::read_to_string(directory.join("type"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let Some(raw) = fs::read_to_string(directory.join("temp"))
            .ok()
            .and_then(|value| value.trim().parse::<i64>().ok())
        else {
            continue;
        };
        let Some(value) = millidegrees_to_celsius(raw) else {
            continue;
        };
        if sensor_type.contains("cpu") || sensor_type.contains("pkg") {
            return Some(value);
        }
        fallback.get_or_insert(value);
    }
    fallback
}

fn millidegrees_to_celsius(value: i64) -> Option<f64> {
    (0..=125_000)
        .contains(&value)
        .then_some(value as f64 / 1000.0)
}

fn read_fan_rpm() -> Option<u64> {
    for sensor in fs::read_dir("/sys/class/hwmon").ok()?.flatten() {
        let Ok(inputs) = fs::read_dir(sensor.path()) else {
            continue;
        };
        for input in inputs.flatten() {
            let name = input.file_name();
            if !name.to_string_lossy().starts_with("fan")
                || !name.to_string_lossy().ends_with("_input")
            {
                continue;
            }
            if let Some(rpm) = fs::read_to_string(input.path())
                .ok()
                .and_then(|value| value.trim().parse::<u64>().ok())
                .filter(|value| *value > 0)
            {
                return Some(rpm);
            }
        }
    }
    None
}

fn read_battery_percent() -> Option<f64> {
    for supply in fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let directory = supply.path();
        let kind = fs::read_to_string(directory.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        if let Some(value) = fs::read_to_string(directory.join("capacity"))
            .ok()
            .and_then(|value| value.trim().parse::<f64>().ok())
        {
            return Some(value.clamp(0.0, 100.0));
        }
    }
    None
}

fn root_storage() -> (Option<u64>, Option<u64>) {
    let path = std::ffi::CString::new("/").expect("root path has no null bytes");
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    let result = unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) };
    if result != 0 {
        return (None, None);
    }
    let stats = unsafe { stats.assume_init() };
    let unit = stats.f_frsize as u64;
    let total = unit.saturating_mul(stats.f_blocks as u64);
    let available = unit.saturating_mul(stats.f_bavail as u64);
    (Some(total.saturating_sub(available)), Some(total))
}

fn read_disk_counters() -> Option<(u64, u64)> {
    let mut read_sectors = 0_u64;
    let mut written_sectors = 0_u64;
    let mut found = false;
    for disk in fs::read_dir("/sys/block").ok()?.flatten() {
        let name = disk.file_name().to_string_lossy().into_owned();
        if ["loop", "ram", "zram", "dm-", "sr", "fd"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        {
            continue;
        }
        let Ok(contents) = fs::read_to_string(disk.path().join("stat")) else {
            continue;
        };
        let Ok(values) = contents
            .split_whitespace()
            .map(str::parse::<u64>)
            .collect::<Result<Vec<_>, _>>()
        else {
            continue;
        };
        if let (Some(read), Some(written)) = (values.get(2), values.get(6)) {
            read_sectors = read_sectors.saturating_add(*read);
            written_sectors = written_sectors.saturating_add(*written);
            found = true;
        }
    }
    found.then_some((read_sectors, written_sectors))
}

fn read_network_counters() -> Option<(u64, u64)> {
    parse_network_counters(&fs::read_to_string("/proc/net/dev").ok()?)
}

fn parse_network_counters(contents: &str) -> Option<(u64, u64)> {
    let mut received = 0_u64;
    let mut transmitted = 0_u64;
    let mut found = false;
    for line in contents.lines() {
        let Some((interface, stats)) = line.split_once(':') else {
            continue;
        };
        if interface.trim() == "lo" {
            continue;
        }
        let values = stats
            .split_whitespace()
            .map(str::parse::<u64>)
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        if let (Some(rx), Some(tx)) = (values.first(), values.get(8)) {
            received = received.saturating_add(*rx);
            transmitted = transmitted.saturating_add(*tx);
            found = true;
        }
    }
    found.then_some((received, transmitted))
}

fn network_connected() -> Option<bool> {
    let interfaces = fs::read_dir("/sys/class/net").ok()?;
    let mut found = false;
    for interface in interfaces.flatten() {
        if interface.file_name() == "lo" {
            continue;
        }
        found = true;
        let Ok(state) = fs::read_to_string(interface.path().join("operstate")) else {
            continue;
        };
        if state.trim() == "up" {
            return Some(true);
        }
    }
    found.then_some(false)
}

fn read_uptime() -> Option<f64> {
    fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn read_nvidia_smi() -> Option<GpuSnapshot> {
    let output = Command::new("nvidia-smi")
        .args([
            "--query-gpu=utilization.gpu,memory.used,memory.total,temperature.gpu",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    parse_nvidia_smi_output(&stdout)
}

fn parse_nvidia_smi_output(output: &str) -> Option<GpuSnapshot> {
    let values = output
        .lines()
        .next()?
        .split(',')
        .map(str::trim)
        .collect::<Vec<_>>();
    if values.len() < 4 {
        return None;
    }
    Some(GpuSnapshot {
        usage_percent: values[0]
            .parse::<f64>()
            .ok()
            .map(|value| value.clamp(0.0, 100.0)),
        memory_used_bytes: values[1]
            .parse::<f64>()
            .ok()
            .map(|mebibytes| (mebibytes * 1_048_576.0) as u64),
        memory_total_bytes: values[2]
            .parse::<f64>()
            .ok()
            .map(|mebibytes| (mebibytes * 1_048_576.0) as u64),
        temperature_c: values[3].parse::<f64>().ok(),
        integrated: false,
    })
}

fn read_drm_gpu() -> GpuSnapshot {
    let mut snapshot = GpuSnapshot::default();
    let Some(cards) = fs::read_dir("/sys/class/drm").ok() else {
        return snapshot;
    };
    for card in cards.flatten() {
        let card_name = card.file_name().to_string_lossy().into_owned();
        if !card_name
            .strip_prefix("card")
            .is_some_and(|suffix| !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
        {
            continue;
        }
        let device = card.path().join("device");
        let vendor = fs::read_to_string(device.join("vendor")).unwrap_or_default();
        snapshot.integrated = vendor.trim() == "0x8086";
        snapshot.usage_percent = fs::read_to_string(device.join("gpu_busy_percent"))
            .ok()
            .and_then(|value| value.trim().parse::<f64>().ok())
            .map(|value| value.clamp(0.0, 100.0));
        snapshot.memory_used_bytes = read_u64(device.join("mem_info_vram_used"));
        snapshot.memory_total_bytes = read_u64(device.join("mem_info_vram_total"));
        if vendor.trim() == "0x1002" {
            snapshot.temperature_c = read_gpu_temperature();
        }
        if snapshot.usage_percent.is_some()
            || snapshot.memory_used_bytes.is_some()
            || snapshot.integrated
        {
            break;
        }
    }
    snapshot
}

fn read_gpu_engine_busy() -> Option<u64> {
    let cards = fs::read_dir("/sys/class/drm").ok()?;
    let mut total = 0_u64;
    let mut found = false;
    for card in cards.flatten() {
        let card_name = card.file_name().to_string_lossy().into_owned();
        if !card_name
            .strip_prefix("card")
            .is_some_and(|suffix| !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
        {
            continue;
        }
        let device = card.path().join("device");
        for root in [
            card.path().join("engine"),
            device.join("engine"),
            device.join("gt/gt0/engines"),
            device.join("gt/gt0/engine"),
        ] {
            for engine in fs::read_dir(root).into_iter().flatten().flatten() {
                if let Some(value) = read_u64(engine.path().join("busy")) {
                    total = total.saturating_add(value);
                    found = true;
                }
            }
        }
    }
    found.then_some(total)
}

fn read_u64(path: impl AsRef<Path>) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn read_rate(previous: u64, current: u64, elapsed: f64, unit: f64) -> Option<f64> {
    if elapsed <= 0.0 || current < previous {
        return None;
    }
    Some((current - previous) as f64 * unit / elapsed)
}

fn rate_pair(
    previous: Option<(u64, u64)>,
    current: Option<(u64, u64)>,
    elapsed: f64,
    unit: f64,
) -> Option<(f64, f64)> {
    let (previous_first, previous_second) = previous?;
    let (current_first, current_second) = current?;
    Some((
        read_rate(previous_first, current_first, elapsed, unit)?,
        read_rate(previous_second, current_second, elapsed, unit)?,
    ))
}

fn busy_percentage(previous: u64, current: u64, elapsed: f64) -> Option<f64> {
    if elapsed <= 0.0 || current < previous {
        return None;
    }
    Some(((current - previous) as f64 / (elapsed * 1_000_000_000.0) * 100.0).clamp(0.0, 100.0))
}

fn percentage(used: Option<u64>, total: Option<u64>) -> Option<f64> {
    let used = used? as f64;
    let total = total? as f64;
    (total > 0.0).then_some((used / total * 100.0).clamp(0.0, 100.0))
}

fn push_history(history: &mut [f64; HISTORY_LEN], value: f64) {
    history.rotate_left(1);
    history[HISTORY_LEN - 1] = value.clamp(0.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::{
        busy_percentage, cpu_usage, parse_cpu_times, parse_crypto_quotes, parse_memory,
        parse_network_counters, parse_nvidia_smi_output, parse_process_rss, parse_process_stat,
        prioritize_processes, process_cpu_percentage, rate_pair, CpuTimes, ProcessMetric,
    };

    #[test]
    fn filters_stablecoins_and_orders_by_market_cap_rank() {
        let tickers = (1..=13)
            .rev()
            .map(|rank| {
                let symbol = match rank {
                    1 => "USDT".into(),
                    3 => "USDC".into(),
                    5 => "DAI".into(),
                    _ => format!("C{rank}"),
                };
                serde_json::json!({
                    "rank": rank,
                    "symbol": symbol,
                    "name": format!("Coin {rank}"),
                    "quotes": {
                        "USD": {
                            "price": rank as f64 + 0.25,
                            "percent_change_24h": rank as f64 - 6.0
                        },
                        "IDR": {"price": rank as f64 * 1000.0}
                    }
                })
            })
            .collect::<Vec<_>>();
        let response = serde_json::to_string(&tickers).unwrap();
        let quotes = parse_crypto_quotes(&response).unwrap();

        assert_eq!(quotes.len(), 10);
        assert_eq!(
            quotes.iter().map(|quote| quote.rank).collect::<Vec<_>>(),
            vec![2, 4, 6, 7, 8, 9, 10, 11, 12, 13]
        );
        assert_eq!(quotes[0].rank, 2);
        assert_eq!(quotes[0].symbol, "C2");
        assert_eq!(quotes[0].price_usd, 2.25);
        assert_eq!(quotes[0].price_idr, 2000.0);
        assert_eq!(quotes[0].change_24h_percent, Some(-4.0));
        assert_eq!(quotes.last().map(|quote| quote.rank), Some(13));
    }

    #[test]
    fn rejects_incomplete_and_invalid_crypto_quotes() {
        assert!(parse_crypto_quotes("[]").is_err());
        let tickers = (1..=10)
            .map(|rank| {
                serde_json::json!({
                    "rank": rank,
                    "symbol": format!("C{rank}"),
                    "name": format!("Coin {rank}"),
                    "quotes": {
                        "USD": {"price": rank as f64},
                        "IDR": {"price": if rank == 1 { 0.0 } else { rank as f64 * 1000.0 }}
                    }
                })
            })
            .collect::<Vec<_>>();
        assert!(parse_crypto_quotes(&serde_json::to_string(&tickers).unwrap()).is_err());
    }

    #[test]
    fn parses_process_stat_with_parentheses_in_the_name() {
        assert_eq!(
            parse_process_stat("321 (busy) worker) S 0 0 0 0 0 0 0 0 0 0 42 13\n"),
            Some((321, "busy) worker".into(), 55))
        );
    }

    #[test]
    fn parses_process_resident_memory_from_status() {
        assert_eq!(
            parse_process_rss("Name:\tworker\nVmRSS:\t4096 kB\n"),
            Some(4_194_304)
        );
        assert_eq!(parse_process_rss("VmRSS:\tinvalid kB\n"), None);
    }

    #[test]
    fn calculates_process_cpu_as_a_per_core_percentage() {
        assert_eq!(
            process_cpu_percentage(Some(20), 30, Some(160), 16),
            Some(100.0)
        );
        assert_eq!(process_cpu_percentage(Some(30), 20, Some(160), 16), None);
        assert_eq!(process_cpu_percentage(None, 30, Some(160), 16), None);
    }

    #[test]
    fn ranks_processes_by_combined_cpu_and_memory_and_limits_to_five() {
        let mut processes = (0..6)
            .map(|index| ProcessMetric {
                pid: index,
                name: format!("process-{index}"),
                cpu_percent: Some(if index == 0 { 40.0 } else { 1.0 }),
                memory_bytes: Some(if index == 1 { 8 * 1024 } else { 0 }),
            })
            .collect::<Vec<_>>();
        prioritize_processes(&mut processes, Some(16 * 1024));

        assert_eq!(processes.len(), 5);
        assert_eq!(processes[0].name, "process-1");
        assert_eq!(processes[1].name, "process-0");
    }

    #[test]
    fn cpu_usage_uses_idle_delta() {
        let previous = CpuTimes {
            total: 1000,
            idle: 700,
        };
        let current = CpuTimes {
            total: 1200,
            idle: 800,
        };
        assert_eq!(cpu_usage(previous, current), Some(50.0));
    }

    #[test]
    fn parses_cpu_stat_counters() {
        let cpu = parse_cpu_times("cpu  100 2 50 700 8 1 4 0 2 0\ncpu0 1 0 1 5\n").unwrap();
        assert_eq!(cpu.total, 865);
        assert_eq!(cpu.idle, 708);
    }

    #[test]
    fn network_counters_ignore_loopback() {
        let contents = "Inter-| Receive | Transmit\n face |bytes\n lo: 99 0 0 0 0 0 0 0 101 0 0 0 0 0 0 0\neth0: 200 0 0 0 0 0 0 0 300 0 0 0 0 0 0 0\n";
        assert_eq!(parse_network_counters(contents), Some((200, 300)));
    }

    #[test]
    fn parses_memory_and_swap_from_kibibytes() {
        let contents =
            "MemTotal: 1048576 kB\nMemAvailable: 262144 kB\nSwapTotal: 2048 kB\nSwapFree: 512 kB\n";
        let kib = 1024_u64;
        assert_eq!(
            parse_memory(contents),
            (
                Some(786_432 * kib),
                Some(1_048_576 * kib),
                Some(262_144 * kib),
                Some(1_536 * kib),
                Some(2_048 * kib)
            )
        );
    }

    #[test]
    fn disk_rate_converts_sectors_and_tracks_read_write_separately() {
        assert_eq!(
            rate_pair(Some((10, 20)), Some((11, 24)), 2.0, 512.0),
            Some((256.0, 1024.0))
        );
    }

    #[test]
    fn parses_nvidia_smi_utilization_memory_and_temperature() {
        let gpu = parse_nvidia_smi_output("39, 512, 8192, 43\n").unwrap();
        assert_eq!(gpu.usage_percent, Some(39.0));
        assert_eq!(gpu.memory_used_bytes, Some(512 * 1_048_576));
        assert_eq!(gpu.memory_total_bytes, Some(8192 * 1_048_576));
        assert_eq!(gpu.temperature_c, Some(43.0));
    }

    #[test]
    fn gpu_engine_usage_is_bounded() {
        assert_eq!(
            busy_percentage(1_000_000_000, 2_500_000_000, 1.0),
            Some(100.0)
        );
    }
}
