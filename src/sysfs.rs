use crate::model::*;
use crate::util::*;
use std::collections::HashMap;
use std::fs;

pub const ARM_PARTS: &[(&str, &str)] = &[
    ("0xd03", "A53"),
    ("0xd04", "A35"),
    ("0xd05", "A55"),
    ("0xd07", "A57"),
    ("0xd08", "A72"),
    ("0xd09", "A73"),
    ("0xd0a", "A75"),
    ("0xd0b", "A76"),
    ("0xd0d", "A77"),
    ("0xd41", "A78"),
    ("0xd46", "A510"),
    ("0xd47", "A710"),
    ("0xd4d", "A715"),
    ("0xd80", "A520"),
    ("0xd81", "A720"),
];

pub fn core_types() -> HashMap<usize, String> {
    let mut out = HashMap::new();
    let mut cpu = -1;
    for line in fs::read_to_string("/proc/cpuinfo")
        .unwrap_or_default()
        .lines()
    {
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim();
            let v = v.trim();
            if k == "processor" {
                cpu = v.parse().unwrap_or(-1);
            } else if k == "CPU part"
                && cpu >= 0
                && let Some((_, typ)) = ARM_PARTS
                    .iter()
                    .find(|(code, _)| code.eq_ignore_ascii_case(v))
            {
                out.insert(cpu as usize, typ.to_string());
            }
        }
    }
    out
}

pub fn parse_meminfo() -> MemStat {
    let mut m = MemStat::default();
    let get = |needle: &str| -> u64 {
        fs::read_to_string("/proc/meminfo")
            .unwrap_or_default()
            .lines()
            .find_map(|line| {
                let (key, val) = line.split_once(':')?;
                (key == needle)
                    .then(|| read_u64_s(val.split_whitespace().next().unwrap_or("0")) * 1024)
            })
            .unwrap_or(0)
    };
    m.total = get("MemTotal");
    m.free = get("MemFree");
    m.available = get("MemAvailable");
    m.buffers = get("Buffers");
    m.cached = get("Cached").saturating_add(get("SReclaimable"));
    m.shared = get("Shmem");
    m.dirty = get("Dirty");
    m.swap_total = get("SwapTotal");
    m.swap_used = get("SwapTotal").saturating_sub(get("SwapFree"));
    m.cma_total = get("CmaTotal");
    m.cma_free = get("CmaFree");
    m.zram_orig = get("Zswap") + get("Zswapped");
    let zram_total = fs::read_dir("/sys/block")
        .map(|ents| {
            ents.filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().starts_with("zram"))
                .count()
        })
        .unwrap_or(0);
    if zram_total > 0 {
        m.zram_orig = get("Zswapped");
        m.zram_compr = fs::read_to_string("/sys/block/zram0/mm_stat")
            .unwrap_or_default()
            .split_whitespace()
            .nth(1)
            .map(read_u64_s)
            .unwrap_or(0);
    }
    m.used = m.total.saturating_sub(m.available);
    m
}

pub fn sensors() -> (Vec<Temp>, Vec<Fan>, Vec<Cooling>, Vec<PowerIn>) {
    let mut temps = Vec::new();
    let mut fans = Vec::new();
    let mut cooling = Vec::new();
    let mut power = Vec::new();
    if let Ok(ents) = fs::read_dir("/sys/class/thermal") {
        for ent in ents.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            let base = format!("/sys/class/thermal/{name}");
            if name.starts_with("thermal_zone") {
                if let Some(v) = read_int(format!("{base}/temp")) {
                    temps.push(Temp {
                        name: read_trim(format!("{base}/type")),
                        celsius: v as f64 / 1000.0,
                    });
                }
            } else if name.starts_with("cooling_device") {
                let cur = read_int(format!("{base}/cur_state")).unwrap_or(0);
                let max = read_int(format!("{base}/max_state")).unwrap_or(0);
                if max > 0 {
                    cooling.push(Cooling {
                        name: read_trim(format!("{base}/type")),
                        current: cur,
                        max,
                    });
                }
            }
        }
    }
    if let Ok(ents) = fs::read_dir("/sys/class/hwmon") {
        for ent in ents.flatten() {
            let dir = ent.file_name().to_string_lossy().into_owned();
            let base = format!("/sys/class/hwmon/{dir}");
            let name = read_trim(format!("{base}/name"));
            if (name == "nvme" || name == "drivetemp")
                && let Some(v) = read_int(format!("{base}/temp1_input"))
            {
                let n = temps.iter().filter(|t| t.name.starts_with(&name)).count();
                temps.push(Temp {
                    name: format!("{name}{n}"),
                    celsius: v as f64 / 1000.0,
                });
            }
            if (name.contains("psy") || name.contains("vin"))
                && let Some(mv) = read_int(format!("{base}/in0_input"))
                && mv > 0
            {
                power.push(PowerIn {
                    name: name.clone(),
                    volts: mv as f64 / 1000.0,
                    amps: read_int(format!("{base}/curr1_input"))
                        .map(|ma| ma as f64 / 1000.0)
                        .unwrap_or(-1.0),
                });
            }
            let rpm = read_int(format!("{base}/fan1_input"));
            let pwm = read_int(format!("{base}/pwm1"));
            if rpm.is_some() || pwm.is_some() {
                fans.push(Fan {
                    name: name.clone(),
                    rpm: rpm.unwrap_or(-1),
                    pwm: pwm.map(|p| p * 100 / 255).unwrap_or(-1),
                });
            }
        }
    }
    (temps, fans, cooling, power)
}

#[derive(Clone, Copy, Default)]
pub struct DiskDelta(pub u64, pub u64, pub u64, pub u64, pub u64, pub u64);

pub fn disks(prev: &mut HashMap<String, DiskDelta>, dt: f64) -> (Vec<Disk>, f64, f64) {
    let mut out = Vec::new();
    let mut total_read = 0.0;
    let mut total_write = 0.0;
    let text = fs::read_to_string("/proc/diskstats").unwrap_or_default();
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 14 {
            continue;
        }
        let name = f[2].to_string();
        let vals: Vec<u64> = f[3..18].iter().filter_map(|v| v.parse().ok()).collect();
        if vals.len() < 10 {
            continue;
        }
        let excluded = ["loop", "ram", "zram", "dm-", "sr", "fd", "nbd", "mtd"]
            .iter()
            .any(|p| name.starts_with(p))
            || name.contains("boot")
            || name.contains("rpmb");
        let partition = read_int(format!("/sys/class/block/{name}/partition")).unwrap_or(0) > 0;
        let size = read_u64(format!("/sys/class/block/{name}/size")).unwrap_or(0) * 512;
        if excluded || partition || size == 0 {
            continue;
        }
        let now = DiskDelta(vals[2] * 512, vals[6] * 512, vals[0], vals[4], vals[9], 0);
        let old = prev.get(&name).copied().unwrap_or(now);
        let scale = |v: u64, old: u64| {
            if dt <= 0.0 {
                0.0
            } else {
                v.saturating_sub(old) as f64 / dt
            }
        };
        let kind = if name.starts_with("nvme") {
            "NVMe"
        } else if name.starts_with("mmcblk") {
            if read_trim(format!("/sys/class/block/{name}/device/type")) == "SD" {
                "SD card"
            } else {
                "eMMC"
            }
        } else if name.starts_with("sd") {
            "SATA"
        } else if name.starts_with("md") {
            "RAID"
        } else {
            "Disk"
        };
        let model = [
            format!("/sys/class/block/{name}/device/model"),
            format!("/sys/class/block/{name}/device/name"),
        ]
        .iter()
        .map(read_trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default();
        let rd = scale(now.0, old.0);
        let wr = scale(now.1, old.1);
        total_read += rd;
        total_write += wr;
        out.push(Disk {
            name: name.clone(),
            kind: kind.into(),
            model,
            size,
            read_bps: rd,
            write_bps: wr,
            read_iops: scale(now.2, old.2),
            write_iops: scale(now.3, old.3),
            utilization: scale(now.5, old.4),
            temperature: disk_temperature(&name),
        });
        prev.insert(name, now);
    }
    (out, total_read, total_write)
}

fn disk_temperature(name: &str) -> f64 {
    let base = format!("/sys/class/block/{name}");
    for root in [
        format!("{base}/device/hwmon"),
        format!("{base}/device/device/hwmon"),
        format!("{base}/hwmon"),
    ] {
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with("hwmon")
                    && let Some(temp) = read_int(entry.path().join("temp1_input"))
                {
                    return temp as f64 / 1000.0;
                }
            }
        }
    }
    -1.0
}

pub fn mounts() -> Vec<Mount> {
    const REAL: [&str; 14] = [
        "ext2", "ext3", "ext4", "xfs", "btrfs", "f2fs", "vfat", "exfat", "ntfs", "ntfs3",
        "fuseblk", "zfs", "jfs", "bcachefs",
    ];
    let mut by_key: HashMap<String, Mount> = HashMap::new();
    for line in fs::read_to_string("/proc/mounts")
        .unwrap_or_default()
        .lines()
    {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 4 {
            continue;
        }
        let (source, path, fs) = (unescape_mount(f[0]), unescape_mount(f[1]), f[2].to_string());
        if !REAL.contains(&fs.as_str()) {
            continue;
        }
        if [
            "/proc",
            "/sys",
            "/dev",
            "/run",
            "/snap",
            "/var/lib/docker",
            "/var/lib/containers",
            "/var/lib/kubelet",
        ]
        .iter()
        .any(|prefix| path == *prefix || path.starts_with(&format!("{prefix}/")))
        {
            continue;
        }
        let device = match stat_device(&path) {
            Some(value) => value,
            None => continue,
        };
        let disk = if fs == "zfs" {
            source.split('/').next().unwrap_or("").to_string()
        } else {
            block_disk_by_device(device).unwrap_or_default()
        };
        let key = if fs == "zfs" {
            format!("zfs:{disk}")
        } else {
            device.to_string()
        };
        if by_key
            .get(&key)
            .is_some_and(|previous| previous.path.len() <= path.len())
        {
            continue;
        }
        let (total, free, avail) = statvfs(&path);
        if total == 0 {
            continue;
        }
        by_key.insert(
            key,
            Mount {
                path,
                source,
                fs,
                total,
                used: total.saturating_sub(free),
                avail,
                disk,
            },
        );
    }
    let mut out: Vec<Mount> = by_key.into_values().collect();
    out.sort_by(|a, b| {
        (a.path != "/")
            .cmp(&(b.path != "/"))
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

fn stat_device(path: &str) -> Option<u64> {
    let cpath = std::ffi::CString::new(path).ok()?;
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    (unsafe { libc::stat(cpath.as_ptr(), &mut st) } == 0).then_some(st.st_dev as u64)
}

fn block_disk_by_device(device: u64) -> Option<String> {
    let major = ((device >> 8) & 0xfff) | ((device >> 32) & !0xfff);
    let minor = (device & 0xff) | ((device >> 12) & !0xff);
    let link = fs::read_link(format!("/sys/dev/block/{major}:{minor}"))
        .ok()
        .map(|path| basename(&path.to_string_lossy()).to_string())?;
    Some(block_disk(&link, 0))
}

fn block_disk(name: &str, depth: usize) -> String {
    let base = format!("/sys/class/block/{name}");
    if depth < 4
        && fs::read_dir(format!("{base}/slaves"))
            .map(|entries| entries.count() > 0)
            .unwrap_or(false)
        && let Some(first) = fs::read_dir(format!("{base}/slaves"))
            .ok()
            .and_then(|mut entries| entries.next())
            .and_then(|entry| entry.ok())
    {
        return block_disk(&first.file_name().to_string_lossy(), depth + 1);
    }
    if read_int(format!("{base}/partition")).unwrap_or(0) > 0
        && let Ok(real) = fs::canonicalize(&base)
    {
        return real
            .parent()
            .and_then(|parent| parent.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| name.to_string());
    }
    name.to_string()
}

fn unescape_mount(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let hex: String = chars.by_ref().take(3).collect();
            if let Ok(v) = u8::from_str_radix(&hex, 16) {
                out.push(v as char);
                continue;
            }
        }
        out.push(c);
    }
    out
}

fn statvfs(path: &str) -> (u64, u64, u64) {
    let cpath = match std::ffi::CString::new(path) {
        Ok(v) => v,
        Err(_) => return (0, 0, 0),
    };
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(cpath.as_ptr(), &mut st) };
    if rc != 0 || st.f_blocks == 0 {
        return (0, 0, 0);
    }
    let b = st.f_bsize.max(st.f_frsize) as u64;
    (
        st.f_blocks as u64 * b,
        st.f_bfree as u64 * b,
        st.f_bavail as u64 * b,
    )
}

pub fn interfaces(prev: &mut HashMap<String, [u64; 8]>, dt: f64) -> (Vec<Iface>, f64, f64) {
    const VIRTUAL_IF: [&str; 21] = [
        "lo", "docker", "veth", "br-", "tap", "fwbr", "fwpr", "fwln", "virbr", "lxc", "tun", "p2p",
        "dummy", "sit", "ip6tnl", "gre", "erspan", "can", "wg", "cni", "flannel",
    ];
    let ips = ip_map();
    let mut out = Vec::new();
    let mut physical_rx = 0.0;
    let mut physical_tx = 0.0;
    let mut all_rx = 0.0;
    let mut all_tx = 0.0;
    let text = fs::read_to_string("/proc/net/dev").unwrap_or_default();
    for line in text.lines().skip(2) {
        let Some((name_raw, rest)) = line.split_once(':') else {
            continue;
        };
        let f: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        if f.len() < 16 {
            continue;
        }
        let name = name_raw.trim().to_string();
        let virtual_if = VIRTUAL_IF.iter().any(|prefix| name.starts_with(prefix));
        let base = format!("/sys/class/net/{name}");
        let physical = std::path::Path::new(&format!("{base}/device")).exists();
        if virtual_if || (!physical && ips.get(&name).is_none_or(Vec::is_empty)) {
            continue;
        }
        let old = prev
            .get(&name)
            .copied()
            .unwrap_or([f[0], f[8], f[2], f[10], f[3], f[11], 0, 0]);
        let scale = |now: u64, before: u64| {
            if dt <= 0.0 {
                0.0
            } else {
                now.saturating_sub(before) as f64 / dt
            }
        };
        let rx = scale(f[0], old[0]);
        let tx = scale(f[8], old[1]);
        let operstate = read_trim(format!("{base}/operstate"));
        let carrier = read_trim(format!("{base}/carrier")) == "1";
        let up = operstate == "up" || (operstate == "unknown" && carrier);
        let carrier = carrier && operstate != "dormant";
        let driver = fs::read_link(format!("{base}/device/driver"))
            .map(|path| basename(&path.to_string_lossy()).to_string())
            .unwrap_or_default();
        let master = fs::read_link(format!("{base}/master"))
            .map(|path| basename(&path.to_string_lossy()).to_string())
            .unwrap_or_default();
        let mut kind = "virtual".to_string();
        let mut ports = Vec::new();
        let mut signal = -256;
        if std::path::Path::new(&format!("{base}/wireless")).exists()
            || std::path::Path::new(&format!("{base}/phy80211")).exists()
        {
            kind = "Wi-Fi".into();
            signal = wifi_signal(&name);
        } else if is_dir(format!("{base}/bridge")) {
            kind = "bridge".into();
            ports = fs::read_dir(format!("{base}/brif"))
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|entry| entry.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
        } else if is_dir(format!("{base}/bonding")) {
            kind = "bond".into();
            ports = read_trim(format!("{base}/bonding/slaves"))
                .split_whitespace()
                .map(str::to_string)
                .collect();
        } else if std::path::Path::new(&format!("/proc/net/vlan/{name}")).exists() {
            kind = "VLAN".into();
        } else if physical {
            kind = "Ethernet".into();
        }
        let mut speed = 0;
        let mut duplex = String::new();
        if carrier && (physical || kind == "bond") {
            speed = read_int(format!("{base}/speed")).unwrap_or(0).max(0);
            duplex = read_trim(format!("{base}/duplex"));
        }
        out.push(Iface {
            name: name.clone(),
            kind: kind.clone(),
            physical,
            driver: driver.clone(),
            mac: read_trim(format!("{base}/address")),
            master,
            ports,
            up,
            carrier,
            speed_mbps: speed,
            duplex,
            mtu: read_int(format!("{base}/mtu")).unwrap_or(0),
            signal_dbm: signal,
            ips: ips.get(&name).cloned().unwrap_or_default(),
            rx_bytes_per_s: rx,
            tx_bytes_per_s: tx,
            rx_total: f[0],
            tx_total: f[8],
            errors: f[2] + f[10],
            drops: f[3] + f[11],
            state: operstate,
        });
        if physical {
            physical_rx += rx;
            physical_tx += tx;
        }
        all_rx += rx;
        all_tx += tx;
        prev.insert(name, [f[0], f[8], f[2], f[10], f[3], f[11], 0, 0]);
    }
    let (mut total_rx, mut total_tx) = if out.iter().any(|it| it.physical) {
        (physical_rx, physical_tx)
    } else {
        (all_rx, all_tx)
    };
    out.sort_by(|a, b| b.carrier.cmp(&a.carrier).then_with(|| a.name.cmp(&b.name)));
    let _ = &mut total_rx;
    let _ = &mut total_tx;
    (out, total_rx, total_tx)
}

fn ip_map() -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    unsafe {
        let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut head) != 0 || head.is_null() {
            return out;
        }
        let mut current = head;
        while !current.is_null() {
            let item = &*current;
            let name = if item.ifa_name.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(item.ifa_name)
                    .to_string_lossy()
                    .into_owned()
            };
            if !item.ifa_addr.is_null() && (*item.ifa_addr).sa_family as i32 == libc::AF_INET {
                let addr = &*(item.ifa_addr as *const libc::sockaddr_in);
                let octets = addr.sin_addr.s_addr.to_ne_bytes();
                let address = format!("{}.{}.{}.{}", octets[0], octets[1], octets[2], octets[3]);
                let mut prefix = 0;
                if !item.ifa_netmask.is_null() {
                    let mask = &*(item.ifa_netmask as *const libc::sockaddr_in);
                    for byte in mask.sin_addr.s_addr.to_ne_bytes() {
                        prefix += byte.count_ones();
                    }
                }
                out.entry(name)
                    .or_default()
                    .push(format!("{address}/{prefix}"));
            }
            current = item.ifa_next;
        }
        libc::freeifaddrs(head);
    }
    for addresses in out.values_mut() {
        addresses.sort();
        addresses.dedup();
    }
    out
}

fn wifi_signal(name: &str) -> i64 {
    for line in fs::read_to_string("/proc/net/wireless")
        .unwrap_or_default()
        .lines()
        .skip(2)
    {
        if let Some((iface, rest)) = line.split_once(':')
            && iface.trim() == name
        {
            return read_i64(rest.split_whitespace().nth(2).unwrap_or("-256"));
        }
    }
    -256
}

pub fn gateway() -> String {
    for line in fs::read_to_string("/proc/net/route")
        .unwrap_or_default()
        .lines()
        .skip(1)
    {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() > 2
            && f[0] != "lo"
            && f[1] == "00000000"
            && let Ok(raw) = u32::from_str_radix(f[2], 16)
        {
            return format!(
                "{}.{}.{}.{}",
                raw & 255,
                raw >> 8 & 255,
                raw >> 16 & 255,
                raw >> 24 & 255
            );
        }
    }
    String::new()
}

pub fn dns_server() -> String {
    fs::read_to_string("/etc/resolv.conf")
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() > 1 && f[0] == "nameserver").then(|| f[1].to_string())
        })
        .unwrap_or_default()
}

pub fn tcp_counts() -> (usize, usize) {
    let count_status = |path: &str, needle: &str| {
        fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .skip(1)
            .filter(|l| l.split_whitespace().nth(3) == Some(needle))
            .count()
    };
    let est = count_status("/proc/net/tcp", "01") + count_status("/proc/net/tcp6", "01");
    let listen = count_status("/proc/net/tcp", "0A") + count_status("/proc/net/tcp6", "0A");
    (est, listen)
}
