use crate::accel::AccelCollector;
use crate::model::*;
use crate::proc::{ProcPrev, sample_tasks, task_counts, users};
use crate::soc::{detect_board, hostname, os_release};
use crate::sysfs::*;
use crate::util::*;
use std::collections::HashMap;
use std::fs;
use std::time::Instant;

#[derive(Clone, Copy, Default)]
struct CpuTick {
    busy: u64,
    total: u64,
}

pub struct Collector {
    pub board: BoardInfo,
    pub os_name: String,
    last: Option<Instant>,
    prev_cpu: HashMap<String, CpuTick>,
    prev_all: [u64; 8],
    prev_ctxt: [u64; 2],
    core_type: HashMap<usize, String>,
    accel: AccelCollector,
    prev_proc: HashMap<i32, ProcPrev>,
    prev_disk: HashMap<String, DiskDelta>,
    prev_net: HashMap<String, [u64; 8]>,
    users: HashMap<u32, String>,
}

impl Default for Collector {
    fn default() -> Self {
        Self::new()
    }
}

impl Collector {
    pub fn new() -> Self {
        Collector {
            board: detect_board(),
            os_name: os_release(),
            last: None,
            prev_cpu: HashMap::new(),
            prev_all: [0; 8],
            prev_ctxt: [0; 2],
            core_type: core_types(),
            accel: AccelCollector::new(),
            prev_proc: HashMap::new(),
            prev_disk: HashMap::new(),
            prev_net: HashMap::new(),
            users: users(),
        }
    }

    fn cpu(&mut self, dt: f64) -> CpuStat {
        let mut st = CpuStat::default();
        let mut ctxt = 0_u64;
        let mut intr = 0_u64;
        let text = fs::read_to_string("/proc/stat").unwrap_or_default();
        for line in text.lines() {
            let mut fields = line.split_whitespace();
            let label = fields.next().unwrap_or("");
            let values: Vec<u64> = fields.take(8).filter_map(|v| v.parse().ok()).collect();
            match label {
                "procs_running" => st.running = values.first().copied().unwrap_or(0) as usize,
                "procs_blocked" => st.blocked = values.first().copied().unwrap_or(0) as usize,
                "ctxt" => ctxt = values.first().copied().unwrap_or(0),
                "intr" if !values.is_empty() => intr = values[0],
                _ if label.starts_with("cpu") && values.len() >= 8 => {
                    let total: u64 = values.iter().sum();
                    let idle = values[3] + values[4];
                    let cur = CpuTick {
                        busy: total.saturating_sub(idle),
                        total,
                    };
                    let old = self.prev_cpu.get(label).copied().unwrap_or(cur);
                    self.prev_cpu.insert(label.to_string(), cur);
                    let usage = if cur.total > old.total && cur.busy >= old.busy {
                        clamp_pct(
                            (cur.busy - old.busy) as f64 / (cur.total - old.total) as f64 * 100.0,
                        )
                    } else {
                        0.0
                    };
                    if label == "cpu" {
                        st.total = usage;
                        st.times = self.cpu_times(values.try_into().unwrap());
                    } else if let Ok(id) = label[3..].parse::<usize>() {
                        let base = format!("/sys/devices/system/cpu/{label}/cpufreq");
                        st.cores.push(Core {
                            id,
                            usage,
                            freq_khz: read_int(format!("{base}/scaling_cur_freq")).unwrap_or(0),
                            max_khz: read_int(format!("{base}/cpuinfo_max_freq")).unwrap_or(0),
                            core_type: self.core_type.get(&id).cloned().unwrap_or_default(),
                        });
                    }
                }
                _ => {}
            }
        }
        if self.prev_ctxt[0] > 0
            && dt > 0.0
            && ctxt >= self.prev_ctxt[0]
            && intr >= self.prev_ctxt[1]
        {
            st.ctxt_rate = (ctxt - self.prev_ctxt[0]) as f64 / dt;
            st.intr_rate = (intr - self.prev_ctxt[1]) as f64 / dt;
        }
        self.prev_ctxt = [ctxt, intr];
        st.clusters = clusters(&st.cores);
        for cluster in &st.clusters {
            for cpu in &cluster.cpus {
                if let Some(core) = st.cores.iter_mut().find(|core| &core.id == cpu)
                    && core.core_type.is_empty()
                {
                    core.core_type = cluster.core_type.clone();
                }
            }
        }
        st
    }

    fn cpu_times(&mut self, raw: [u64; 8]) -> CpuTimes {
        let old = self.prev_all;
        self.prev_all = raw;
        let mut delta = [0.0; 8];
        let mut total = 0.0;
        for i in 0..8 {
            delta[i] = raw[i].saturating_sub(old[i]) as f64;
            total += delta[i];
        }
        if old[0] == 0 || total == 0.0 {
            return CpuTimes::default();
        }
        let p = |v: f64| v / total * 100.0;
        CpuTimes {
            user: p(delta[0] + delta[1]),
            system: p(delta[2]),
            iowait: p(delta[4]),
            irq: p(delta[5] + delta[6]),
            steal: p(delta[7]),
        }
    }

    pub fn sample(&mut self, with_threads: bool) -> Snapshot {
        let now = Instant::now();
        let dt = self
            .last
            .map(|last| now.duration_since(last).as_secs_f64())
            .unwrap_or(0.0);
        self.last = Some(now);
        let mem = parse_meminfo();
        let mut s = Snapshot {
            time: local_time_string(),
            board: self.board.clone(),
            os: self.os_name.clone(),
            hostname: hostname(),
            cpu: self.cpu(dt),
            mem,
            is_root: unsafe { libc::geteuid() } == 0,
            ..Default::default()
        };
        if with_threads {
            s.procs = sample_tasks(
                s.is_root,
                &self.users,
                &mut self.prev_proc,
                s.mem.total,
                true,
                dt,
            );
            (s.tasks, s.threads) = task_counts();
        } else {
            s.procs = sample_tasks(
                s.is_root,
                &self.users,
                &mut self.prev_proc,
                s.mem.total,
                false,
                dt,
            );
            (s.tasks, s.threads) = task_counts();
        }
        s.accelerators = self.accel.sample(dt, &s.procs);
        s.media_engines = self.accel.media_sample(&s.procs);
        (s.temps, s.fans, s.cooling, s.power_in) = sensors();
        (s.interfaces, s.net_rx_bytes_per_s, s.net_tx_bytes_per_s) =
            interfaces(&mut self.prev_net, dt);
        s.gateway = gateway();
        s.dns = dns_server();
        (s.tcp_established, s.tcp_listening) = tcp_counts();
        (s.disks, s.disk_read_bytes_per_s, s.disk_write_bytes_per_s) =
            disks(&mut self.prev_disk, dt);
        s.mounts = mounts();
        if let Some((total, used)) = root_fs() {
            s.disk_total = total;
            s.disk_used = used;
        }
        let uptime = read_trim("/proc/uptime")
            .split_whitespace()
            .next()
            .map(read_float)
            .unwrap_or(0.0);
        s.uptime_s = uptime;
        let load: Vec<f64> = read_trim("/proc/loadavg")
            .split_whitespace()
            .take(3)
            .map(|v| v.parse().unwrap_or(0.0))
            .collect();
        let n = 3.min(load.len());
        s.loadavg[..n].copy_from_slice(&load[..n]);
        s
    }
}

fn clusters(cores: &[Core]) -> Vec<Cluster> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/sys/devices/system/cpu/cpufreq") {
        for ent in rd.flatten() {
            let policy = ent.file_name().to_string_lossy().into_owned();
            if !policy.starts_with("policy") {
                continue;
            }
            let base = format!("/sys/devices/system/cpu/cpufreq/{policy}");
            let mut c = Cluster {
                governor: read_trim(format!("{base}/scaling_governor")),
                cur_khz: read_int(format!("{base}/scaling_cur_freq")).unwrap_or(0),
                min_khz: read_int(format!("{base}/cpuinfo_min_freq")).unwrap_or(0),
                max_khz: read_int(format!("{base}/cpuinfo_max_freq")).unwrap_or(0),
                cap_khz: read_int(format!("{base}/scaling_max_freq")).unwrap_or(0),
                ..Default::default()
            };
            let mut sum = 0.0;
            let mut count = 0;
            for token in read_trim(format!("{base}/related_cpus")).split_whitespace() {
                if let Ok(id) = token.parse::<usize>() {
                    c.cpus.push(id);
                    if let Some(core) = cores.iter().find(|core| core.id == id) {
                        sum += core.usage;
                        count += 1;
                        if c.core_type.is_empty() {
                            c.core_type = core.core_type.clone();
                        }
                    }
                }
            }
            if count > 0 {
                c.usage = sum / count as f64;
            }
            if !c.cpus.is_empty() {
                out.push(c);
            }
        }
    }
    if out.is_empty() {
        for core in cores {
            out.push(Cluster {
                cpus: vec![core.id],
                core_type: core.core_type.clone(),
                cur_khz: core.freq_khz,
                max_khz: core.max_khz,
                usage: core.usage,
                ..Default::default()
            });
        }
    }
    // socmon displays clusters by the first related CPU, so little cores such
    // as A55 cpu0-3 appear before big cores such as A76 cpu4-5/cpu6-7.
    out.sort_by_key(|cluster| cluster.cpus.first().copied().unwrap_or(usize::MAX));
    out
}

fn root_fs() -> Option<(u64, u64)> {
    let cpath = std::ffi::CString::new("/").ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(cpath.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let b = st.f_bsize.max(st.f_frsize) as u64;
    Some((
        st.f_blocks as u64 * b,
        st.f_blocks.saturating_sub(st.f_bfree) as u64 * b,
    ))
}

fn local_time_string() -> String {
    unsafe {
        let epoch = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&epoch, &mut tm).is_null() {
            return String::new();
        }
        format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
}
