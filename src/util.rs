use std::fs;
use std::path::Path;

pub fn read_trim<P: AsRef<Path>>(path: P) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim_end_matches(['\0', '\n'])
        .trim()
        .to_string()
}

pub fn read_int<P: AsRef<Path>>(path: P) -> Option<i64> {
    let s = read_trim(path).split(['\t', ' ']).next()?.to_string();
    s.parse().ok()
}

pub fn read_u64<P: AsRef<Path>>(path: P) -> Option<u64> {
    let s = read_trim(path).split(['\t', ' ']).next()?.to_string();
    s.parse().ok()
}

pub fn read_float(s: &str) -> f64 {
    s.trim().parse().unwrap_or(0.0)
}

pub fn read_i64(s: &str) -> i64 {
    s.trim().parse().unwrap_or(0)
}

pub fn read_u64_s(s: &str) -> u64 {
    s.trim().parse().unwrap_or(0)
}

pub fn is_dir<P: AsRef<Path>>(path: P) -> bool {
    Path::new(path.as_ref()).is_dir()
}

pub fn clamp_pct(v: f64) -> f64 {
    v.clamp(0.0, 100.0)
}

pub fn basename(link_target: &str) -> String {
    link_target.rsplit('/').next().unwrap_or("").to_string()
}

pub fn pct_of(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        used as f64 / total as f64 * 100.0
    }
}
