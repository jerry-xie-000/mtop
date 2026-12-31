# mtop

[中文说明](README.zh-CN.md)

A Linux SoC monitor built with **Rust + ratatui**. `mtop` is inspired by the
UI and dashboard layout of [`socmon`](https://github.com/anand34577/socmon),
but is an independent Rust implementation. It shows CPU clusters, memory,
GPU/NPU/devfreq devices, media engines, network, storage, sensors, and tasks.
It reads Linux interfaces directly—`/proc`, `/sys`, debugfs and device-tree—
without a daemon.

![mtop dashboard](docs/images/dashboard.png)

## Highlights

- btop-style TUI with 24-bit RGB colors and compact card layout
- CPU cluster clocks, governors, caps, load, context switches and per-core usage
- Memory apps/cache/free breakdown, swap, zram and CMA details
- GPU/NPU/devfreq load, clock and temperature where the driver exposes them
- Rockchip MPP / Allwinner VE media engine status when available
- Network interfaces, rates, addresses, gateway/DNS and TCP counts
- Disks, filesystem usage, I/O rates and thermal sensors
- Process view with CPU, RSS, disk I/O and hardware-device tags
- `t` kernel-thread view and `y` two-column process table
- JSON snapshots and reproducible text frames for debugging or automation

## Quick start

```bash
cargo run --release
```

The dashboard assumes at least a 100-column terminal. Press `q` or `Esc` to quit.

### Keyboard

| Key | Action |
| --- | --- |
| `t` | Toggle process/kernel-thread view |
| `y` | Toggle two-column/single-column process table |
| `Up` / `Down`, `k` / `j` | Move the task cursor |
| `Left` / `Right` | Scroll long thread names and commands |
| `PageUp` / `PageDown`, `Home` / `End` | Move by page or jump to first/last row |
| `s` | Cycle sort order: CPU, memory, disk I/O |
| `c`, `m`, `i` | Sort by CPU, memory, or disk I/O directly |
| `q`, `Esc`, `Ctrl+C` | Quit |

The footer shows the current sort mode and both `t` / `y` actions.

### Mouse selection and copying

`mtop` does not capture mouse events, so the terminal's native selection stays
available. Select text such as a PID or command with the mouse, then copy using
your terminal shortcut (`Ctrl+Shift+C` on many Linux terminals, `Cmd+C` on
macOS terminals). The program has no internal clipboard command.

### Command line

```bash
# Live dashboard, refreshing once per second
mtop

# Change the refresh interval
mtop --interval 500ms

# Print one pretty JSON snapshot and exit
mtop --once > snapshot.json

# Render a plain-text frame at a fixed size
mtop --frame 160x40

# Force/disable 24-bit color
mtop --color true
mtop --color 256
```

`--color auto` follows `COLORTERM`; the default is `true`.

## Target SoCs and graceful fallback

`mtop` is designed primarily for Rockchip and Allwinner Linux boards. Built-in
profiles cover:

| SoC | CPU | GPU | NPU |
| --- | --- | --- | --- |
| Rockchip RK3588 | 4×A76 + 4×A55 | Mali-G610 MP4 | RKNPU, 6 TOPS, 3 cores |
| Rockchip RK3576 | 4×A72 + 4×A53 | Mali-G52 MC3 | RKNPU, 6 TOPS, 2 cores |
| Rockchip RK3566 / RK3568 | 4×A55 | Mali-G52 2EE | RKNPU, 0.8 TOPS, 1 core |
| Allwinner A733 | 2×A76 + 6×A55 | IMG BXM-4-64 | VIP9000, 3 TOPS, 1 core |
| Allwinner A527 / T527 | 8×A55 | Mali-G57 MC1 | VIP, 2 TOPS, 1 core |

The panels use device-tree, cpufreq, devfreq, debugfs, MPP/VE and hwmon data
where the vendor kernel exposes them. On other Linux systems, `mtop` still
provides generic CPU, memory, network, storage, sensor and task panels;
accelerator cards report “not detected” when the kernel does not expose the
relevant interface.

Root privileges may expose additional GPU/NPU load and hardware-block users
because some counters and file-descriptor details are restricted by the kernel.

The process `HW` column reports devices that a process currently holds open
(for example `/dev/mpp_service`, `/dev/rga` or `/dev/rknpu`). It is therefore
per-process permission-aware: use `sudo mtop` to inspect processes owned by
other users. Global AI/media utilization can still be shown without root.

## Reference project

`mtop` uses `socmon` as the reference for its dashboard organization, panel
concepts, process-column behavior, and Rockchip/Allwinner-focused data sources.
It is not a Go-to-Rust line-by-line port; the terminal renderer, key handling,
JSON model, and build workflow are implemented in Rust with `ratatui`.

## Build

### Native build

```bash
cargo build --release
./target/release/mtop
```

### Yocto / Poky ARM64

The repository includes a Poky 6.0.3 configuration for RK-class ARM64 boards:

```bash
./build-aarch64.sh
```

The resulting binary is:

```text
target/aarch64-unknown-linux-gnu/release/mtop
```

Copy and run it on the board:

```bash
scp target/aarch64-unknown-linux-gnu/release/mtop board:/usr/local/bin/
ssh board 'mtop'
```

If your SDK is installed elsewhere, edit
[.cargo/config.toml](.cargo/config.toml) or source the SDK environment before
running `cargo build`.

## Development

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Useful checks without entering the full-screen UI:

```bash
cargo run -- --once --frame 160x40
```

## License

MIT. See [LICENSE](LICENSE).
