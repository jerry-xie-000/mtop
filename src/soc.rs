use crate::model::BoardInfo;
use crate::util::read_trim;
use std::fs;

struct Profile {
    name: &'static str,
    vendor: &'static str,
    matches: &'static [&'static str],
    cpu: &'static str,
    gpu: &'static str,
    npu: &'static str,
    npu_tops: f64,
    npu_cores: usize,
}

const PROFILES: [Profile; 5] = [
    Profile {
        name: "RK3588",
        vendor: "rockchip",
        matches: &["rk3588"],
        cpu: "4xA76 + 4xA55",
        gpu: "Mali-G610 MP4",
        npu: "RKNPU",
        npu_tops: 6.0,
        npu_cores: 3,
    },
    Profile {
        name: "RK3576",
        vendor: "rockchip",
        matches: &["rk3576"],
        cpu: "4xA72 + 4xA53",
        gpu: "Mali-G52 MC3",
        npu: "RKNPU",
        npu_tops: 6.0,
        npu_cores: 2,
    },
    Profile {
        name: "RK3566",
        vendor: "rockchip",
        matches: &["rk3566", "rk3568"],
        cpu: "4xA55",
        gpu: "Mali-G52 2EE",
        npu: "RKNPU",
        npu_tops: 0.8,
        npu_cores: 1,
    },
    Profile {
        name: "Allwinner A733",
        vendor: "allwinner",
        matches: &["a733", "sun60i"],
        cpu: "2xA76 + 6xA55",
        gpu: "IMG BXM-4-64",
        npu: "VIP9000",
        npu_tops: 3.0,
        npu_cores: 1,
    },
    Profile {
        name: "Allwinner A527/T527",
        vendor: "allwinner",
        matches: &["a527", "t527", "sun55i"],
        cpu: "8xA55",
        gpu: "Mali-G57 MC1",
        npu: "VIP",
        npu_tops: 2.0,
        npu_cores: 1,
    },
];

const BOARD_NAMES: [(&str, &str); 8] = [
    ("cubie-a7a", "Radxa Cubie A7A"),
    ("cubie-a7s", "Radxa Cubie A7S"),
    ("cubie-a5e", "Radxa Cubie A5E"),
    ("rock-5b", "Radxa ROCK 5B"),
    ("rock-5a", "Radxa ROCK 5A"),
    ("rock-4d", "Radxa ROCK 4D"),
    ("rock-3a", "Radxa ROCK 3A"),
    ("rock-3c", "Radxa ROCK 3C"),
];

pub fn detect_board() -> BoardInfo {
    let mut board = BoardInfo {
        model: read_trim("/proc/device-tree/model"),
        kernel: read_trim("/proc/sys/kernel/osrelease"),
        ..Default::default()
    };
    let raw = format!(
        "{} {}",
        read_trim("/proc/device-tree/compatible"),
        board.model
    );
    let hay = raw.to_ascii_lowercase().replace(' ', "-");
    board.board = BOARD_NAMES
        .iter()
        .find(|(needle, _)| hay.contains(needle))
        .map(|(_, name)| name.to_string())
        .unwrap_or_default();
    for p in PROFILES {
        if p.matches.iter().any(|needle| hay.contains(needle)) {
            board.soc = p.name.into();
            board.vendor = p.vendor.into();
            board.cpu = p.cpu.into();
            board.gpu = p.gpu.into();
            board.npu = p.npu.into();
            board.npu_tops = p.npu_tops;
            board.npu_cores = p.npu_cores;
            return board;
        }
    }
    board.soc = "unknown".into();
    if board.model.is_empty() {
        board.model = hostname();
    }
    board
}

pub fn hostname() -> String {
    fs::read_to_string("/proc/sys/kernel/hostname")
        .unwrap_or_default()
        .trim()
        .to_string()
}

pub fn os_release() -> String {
    let text = fs::read_to_string("/etc/os-release").unwrap_or_default();
    text.lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map(|s| s.trim_matches('"').to_string())
        .unwrap_or_default()
}
