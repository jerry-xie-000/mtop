use crate::model::*;
use crate::util::*;
use std::collections::HashMap;
use std::fs;

const RKNPU_DIR: &str = "/sys/kernel/debug/rknpu";
const PVR_DIR: &str = "/sys/kernel/debug/pvr";
const MALI_DBG: &str = "/sys/kernel/debug/mali0";

#[derive(Clone, Default)]
pub struct PmTracker {
    pub prev_active: i64,
    pub prev_suspended: i64,
    pub seen_suspend: bool,
}

pub struct AccelCollector {
    pub devfreqs: Vec<(String, String, String)>,
    pub media: Vec<(String, String, String, String, String)>,
    pub pm: HashMap<String, PmTracker>,
    pub gpu_info: String,
}

impl Default for AccelCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl AccelCollector {
    pub fn new() -> Self {
        let mut this = AccelCollector {
            devfreqs: discover_devfreq(),
            media: discover_media(),
            pm: HashMap::new(),
            gpu_info: find_gpu_info(),
        };
        this.media.sort_by(|a, b| {
            media_order(&a.1)
                .cmp(&media_order(&b.1))
                .then_with(|| a.0.cmp(&b.0))
        });
        let mut counts: HashMap<String, usize> = HashMap::new();
        for media in &this.media {
            *counts.entry(media.1.clone()).or_default() += 1;
        }
        let mut indexes: HashMap<String, usize> = HashMap::new();
        for media in &mut this.media {
            if counts[&media.1] > 1 {
                let index = indexes.entry(media.1.clone()).or_default();
                media.1 = format!("{} {}", media.1, index);
                *index += 1;
            }
        }
        this
    }

    fn pm_busy(&mut self, dir: &str) -> f64 {
        let active = read_int(format!("{dir}/power/runtime_active_time")).unwrap_or(-1);
        let suspended = read_int(format!("{dir}/power/runtime_suspended_time")).unwrap_or(-1);
        if active < 0 || suspended < 0 {
            return -1.0;
        }
        let tracker = self.pm.entry(dir.to_string()).or_default();
        let old = (
            tracker.prev_active,
            tracker.prev_suspended,
            tracker.seen_suspend,
        );
        tracker.prev_active = active;
        tracker.prev_suspended = suspended;
        if suspended > 0 {
            tracker.seen_suspend = true;
        }
        let (pa, ps, seen) = old;
        if !seen || pa == 0 || active < pa || suspended < ps {
            return -1.0;
        }
        let da = (active - pa) as f64;
        let ds = (suspended - ps) as f64;
        if da + ds <= 0.0 {
            -1.0
        } else {
            clamp_pct(da / (da + ds) * 100.0)
        }
    }

    pub fn sample(&mut self, dt: f64, procs: &[Process]) -> Vec<Accel> {
        let _ = dt;
        let mut out = Vec::new();
        for (path, name, kind) in self.devfreqs.clone() {
            let mut a = Accel {
                kind: kind.clone(),
                name: name.clone(),
                load: -1.0,
                governor: read_trim(format!("{path}/governor")),
                freq_hz: read_int(format!("{path}/cur_freq")).unwrap_or(0),
                ..Default::default()
            };
            if kind != "NPU" {
                a.load = dev_load(&path);
            }
            (a.min_hz, a.max_hz) = freq_range(&path);
            out.push(a);
        }
        accel_of(&mut out, "NPU", "rknpu");
        if is_dir(RKNPU_DIR) {
            let text = read_trim(format!("{RKNPU_DIR}/load"));
            let per = percentages(&text);
            if let Some(a) = find_accel(&mut out, "NPU") {
                if !per.is_empty() {
                    let sum: f64 = per.iter().sum();
                    let count = per.len();
                    a.per_core = per;
                    a.load = sum / count as f64;
                }
                let version = read_trim(format!("{RKNPU_DIR}/version"));
                a.driver = version
                    .split_once(':')
                    .map(|x| x.1.trim())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&version)
                    .to_string();
                if a.freq_hz == 0 {
                    a.freq_hz = read_int(format!("{RKNPU_DIR}/freq")).unwrap_or(0);
                }
            }
        }
        accel_of(&mut out, "GPU", "mali");
        if let Some(a) = find_accel(&mut out, "GPU") {
            let gpu_text = read_trim(&self.gpu_info);
            a.cores = gpu_text
                .split_whitespace()
                .position(|w| w == "cores")
                .and_then(|idx| {
                    gpu_text
                        .split_whitespace()
                        .nth(idx.wrapping_sub(1))
                        .and_then(|v| v.parse().ok())
                })
                .unwrap_or(0);
            if a.load < 0.0 {
                let util = std::path::Path::new(&self.gpu_info)
                    .parent()
                    .and_then(|p| read_int(p.join("utilisation")));
                a.load = util.map(|v| v as f64).unwrap_or(-1.0);
            }
            let mem_text = read_trim(format!("{MALI_DBG}/gpu_memory"));
            let mut total = 0;
            let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
            for line in mem_text.lines() {
                let f: Vec<&str> = line.split_whitespace().collect();
                if f.len() >= 2
                    && f[0].starts_with("mali")
                    && let Ok(pages) = f[1].parse::<u64>()
                {
                    total = pages * page;
                }
            }
            a.mem_used = total;
            if a.max_hz == 0 {
                a.freq_hz = read_int(format!("{MALI_DBG}/clock")).unwrap_or(a.freq_hz);
            }
        }
        if is_dir(PVR_DIR) {
            let a = accel_of(&mut out, "GPU", "pvr");
            let status = read_trim(format!("{PVR_DIR}/status"));
            a.load = gpu_utilization(&status).unwrap_or(a.load);
            a.driver = read_trim(format!("{PVR_DIR}/version"));
        }
        for a in &mut out {
            if a.temperature < 0.0 {
                a.temperature = thermal_for(&a.name);
            }
            if a.kind == "GPU" && a.governor.is_empty() {
                a.governor = read_trim(format!("/sys/class/devfreq/{}/governor", a.name));
            }
        }
        out.sort_by_key(|a| match a.kind.as_str() {
            "GPU" => 0,
            "NPU" => 1,
            "DDR" => 2,
            _ => 3,
        });
        let holders: HashMap<String, Vec<String>> = procs
            .iter()
            .flat_map(|p| p.tags.iter().map(move |tag| (tag.clone(), p.name.clone())))
            .fold(HashMap::new(), |mut map, (tag, name)| {
                map.entry(tag).or_default().push(name);
                map
            });
        let _ = holders;
        out
    }

    pub fn media_sample(&mut self, procs: &[Process]) -> Vec<MediaBlock> {
        let mpp = mpp_load();
        let rga = rga_load();
        let mut idx = 0;
        let mut out = Vec::new();
        for (dev, name, role, devfreq, pm_dir) in self.media.clone() {
            let mut busy = -1.0;
            let mut estimated = false;
            let status = read_trim(format!("{pm_dir}/power/runtime_status"));
            let freq = read_int(format!("{devfreq}/cur_freq")).unwrap_or(0);
            if let Some(v) = mpp.get(&dev) {
                busy = *v;
            } else if name.starts_with("RGA") && idx < rga.len() {
                busy = rga[idx];
            } else {
                let pm = self.pm_busy(&pm_dir);
                if pm >= 0.0 {
                    busy = pm;
                    estimated = true;
                }
            }
            if name.starts_with("RGA") {
                idx += 1;
            }
            let holders = procs
                .iter()
                .filter(|p| {
                    p.tags
                        .iter()
                        .any(|tag| name.contains(tag) || (tag == "MPP" && !name.starts_with("RGA")))
                })
                .map(|p| p.name.clone())
                .take(6)
                .collect();
            out.push(MediaBlock {
                name,
                role,
                dev,
                status,
                busy,
                freq_hz: freq,
                estimated,
                holders,
            });
        }
        out
    }
}

fn discover_devfreq() -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/sys/class/devfreq") {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            let low = name.to_ascii_lowercase();
            let kind = if low.contains("npu") || low.contains("vip") || low.contains("nna") {
                "NPU"
            } else if low.contains("gpu")
                || low.contains("mali")
                || low.contains("bxm")
                || low.contains("pvr")
            {
                "GPU"
            } else if low.contains("dmc") || low.contains("ddr") || low.contains("dram") {
                "DDR"
            } else {
                continue;
            };
            out.push((format!("/sys/class/devfreq/{name}"), name, kind.to_string()));
        }
    }
    out
}

fn discover_media() -> Vec<(String, String, String, String, String)> {
    const RULES: [(&str, &str, &str); 12] = [
        ("rkvdec", "RKVDEC", "decode"),
        ("av1d", "AV1D", "AV1 dec"),
        ("vdpu", "VDPU", "decode"),
        ("rkvenc", "RKVENC", "encode"),
        ("vepu", "VEPU", "encode"),
        ("jpegd", "JPEGD", "JPEG dec"),
        ("jpege", "JPEGE", "JPEG enc"),
        ("vdpp", "VDPP", "post-proc"),
        ("rga", "RGA", "2D/scale"),
        ("iep", "IEP", "deint"),
        ("video-codec", "VPU", "codec"),
        ("cedar", "VE", "codec"),
    ];
    let base = "/sys/bus/platform/devices";
    let mut found = Vec::new();
    if let Ok(rd) = fs::read_dir(base) {
        for ent in rd.flatten() {
            let full = ent.file_name().to_string_lossy().into_owned();
            let short = full
                .split_once('.')
                .map(|x| x.1.to_string())
                .unwrap_or_else(|| full.clone());
            let low = short.to_ascii_lowercase();
            if ["mmu", "ccu", "srv", "nocp", "clk", "opp", "pd_"]
                .iter()
                .any(|x| low.contains(x))
            {
                continue;
            }
            let rule = RULES.iter().find(|(needle, _, _)| low.contains(needle));
            let (label, role) = match rule {
                Some((_, label, role)) => (label.to_string(), role.to_string()),
                None => continue,
            };
            let driver_link = fs::read_link(format!("{base}/{full}/driver"))
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let driver = basename(&driver_link).to_ascii_lowercase();
            let codec = [
                "mpp", "rga", "iep", "cedar", "hantro", "rkvdec", "cedrus", "vpu", "vdpp", "vdec",
                "venc", "jpeg", "av1",
            ]
            .iter()
            .any(|x| driver.contains(x));
            if !codec {
                continue;
            }
            let devfreq = if is_dir(format!("/sys/class/devfreq/{full}")) {
                format!("/sys/class/devfreq/{full}")
            } else {
                Default::default()
            };
            found.push((full.clone(), label, role, devfreq, format!("{base}/{full}")));
        }
    }
    found
}

fn media_order(label: &str) -> usize {
    [
        "RKVDEC", "AV1D", "VDPU", "RKVENC", "VEPU", "JPEGD", "JPEGE", "VDPP", "RGA", "IEP", "VPU",
        "VE",
    ]
    .iter()
    .position(|x| *x == label)
    .unwrap_or(99)
}

fn dev_load(dir: &str) -> f64 {
    let load = read_trim(format!("{dir}/load"));
    if let Some(at) = load.find('@')
        && let Ok(v) = load[..at].trim().parse()
    {
        return v;
    }
    for f in [
        "utilisation",
        "gpuload",
        "device/utilisation",
        "device/gpuload",
    ] {
        if let Some(v) = read_int(format!("{dir}/{f}")) {
            return v as f64;
        }
    }
    -1.0
}

fn freq_range(dir: &str) -> (i64, i64) {
    let mut lo = 0;
    let mut hi = 0;
    for token in read_trim(format!("{dir}/available_frequencies")).split_whitespace() {
        if let Ok(v) = token.parse::<i64>() {
            if lo == 0 || v < lo {
                lo = v;
            }
            hi = hi.max(v);
        }
    }
    if hi == 0 {
        lo = read_int(format!("{dir}/min_freq")).unwrap_or(0);
        hi = read_int(format!("{dir}/max_freq")).unwrap_or(0);
    }
    (lo, hi)
}

fn accel_of<'a>(out: &'a mut Vec<Accel>, kind: &str, name: &str) -> &'a mut Accel {
    if !out.iter().any(|a| a.kind == kind) {
        out.push(Accel {
            kind: kind.into(),
            name: name.into(),
            load: -1.0,
            ..Default::default()
        });
    }
    out.iter_mut().find(|a| a.kind == kind).unwrap()
}

fn find_accel<'a>(out: &'a mut [Accel], kind: &str) -> Option<&'a mut Accel> {
    out.iter_mut().find(|a| a.kind == kind)
}

fn percentages(text: &str) -> Vec<f64> {
    let mut out = Vec::new();
    for chunk in text.split(|c: char| !c.is_ascii_digit() && c != '%' && c != '.' && c != '-') {
        if let Some(pct) = chunk.strip_suffix('%')
            && let Ok(v) = pct.parse()
        {
            out.push(v);
        }
    }
    out
}

fn gpu_utilization(text: &str) -> Option<f64> {
    let low = text.to_ascii_lowercase();
    let pos = low.find("gpu utilization")?;
    let after = &low[pos..];
    let pct = after.find('%')?;
    let start = after[..pct].rfind(|c: char| !c.is_ascii_digit() && c != '.')? + 1;
    after[start..pct].parse().ok()
}

fn thermal_for(name: &str) -> f64 {
    let needle = name.to_ascii_lowercase();
    if let Ok(rd) = fs::read_dir("/sys/class/thermal") {
        for ent in rd.flatten() {
            let path = ent.path();
            if path
                .file_name()
                .map(|f| f.to_string_lossy().starts_with("thermal_zone"))
                .unwrap_or(false)
            {
                let typ = read_trim(path.join("type")).to_ascii_lowercase();
                let matched = needle.contains("gpu") && typ.contains("gpu")
                    || needle.contains("npu") && typ.contains("npu")
                    || needle.contains("dmc") && (typ.contains("ddr") || typ.contains("dram"));
                if matched {
                    return read_int(path.join("temp"))
                        .map(|v| v as f64 / 1000.0)
                        .unwrap_or(-1.0);
                }
            }
        }
    }
    -1.0
}

fn find_gpu_info() -> String {
    for base in ["/sys/class/misc/mali0/device", "/sys/devices/platform"] {
        if let Ok(rd) = fs::read_dir(base) {
            for ent in rd.flatten() {
                let candidate = ent.path().join("gpuinfo");
                if candidate.exists() {
                    return candidate.to_string_lossy().into_owned();
                }
            }
        }
    }
    format!("{MALI_DBG}/gpuinfo")
}

fn mpp_load() -> HashMap<String, f64> {
    let mut out = HashMap::new();
    for line in fs::read_to_string("/proc/mpp_service/load")
        .unwrap_or_default()
        .lines()
    {
        let dev = line.split_whitespace().next().unwrap_or("").to_string();
        if let Some(util) = line.split("utilization:").nth(1) {
            let end = util.find('%').unwrap_or(util.len());
            if let Ok(v) = util[..end].trim().parse() {
                out.insert(dev, v);
            }
        }
    }
    out
}

fn rga_load() -> Vec<f64> {
    let text = read_trim("/sys/kernel/debug/rkrga/load");
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(pos) = line.find("load = ") {
            let after = &line[pos + 7..];
            if let Some(end) = after.find('%')
                && let Ok(v) = after[..end].trim().parse()
            {
                out.push(v);
            }
        }
    }
    out
}
