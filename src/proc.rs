use crate::model::*;
use crate::util::*;
use std::collections::HashMap;
use std::fs;

#[derive(Clone, Copy, Default)]
pub struct ProcPrev {
    pub ticks: u64,
    pub read: u64,
    pub written: u64,
}

pub fn parse_stat_file(text: &str) -> Option<(i32, String, String, i32, [u64; 6], u64)> {
    let close = text.rfind(") ")?;
    let pid: i32 = text[..close].split('(').next()?.trim().parse().ok()?;
    let name = text[text.find('(')? + 1..close].to_string();
    let after = &text[close + 2..];
    let f: Vec<&str> = after.split_whitespace().collect();
    if f.len() < 22 {
        return None;
    }
    let state = after.split_whitespace().next().unwrap_or("?").to_string();
    let ppid: i32 = after
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let parsed = |idx: usize| f.get(idx).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    // proc stat fields 14, 15, 20, 22, 23 and 24 (after fields 1-3 were removed).
    let vals = [
        parsed(11),
        parsed(12),
        parsed(17),
        parsed(19),
        parsed(20),
        parsed(21),
    ];
    Some((pid, name, state, ppid, vals, 0))
}

pub fn users() -> HashMap<u32, String> {
    let mut out = HashMap::new();
    for line in fs::read_to_string("/etc/passwd")
        .unwrap_or_default()
        .lines()
    {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() >= 3
            && let Ok(uid) = f[2].parse()
        {
            out.insert(uid, f[0].to_string());
        }
    }
    out
}

pub fn sample_tasks(
    root: bool,
    users: &HashMap<u32, String>,
    prev: &mut HashMap<i32, ProcPrev>,
    mem_total: u64,
    threads: bool,
    dt: f64,
) -> Vec<Process> {
    let mut rows = Vec::new();
    let mut dirs: Vec<_> = fs::read_dir("/proc")
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    dirs.sort_by_key(|p| numeric_pid(p));
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
    let clk = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
    let clk = if clk > 0.0 { clk } else { 100.0 };

    for proc_dir in dirs {
        let pid = numeric_pid(&proc_dir);
        if pid <= 0 {
            continue;
        }
        let task_base = proc_dir.join("task");
        let mut task_dirs = fs::read_dir(&task_base)
            .map(|rd| rd.flatten().map(|e| e.path()).collect::<Vec<_>>())
            .unwrap_or_default();
        task_dirs.sort_by_key(|p| numeric_pid(p));
        let aggregate = sample_one(
            &proc_dir,
            &proc_dir.join("task").join(pid.to_string()),
            pid,
            root,
            users,
            prev,
            mem_total,
            page_size,
            clk,
            dt,
            false,
        );
        if let Some(p) = aggregate {
            rows.push(p);
        }
        if !threads || task_dirs.len() <= 1 {
            continue;
        }
        for task_dir in task_dirs {
            let tid = numeric_pid(&task_dir);
            if tid <= 0 || tid == pid {
                continue;
            }
            if let Some(mut row) = sample_one(
                &proc_dir, &task_dir, tid, root, users, prev, mem_total, page_size, clk, dt, true,
            ) {
                row.pid = pid;
                row.tid = tid;
                row.threads = 0;
                rows.push(row);
            }
        }
    }
    rows
}

fn numeric_pid(path: &std::path::Path) -> i32 {
    path.file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.parse().ok())
        .unwrap_or(-1)
}

#[allow(clippy::too_many_arguments)]
fn sample_one(
    proc_dir: &std::path::Path,
    task_dir: &std::path::Path,
    id: i32,
    root: bool,
    users: &HashMap<u32, String>,
    prev: &mut HashMap<i32, ProcPrev>,
    mem_total: u64,
    page_size: u64,
    clk: f64,
    dt: f64,
    is_thread: bool,
) -> Option<Process> {
    let stat_text = fs::read_to_string(task_dir.join("stat")).ok()?;
    let parsed = parse_stat_file(&stat_text)?;
    let (_, name, state, ppid, vals, _) = parsed;
    let status = fs::read_to_string(proc_dir.join("status")).unwrap_or_default();
    let uid = status
        .lines()
        .find_map(|line| {
            let body = line.strip_prefix("Uid:")?;
            body.split_whitespace().nth(1).and_then(|v| v.parse().ok())
        })
        .unwrap_or(0);

    let cmdline = if is_thread {
        String::new()
    } else {
        command_line(&proc_dir.join("cmdline"))
    };
    let (read, written) = if !is_thread || root || uid == current_uid() {
        let io = fs::read_to_string(task_dir.join("io")).unwrap_or_default();
        let get = |needle: &str| {
            io.lines()
                .find_map(|line| {
                    line.strip_prefix(needle)
                        .map(|v| read_u64_s(v.split_whitespace().next().unwrap_or("0")))
                })
                .unwrap_or(0)
        };
        (get("read_bytes:"), get("write_bytes:"))
    } else {
        (0, 0)
    };
    let old = prev.get(&id).copied().unwrap_or(ProcPrev {
        ticks: vals[0] + vals[1],
        read,
        written,
    });
    let ticks = vals[0] + vals[1];
    let scale = |v: u64, before: u64| {
        if dt <= 0.0 {
            0.0
        } else {
            v.saturating_sub(before) as f64 / dt
        }
    };
    let cpu = if dt <= 0.0 {
        0.0
    } else {
        (ticks.saturating_sub(old.ticks)) as f64 / clk / dt * 100.0
    };
    let rss = vals[5] * page_size;
    let virt = vals[4];
    let tags = if (root || uid == current_uid()) && !cmdline.is_empty() {
        fd_tags(task_dir)
    } else {
        Vec::new()
    };
    let row = Process {
        pid: id,
        tid: id,
        ppid,
        uid,
        user: users.get(&uid).cloned().unwrap_or_else(|| uid.to_string()),
        state,
        name,
        cmdline,
        is_thread,
        cpu_pct: cpu,
        mem_pct: pct_of(rss, mem_total),
        rss,
        virt,
        threads: vals[2] as usize,
        io_read_bps: scale(read, old.read),
        io_write_bps: scale(written, old.written),
        total_read: read,
        total_written: written,
        start_time: vals[3],
        tags,
        gpu_pct: 0.0,
        gpu_mem: 0,
    };
    prev.insert(
        id,
        ProcPrev {
            ticks,
            read,
            written,
        },
    );
    Some(row)
}

fn current_uid() -> u32 {
    unsafe { libc::getuid() }
}

fn fd_tags(dir: &std::path::Path) -> Vec<String> {
    let mut tags = std::collections::BTreeSet::new();
    let fds = fs::read_dir(dir.join("fd"))
        .map(|rd| rd.flatten().take(512).collect::<Vec<_>>())
        .unwrap_or_default();
    for fd in fds {
        let target = match fs::read_link(fd.path()) {
            Ok(v) => v.to_string_lossy().into_owned(),
            Err(_) => continue,
        };
        if target.starts_with("/dev/")
            && let Some(tag) = classify_dev(&target)
        {
            tags.insert(tag);
        }
    }
    let mut tags: Vec<String> = tags.into_iter().collect();
    let order = |tag: &str| match tag {
        "VPU" => 0,
        "RGA" => 1,
        "GPU" => 2,
        "NPU" => 3,
        _ => 4,
    };
    tags.sort_by_key(|tag| order(tag));
    tags
}

fn command_line(path: &std::path::Path) -> String {
    let raw = fs::read_to_string(path).unwrap_or_default();
    let mut args: Vec<String> = raw
        .split('\0')
        .filter(|arg| !arg.is_empty())
        .flat_map(|arg| arg.split_whitespace().map(str::to_string))
        .collect();
    if args.is_empty() {
        return String::new();
    }
    args[0] = basename(&args[0]);
    args.join(" ")
}

fn classify_dev(path: &str) -> Option<String> {
    let base = basename(path);
    let lower = path.to_ascii_lowercase();
    if path == "/dev/mpp_service"
        || path == "/dev/cedar_dev"
        || path == "/dev/vpu_service"
        || path == "/dev/hevc_service"
        || lower.starts_with("/dev/rkvdec")
        || lower.starts_with("/dev/rkvenc")
    {
        return Some("VPU".into());
    }
    if path == "/dev/rga" || lower.starts_with("/dev/iep") {
        return Some("RGA".into());
    }
    if path == "/dev/mali0" || lower.starts_with("/dev/pvr") {
        return Some("GPU".into());
    }
    if path == "/dev/rknpu" || path == "/dev/vipcore" || lower.starts_with("/dev/accel/") {
        return Some("NPU".into());
    }
    if lower.starts_with("/dev/video") {
        let name = read_trim(format!("/sys/class/video4linux/{base}/name")).to_ascii_lowercase();
        if ["dec", "enc", "codec", "hantro", "cedrus", "vpu", "jpeg"]
            .iter()
            .any(|part| name.contains(part))
        {
            return Some("VPU".into());
        }
        if name.contains("rga") {
            return Some("RGA".into());
        }
        return Some("CAM".into());
    }
    if lower.starts_with("/dev/dri/") {
        let driver = fs::read_link(format!("/sys/class/drm/{base}/device/driver"))
            .map(|path| basename(&path.to_string_lossy()).to_ascii_lowercase())
            .unwrap_or_default();
        if driver == "rknpu" {
            return Some("NPU".into());
        }
        if ["panfrost", "panthor", "mali", "pvrsrvkm", "powervr", "lima"].contains(&driver.as_str())
        {
            return Some("GPU".into());
        }
    }
    None
}

pub fn task_counts() -> (usize, usize) {
    let mut tasks = 0;
    let mut threads = 0;
    if let Ok(rd) = fs::read_dir("/proc") {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            if name.parse::<i32>().is_ok() {
                tasks += 1;
                threads += fs::read_dir(ent.path().join("task"))
                    .map(|rd| rd.count())
                    .unwrap_or(1);
            }
        }
    }
    (tasks, threads)
}
