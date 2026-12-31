use crate::model::*;
use crate::util::pct_of;
use ratatui::{
    Frame,
    backend::TestBackend,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use std::collections::HashMap;
use std::env;
use std::fmt::Write as _;
use std::sync::OnceLock;

pub const SORTS: [&str; 3] = ["CPU", "memory", "disk I/O"];

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Cpu,
    Mem,
    Io,
}

#[derive(Default)]
pub struct History {
    map: HashMap<String, Vec<f64>>,
}

impl History {
    fn add(&mut self, key: &str, value: f64) {
        let values = self.map.entry(key.to_string()).or_default();
        values.push(value);
        if values.len() > 600 {
            values.remove(0);
        }
    }
    fn get(&self, key: &str) -> &[f64] {
        self.map.get(key).map(Vec::as_slice).unwrap_or(&[])
    }
}

pub struct App {
    pub snapshot: Snapshot,
    pub show_threads: bool,
    pub two_columns: bool,
    pub selected: usize,
    pub offset: usize,
    pub scroll_x: usize,
    pub max_scroll: usize,
    pub sort: Sort,
    pub status: String,
    pub history: History,
}

impl App {
    pub fn new(snapshot: Snapshot) -> Self {
        let mut app = App {
            snapshot,
            show_threads: false,
            two_columns: true,
            selected: 0,
            offset: 0,
            scroll_x: 0,
            max_scroll: 0,
            sort: Sort::Cpu,
            status: String::new(),
            history: History::default(),
        };
        app.record();
        app
    }

    fn record(&mut self) {
        let s = self.snapshot.clone();
        self.history.add("cpu", s.cpu.total);
        for core in &s.cpu.cores {
            self.history.add(&format!("core{}", core.id), core.usage);
        }
        self.history.add("mem", pct_of(s.mem.used, s.mem.total));
        if let Some(a) = s.accel("GPU")
            && a.load >= 0.0
        {
            self.history.add("gpu", a.load);
        }
        if let Some(a) = s.accel("NPU")
            && a.load >= 0.0
        {
            self.history.add("npu", a.load);
        }
        let media = s.media_engines.iter().map(|m| m.busy).fold(-1.0, f64::max);
        if !s.media_engines.is_empty() {
            self.history.add("media", media.max(0.0));
        }
        self.history.add("rx", s.net_rx_bytes_per_s);
        self.history.add("tx", s.net_tx_bytes_per_s);
        self.history.add("dr", s.disk_read_bytes_per_s);
        self.history.add("dw", s.disk_write_bytes_per_s);
        let temp = temp_for(&s, &[]);
        if temp > 0.0 {
            self.history.add("temp", temp);
        }
    }

    pub fn set_snapshot(&mut self, mut snapshot: Snapshot) {
        if self.show_threads {
            snapshot.procs.retain(|p| p.is_thread);
        } else {
            snapshot.procs.retain(|p| !p.is_thread);
        }
        self.snapshot = snapshot;
        self.record();
        self.max_scroll = self
            .snapshot
            .procs
            .iter()
            .map(|p| {
                if self.show_threads || p.cmdline.is_empty() {
                    p.name.chars().count()
                } else {
                    p.cmdline.chars().count()
                }
            })
            .max()
            .unwrap_or(0)
            .saturating_sub(1);
        let count = self.snapshot.procs.len();
        self.selected = self.selected.min(count.saturating_sub(1));
        self.offset = self.offset.min(self.selected);
        self.offset = self.offset.max(self.selected.saturating_sub(1));
    }
}

// Colors and ANSI output are deliberately the same values used by socmon.
#[derive(Clone, Copy, PartialEq)]
struct Rgb {
    r: u8,
    g: u8,
    b: u8,
}
const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const C_BORDER: Rgb = Rgb {
    r: 58,
    g: 64,
    b: 80,
};
const C_TEXT: Rgb = Rgb {
    r: 225,
    g: 229,
    b: 238,
};
const C_DIM: Rgb = Rgb {
    r: 125,
    g: 132,
    b: 150,
};
const C_FAINT: Rgb = Rgb {
    r: 80,
    g: 86,
    b: 102,
};
const C_TRACK: Rgb = Rgb {
    r: 44,
    g: 48,
    b: 58,
};
const C_KEY_BG: Rgb = Rgb {
    r: 50,
    g: 56,
    b: 74,
};
const C_OK: Rgb = Rgb {
    r: 90,
    g: 210,
    b: 130,
};
const C_WARN: Rgb = Rgb {
    r: 240,
    g: 190,
    b: 80,
};
const C_BAD: Rgb = Rgb {
    r: 240,
    g: 90,
    b: 90,
};
const C_CPU: Rgb = Rgb {
    r: 100,
    g: 170,
    b: 255,
};
const C_GPU: Rgb = Rgb {
    r: 255,
    g: 165,
    b: 90,
};
const C_NPU: Rgb = Rgb {
    r: 190,
    g: 140,
    b: 255,
};
const C_MEDIA: Rgb = Rgb {
    r: 255,
    g: 120,
    b: 170,
};
const C_MEM: Rgb = Rgb {
    r: 90,
    g: 210,
    b: 200,
};
const C_CACHE: Rgb = Rgb {
    r: 70,
    g: 120,
    b: 190,
};
const C_DISK: Rgb = Rgb {
    r: 240,
    g: 200,
    b: 90,
};
const C_NET: Rgb = Rgb {
    r: 110,
    g: 220,
    b: 160,
};
const C_UP: Rgb = Rgb {
    r: 255,
    g: 165,
    b: 90,
};
const C_SENS: Rgb = Rgb {
    r: 240,
    g: 130,
    b: 100,
};
const HEAT_COLOR: Rgb = Rgb { r: 0, g: 0, b: 0 };

fn q6(v: u8) -> i32 {
    (v as i32 * 5 + 127) / 255
}
static TRUE_COLOR: OnceLock<bool> = OnceLock::new();

pub fn set_color_mode(mode: &str) -> anyhow::Result<()> {
    let enabled = match mode {
        "true" | "24" | "truecolor" => true,
        "256" => false,
        "auto" => {
            let value = env::var("COLORTERM")
                .unwrap_or_default()
                .to_ascii_lowercase();
            value.contains("truecolor") || value.contains("24bit")
        }
        _ => anyhow::bail!("color mode must be auto, true, or 256"),
    };
    TRUE_COLOR
        .set(enabled)
        .map_err(|_| anyhow::anyhow!("color mode already initialised"))
}

fn true_color() -> bool {
    *TRUE_COLOR.get_or_init(|| {
        let value = env::var("COLORTERM")
            .unwrap_or_default()
            .to_ascii_lowercase();
        value.contains("truecolor") || value.contains("24bit")
    })
}

fn fg(c: Rgb) -> String {
    if true_color() {
        format!("\x1b[38;2;{};{};{}m", c.r, c.g, c.b)
    } else {
        format!("\x1b[38;5;{}m", 16 + 36 * q6(c.r) + 6 * q6(c.g) + q6(c.b))
    }
}
fn bg_ansi(c: Rgb) -> String {
    if true_color() {
        format!("\x1b[48;2;{};{};{}m", c.r, c.g, c.b)
    } else {
        format!("\x1b[48;5;{}m", 16 + 36 * q6(c.r) + 6 * q6(c.g) + q6(c.b))
    }
}
fn paint(c: Rgb, s: impl AsRef<str>) -> String {
    format!("{}{}{}", fg(c), s.as_ref(), RESET)
}
fn dim(s: impl AsRef<str>) -> String {
    paint(C_DIM, s)
}
fn faint(s: impl AsRef<str>) -> String {
    paint(C_FAINT, s)
}
fn text(s: impl AsRef<str>) -> String {
    paint(C_TEXT, s)
}
fn big(c: Rgb, s: impl AsRef<str>) -> String {
    format!("{}{}{}", BOLD, fg(c), s.as_ref())
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}
fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    fn channel(x: u8, y: u8, t: f64) -> u8 {
        (x as f64 + (y as f64 - x as f64) * t + 0.5) as u8
    }
    Rgb {
        r: channel(a.r, b.r, t),
        g: channel(a.g, b.g, t),
        b: channel(a.b, b.b, t),
    }
}
fn heat(p: f64) -> Rgb {
    let p = clamp(p, 0.0, 100.0);
    if p < 50.0 {
        C_OK
    } else if p < 75.0 {
        mix(C_OK, C_WARN, (p - 50.0) / 25.0)
    } else {
        mix(C_WARN, C_BAD, (p - 75.0) / 25.0)
    }
}
fn load_color(p: f64) -> Rgb {
    if p >= 85.0 {
        C_BAD
    } else if p >= 60.0 {
        C_WARN
    } else {
        C_OK
    }
}
fn load_word(p: f64) -> &'static str {
    if p < 5.0 {
        "Idle"
    } else if p < 30.0 {
        "Light"
    } else if p < 60.0 {
        "Moderate"
    } else if p < 85.0 {
        "Busy"
    } else {
        "Maxed out"
    }
}
fn temp_color(c: f64) -> Rgb {
    if c >= 85.0 {
        C_BAD
    } else if c >= 75.0 {
        C_WARN
    } else if c >= 60.0 {
        mix(C_OK, C_WARN, (c - 60.0) / 15.0)
    } else {
        C_OK
    }
}
fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut i = 0;
    while value >= 1024.0 && i + 1 < units.len() {
        value /= 1024.0;
        i += 1;
    }
    if i == 0 || value >= 100.0 {
        format!("{:.0} {}", value, units[i])
    } else {
        format!("{:.1} {}", value, units[i])
    }
}
fn rate(bps: f64) -> String {
    format!("{}/s", size(bps.max(0.0) as u64))
}
fn hz(v: i64) -> String {
    if v as f64 >= 1e9 {
        format!("{:.2} GHz", v as f64 / 1e9)
    } else if v > 0 {
        format!("{} MHz", v / 1_000_000)
    } else {
        "—".into()
    }
}
fn link_speed(mbps: i64) -> String {
    if mbps >= 1000 {
        let value = mbps as f64 / 1000.0;
        let mut s = format!("{:.2}", value);
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
        format!("{s} Gb/s")
    } else {
        format!("{mbps} Mb/s")
    }
}
fn count(v: f64) -> String {
    if v >= 1e6 {
        format!("{:.1}M", v / 1e6)
    } else if v >= 1e4 {
        format!("{:.0}k", v / 1e3)
    } else if v >= 1e3 {
        format!("{:.1}k", v / 1e3)
    } else {
        format!("{:.0}", v)
    }
}
fn pct(p: f64) -> String {
    if p > 0.0 && p < 9.95 {
        format!("{:.1}%", p)
    } else {
        format!("{:.0}%", p)
    }
}
fn dur(sec: f64) -> String {
    let s = sec.max(0.0) as u64;
    if s >= 60 {
        format!("{}m{:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}
fn ghz(khz: i64) -> String {
    if khz <= 0 {
        "—".into()
    } else if khz >= 1_000_000 {
        format!("{:.2}G", khz as f64 / 1e6)
    } else {
        format!("{}M", khz / 1000)
    }
}

// Plain-text layout helpers mirror socmon's rune-count implementation.
fn visible_length(s: &str) -> usize {
    let mut count = 0;
    let mut escape = false;
    for c in s.chars() {
        if escape {
            if c == 'm' {
                escape = false;
            }
        } else if c == '\x1b' {
            escape = true;
        } else {
            count += 1;
        }
    }
    count
}
fn clip_plain(s: &str, width: usize) -> String {
    let mut out = String::new();
    let mut visible = 0;
    let mut escape = false;
    for c in s.chars() {
        if escape {
            out.push(c);
            if c == 'm' {
                escape = false;
            }
            continue;
        }
        if c == '\x1b' {
            escape = true;
            out.push(c);
            continue;
        }
        if visible >= width {
            break;
        }
        out.push(c);
        visible += 1;
    }
    out + RESET
}
fn ellip(s: &str, width: usize) -> String {
    if width == 0 {
        String::new()
    } else if s.chars().count() <= width {
        s.to_string()
    } else {
        s.chars().take(width - 1).collect::<String>() + "…"
    }
}
fn pad(s: &str, width: usize) -> String {
    let mut out = s.to_string();
    for _ in visible_length(s)..width {
        out.push(' ');
    }
    out
}
fn pad_left(s: &str, width: usize) -> String {
    let mut out = String::new();
    for _ in visible_length(s)..width {
        out.push(' ');
    }
    out.push_str(s);
    out
}
fn center(s: &str, width: usize) -> String {
    let visible = visible_length(s);
    if visible >= width {
        return clip_plain(s, width);
    }
    let padding = width - visible;
    let left = padding / 2;
    let right = padding - left;
    format!(
        "{}{}{}",
        " ".repeat(left),
        clip_plain(s, width),
        " ".repeat(right)
    )
}
fn fit(s: &str, width: usize) -> String {
    pad(&clip_plain(s, width), width)
}
fn split(l: &str, r: &str, width: usize) -> String {
    let l = if visible_length(l) + visible_length(r) + 1 > width {
        clip_plain(l, width.saturating_sub(visible_length(r) + 1))
    } else {
        l.to_string()
    };
    let gap = width
        .saturating_sub(visible_length(&l) + visible_length(r))
        .max(1);
    format!("{l}{}{r}", " ".repeat(gap))
}
fn kv(key: &str, value: &str, width: usize) -> String {
    split(&dim(key), value, width)
}
fn grid(cells: &[String], n: usize, width: usize, gap: usize) -> Vec<String> {
    if n == 0 || cells.is_empty() {
        return Vec::new();
    }
    let n = n.min(cells.len());
    let rows = cells.len().div_ceil(n);
    let cw = (width - gap * (n - 1)) / n;
    let mut out = Vec::new();
    for r in 0..rows {
        let mut line = String::new();
        for c in 0..n {
            let i = c * rows + r;
            let cell = cells.get(i).map(String::as_str).unwrap_or("");
            if c > 0 {
                line.push_str(&" ".repeat(gap));
            }
            if c == n - 1 {
                line.push_str(&fit(cell, width - (cw + gap) * (n - 1)));
            } else {
                line.push_str(&fit(cell, cw));
            }
        }
        out.push(line);
    }
    out
}
fn kv_grid(pairs: &[(String, String)], width: usize) -> Vec<String> {
    let n = if width >= 52 { 2 } else { 1 };
    let cw = (width - 2 * (n - 1)) / n;
    let mut out = Vec::new();
    let mut row = Vec::new();
    let flush = |out: &mut Vec<String>, row: &mut Vec<String>| {
        if !row.is_empty() {
            out.push(row.join("  "));
            row.clear();
        }
    };
    for (key, value) in pairs {
        if n > 1 && visible_length(key) + visible_length(value) + 2 > cw {
            flush(&mut out, &mut row);
            out.push(kv(key, value, width));
            continue;
        }
        row.push(kv(key, value, cw));
        if row.len() == n {
            flush(&mut out, &mut row);
        }
    }
    flush(&mut out, &mut row);
    out
}
fn bar(p: f64, width: usize, color: Option<Rgb>) -> String {
    if width == 0 {
        return String::new();
    }
    let mut halves = (clamp(p, 0.0, 100.0) / 100.0 * (width * 2) as f64 + 0.5) as i32;
    if p > 0.5 && halves == 0 {
        halves = 1;
    }
    let mut out = String::new();
    for i in 0..width {
        let mut c = C_TRACK;
        let mut ch = "━";
        if 2 * (i as i32) < halves {
            c = color.unwrap_or_else(|| heat((i + 1) as f64 / width as f64 * 100.0));
            if 2 * i as i32 + 1 == halves {
                ch = "╸";
            }
        }
        let _ = write!(out, "{}{}", fg(c), ch);
    }
    out + RESET
}
fn hbar(p: f64, width: usize) -> String {
    bar(p, width, None)
}
fn stack(width: usize, segments: &[(f64, Rgb)]) -> String {
    let mut out = String::new();
    let mut used = 0;
    let mut acc = 0.0;
    for (p, c) in segments {
        acc += p;
        let end = (clamp(acc, 0.0, 100.0) / 100.0 * width as f64 + 0.5) as i32;
        let end = (end as usize).min(width);
        if end > used {
            let _ = write!(out, "{}{}", fg(*c), "━".repeat(end - used));
            used = end;
        }
    }
    out + &format!("{}{}", fg(C_TRACK), "━".repeat(width - used)) + RESET
}
const SPARK_RUNES: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
fn spark(values: &[f64], width: usize, mut top: f64, color: Rgb) -> String {
    if width == 0 {
        return String::new();
    }
    if top <= 0.0 {
        top = 1.0;
        for v in values {
            top = top.max(*v);
        }
    }
    let mut out = String::new();
    let shown: Vec<f64> = if values.len() > width {
        values[values.len() - width..].to_vec()
    } else {
        values.to_vec()
    };
    let missing = width.saturating_sub(shown.len());
    for _ in 0..missing {
        let _ = write!(out, "{}▁", fg(C_TRACK));
    }
    for v in shown {
        let level = (clamp(v / top, 0.0, 1.0) * 8.0 + 0.5) as usize;
        let c = if color == HEAT_COLOR {
            heat(v / top * 100.0)
        } else {
            color
        };
        if level == 0 {
            let _ = write!(out, "{}▁", fg(C_TRACK));
        } else {
            let _ = write!(out, "{}{}", fg(c), SPARK_RUNES[level]);
        }
    }
    out + RESET
}
fn graph(values: &[f64], width: usize, height: usize, mut top: f64, color: Rgb) -> Vec<String> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    if top <= 0.0 {
        top = 1.0;
        for v in values {
            top = top.max(*v);
        }
    }
    let shown: Vec<f64> = if values.len() > width {
        values[values.len() - width..].to_vec()
    } else {
        values.to_vec()
    };
    let offset = width - shown.len();
    let mut out = vec![String::new(); height];
    for (r, slot) in out.iter_mut().enumerate() {
        let row = height - 1 - r;
        let mut line = String::new();
        for x in 0..width {
            if x < offset {
                line.push(' ');
                continue;
            }
            let v = shown[x - offset];
            let e = (clamp(v / top, 0.0, 1.0) * (height * 8) as f64 + 0.5) as i32;
            let cell = e - (row * 8) as i32;
            let c = if color == HEAT_COLOR {
                heat((row + 1) as f64 / height as f64 * 100.0)
            } else {
                color
            };
            if cell >= 8 {
                let _ = write!(line, "{}█", fg(c));
            } else if cell > 0 {
                let _ = write!(line, "{}{}", fg(c), SPARK_RUNES[cell as usize]);
            } else if row == 0 {
                let _ = write!(line, "{}▁", fg(C_TRACK));
            } else {
                line.push(' ');
            }
        }
        *slot = line + RESET;
    }
    out
}

fn temp_for(s: &Snapshot, subs: &[&str]) -> f64 {
    let mut result = -1.0_f64;
    for t in &s.temps {
        let name = t.name.to_ascii_lowercase();
        if name.contains("idle") {
            continue;
        }
        if subs.is_empty() || subs.iter().any(|sub| name.contains(sub)) {
            result = result.max(t.celsius);
        }
    }
    result
}
fn accel_clone(s: &Snapshot, kind: &str) -> Option<Accel> {
    s.accel(kind).cloned()
}
fn is_big(typ: &str) -> bool {
    [
        "A57", "A72", "A73", "A75", "A76", "A77", "A78", "A710", "A715", "A720",
    ]
    .contains(&typ)
}
fn core_summary(s: &Snapshot) -> String {
    let mut order: Vec<String> = Vec::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for core in &s.cpu.cores {
        let typ = if core.core_type.is_empty() {
            "core".to_string()
        } else {
            core.core_type.clone()
        };
        if !counts.contains_key(&typ) {
            order.push(typ.clone());
        }
        *counts.entry(typ).or_default() += 1;
    }
    order.sort_by_key(|typ| if is_big(typ) { 0 } else { 1 });
    order
        .iter()
        .map(|typ| format!("{}×{}", counts[typ], typ))
        .collect::<Vec<_>>()
        .join(" + ")
}
fn throttled(s: &Snapshot) -> Vec<&Cooling> {
    s.cooling
        .iter()
        .filter(|c| {
            c.current > 0
                && ["cpu", "devfreq", "gpu", "npu"]
                    .iter()
                    .any(|needle| c.name.to_ascii_lowercase().contains(needle))
        })
        .collect()
}
fn users_of<'a>(s: &'a Snapshot, kinds: &[&str]) -> Vec<&'a Process> {
    let mut out: Vec<&Process> = s
        .procs
        .iter()
        .filter(|p| p.tags.iter().any(|h| kinds.contains(&h.as_str())))
        .collect();
    out.sort_by(|a, b| {
        b.gpu_pct
            .total_cmp(&a.gpu_pct)
            .then_with(|| b.cpu_pct.total_cmp(&a.cpu_pct))
    });
    out
}
fn user_line(processes: &[&Process], with_gpu: bool) -> String {
    let mut order: Vec<String> = Vec::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut gpu: HashMap<String, f64> = HashMap::new();
    for p in processes {
        if !counts.contains_key(&p.name) {
            order.push(p.name.clone());
        }
        *counts.entry(p.name.clone()).or_default() += 1;
        *gpu.entry(p.name.clone()).or_default() += p.gpu_pct;
    }
    let mut parts = Vec::new();
    for name in order {
        let mut part = text(&name);
        if counts[&name] > 1 {
            part.push_str(&dim(format!(" ×{}", counts[&name])));
        }
        if with_gpu && gpu[&name] >= 0.5 {
            part.push_str(&format!(" {}", paint(heat(gpu[&name]), pct(gpu[&name]))));
        }
        parts.push(part);
    }
    parts.join(&dim(" · "))
}
fn hw_tags(tags: &[String]) -> String {
    let color = |tag: &str| {
        if tag == "VPU" {
            C_MEDIA
        } else if tag == "GPU" {
            C_GPU
        } else if tag == "NPU" {
            C_NPU
        } else if tag == "RGA" {
            mix(C_MEDIA, C_DIM, 0.4)
        } else {
            C_DIM
        }
    };
    tags.iter()
        .map(|tag| paint(color(tag), tag))
        .collect::<Vec<_>>()
        .join(" ")
}
fn cpu_range(ids: &[usize]) -> String {
    if ids.is_empty() {
        return String::new();
    }
    if ids.len() == 1 {
        return format!("cpu{}", ids[0]);
    }
    if ids.windows(2).all(|w| w[1] == w[0] + 1) {
        return format!("cpu{}-{}", ids[0], ids[ids.len() - 1]);
    }
    format!(
        "cpu{}",
        ids.iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}
fn cpu_body(s: &Snapshot, width: usize, hist: &History) -> Vec<String> {
    let p = s.cpu.total;
    let t = &s.cpu.times;
    let head = big(load_color(p), pct(p)) + &format!("  {}", text(load_word(p)));
    let mut parts = vec![
        dim(format!("usr {}", pct(t.user))),
        dim(format!("sys {}", pct(t.system))),
        dim(format!("iowait {}", pct(t.iowait))),
        dim(format!("irq {}", pct(t.irq))),
    ];
    if t.steal > 0.5 {
        parts.push(dim(format!("steal {}", pct(t.steal))));
    }
    let mut br = parts.join("  ");
    while parts.len() > 1 && visible_length(&head) + visible_length(&br) + 2 > width {
        parts.pop();
        br = parts.join("  ");
    }
    let mut body = vec![
        split(&head, &br, width),
        spark(hist.get("cpu"), width, 100.0, HEAT_COLOR),
    ];
    let has_freq = s.cpu.cores.iter().any(|c| c.freq_khz > 0);
    let mut cores: Vec<&Core> = s.cpu.cores.iter().collect();
    cores.sort_by_key(|c| c.id);
    let n = cores.len();
    if n > 0 {
        let ncol = 1.max(n.min((width + 2) / 34));
        let mut rows = n.div_ceil(ncol);
        let ncol = n.div_ceil(rows);
        let cw = (width - 2 * (ncol - 1)) / ncol;
        let mut cells = Vec::new();
        for core in cores {
            rows = rows.max(1);
            let tc = if is_big(&core.core_type) {
                C_CPU
            } else {
                C_DIM
            };
            let typ: String = if core.core_type.is_empty() {
                "    ".to_string()
            } else {
                format!("{:<4}", core.core_type)
            };
            let lab = dim(format!("cpu{:<2}", core.id)) + &format!(" {}", paint(tc, &typ));
            let fw = if has_freq { 6 } else { 0 };
            let mut cell = format!(
                "{} {} {}",
                lab,
                hbar(core.usage, 3.max(cw.saturating_sub(18 + fw))),
                pad_left(&paint(load_color(core.usage), pct(core.usage)), 6)
            );
            if has_freq {
                cell.push_str(&pad_left(&text(ghz(core.freq_khz)), 6));
            }
            cells.push(cell);
        }
        body.extend(grid(&cells, ncol, width, 2));
    }
    let mut governor = String::new();
    let mut same = true;
    for (i, cluster) in s.cpu.clusters.iter().enumerate() {
        if i == 0 {
            governor = cluster.governor.clone();
        }
        same &= cluster.governor == governor;
    }
    for cluster in &s.cpu.clusters {
        let mut typ = cluster.core_type.clone();
        let mut tc = C_DIM;
        if typ.is_empty() {
            typ = "core".into();
        }
        if is_big(&cluster.core_type) {
            tc = C_CPU;
        }
        let lab = paint(tc, format!("{typ:<4}"))
            + &text(format!(" ×{} ", cluster.cpus.len()))
            + &dim(format!("{:<8}", cpu_range(&cluster.cpus)));
        let mut clk = text(format!("{:.2}", cluster.cur_khz as f64 / 1e6))
            + &dim(format!("/{:.2} GHz", cluster.max_khz as f64 / 1e6));
        if cluster.max_khz == 0 {
            clk = dim("no cpufreq");
        }
        if cluster.cap_khz > 0 && cluster.cap_khz < cluster.max_khz {
            clk.push_str(&paint(
                C_WARN,
                format!(" cap {:.2}", cluster.cap_khz as f64 / 1e6),
            ));
        }
        if !same {
            clk.push_str(&dim(format!(" {}", cluster.governor)));
        }
        let bw = 4.max(width.saturating_sub(visible_length(&lab) + visible_length(&clk) + 8));
        body.push(format!(
            "{}{}{}  {}",
            lab,
            hbar(cluster.usage, bw),
            pad_left(&paint(load_color(cluster.usage), pct(cluster.usage)), 6),
            clk
        ));
    }
    let mut la = dim("load ")
        + &text(format!(
            "{:.2} {:.2} {:.2}",
            s.loadavg[0], s.loadavg[1], s.loadavg[2]
        ));
    la += &(dim("  run ")
        + &text(s.cpu.running.to_string())
        + &dim("  blocked ")
        + &paint(
            if s.cpu.blocked > 0 { C_WARN } else { C_TEXT },
            s.cpu.blocked.to_string(),
        ));
    let mut right = String::new();
    let extras = [
        dim(format!("ctx {}/s", count(s.cpu.ctxt_rate))),
        if same { String::new() } else { dim(&governor) },
    ];
    for extra in extras {
        if !extra.is_empty()
            && visible_length(&la) + visible_length(&right) + visible_length(&extra) + 4 <= width
        {
            right = extra + (if !right.is_empty() { "  " } else { "" }) + &right;
        }
    }
    body.push(split(&la, &right, width));
    body
}

fn mem_body(s: &Snapshot, width: usize) -> Vec<String> {
    let m = &s.mem;
    let p = pct_of(m.used, m.total);
    let cache = m.available.saturating_sub(m.available.min(m.free));
    let mut body = vec![
        split(
            &(big(load_color(p), pct(p)) + &format!("  {}", text("used"))),
            &format!(
                "{}{}",
                text(size(m.used)),
                dim(format!(" of {}", size(m.total)))
            ),
            width,
        ),
        stack(width, &[(p, C_MEM), (pct_of(cache, m.total), C_CACHE)]),
        paint(C_MEM, "■")
            + &dim(" apps ")
            + &text(size(m.used))
            + &format!(
                "   {}{}   {}{}",
                paint(C_CACHE, "■"),
                dim(" cache "),
                paint(C_TRACK, "■"),
                dim(" free ")
            )
            + &text(size(m.free)),
    ];
    let mut pairs = vec![
        ("Available".to_string(), text(size(m.available))),
        ("Page cache".to_string(), text(size(m.cached))),
        ("Buffers".to_string(), text(size(m.buffers))),
        ("Shared".to_string(), text(size(m.shared))),
    ];
    if m.swap_total > 0 {
        let sp = pct_of(m.swap_used, m.swap_total);
        pairs.push((
            "Swap".into(),
            paint(if sp > 50.0 { C_WARN } else { C_TEXT }, size(m.swap_used))
                + &dim(format!(" / {}", size(m.swap_total))),
        ));
    }
    if m.zram_orig > 0 && m.zram_compr > 0 {
        pairs.push((
            "zram".into(),
            text(size(m.zram_compr))
                + &dim(format!(
                    " · {:.1}×",
                    m.zram_orig as f64 / m.zram_compr as f64
                )),
        ));
    }
    pairs.push(("Dirty".into(), text(size(m.dirty))));
    if m.cma_total > 0 {
        pairs.push((
            "CMA used".into(),
            text(size(m.cma_total.saturating_sub(m.cma_free)))
                + &dim(format!(" / {}", size(m.cma_total))),
        ));
    }
    if let Some(ddr) = accel_clone(s, "DDR") {
        if ddr.freq_hz > 0 {
            pairs.push(("DDR clock".into(), text(hz(ddr.freq_hz))));
        }
        if ddr.load >= 0.0 {
            pairs.push((
                "DDR load".into(),
                paint(load_color(ddr.load), pct(ddr.load)),
            ));
        }
    }
    let dt = temp_for(s, &["ddr", "dram"]);
    if dt >= 0.0 {
        pairs.push((
            "DDR temp".into(),
            paint(temp_color(dt), format!("{dt:.1}°C")),
        ));
    }
    body.extend(kv_grid(&pairs, width));
    body
}
fn load_head(a: &Accel, width: usize, right: &str) -> Vec<String> {
    if a.load < 0.0 {
        let hint = if a.note.is_empty() {
            "driver does not report it"
        } else {
            &a.note
        };
        return vec![split(&text("Usage not reported"), right, width), dim(hint)];
    }
    let mut v = pct(a.load);
    if a.estimated {
        v = format!("~{v}");
    }
    vec![split(
        &(big(load_color(a.load), v) + &format!("  {}", text(load_word(a.load)))),
        right,
        width,
    )]
}
fn clock_text(a: &Accel) -> String {
    if a.freq_hz <= 0 {
        String::new()
    } else {
        let mut s = text(hz(a.freq_hz));
        if a.max_hz > 0 {
            s.push_str(&dim(format!(" / {}", hz(a.max_hz))));
        }
        s
    }
}
fn gpu_body(s: &Snapshot, a: &Accel, width: usize, hist: &History) -> Vec<String> {
    let mut body = load_head(a, width, &clock_text(a));
    if a.load >= 0.0 {
        body.push(spark(hist.get("gpu"), width, 100.0, HEAT_COLOR));
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    let t = temp_for(s, &["gpu"]);
    if t >= 0.0 {
        pairs.push((
            "Temperature".into(),
            paint(temp_color(t), format!("{t:.1}°C")),
        ));
    }
    if !a.governor.is_empty() {
        pairs.push(("Governor".into(), text(&a.governor)));
    }
    if a.mem_used > 0 {
        pairs.push(("Memory".into(), text(size(a.mem_used))));
    }
    if a.estimated {
        pairs.push(("Load source".into(), dim("power-on time")));
    }
    body.extend(kv_grid(&pairs, width));
    let users = users_of(s, &["GPU"]);
    if !users.is_empty() {
        body.push(split(&dim("Used by"), &user_line(&users, true), width));
    } else if s.is_root {
        body.push(split(&dim("Used by"), &dim("no apps"), width));
    }
    body
}
fn npu_body(s: &Snapshot, a: &Accel, width: usize, hist: &History) -> Vec<String> {
    let mut body = load_head(a, width, &clock_text(a));
    if a.load >= 0.0 {
        body.push(spark(hist.get("npu"), width, 100.0, HEAT_COLOR));
    }
    let n = a.per_core.len();
    if n > 1 {
        let mut label = "Core%d ";
        let mut ncol = n;
        if n * 14 + 2 * (n - 1) > width {
            label = "C%d ";
            if n * 11 + 2 * (n - 1) > width {
                ncol = 1.max((width + 2) / 13);
            }
        }
        let cw = (width - 2 * (ncol - 1)) / ncol;
        let label_width = label.replace("%d", &0.to_string()).chars().count();
        let mut cells = Vec::new();
        for (i, v) in a.per_core.iter().enumerate() {
            let rendered = label.replace("%d", &i.to_string());
            cells.push(
                dim(&rendered)
                    + &hbar(*v, 3.max(cw.saturating_sub(label_width + 5)))
                    + &pad_left(&paint(load_color(*v), pct(*v)), 5),
            );
        }
        for i in (0..cells.len()).step_by(ncol) {
            body.push(cells[i..(i + ncol).min(cells.len())].join("  "));
        }
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    let t = temp_for(s, &["npu"]);
    if t >= 0.0 {
        pairs.push((
            "Temperature".into(),
            paint(temp_color(t), format!("{t:.1}°C")),
        ));
    }
    if !a.governor.is_empty() {
        pairs.push(("Governor".into(), text(&a.governor)));
    }
    if a.mem_used > 0 {
        pairs.push(("Memory".into(), text(size(a.mem_used))));
    }
    if !a.driver.is_empty() {
        pairs.push(("Driver".into(), text(&a.driver)));
    }
    if !a.state.is_empty() {
        pairs.push(("Queue".into(), text(&a.state)));
    }
    body.extend(kv_grid(&pairs, width));
    let users = users_of(s, &["NPU"]);
    if !users.is_empty() {
        body.push(split(&dim("Used by"), &user_line(&users, false), width));
    } else if s.is_root {
        body.push(split(&dim("Used by"), &dim("no apps"), width));
    }
    body
}
fn media_body(s: &Snapshot, width: usize, hist: &History) -> Vec<String> {
    let users = users_of(s, &["VPU", "RGA"]);
    let mut busy = 0.0_f64;
    let mut on = 0;
    for m in &s.media_engines {
        busy = busy.max(m.busy);
        if m.status == "active" {
            on += 1;
        }
    }
    let mut head;
    if !users.is_empty() || busy >= 1.0 {
        head = big(C_MEDIA, "● In use");
        if !users.is_empty() {
            head += &dim(format!(
                "  by {} app{}",
                users.len(),
                if users.len() > 1 { "s" } else { "" }
            ));
        }
    } else if s.media_engines.is_empty() {
        head = text("No engine driver found");
    } else {
        head = paint(C_DIM, "○ ") + &text("Idle");
    }
    let right = if !s.media_engines.is_empty() {
        text(on.to_string()) + &dim(format!(" of {} engines powered", s.media_engines.len()))
    } else {
        String::new()
    };
    let mut body = vec![split(&head, &right, width)];
    if !s.media_engines.is_empty() {
        body.push(spark(hist.get("media"), width, 100.0, HEAT_COLOR));
        let ncol = 1.max(s.media_engines.len().min((width + 2) / 25));
        let cw = (width - 2 * (ncol - 1)) / ncol;
        let mut cells = Vec::new();
        for m in &s.media_engines {
            let dot = if m.status == "active" {
                paint(C_MEDIA, "●")
            } else {
                paint(C_TRACK, "○")
            };
            let mut v = dim("off");
            if m.busy >= 0.0 {
                let mut value = pct(m.busy);
                if m.estimated {
                    value = format!("~{value}");
                }
                v = paint(load_color(m.busy), value);
            } else if m.status == "active" {
                v = paint(C_MEDIA, "on");
            } else if m.status.is_empty() {
                v = dim("n/a");
            }
            let mut lab = dot + &format!(" {}", text(format!("{:<9}", m.name)));
            if cw >= 36 {
                lab.push_str(&dim(format!("{:<9}", m.role)));
            }
            cells.push(format!(
                "{}{}{}",
                lab,
                hbar(
                    m.busy.max(0.0),
                    3.max(cw.saturating_sub(visible_length(&lab) + 6))
                ),
                pad_left(&v, 6)
            ));
        }
        body.extend(grid(&cells, ncol, width, 2));
    }
    if !users.is_empty() {
        for (i, p) in users.iter().enumerate() {
            if i == 3 {
                body.push(
                    dim(format!("  +{} more · ", users.len() - 3)) + &user_line(&users[3..], false),
                );
                break;
            }
            let cmd = if p.cmdline.is_empty() {
                p.name.clone()
            } else {
                p.cmdline.clone()
            };
            let right = hw_tags(&p.tags)
                + &format!(
                    "  {}{}",
                    text(pad_left(
                        &pct(p.cpu_pct / s.cpu.cores.len().max(1) as f64),
                        5
                    )),
                    dim(" cpu")
                );
            body.push(split(
                &(faint(format!("{:<7}", p.pid))
                    + &text(ellip(
                        &cmd,
                        width.saturating_sub(visible_length(&right) + 9),
                    ))),
                &right,
                width,
            ));
        }
    } else if !s.is_root {
        body.push(dim("Run as root to see which apps use the engines"));
    } else {
        body.push(split(&dim("Apps using the engines"), &dim("none"), width));
    }
    body
}

fn iface_link(it: &Iface, all: &[Iface]) -> String {
    if it.physical && !it.carrier {
        return paint(C_BAD, "no link");
    }
    if it.kind == "Wi-Fi" && it.signal_dbm > -100 && it.signal_dbm != 0 {
        let c = if it.signal_dbm < -75 {
            C_BAD
        } else if it.signal_dbm < -65 {
            C_WARN
        } else {
            C_OK
        };
        return paint(c, format!("{} dBm", it.signal_dbm));
    }
    if it.speed_mbps > 0 {
        let mut suffix = String::new();
        if !it.duplex.is_empty() && it.duplex != "full" {
            suffix = paint(C_WARN, format!(" {}", it.duplex));
        } else if it.duplex == "full" {
            suffix = dim(" full");
        }
        return text(link_speed(it.speed_mbps)) + &suffix;
    }
    if !it.ports.is_empty() {
        for p in all {
            if p.physical && it.ports.contains(&p.name) {
                return dim("via ") + &text(&p.name) + &format!(" {}", iface_link(p, all));
            }
        }
        return dim(format!("ports {}", it.ports.join(",")));
    }
    String::new()
}
fn net_body(s: &Snapshot, width: usize, hist: &History) -> Vec<String> {
    let hw = (width - 2) / 2;
    let mut body = vec![
        split(
            &(paint(C_NET, "▼ ") + &big(C_NET, rate(s.net_rx_bytes_per_s)) + &dim(" in")),
            &format!(
                "{}{}{}",
                dim("out "),
                big(C_UP, rate(s.net_tx_bytes_per_s)),
                paint(C_UP, " ▲")
            ),
            width,
        ),
        spark(hist.get("rx"), hw, 0.0, C_NET)
            + &format!(
                "  {}",
                spark(hist.get("tx"), width.saturating_sub(hw + 2), 0.0, C_UP)
            ),
    ];
    let shown: std::collections::HashSet<_> = s.interfaces.iter().map(|i| i.name.clone()).collect();
    for it in &s.interfaces {
        if !it.master.is_empty() && shown.contains(&it.master) {
            continue;
        }
        let dot = if it.carrier {
            paint(C_OK, "●")
        } else {
            paint(C_BAD, "○")
        };
        let mut ip = String::new();
        if let Some(first) = it.ips.first() {
            ip = text(first);
            if it.ips.len() > 1 {
                ip.push_str(&dim(format!(" +{}", it.ips.len() - 1)));
            }
        }
        let link = iface_link(it, &s.interfaces);
        let mut l = dot.clone() + &format!(" {} {}  {}", text(&it.name), dim(&it.kind), link);
        if visible_length(&l) + visible_length(&ip) + 1 > width {
            l = dot + &format!(" {}  {}", text(&it.name), link);
        }
        body.push(split(&l, &ip, width));
        if !it.carrier && it.ips.is_empty() {
            continue;
        }
        let mut l2 = format!(
            "  {}{}  {}{}",
            paint(C_NET, "▼"),
            text(pad_left(&rate(it.rx_bytes_per_s), 10)),
            paint(C_UP, "▲"),
            text(pad_left(&rate(it.tx_bytes_per_s), 10))
        );
        let mut r2 = dim("Σ ") + &text(size(it.rx_total)) + &dim(" / ") + &text(size(it.tx_total));
        if it.errors + it.drops > 0 {
            r2 = paint(
                C_WARN,
                format!(
                    "err {} drop {}  ",
                    count(it.errors as f64),
                    count(it.drops as f64)
                ),
            ) + &r2;
        }
        for extra in [&it.driver, &format!("mtu {}", it.mtu), &it.mac] {
            if extra.is_empty() || extra == "usb" || extra == "mtu 1500" || extra == "mtu 0" {
                continue;
            }
            if visible_length(&l2) + 3 + extra.chars().count() + visible_length(&r2) + 1 > width {
                break;
            }
            l2.push_str(&dim(format!(" · {extra}")));
        }
        body.push(split(&l2, &r2, width));
    }
    let mut pairs = vec![("Hostname".to_string(), text(&s.hostname))];
    if !s.gateway.is_empty() {
        pairs.push(("Gateway".into(), text(&s.gateway)));
    }
    if !s.dns.is_empty() {
        pairs.push(("DNS".into(), text(&s.dns)));
    }
    pairs.push((
        "TCP".into(),
        text(s.tcp_established.to_string())
            + &dim(" open · ")
            + &text(s.tcp_listening.to_string())
            + &dim(" listen"),
    ));
    body.extend(kv_grid(&pairs, width));
    body
}
fn mount_line(m: &Mount, width: usize) -> String {
    let p = pct_of(m.used, m.used + m.avail);
    let right = pad_left(&paint(load_color(p), pct(p)), 5)
        + &format!(
            "  {}{}{}{}{}",
            text(pad_left(&size(m.used), 8)),
            dim(" / "),
            text(pad_left(&size(m.total), 7)),
            dim(format!(" {:<5}", m.fs)),
            ""
        );
    let pw = 16.min(6.max(width / 5));
    let bw = 4.max(width.saturating_sub(pw + 2 + visible_length(&right) + 1));
    format!(
        "  {}{} {}",
        text(pad(&ellip(&m.path, pw.saturating_sub(1)), pw)),
        hbar(p, bw),
        right
    )
}
fn disk_body(s: &Snapshot, width: usize, hist: &History) -> Vec<String> {
    let hw = (width - 2) / 2;
    let mut body = vec![
        split(
            &(dim("read ") + &big(C_DISK, rate(s.disk_read_bytes_per_s))),
            &format!(
                "{}{}",
                dim("write "),
                big(C_UP, rate(s.disk_write_bytes_per_s))
            ),
            width,
        ),
        spark(hist.get("dr"), hw, 0.0, C_DISK)
            + &format!(
                "  {}",
                spark(hist.get("dw"), width.saturating_sub(hw + 2), 0.0, C_UP)
            ),
    ];
    let mut used = vec![false; s.mounts.len()];
    for d in &s.disks {
        let busy = dim("busy ") + &paint(load_color(d.utilization), pct(d.utilization));
        let mut l = BOLD.to_string()
            + &text(&d.name)
            + &format!(" {} {}", paint(C_DISK, &d.kind), text(size(d.size)));
        if d.temperature > 0.0 {
            l.push_str(&format!(
                " {}",
                paint(temp_color(d.temperature), format!("{:.0}°C", d.temperature))
            ));
        }
        let room = width.saturating_sub(visible_length(&l) + visible_length(&busy) + 3);
        if !d.model.is_empty() && room >= 6 {
            l.push_str(&format!(" {}", dim(ellip(&d.model, room))));
        }
        body.push(split(&l, &busy, width));
        body.push(split(
            &format!(
                "  {}{}{}",
                dim("R "),
                text(rate(d.read_bps)),
                faint(format!(" · {} iops", count(d.read_iops)))
            ),
            &format!(
                "{}{}{}",
                dim("W "),
                text(rate(d.write_bps)),
                faint(format!(" · {} iops", count(d.write_iops)))
            ),
            width,
        ));
        for (i, m) in s.mounts.iter().enumerate() {
            if m.disk == d.name {
                used[i] = true;
                body.push(mount_line(m, width));
            }
        }
    }
    let mut group = String::new();
    for (i, m) in s.mounts.iter().enumerate() {
        if used[i] {
            continue;
        }
        let g = if m.disk.is_empty() {
            "other".to_string()
        } else {
            m.disk.clone()
        };
        if g != group {
            group = g.clone();
            body.push(BOLD.to_string() + &text(g.replace("zfs:", "ZFS pool ")));
        }
        body.push(mount_line(m, width));
    }
    body
}
fn sensor_name(name: &str) -> String {
    let mut n = name.to_ascii_lowercase();
    for suffix in ["-thermal", "_thermal", "-zone", "_zone", "-temp", "_temp"] {
        if n.ends_with(suffix) {
            let len = n.len() - suffix.len();
            n.truncate(len);
        }
    }
    n
}
fn sensors_body(s: &Snapshot, width: usize) -> Vec<String> {
    let mut ts: Vec<Temp> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for t in &s.temps {
        let n = sensor_name(&t.name);
        if n.contains("idle") || !seen.insert(n.clone()) {
            continue;
        }
        ts.push(Temp {
            name: n,
            celsius: t.celsius,
        });
    }
    ts.sort_by(|a, b| a.name.cmp(&b.name));
    let mut body = Vec::new();
    if !ts.is_empty() {
        let ncol = 1.max(ts.len().min((width + 3) / 22));
        let cw = (width - 3 * (ncol - 1)) / ncol;
        let cells = ts
            .iter()
            .map(|t| {
                split(
                    &dim(ellip(&t.name, cw.saturating_sub(8))),
                    &paint(temp_color(t.celsius), format!("{:.1}°C", t.celsius)),
                    cw,
                )
            })
            .collect::<Vec<_>>();
        body.extend(grid(&cells, ncol, width, 3));
    } else {
        body.push(dim("No temperature sensors"));
    }
    for f in &s.fans {
        let mut v = String::new();
        if f.rpm >= 0 {
            v = text(format!("{} rpm", f.rpm));
        }
        if f.pwm >= 0 {
            v += &(dim(" duty ") + &text(format!("{}%", f.pwm)));
        }
        body.push(kv(&format!("Fan {}", f.name), &v, width));
    }
    for p in &s.power_in {
        let mut v = text(format!("{:.2} V", p.volts));
        if p.amps >= 0.0 {
            v += &(dim(" · ")
                + &text(format!("{:.2} A", p.amps))
                + &dim(" · ")
                + &text(format!("{:.1} W", p.volts * p.amps)));
        }
        body.push(kv("Power in", &v, width));
    }
    let th = throttled(s);
    if !th.is_empty() {
        let parts = th
            .iter()
            .map(|c| format!("{} {}/{}", c.name, c.current, c.max))
            .collect::<Vec<_>>()
            .join(" · ");
        body.push(split(
            &paint(C_WARN, "▲ Throttling"),
            &paint(C_WARN, parts),
            width,
        ));
    } else if !s.cooling.is_empty() {
        body.push(split(
            &dim("Thermal throttling"),
            &paint(C_OK, "none"),
            width,
        ));
    }
    body
}

fn command_text(p: &Process, thread_mode: bool, scroll_x: usize) -> String {
    let full = if thread_mode || p.cmdline.is_empty() {
        p.name.clone()
    } else {
        p.cmdline.clone()
    };
    full.chars().skip(scroll_x).collect()
}
#[allow(clippy::too_many_arguments)]
fn procs_body(
    s: &Snapshot,
    width: usize,
    rows: usize,
    sort: Sort,
    thread_mode: bool,
    two_columns: bool,
    selected: usize,
    scroll_x: usize,
    offset: &mut usize,
) -> Vec<String> {
    let mut ps: Vec<&Process> = s
        .procs
        .iter()
        .filter(|p| thread_mode || !p.cmdline.is_empty())
        .collect();
    let key = |p: &Process| match sort {
        Sort::Mem => p.rss as f64,
        Sort::Io => p.io_read_bps + p.io_write_bps,
        Sort::Cpu => p.cpu_pct,
    };
    ps.sort_by(|a, b| key(b).total_cmp(&key(a)).then_with(|| b.rss.cmp(&a.rss)));
    let selected = selected.min(ps.len().saturating_sub(1));
    let n = rows.saturating_sub(1);
    let use_two_columns = two_columns && width >= 110 && n > 0;
    let page_size = if use_two_columns {
        n.saturating_mul(2)
    } else {
        n
    };
    let visible = page_size.min(ps.len());
    if selected < *offset {
        *offset = selected;
    }
    if visible > 0 && selected >= *offset + visible {
        *offset = selected + 1 - visible;
    }
    #[derive(Clone)]
    struct Col {
        head: &'static str,
        w: usize,
        right: bool,
        drop: usize,
    }
    let cols = [
        Col {
            head: "PID",
            w: 7,
            right: true,
            drop: 9,
        },
        Col {
            head: "USER",
            w: 9,
            right: false,
            drop: 4,
        },
        Col {
            head: "S",
            w: 2,
            right: false,
            drop: 1,
        },
        Col {
            head: "THR",
            w: 4,
            right: true,
            drop: 2,
        },
        Col {
            head: "CPU%",
            w: 6,
            right: true,
            drop: 8,
        },
        Col {
            head: "MEM%",
            w: 6,
            right: true,
            drop: 5,
        },
        Col {
            head: "RSS",
            w: 9,
            right: true,
            drop: 7,
        },
        Col {
            head: "DISK",
            w: 10,
            right: true,
            drop: 6,
        },
        Col {
            head: "HW",
            w: 13,
            right: true,
            drop: 7,
        },
        Col {
            head: "COMMAND",
            w: 0,
            right: false,
            drop: 10,
        },
    ];
    let cores = s.cpu.cores.len().max(1) as f64;
    let line = |table_width: usize,
                p: Option<&&Process>,
                selected_row: bool,
                allow_column_drop: bool|
     -> String {
        let mut active: Vec<Col> = cols.to_vec();
        while allow_column_drop
            && table_width.saturating_sub(active.iter().map(|c| c.w + 1).sum::<usize>()) < 30
            && active.len() > 4
        {
            let mut low = 0;
            for (i, c) in active.iter().enumerate() {
                if c.head != "COMMAND" && c.drop < active[low].drop {
                    low = i;
                }
            }
            active.remove(low);
        }
        let fixed = active.iter().map(|c| c.w + 1).sum::<usize>();
        let cmd_w = 8.max(table_width.saturating_sub(fixed) + 1);
        let mut out = String::new();
        for (i, c) in active.iter().enumerate() {
            let cw = if c.head == "COMMAND" { cmd_w } else { c.w };
            let v = match (c.head, p) {
                (_, None) => {
                    let mut head = c.head.to_string();
                    if c.head == "CPU%" && sort == Sort::Cpu
                        || c.head == "RSS" && sort == Sort::Mem
                        || c.head == "DISK" && sort == Sort::Io
                    {
                        head.push('▾');
                    }
                    if head.ends_with('▾') {
                        BOLD.to_string() + &text(head)
                    } else {
                        dim(head)
                    }
                }
                (_, Some(p)) => match c.head {
                    "PID" => faint(p.pid.to_string()),
                    "USER" => dim(ellip(&p.user, 8)),
                    "S" => {
                        let c = if p.state == "R" {
                            C_OK
                        } else if p.state == "D" {
                            C_BAD
                        } else if p.state == "Z" {
                            C_WARN
                        } else {
                            C_DIM
                        };
                        paint(c, &p.state)
                    }
                    "THR" => dim(p.threads.to_string()),
                    "CPU%" => {
                        let c = p.cpu_pct / cores;
                        paint(
                            if c >= 0.05 { load_color(c) } else { C_DIM },
                            format!("{:.1}", c),
                        )
                    }
                    "MEM%" => dim(format!("{:.1}", p.mem_pct)),
                    "RSS" => text(size(p.rss)),
                    "DISK" => {
                        let io = p.io_read_bps + p.io_write_bps;
                        if io > 0.0 {
                            text(rate(io))
                        } else {
                            faint("—")
                        }
                    }
                    "HW" => {
                        let mut t = hw_tags(&p.tags);
                        if p.gpu_pct >= 0.5 {
                            t += &format!(" {}", paint(C_GPU, pct(p.gpu_pct)));
                        }
                        if t.is_empty() { faint("—") } else { t }
                    }
                    _ => {
                        let mut value = text(command_text(p, thread_mode, scroll_x));
                        if selected_row {
                            value = format!("{}{}{}", bg_ansi(C_KEY_BG), value, RESET);
                        }
                        value
                    }
                },
            };
            if p.is_none() {
                out.push_str(&center(&v, cw));
            } else if c.right {
                out.push_str(&pad_left(&clip_plain(&v, cw), cw));
            } else {
                out.push_str(&fit(&v, cw));
            }
            if i < active.len() - 1 {
                out.push(' ');
            }
        }
        out
    };
    if !use_two_columns {
        let mut out = vec![line(width, None, false, true)];
        for (i, p) in ps.iter().enumerate().skip(*offset).take(visible) {
            out.push(line(width, Some(p), thread_mode && i == selected, true));
        }
        return out;
    }

    // The two-column view is one scrolling window of `page_size` entries,
    // split left/right after the header. Cursor paging stays stable across
    // periodic resampling and sorting.
    let left_width = (width.saturating_sub(3)) / 2;
    let right_width = width.saturating_sub(3 + left_width);
    let make_table = |items: std::slice::Iter<'_, &Process>,
                      first_index: usize,
                      table_width: usize|
     -> Vec<String> {
        let mut table = vec![line(table_width, None, false, false)];
        for (relative, p) in items.enumerate() {
            let index = first_index + relative;
            table.push(line(
                table_width,
                Some(p),
                thread_mode && index == selected,
                false,
            ));
        }
        table
    };
    let start = (*offset).min(ps.len());
    let left_end = (start + n).min(ps.len());
    let right_start = left_end;
    let right_end = (right_start + n).min(ps.len());
    let left = make_table(ps[start..left_end].iter(), start, left_width);
    let right = make_table(ps[right_start..right_end].iter(), right_start, right_width);
    let separator = format!("{} │ {}", fg(border_for(C_TEXT)), RESET);
    let mut out = Vec::with_capacity(n + 1);
    for row in 0..=n {
        let left_line = left.get(row).map(String::as_str).unwrap_or("");
        let right_line = right.get(row).map(String::as_str).unwrap_or("");
        out.push(format!(
            "{}{}{}",
            fit(left_line, left_width),
            separator,
            right_line
        ));
    }
    out
}
fn footer_line(s: &Snapshot, width: usize, sort: Sort, _thread_mode: bool) -> String {
    let key = |k: &str, what: &str| {
        bg_ansi(C_KEY_BG) + BOLD + &paint(C_TEXT, format!(" {k} ")) + &format!(" {}  ", dim(what))
    };
    let l = format!(
        " {}{}{}{}{}{}{}",
        key("q", "quit"),
        key("s", &format!("sort: {}", SORTS[sort as usize])),
        key("c", "CPU"),
        key("m", "memory"),
        key("i", "disk I/O"),
        key("t", "thread/process"),
        key("y", "two/single column")
    );
    let mut r = faint("socmon · every 1s ");
    if !s.is_root {
        r = paint(
            C_WARN,
            "not root: GPU/NPU load and app hardware use are hidden  ",
        ) + &r;
    }
    split(&l, &r, width)
}
#[derive(Clone)]
struct PanelDef {
    title: String,
    meta: String,
    color: Rgb,
    has_fill: bool,
}
fn panel_def(s: &Snapshot, key: &str) -> Option<PanelDef> {
    let meta = |value: String| dim(value);
    Some(match key {
        "cpu" => {
            let temp = temp_for(s, &["cpu", "core", "soc"]);
            let mut m = meta(format!("{} cores · {}", s.cpu.cores.len(), core_summary(s)));
            if temp >= 0.0 {
                m = paint(temp_color(temp), format!("{:.0}°C", temp)) + &dim(" · ") + &m;
            }
            PanelDef {
                title: "Processor".into(),
                meta: m,
                color: C_CPU,
                has_fill: true,
            }
        }
        "mem" => PanelDef {
            title: "Memory".into(),
            meta: meta(size(s.mem.total)),
            color: C_MEM,
            has_fill: true,
        },
        "net" => PanelDef {
            title: "Network".into(),
            meta: meta(format!("{} interfaces", s.interfaces.len())),
            color: C_NET,
            has_fill: true,
        },
        "disk" => PanelDef {
            title: "Storage".into(),
            meta: meta(format!(
                "{} disks · {} filesystems",
                s.disks.len(),
                s.mounts.len()
            )),
            color: C_DISK,
            has_fill: true,
        },
        "sens" => {
            let mut m = String::new();
            let t = temp_for(s, &[]);
            if t > 0.0 {
                m = dim("hottest ") + &paint(temp_color(t), format!("{:.0}°C", t));
            }
            PanelDef {
                title: "Sensors".into(),
                meta: m,
                color: C_SENS,
                has_fill: true,
            }
        }
        "gpu" => {
            let a = accel_clone(s, "GPU")?;
            let mut title = "Graphics".to_string();
            if !s.board.gpu.is_empty() {
                title += &format!(" · {}", s.board.gpu);
            }
            let mut m = String::new();
            if a.cores > 0 {
                m = meta(format!("{} shader cores", a.cores));
            }
            PanelDef {
                title,
                meta: m,
                color: C_GPU,
                has_fill: true,
            }
        }
        "npu" => {
            let a = accel_clone(s, "NPU")?;
            let mut title = "AI Accelerator".to_string();
            if s.board.npu_tops > 0.0 {
                title += &format!(
                    " · {}",
                    if s.board.npu_tops.fract() == 0.0 {
                        format!("{:.0} TOPS", s.board.npu_tops)
                    } else {
                        format!("{:.1} TOPS", s.board.npu_tops)
                    }
                );
            }
            let cores = if a.per_core.is_empty() {
                s.board.npu_cores
            } else {
                a.per_core.len()
            };
            let m = if cores > 1 {
                meta(format!("{} · {} cores", s.board.npu, cores))
            } else {
                meta(s.board.npu.clone())
            };
            PanelDef {
                title,
                meta: m,
                color: C_NPU,
                has_fill: true,
            }
        }
        "media" => {
            let vendor = match s.board.vendor.as_str() {
                "rockchip" => "Rockchip MPP",
                "allwinner" => "Allwinner VE",
                _ => "V4L2",
            };
            PanelDef {
                title: "Video Engines".into(),
                meta: meta(vendor.to_string()),
                color: C_MEDIA,
                has_fill: true,
            }
        }
        _ => None?,
    })
}
fn panel_body(s: &Snapshot, key: &str, width: usize, hist: &History) -> Vec<String> {
    match key {
        "cpu" => cpu_body(s, width, hist),
        "mem" => mem_body(s, width),
        "gpu" => accel_clone(s, "GPU").map_or_else(Vec::new, |a| gpu_body(s, &a, width, hist)),
        "npu" => accel_clone(s, "NPU").map_or_else(Vec::new, |a| npu_body(s, &a, width, hist)),
        "media" => media_body(s, width, hist),
        "net" => net_body(s, width, hist),
        "disk" => disk_body(s, width, hist),
        _ => sensors_body(s, width),
    }
}
fn panel_fill(_s: &Snapshot, key: &str, width: usize, rows: usize, hist: &History) -> Vec<String> {
    let history_fill =
        |title: &str, hkey: &str, top: f64, color: Rgb, fmt: fn(f64) -> String| -> Vec<String> {
            let vals = hist.get(hkey);
            if rows < 3 || vals.len() < 2 {
                return Vec::new();
            }
            let vals = if vals.len() > width {
                &vals[vals.len() - width..]
            } else {
                vals
            };
            let sum = vals.iter().sum::<f64>() / vals.len() as f64;
            let peak = vals.iter().fold(0.0_f64, |a, b| a.max(*b));
            let mut out = vec![
                String::new(),
                split(
                    &dim(format!("{title} · last {}", dur(vals.len() as f64))),
                    &format!(
                        "{}{}{}{}",
                        dim("avg "),
                        text(fmt(sum)),
                        dim("  peak "),
                        text(fmt(peak))
                    ),
                    width,
                ),
            ];
            out.extend(graph(vals, width, rows - 2, top, color));
            out
        };
    match key {
        "cpu" => history_fill("CPU", "cpu", 100.0, HEAT_COLOR, pct),
        "mem" => history_fill("Memory used", "mem", 100.0, C_MEM, pct),
        "gpu" => history_fill("GPU", "gpu", 100.0, HEAT_COLOR, pct),
        "npu" => history_fill("NPU", "npu", 100.0, HEAT_COLOR, pct),
        "media" => history_fill("Busiest engine", "media", 100.0, HEAT_COLOR, pct),
        "sens" => history_fill("Hottest sensor", "temp", 0.0, C_SENS, |v| {
            format!("{v:.0}°C")
        }),
        "net" => {
            if rows < 6 || hist.get("rx").len() < 2 {
                return Vec::new();
            }
            let half = |title: &str, key: &str, color: Rgb, h: usize| -> Vec<String> {
                let vals = hist.get(key);
                let vals = if vals.len() > width {
                    &vals[vals.len() - width..]
                } else {
                    vals
                };
                let peak = vals.iter().fold(0.0_f64, |a, b| a.max(*b));
                let mut out = vec![split(
                    &dim(format!("{title} · last {}", dur(vals.len() as f64))),
                    &format!("{}{}", dim("peak "), text(rate(peak))),
                    width,
                )];
                out.extend(graph(vals, width, h - 1, 0.0, color));
                out
            };
            let h1 = (rows - 1) / 2;
            let mut out = vec![String::new()];
            out.extend(half("Download", "rx", C_NET, h1));
            out.extend(half("Upload", "tx", C_UP, rows - 1 - h1));
            out
        }
        "disk" => {
            if rows < 6 || hist.get("dr").len() < 2 {
                return Vec::new();
            }
            let half = |title: &str, key: &str, color: Rgb, h: usize| -> Vec<String> {
                let vals = hist.get(key);
                let vals = if vals.len() > width {
                    &vals[vals.len() - width..]
                } else {
                    vals
                };
                let peak = vals.iter().fold(0.0_f64, |a, b| a.max(*b));
                let mut out = vec![split(
                    &dim(format!("{title} · last {}", dur(vals.len() as f64))),
                    &format!("{}{}", dim("peak "), text(rate(peak))),
                    width,
                )];
                out.extend(graph(vals, width, h - 1, 0.0, color));
                out
            };
            let h1 = (rows - 1) / 2;
            let mut out = vec![String::new()];
            out.extend(half("Disk read", "dr", C_DISK, h1));
            out.extend(half("Disk write", "dw", C_UP, rows - 1 - h1));
            out
        }
        _ => Vec::new(),
    }
}
fn card(
    title: &str,
    meta: &str,
    color: Rgb,
    mut body: Vec<String>,
    w: usize,
    h: usize,
) -> Vec<String> {
    let inner = w.saturating_sub(4);
    while body.len() < h.saturating_sub(2) {
        body.push(String::new());
    }
    if h >= 2 && body.len() > h - 2 {
        body.truncate(h - 2);
    }
    let border = fg(border_for(color));
    let t = clip_plain(
        &format!(" {}{}{}{} ", BOLD, fg(color), title, RESET),
        w.saturating_sub(6),
    );
    let mut m = String::new();
    if !meta.is_empty() {
        m = format!(" {meta} ");
        if visible_length(&t) + visible_length(&m) + 5 > w {
            m.clear();
        }
    }
    let fill = w.saturating_sub(4 + visible_length(&t) + visible_length(&m));
    let mut out = vec![
        border.clone()
            + "╭─"
            + RESET
            + &t
            + &border.clone()
            + &"─".repeat(fill)
            + RESET
            + &m
            + &border.clone()
            + "─╮"
            + RESET,
    ];
    for line in body {
        let mut row = String::new();
        row.push_str(&border);
        row.push('│');
        row.push_str(RESET);
        row.push(' ');
        row.push_str(&fit(&line, inner));
        row.push(' ');
        row.push_str(&border);
        row.push('│');
        row.push_str(RESET);
        out.push(row);
    }
    out.push(format!(
        "{}╰{}╯{}",
        border,
        "─".repeat(w.saturating_sub(2)),
        RESET
    ));
    out
}

// Give each card a clearly separate, but still muted, frame tint. The title
// remains the brighter panel accent colour.
fn border_for(color: Rgb) -> Rgb {
    if color == C_TEXT {
        C_BORDER
    } else {
        mix(C_BORDER, color, 0.62)
    }
}
fn render_frame(app: &mut App, w: usize, h: usize) -> String {
    let s = app.snapshot.clone();

    let layout: Vec<Vec<&str>> = if w >= 150 {
        let mut mid = vec![];
        for key in ["gpu", "npu", "media"] {
            if panel_def(&s, key).is_some() {
                mid.push(key);
            }
        }
        let mut right = vec!["net", "disk", "sens"];
        if mid.len() < 2 {
            mid.push("disk");
            right = vec!["net", "sens"];
        }
        vec![vec!["cpu", "mem"], mid, right]
    } else if w >= 96 {
        let mut right = vec![];
        for key in ["gpu", "npu", "media"] {
            if panel_def(&s, key).is_some() {
                right.push(key);
            }
        }
        right.extend(["net", "sens"]);
        vec![vec!["cpu", "mem", "disk"], right]
    } else {
        let mut col = vec!["cpu", "mem"];
        for key in ["gpu", "npu", "media"] {
            if panel_def(&s, key).is_some() {
                col.push(key);
            }
        }
        col.extend(["net", "disk", "sens"]);
        vec![col]
    };
    let n = layout.len();
    let cw = (w - (n - 1)) / n;
    let widths: Vec<usize> = (0..n)
        .map(|i| {
            if i == n - 1 {
                w - (n - 1) * (cw + 1)
            } else {
                cw
            }
        })
        .collect();
    let mut bodies: Vec<Vec<Vec<String>>> = vec![Vec::new(); n];
    let mut col_height = vec![0usize; n];
    let mut top_h = 0;
    for (i, col) in layout.iter().enumerate() {
        for key in col {
            let b = panel_body(&s, key, widths[i].saturating_sub(4), &app.history);
            col_height[i] += b.len() + 2;
            bodies[i].push(b);
        }
        top_h = top_h.max(col_height[i]);
    }

    // Reserve enough rows for the fill chart on each column's final card.
    // Without this, a one-line height change can make the spare area disappear,
    // so labels such as "Memory used" and "Hottest sensor" flicker on resize.
    let fill_rows_for = |key: &str| -> usize { if matches!(key, "net" | "disk") { 6 } else { 3 } };
    let avail = h.saturating_sub(1);
    let min_procs = if s.procs.is_empty() { 0 } else { 6 };
    let limit = avail.saturating_sub(min_procs);
    if top_h > limit {
        top_h = if limit >= 14 { limit } else { top_h.min(avail) };
    }
    let shave_order = |key: &str| match key {
        "sens" => 0,
        "disk" => 1,
        "net" => 2,
        "mem" => 3,
        "npu" => 4,
        "gpu" => 5,
        "media" => 6,
        _ => 7,
    };
    let mut cols: Vec<Vec<String>> = Vec::new();
    for (i, col) in layout.iter().enumerate() {
        let last_key = col[col.len() - 1];
        let last_fill_rows = fill_rows_for(last_key);
        let fill_target = top_h.saturating_sub(last_fill_rows);
        for keep in [3, 1] {
            while col_height[i] > fill_target {
                let mut j = None;
                for (k, key) in col.iter().enumerate() {
                    let is_last = k == col.len() - 1;
                    let min_body = if is_last { last_fill_rows } else { keep };
                    if bodies[i][k].len() > min_body
                        && j.is_none_or(|old| shave_order(key) < shave_order(col[old]))
                    {
                        j = Some(k);
                    }
                }
                match j {
                    Some(k) => {
                        bodies[i][k].pop();
                        col_height[i] -= 1;
                    }
                    None => break,
                }
            }
        }
        let last = col.len() - 1;
        let spare = top_h.saturating_sub(col_height[i]);
        if spare > 0
            && panel_def(&s, col[last])
                .map(|p| p.has_fill)
                .unwrap_or(false)
        {
            let fill = panel_fill(
                &s,
                col[last],
                widths[i].saturating_sub(4),
                spare,
                &app.history,
            );
            bodies[i][last].extend(fill);
            col_height[i] += spare;
        }
        let mut lines = Vec::new();
        for (k, key) in col.iter().enumerate() {
            let def = panel_def(&s, key).expect("panel exists");
            let height = if k == last {
                top_h - lines.len()
            } else {
                bodies[i][k].len() + 2
            };
            lines.extend(card(
                &def.title,
                &def.meta,
                def.color,
                bodies[i][k].clone(),
                widths[i],
                height,
            ));
        }
        cols.push(lines);
    }
    let mut lines = Vec::new();
    for r in 0..top_h {
        let mut line = String::new();
        for i in 0..cols.len() {
            if i > 0 {
                line.push(' ');
            }
            if r < cols[i].len() {
                line.push_str(&cols[i][r]);
            } else {
                line.push_str(&" ".repeat(widths[i]));
            }
        }
        lines.push(line);
    }
    let rest = avail.saturating_sub(top_h);
    if rest >= 4 && !s.procs.is_empty() {
        let meta = dim(format!(
            "{} tasks · {} threads · sorted by {}{}",
            s.tasks,
            s.threads,
            SORTS[app.sort as usize],
            if app.show_threads {
                " · thread view"
            } else {
                ""
            }
        ));
        let mut proc_body = card(
            "Processes",
            &meta,
            C_TEXT,
            procs_body(
                &s,
                w.saturating_sub(4),
                rest - 2,
                app.sort,
                app.show_threads,
                app.two_columns,
                app.selected,
                app.scroll_x,
                &mut app.offset,
            ),
            w,
            rest,
        );
        proc_body.truncate(rest);
        lines.extend(proc_body);
    }
    while lines.len() < h - 1 {
        lines.push(String::new());
    }
    if lines.len() > h - 1 {
        lines.truncate(h - 1);
    }
    lines.push(footer_line(&s, w, app.sort, app.show_threads));
    lines
        .iter()
        .map(|l| clip_plain(l, w))
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_ansi_lines(input: &str) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for raw in input.split('\n') {
        let mut style = Style::default();
        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut plain = String::new();
        let mut chars = raw.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\x1b' && chars.peek() == Some(&'[') {
                chars.next();
                let mut sequence = String::new();
                if !plain.is_empty() {
                    spans.push(Span::styled(std::mem::take(&mut plain), style));
                }
                for esc in chars.by_ref() {
                    if esc.is_ascii_alphabetic() {
                        if esc == 'm' {
                            if sequence.is_empty() || sequence == "0" {
                                style = Style::default();
                            } else {
                                let params: Vec<&str> = sequence.split(';').collect();
                                let mut idx = 0;
                                while idx < params.len() {
                                    match params[idx].parse::<u8>().unwrap_or(0) {
                                        0 => style = Style::default(),
                                        1 => style = style.add_modifier(Modifier::BOLD),
                                        22 => style = style.remove_modifier(Modifier::BOLD),
                                        code @ (38 | 48) => {
                                            if params.get(idx + 1) == Some(&"2")
                                                && params.len() >= idx + 5
                                            {
                                                let color = Color::Rgb(
                                                    params[idx + 2].parse().unwrap_or(0),
                                                    params[idx + 3].parse().unwrap_or(0),
                                                    params[idx + 4].parse().unwrap_or(0),
                                                );
                                                style = if code == 38 {
                                                    style.fg(color)
                                                } else {
                                                    style.bg(color)
                                                };
                                                idx += 4;
                                            } else if params.get(idx + 1) == Some(&"5")
                                                && params.len() >= idx + 3
                                            {
                                                let color = Color::Indexed(
                                                    params[idx + 2].parse().unwrap_or(0),
                                                );
                                                style = if code == 38 {
                                                    style.fg(color)
                                                } else {
                                                    style.bg(color)
                                                };
                                                idx += 2;
                                            }
                                        }
                                        code => {
                                            let color = Color::Indexed(code);
                                            style = if (30..=37).contains(&code)
                                                || (90..=97).contains(&code)
                                            {
                                                style.fg(color)
                                            } else {
                                                style.bg(color)
                                            };
                                        }
                                    }
                                    idx += 1;
                                }
                            }
                        }
                        break;
                    } else {
                        sequence.push(esc);
                    }
                }
                continue;
            }
            plain.push(c);
        }
        if !plain.is_empty() {
            spans.push(Span::styled(plain, style));
        }
        lines.push(Line::from(spans));
    }
    lines
}
pub fn draw(f: &mut Frame<'_>, app: &mut App) {
    let area = f.area();
    if area.width == 0 || area.height == 0 {
        return;
    }
    let rendered = render_frame(app, area.width as usize, area.height as usize);
    let lines = parse_ansi_lines(&rendered);
    f.render_widget(Paragraph::new(lines), area);
}
pub fn frame_string(snapshot: Snapshot, width: u16, height: u16, threads: bool) -> String {
    let mut app = App::new(snapshot.clone());
    app.show_threads = threads;
    app.set_snapshot(snapshot);
    let backend = TestBackend::new(width, height);
    let mut terminal = ratatui::Terminal::new(backend).expect("test terminal");
    terminal
        .draw(|frame| draw(frame, &mut app))
        .expect("test draw");
    let mut output = String::new();
    for y in 0..height {
        for x in 0..width {
            output.push_str(terminal.backend().buffer()[(x, y)].symbol());
        }
        output.push('\n');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_24bit_colors_into_ratatui_styles() {
        let _ = set_color_mode("true");
        let lines = parse_ansi_lines(&format!(
            "{}border{} {}{}title{}{}",
            fg(C_BORDER),
            RESET,
            BOLD,
            fg(C_CPU),
            RESET,
            RESET
        ));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].spans.len(), 3);
        assert_eq!(lines[0].spans[0].content, "border");
        assert_eq!(
            lines[0].spans[0].style.fg,
            Some(Color::Rgb(C_BORDER.r, C_BORDER.g, C_BORDER.b))
        );
        assert_eq!(lines[0].spans[1].content, " ");
        assert_eq!(lines[0].spans[2].content, "title");
        assert_eq!(
            lines[0].spans[2].style.fg,
            Some(Color::Rgb(C_CPU.r, C_CPU.g, C_CPU.b))
        );
        assert_eq!(lines[0].spans[2].style.add_modifier, Modifier::BOLD);
    }
}

#[cfg(test)]
mod card_tests {
    use super::*;

    #[test]
    fn card_right_border_uses_panel_border_colour() {
        let _ = set_color_mode("true");
        let border = border_for(C_CPU);
        let rendered = card("Test", "", C_CPU, vec!["body".to_string()], 24, 3);
        let body = parse_ansi_lines(&rendered[1]);
        let last = body[0].spans.last().expect("body spans");
        assert_eq!(last.content, "│");
        assert_eq!(
            last.style.fg,
            Some(Color::Rgb(border.r, border.g, border.b))
        );
    }
}

#[cfg(test)]
mod ghz_tests {
    use super::*;
    #[test]
    fn ghz_value() {
        println!("ghz={}", ghz(4_500_000));
        assert_eq!(ghz(4_500_000), "4.50G");
    }
}

#[cfg(test)]
mod cpu_cell_tests {
    use super::*;
    #[test]
    fn cpu_freq_cell() {
        let _ = set_color_mode("true");
        let cell = pad_left(&text(ghz(4_500_000)), 6);
        println!("{cell:?}");
        assert!(cell.contains('G'));
    }
}
