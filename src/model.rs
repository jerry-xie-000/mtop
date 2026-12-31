use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
pub struct BoardInfo {
    pub model: String,
    pub board: String,
    pub soc: String,
    pub vendor: String,
    pub cpu: String,
    pub gpu: String,
    pub npu: String,
    pub npu_tops: f64,
    pub npu_cores: usize,
    pub kernel: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Core {
    pub id: usize,
    pub usage: f64,
    pub freq_khz: i64,
    pub max_khz: i64,
    pub core_type: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Cluster {
    pub cpus: Vec<usize>,
    pub core_type: String,
    pub governor: String,
    pub cur_khz: i64,
    pub min_khz: i64,
    pub max_khz: i64,
    pub cap_khz: i64,
    pub usage: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CpuTimes {
    pub user: f64,
    pub system: f64,
    pub iowait: f64,
    pub irq: f64,
    pub steal: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CpuStat {
    pub total: f64,
    pub times: CpuTimes,
    pub cores: Vec<Core>,
    pub clusters: Vec<Cluster>,
    pub running: usize,
    pub blocked: usize,
    pub ctxt_rate: f64,
    pub intr_rate: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MemStat {
    pub total: u64,
    pub used: u64,
    pub free: u64,
    pub available: u64,
    pub cached: u64,
    pub buffers: u64,
    pub shared: u64,
    pub dirty: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub cma_total: u64,
    pub cma_free: u64,
    pub zram_orig: u64,
    pub zram_compr: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Accel {
    pub kind: String,
    pub name: String,
    pub load: f64,
    pub estimated: bool,
    pub per_core: Vec<f64>,
    pub freq_hz: i64,
    pub min_hz: i64,
    pub max_hz: i64,
    pub governor: String,
    pub temperature: f64,
    pub cores: usize,
    pub mem_used: u64,
    pub mem_peak: u64,
    pub mem_total: u64,
    pub driver: String,
    pub info: String,
    pub note: String,
    pub state: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MediaBlock {
    pub name: String,
    pub role: String,
    pub dev: String,
    pub status: String,
    pub busy: f64,
    pub freq_hz: i64,
    pub estimated: bool,
    pub holders: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Temp {
    pub name: String,
    pub celsius: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Fan {
    pub name: String,
    pub rpm: i64,
    pub pwm: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Cooling {
    pub name: String,
    pub current: i64,
    pub max: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct PowerIn {
    pub name: String,
    pub volts: f64,
    pub amps: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Iface {
    pub name: String,
    pub kind: String,
    pub physical: bool,
    pub driver: String,
    pub master: String,
    pub ports: Vec<String>,
    pub up: bool,
    pub carrier: bool,
    pub state: String,
    pub ips: Vec<String>,
    pub speed_mbps: i64,
    pub duplex: String,
    pub mtu: i64,
    pub signal_dbm: i64,
    pub mac: String,
    pub rx_bytes_per_s: f64,
    pub tx_bytes_per_s: f64,
    pub rx_total: u64,
    pub tx_total: u64,
    pub errors: u64,
    pub drops: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Disk {
    pub name: String,
    pub kind: String,
    pub model: String,
    pub size: u64,
    pub read_bps: f64,
    pub write_bps: f64,
    pub read_iops: f64,
    pub write_iops: f64,
    pub utilization: f64,
    pub temperature: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Mount {
    pub path: String,
    pub source: String,
    pub fs: String,
    pub disk: String,
    pub total: u64,
    pub used: u64,
    pub avail: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Process {
    pub pid: i32,
    pub tid: i32,
    pub ppid: i32,
    pub uid: u32,
    pub user: String,
    pub state: String,
    pub name: String,
    pub cmdline: String,
    pub is_thread: bool,
    pub cpu_pct: f64,
    pub mem_pct: f64,
    pub rss: u64,
    pub virt: u64,
    pub threads: usize,
    pub io_read_bps: f64,
    pub io_write_bps: f64,
    pub total_read: u64,
    pub total_written: u64,
    pub start_time: u64,
    pub tags: Vec<String>,
    pub gpu_pct: f64,
    pub gpu_mem: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Snapshot {
    pub time: String,
    pub board: BoardInfo,
    pub os: String,
    pub hostname: String,
    pub uptime_s: f64,
    pub loadavg: [f64; 3],
    pub cpu: CpuStat,
    pub mem: MemStat,
    pub accelerators: Vec<Accel>,
    pub media_engines: Vec<MediaBlock>,
    pub temps: Vec<Temp>,
    pub fans: Vec<Fan>,
    pub cooling: Vec<Cooling>,
    pub power_in: Vec<PowerIn>,
    pub interfaces: Vec<Iface>,
    pub gateway: String,
    pub dns: String,
    pub tcp_established: usize,
    pub tcp_listening: usize,
    pub net_rx_bytes_per_s: f64,
    pub net_tx_bytes_per_s: f64,
    pub disks: Vec<Disk>,
    pub mounts: Vec<Mount>,
    pub disk_read_bytes_per_s: f64,
    pub disk_write_bytes_per_s: f64,
    pub disk_total: u64,
    pub disk_used: u64,
    pub tasks: usize,
    pub threads: usize,
    pub is_root: bool,
    pub procs: Vec<Process>,
}

impl Snapshot {
    pub fn accel(&self, kind: &str) -> Option<&Accel> {
        self.accelerators.iter().find(|accel| accel.kind == kind)
    }
}
