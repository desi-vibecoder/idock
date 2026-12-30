use gtk4::gio;
use gtk4::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const MAGIC_VAR_NAMES: &[&str] = &[
    "idock_temps",
    "idock_ram",
    "idock_disk",
    "idock_battery",
    "idock_cpu",
    "idock_net",
    "idock_time",
    "idock_config_dir",
    "idock_cmd",
    "idock_executable",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MagicVars {
    pub idock_temps: BTreeMap<String, f64>,
    pub idock_ram: RamStats,
    pub idock_disk: BTreeMap<String, DiskStats>,
    pub idock_battery: BatteryStats,
    pub idock_cpu: CpuStats,
    pub idock_net: BTreeMap<String, NetStats>,
    pub idock_time: u64,
    pub idock_config_dir: String,
    pub idock_cmd: String,
    pub idock_executable: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RamStats {
    pub total_mem: u64,
    pub free_mem: u64,
    pub total_swap: u64,
    pub free_swap: u64,
    pub available_mem: u64,
    pub used_mem: u64,
    pub used_mem_perc: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DiskStats {
    pub name: String,
    pub total: u64,
    pub free: u64,
    pub used: u64,
    pub used_perc: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BatteryEntry {
    pub capacity: u8,
    pub status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BatteryStats {
    #[serde(flatten)]
    pub batteries: BTreeMap<String, BatteryEntry>,
    pub total_avg: f64,
    pub plugged: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CpuCore {
    pub core: String,
    pub freq: u64,
    pub usage: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CpuStats {
    pub cores: Vec<CpuCore>,
    pub avg: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NetStats {
    pub up: u64,
    pub down: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CpuSample {
    idle: u64,
    total: u64,
}

#[derive(Debug, Clone)]
pub struct StatsCollector {
    prev_cpu: HashMap<String, CpuSample>,
    prev_net: HashMap<String, (u64, u64)>,
    config_dir: String,
    cmd: String,
    executable: String,
    cached: Option<MagicVars>,
}

impl StatsCollector {
    pub fn new(config_path: &Path) -> Self {
        let executable = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "idock".to_string());
        let config_dir = config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| ".".to_string());
        let cmd = format_idock_cmd(config_path);

        Self {
            prev_cpu: HashMap::new(),
            prev_net: HashMap::new(),
            config_dir,
            cmd,
            executable,
            cached: None,
        }
    }

    /// Collects all 10 `idock_*` variables and updates CPU/network delta baselines.
    pub fn collect(&mut self) -> MagicVars {
        let idock_time = current_unix_time();
        let idock_cpu = self.sample_cpu();
        let idock_ram = sample_ram();
        let idock_disk = sample_disks();
        let idock_battery = sample_batteries();
        let idock_temps = sample_temps();
        let idock_net = self.sample_net();

        let snapshot = MagicVars {
            idock_temps,
            idock_ram,
            idock_disk,
            idock_battery,
            idock_cpu,
            idock_net,
            idock_time,
            idock_config_dir: self.config_dir.clone(),
            idock_cmd: self.cmd.clone(),
            idock_executable: self.executable.clone(),
        };
        self.cached = Some(snapshot.clone());
        snapshot
    }

    /// Lightweight update for the 1s `idock_time` tick without touching `/proc` or `/sys`.
    pub fn collect_time_only(&mut self) -> u64 {
        let now = current_unix_time();
        if let Some(ref mut cached) = self.cached {
            cached.idock_time = now;
        }
        now
    }

    /// Returns a fresh snapshot for CLI calls when no daemon is running, sleeping briefly
    /// so `idock_cpu` usage and `idock_net` deltas are meaningful instead of all zeros.
    pub fn collect_one_shot(config_path: &Path) -> MagicVars {
        let mut collector = Self::new(config_path);
        collector.prime_baselines();
        thread::sleep(Duration::from_millis(120));
        collector.collect()
    }

    fn prime_baselines(&mut self) {
        if let Ok(stat) = fs::read_to_string("/proc/stat") {
            self.prev_cpu = parse_proc_stat(&stat);
        }
        if let Ok(net) = fs::read_to_string("/proc/net/dev") {
            self.prev_net = parse_proc_net_dev(&net);
        }
    }

    fn sample_cpu(&mut self) -> CpuStats {
        let current = fs::read_to_string("/proc/stat")
            .map(|s| parse_proc_stat(&s))
            .unwrap_or_default();
        let freqs = read_cpu_freqs_mhz();

        let mut core_names: Vec<String> = current
            .keys()
            .filter(|k| k.starts_with("cpu") && k.len() > 3)
            .cloned()
            .collect();
        core_names.sort_by_key(|name| {
            name.strip_prefix("cpu")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(u32::MAX)
        });

        let mut cores = Vec::with_capacity(core_names.len());
        let mut sum = 0.0;
        for name in core_names {
            let sample = current[&name];
            let usage = self
                .prev_cpu
                .get(&name)
                .map(|prev| compute_cpu_usage(*prev, sample))
                .unwrap_or(0.0);
            let freq = freqs.get(&name).copied().unwrap_or(0);
            sum += usage;
            cores.push(CpuCore {
                core: name,
                freq,
                usage: round_2(usage),
            });
        }

        let avg = if let (Some(prev), Some(curr)) = (self.prev_cpu.get("cpu"), current.get("cpu")) {
            compute_cpu_usage(*prev, *curr)
        } else if !cores.is_empty() {
            sum / cores.len() as f64
        } else {
            0.0
        };

        self.prev_cpu = current;
        CpuStats {
            cores,
            avg: round_2(avg),
        }
    }

    fn sample_net(&mut self) -> BTreeMap<String, NetStats> {
        let current = fs::read_to_string("/proc/net/dev")
            .map(|s| parse_proc_net_dev(&s))
            .unwrap_or_default();

        let mut out = BTreeMap::new();
        for (iface, &(rx, tx)) in &current {
            let (down, up) = self
                .prev_net
                .get(iface)
                .map(|&(prev_rx, prev_tx)| (rx.saturating_sub(prev_rx), tx.saturating_sub(prev_tx)))
                .unwrap_or((0, 0));
            out.insert(iface.clone(), NetStats { up, down });
        }

        self.prev_net = current;
        out
    }
}

impl MagicVars {
    /// Looks up a single magic variable by its exact lowercase name (`idock_cpu`, etc.).
    pub fn get_value(&self, name: &str) -> Result<serde_json::Value, String> {
        let val = match name.trim() {
            "idock_temps" => serde_json::to_value(&self.idock_temps),
            "idock_ram" => serde_json::to_value(&self.idock_ram),
            "idock_disk" => serde_json::to_value(&self.idock_disk),
            "idock_battery" => serde_json::to_value(&self.idock_battery),
            "idock_cpu" => serde_json::to_value(&self.idock_cpu),
            "idock_net" => serde_json::to_value(&self.idock_net),
            "idock_time" => serde_json::to_value(self.idock_time),
            "idock_config_dir" => serde_json::to_value(&self.idock_config_dir),
            "idock_cmd" => serde_json::to_value(&self.idock_cmd),
            "idock_executable" => serde_json::to_value(&self.idock_executable),
            other => {
                return Err(format!(
                    "unknown variable '{other}'; expected one of: {}",
                    MAGIC_VAR_NAMES.join(", ")
                ));
            }
        };
        val.map_err(|e| format!("failed to serialize variable '{name}': {e}"))
    }

    /// Formats all 10 variables in `eww state` style (`name: json`).
    pub fn format_state(&self) -> String {
        let mut lines = Vec::with_capacity(MAGIC_VAR_NAMES.len());
        for &name in MAGIC_VAR_NAMES {
            if let Ok(value) = self.get_value(name) {
                let rendered = match value {
                    serde_json::Value::String(s) => s,
                    other => other.to_string(),
                };
                lines.push(format!("{name}: {rendered}"));
            }
        }
        lines.join("\n")
    }
}

pub fn current_unix_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn format_idock_cmd(config_path: &Path) -> String {
    let default_path = crate::config::Config::default_path();
    if config_path == default_path {
        "idock".to_string()
    } else {
        format!(
            "idock -c {}",
            shell_quote(&config_path.display().to_string())
        )
    }
}

fn shell_quote(s: &str) -> String {
    if s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/-_.:@".contains(&b))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\"'\"'"))
    }
}

fn round_2(val: f64) -> f64 {
    if !val.is_finite() {
        0.0
    } else {
        (val * 100.0).round() / 100.0
    }
}

fn sample_ram() -> RamStats {
    fs::read_to_string("/proc/meminfo")
        .map(|content| parse_meminfo(&content))
        .unwrap_or_default()
}

fn parse_meminfo(input: &str) -> RamStats {
    let mut total_mem = 0u64;
    let mut free_mem = 0u64;
    let mut available_mem = 0u64;
    let mut total_swap = 0u64;
    let mut free_swap = 0u64;
    let mut has_available = false;

    for line in input.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let kib = rest
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let bytes = kib.saturating_mul(1024);
        match key.trim() {
            "MemTotal" => total_mem = bytes,
            "MemFree" => free_mem = bytes,
            "MemAvailable" => {
                available_mem = bytes;
                has_available = true;
            }
            "SwapTotal" => total_swap = bytes,
            "SwapFree" => free_swap = bytes,
            _ => {}
        }
    }

    if !has_available {
        available_mem = free_mem;
    }
    let used_mem = total_mem.saturating_sub(available_mem);
    let used_mem_perc = if total_mem > 0 {
        round_2((used_mem as f64 / total_mem as f64) * 100.0)
    } else {
        0.0
    };

    RamStats {
        total_mem,
        free_mem,
        total_swap,
        free_swap,
        available_mem,
        used_mem,
        used_mem_perc,
    }
}

fn parse_proc_stat(input: &str) -> HashMap<String, CpuSample> {
    let mut samples = HashMap::new();
    for line in input.lines() {
        let mut parts = line.split_whitespace();
        let Some(label) = parts.next() else {
            continue;
        };
        if !label.starts_with("cpu") {
            continue;
        }
        if label.len() > 3 && !label[3..].bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let values: Vec<u64> = parts.filter_map(|p| p.parse::<u64>().ok()).collect();
        if values.len() < 4 {
            continue;
        }
        let idle = values[3].saturating_add(values.get(4).copied().unwrap_or(0));
        let total = values.iter().copied().sum();
        samples.insert(label.to_string(), CpuSample { idle, total });
    }
    samples
}

fn compute_cpu_usage(prev: CpuSample, curr: CpuSample) -> f64 {
    let total_delta = curr.total.saturating_sub(prev.total);
    if total_delta == 0 {
        return 0.0;
    }
    let idle_delta = curr.idle.saturating_sub(prev.idle).min(total_delta);
    let busy = total_delta - idle_delta;
    ((busy as f64 / total_delta as f64) * 100.0).clamp(0.0, 100.0)
}

fn read_cpu_freqs_mhz() -> HashMap<String, u64> {
    let mut freqs = HashMap::new();
    if let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("cpu") || !name[3..].bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let path = entry.path().join("cpufreq/scaling_cur_freq");
            if let Ok(raw) = fs::read_to_string(path) {
                if let Ok(khz) = raw.trim().parse::<u64>() {
                    freqs.insert(name, khz / 1000);
                }
            }
        }
    }
    if freqs.is_empty() {
        if let Ok(cpuinfo) = fs::read_to_string("/proc/cpuinfo") {
            let mut idx = 0u32;
            for line in cpuinfo.lines() {
                if let Some((key, val)) = line.split_once(':') {
                    if key.trim() == "cpu MHz" {
                        if let Ok(mhz) = val.trim().parse::<f64>() {
                            freqs.insert(format!("cpu{idx}"), mhz.round() as u64);
                            idx += 1;
                        }
                    }
                }
            }
        }
    }
    freqs
}

fn parse_proc_net_dev(input: &str) -> HashMap<String, (u64, u64)> {
    let mut map = HashMap::new();
    for line in input.lines().skip(2) {
        let Some((iface_raw, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = iface_raw.trim();
        if iface.is_empty() {
            continue;
        }
        let cols: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|p| p.parse::<u64>().ok())
            .collect();
        // Column 0 = rx_bytes, Column 8 = tx_bytes
        if let (Some(&rx), Some(&tx)) = (cols.first(), cols.get(8)) {
            map.insert(iface.to_string(), (rx, tx));
        }
    }
    map
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MountEntry {
    device: String,
    mount_point: String,
    fs_type: String,
}

fn parse_mounts(input: &str) -> Vec<MountEntry> {
    const IGNORED_FS: &[&str] = &[
        "proc",
        "sysfs",
        "devtmpfs",
        "devpts",
        "tmpfs",
        "cgroup",
        "cgroup2",
        "squashfs",
        "overlay",
        "securityfs",
        "debugfs",
        "tracefs",
        "fusectl",
        "configfs",
        "pstore",
        "bpf",
        "mqueue",
        "hugetlbfs",
        "autofs",
        "efivarfs",
        "ramfs",
        "nsfs",
        "rpc_pipefs",
        "binfmt_misc",
        "fuse.portal",
        "fuse.gvfsd-fuse",
    ];

    let mut seen_mounts = HashMap::new();
    let mut out = Vec::new();
    for line in input.lines() {
        let mut parts = line.split_whitespace();
        let (Some(dev), Some(raw_mount), Some(fs_type)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if raw_mount != "/" && (IGNORED_FS.contains(&fs_type) || dev.starts_with("/dev/loop")) {
            continue;
        }
        if raw_mount.starts_with("/proc")
            || raw_mount.starts_with("/sys")
            || raw_mount.starts_with("/dev")
            || raw_mount.starts_with("/run")
        {
            continue;
        }
        if !dev.starts_with('/') && raw_mount != "/" {
            continue;
        }
        let mount_point = unescape_mount_path(raw_mount);
        if seen_mounts.insert(mount_point.clone(), ()).is_some() {
            continue;
        }
        out.push(MountEntry {
            device: dev.to_string(),
            mount_point,
            fs_type: fs_type.to_string(),
        });
    }
    out
}

fn unescape_mount_path(raw: &str) -> String {
    raw.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

fn sample_disks() -> BTreeMap<String, DiskStats> {
    let mut disks = BTreeMap::new();
    let Ok(mounts_txt) = fs::read_to_string("/proc/self/mounts") else {
        return disks;
    };
    for mount in parse_mounts(&mounts_txt) {
        let gfile = gio::File::for_path(&mount.mount_point);
        let Ok(info) = gfile.query_filesystem_info(
            "filesystem::size,filesystem::free,filesystem::used",
            gio::Cancellable::NONE,
        ) else {
            continue;
        };
        let total = info.attribute_uint64("filesystem::size");
        if total == 0 {
            continue;
        }
        let free = info.attribute_uint64("filesystem::free");
        let used = if info.has_attribute("filesystem::used") {
            info.attribute_uint64("filesystem::used")
        } else {
            total.saturating_sub(free)
        };
        let used_perc = round_2((used as f64 / total as f64) * 100.0);
        disks.insert(
            mount.mount_point,
            DiskStats {
                name: mount.device,
                total,
                free,
                used,
                used_perc,
            },
        );
    }
    disks
}

fn sample_batteries() -> BatteryStats {
    sample_batteries_from(Path::new("/sys/class/power_supply"))
}

fn sample_batteries_from(base_dir: &Path) -> BatteryStats {
    let mut stats = BatteryStats::default();
    let Ok(entries) = fs::read_dir(base_dir) else {
        return stats;
    };

    let mut energy_now_sum = 0f64;
    let mut energy_full_sum = 0f64;
    let mut fallback_caps = Vec::new();
    let mut has_energy_ratio = true;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let supply_type = read_trimmed(&path.join("type")).unwrap_or_default();

        if supply_type.eq_ignore_ascii_case("Mains") || supply_type.eq_ignore_ascii_case("USB") {
            if read_trimmed(&path.join("online")).as_deref() == Some("1") {
                stats.plugged = true;
            }
            continue;
        }

        if !supply_type.eq_ignore_ascii_case("Battery") {
            continue;
        }

        let scope = read_trimmed(&path.join("scope")).unwrap_or_default();
        let is_system_battery = !scope.eq_ignore_ascii_case("Device");

        let status = read_trimmed(&path.join("status")).unwrap_or_else(|| "Unknown".to_string());
        if is_system_battery
            && (status.eq_ignore_ascii_case("Charging") || status.eq_ignore_ascii_case("Full"))
        {
            stats.plugged = true;
        }

        let energy_pair = read_pair(&path.join("energy_now"), &path.join("energy_full"))
            .or_else(|| read_pair(&path.join("charge_now"), &path.join("charge_full")));

        let capacity = read_trimmed(&path.join("capacity"))
            .and_then(|s| s.parse::<u8>().ok())
            .or_else(|| {
                energy_pair.and_then(|(now, full)| {
                    (full > 0.0).then(|| ((now / full) * 100.0).round().clamp(0.0, 100.0) as u8)
                })
            });

        let Some(capacity) = capacity.map(|c| c.min(100)) else {
            continue;
        };

        if is_system_battery {
            if let Some((now, full)) = energy_pair.filter(|&(_, full)| full > 0.0) {
                energy_now_sum += now;
                energy_full_sum += full;
            } else {
                has_energy_ratio = false;
            }
            fallback_caps.push(f64::from(capacity));
        }

        stats
            .batteries
            .insert(name, BatteryEntry { capacity, status });
    }

    if has_energy_ratio && energy_full_sum > 0.0 {
        stats.total_avg = round_2(((energy_now_sum / energy_full_sum) * 100.0).clamp(0.0, 100.0));
    } else if !fallback_caps.is_empty() {
        let sum: f64 = fallback_caps.iter().sum();
        stats.total_avg = round_2(sum / fallback_caps.len() as f64);
    }

    stats
}

fn read_pair(now_path: &Path, full_path: &Path) -> Option<(f64, f64)> {
    let now = read_trimmed(now_path)?.parse::<f64>().ok()?;
    let full = read_trimmed(full_path)?.parse::<f64>().ok()?;
    (now.is_finite() && full.is_finite() && full > 0.0).then_some((now.max(0.0), full))
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn sample_temps() -> BTreeMap<String, f64> {
    let mut temps = BTreeMap::new();

    if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
        for entry in entries.flatten() {
            let dir = entry.path();
            let chip = read_trimmed(&dir.join("name"))
                .unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
            let Ok(files) = fs::read_dir(&dir) else {
                continue;
            };
            for file in files.flatten() {
                let fname = file.file_name().to_string_lossy().to_string();
                let Some(prefix) = fname.strip_suffix("_input") else {
                    continue;
                };
                if !prefix.starts_with("temp") {
                    continue;
                }
                let Some(milli_c) = read_trimmed(&file.path()).and_then(|s| s.parse::<f64>().ok())
                else {
                    continue;
                };
                let celsius = milli_c / 1000.0;
                if !celsius.is_finite() || !(-40.0..=200.0).contains(&celsius) {
                    continue;
                }
                let label = read_trimmed(&dir.join(format!("{prefix}_label")));
                let key = match label {
                    Some(lbl) => format!("{chip}:{lbl}"),
                    None => format!("{chip}:{prefix}"),
                };
                temps.insert(key, round_2(celsius));
            }
        }
    }

    if temps.is_empty() {
        if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.starts_with("thermal_zone") {
                    continue;
                }
                let dir = entry.path();
                let Some(milli_c) =
                    read_trimmed(&dir.join("temp")).and_then(|s| s.parse::<f64>().ok())
                else {
                    continue;
                };
                let celsius = milli_c / 1000.0;
                if !celsius.is_finite() || !(-40.0..=200.0).contains(&celsius) {
                    continue;
                }
                let zone_type = read_trimmed(&dir.join("type")).unwrap_or(name.clone());
                temps.insert(format!("{zone_type}:{name}"), round_2(celsius));
            }
        }
    }

    temps
}

pub fn format_bytes_short(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;

    let b = bytes as f64;
    if b >= TIB {
        format!("{:.1} TiB", b / TIB)
    } else if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_rate_compact(bytes_per_sec: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;

    let b = bytes_per_sec as f64;
    if b >= TIB {
        if b >= TIB * 10.0 {
            format!("{:.0}T", b / TIB)
        } else {
            format!("{:.1}T", b / TIB)
        }
    } else if b >= GIB {
        if b >= GIB * 10.0 {
            format!("{:.0}G", b / GIB)
        } else {
            format!("{:.1}G", b / GIB)
        }
    } else if b >= MIB {
        if b >= MIB * 10.0 {
            format!("{:.0}M", b / MIB)
        } else {
            format!("{:.1}M", b / MIB)
        }
    } else if b >= KIB {
        format!("{:.0}K", b / KIB)
    } else {
        format!("{bytes_per_sec}B")
    }
}

pub fn format_clock_hms(unix_secs: u64) -> String {
    glib::DateTime::from_unix_local(unix_secs as i64)
        .and_then(|dt| dt.format("%H:%M:%S"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| {
            let secs = unix_secs % 86_400;
            format!(
                "{:02}:{:02}:{:02}",
                secs / 3600,
                (secs % 3600) / 60,
                secs % 60
            )
        })
}

pub const DEFAULT_DATE_FORMAT: &str = "%a %d/%m/%Y";

pub fn format_date_custom(unix_secs: u64, fmt: &str) -> String {
    let trimmed = fmt.trim();
    let effective = if trimmed.is_empty() {
        DEFAULT_DATE_FORMAT
    } else {
        trimmed
    };
    let Some(dt) = glib::DateTime::from_unix_local(unix_secs as i64).ok() else {
        return String::new();
    };
    dt.format(effective)
        .or_else(|_| dt.format(DEFAULT_DATE_FORMAT))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

use gtk4::glib;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn parses_meminfo_and_calculates_used_percent() {
        let input = "\
MemTotal:       16384000 kB
MemFree:         2000000 kB
MemAvailable:    8192000 kB
SwapTotal:       4096000 kB
SwapFree:        3072000 kB
";
        let ram = parse_meminfo(input);
        assert_eq!(ram.total_mem, 16_384_000 * 1024);
        assert_eq!(ram.available_mem, 8_192_000 * 1024);
        assert_eq!(ram.used_mem, 8_192_000 * 1024);
        assert_eq!(ram.used_mem_perc, 50.0);
        assert_eq!(ram.total_swap, 4_096_000 * 1024);
        assert_eq!(ram.free_swap, 3_072_000 * 1024);
    }

    #[test]
    fn parses_proc_stat_and_computes_cpu_usage() {
        let before = "\
cpu  100 0 100 800 0 0 0 0 0 0
cpu0 50 0 50 400 0 0 0 0 0 0
cpu1 50 0 50 400 0 0 0 0 0 0
";
        let after = "\
cpu  150 0 150 900 0 0 0 0 0 0
cpu0 100 0 50 450 0 0 0 0 0 0
cpu1 50 0 100 450 0 0 0 0 0 0
";
        let s1 = parse_proc_stat(before);
        let s2 = parse_proc_stat(after);
        assert_eq!(compute_cpu_usage(s1["cpu"], s2["cpu"]), 50.0);
        assert_eq!(compute_cpu_usage(s1["cpu0"], s2["cpu0"]), 50.0);
        assert_eq!(compute_cpu_usage(s1["cpu"], s1["cpu"]), 0.0);
    }

    #[test]
    fn parses_proc_net_dev_rx_and_tx() {
        let sample = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo:   1024      10    0    0    0     0          0         0     2048      20    0    0    0     0       0          0
 wlan0: 500000     400    0    0    0     0          0         0   125000     200    0    0    0     0       0          0
";
        let parsed = parse_proc_net_dev(sample);
        assert_eq!(parsed.get("lo"), Some(&(1024, 2048)));
        assert_eq!(parsed.get("wlan0"), Some(&(500_000, 125_000)));
    }

    #[test]
    fn filters_pseudo_mounts_and_unescapes_spaces() {
        let mounts = "\
/dev/nvme0n1p2 / ext4 rw,relatime 0 0
proc /proc proc rw 0 0
tmpfs /tmp tmpfs rw 0 0
/dev/sda1 /mnt/My\\040Drive ext4 rw 0 0
";
        let parsed = parse_mounts(mounts);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].mount_point, "/");
        assert_eq!(parsed[1].mount_point, "/mnt/My Drive");
    }

    #[test]
    fn reads_battery_with_charge_fallback_and_ignores_missing_energy() {
        let base = PathBuf::from(format!("/tmp/idock-bat-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let bat = base.join("BAT0");
        let ac = base.join("AC");
        let mouse = base.join("hidpp_battery_0");
        fs::create_dir_all(&bat).unwrap();
        fs::create_dir_all(&ac).unwrap();
        fs::create_dir_all(&mouse).unwrap();

        fs::write(bat.join("type"), "Battery\n").unwrap();
        fs::write(bat.join("status"), "Discharging\n").unwrap();
        fs::write(bat.join("capacity"), "74\n").unwrap();
        fs::write(bat.join("charge_now"), "1500\n").unwrap();
        fs::write(bat.join("charge_full"), "2000\n").unwrap();

        fs::write(ac.join("type"), "Mains\n").unwrap();
        fs::write(ac.join("online"), "1\n").unwrap();

        fs::write(mouse.join("type"), "Battery\n").unwrap();
        fs::write(mouse.join("scope"), "Device\n").unwrap();
        fs::write(mouse.join("status"), "Discharging\n").unwrap();
        fs::write(mouse.join("capacity"), "20\n").unwrap();

        let stats = sample_batteries_from(&base);
        let _ = fs::remove_dir_all(&base);

        assert!(stats.plugged);
        assert_eq!(stats.batteries["BAT0"].capacity, 74);
        assert_eq!(stats.batteries["BAT0"].status, "Discharging");
        assert_eq!(stats.batteries["hidpp_battery_0"].capacity, 20);
        // System battery total_avg ignores peripheral Device scope battery.
        assert_eq!(stats.total_avg, 75.0);
    }

    #[test]
    fn formats_all_ten_lowercase_magic_vars() {
        let vars = MagicVars {
            idock_temps: BTreeMap::from([("coretemp:Package".into(), 48.5)]),
            idock_ram: RamStats::default(),
            idock_disk: BTreeMap::new(),
            idock_battery: BatteryStats::default(),
            idock_cpu: CpuStats::default(),
            idock_net: BTreeMap::new(),
            idock_time: 1_760_000_000,
            idock_config_dir: "/home/user/.config/idock".into(),
            idock_cmd: "idock".into(),
            idock_executable: "/usr/local/bin/idock".into(),
        };
        let state = vars.format_state();
        for &name in MAGIC_VAR_NAMES {
            assert!(state.contains(&format!("{name}: ")), "missing {name}");
            assert!(vars.get_value(name).is_ok(), "get_value failed for {name}");
        }
        assert!(vars.get_value("EWW_CPU").is_err());
    }

    #[test]
    fn formats_compact_rates() {
        assert_eq!(format_rate_compact(0), "0B");
        assert_eq!(format_rate_compact(512), "512B");
        assert_eq!(format_rate_compact(12 * 1024), "12K");
        assert_eq!(format_rate_compact(1_572_864), "1.5M");
        assert_eq!(format_rate_compact(24 * 1024 * 1024), "24M");
        assert_eq!(format_rate_compact(2 * 1024 * 1024 * 1024), "2.0G");
    }

    #[test]
    fn formats_custom_date_string() {
        let formatted = format_date_custom(1_760_000_000, "%d/%m/%Y");
        assert!(formatted.contains('/'), "unexpected date: {formatted}");
        assert_eq!(formatted.len(), 10);
        let fallback = format_date_custom(1_760_000_000, "   ");
        assert!(fallback.contains('/'), "unexpected fallback: {fallback}");
    }
}
