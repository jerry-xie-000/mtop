# mtop

[English](README.md)

`mtop` 是一个使用 **Rust + ratatui** 实现的 Linux SoC 监控工具，界面和仪表盘
布局参考 [`socmon`](https://github.com/anand34577/socmon)，但它是独立的 Rust
实现。它直接读取 `/proc`、`/sys`、debugfs 和设备树数据，实时展示 CPU、内存、
GPU/NPU/devfreq、媒体引擎、网络、存储、传感器和任务信息，不需要后台服务。

![mtop 仪表盘](docs/images/dashboard.png)

## 功能

- btop 风格 TUI，支持 24-bit RGB 颜色和紧凑卡片布局
- CPU 集群频率、governor、cap 状态、负载、上下文切换和每个核心的使用率
- 内存 apps/cache/free、swap、zram、CMA 等信息
- 驱动暴露时显示 GPU/NPU/devfreq 的负载、频率和温度
- 支持 Rockchip MPP / Allwinner VE 媒体引擎状态
- 网卡速率、IP、gateway/DNS、TCP 连接数
- 磁盘、文件系统用量、I/O 速率和温度传感器
- 进程视图包含 CPU、RSS、磁盘 I/O 和硬件设备标签
- `t` 切换内核线程视图，`y` 切换进程表两列/单列
- 支持 JSON 快照和固定尺寸文本 frame，便于自动化与调试

## 快速开始

```bash
cargo run --release
```

建议终端宽度至少 100 列。按 `q` 或 `Esc` 退出。

### 快捷键

| 按键 | 说明 |
| --- | --- |
| `t` | 切换进程 / 内核线程视图 |
| `y` | 切换进程表两列 / 单列 |
| `↑` / `↓`，`k` / `j` | 移动任务光标 |
| `←` / `→` | 横向滚动长线程名或命令 |
| `PageUp` / `PageDown`，`Home` / `End` | 上下翻页，跳到首行/末行 |
| `s` | 循环切换排序：CPU、内存、磁盘 I/O |
| `c`、`m`、`i` | 分别按 CPU、内存、磁盘 I/O 排序 |
| `q`、`Esc`、`Ctrl+C` | 退出 |

底部状态栏会显示当前排序方式，以及 `t` / `y` 的作用。

### 鼠标选择与复制

`mtop` 不捕获鼠标事件，因此终端自带的选择功能可以正常使用。可以直接用鼠标选择
PID、命令等内容，再用终端快捷键复制；多数 Linux 终端是 `Ctrl+Shift+C`，macOS
终端通常是 `Cmd+C`。程序本身没有内置剪贴板命令。

### 命令行

```bash
# 默认每秒刷新一次
mtop

# 修改刷新间隔
mtop --interval 500ms

# 输出一次 JSON 快照后退出
mtop --once > snapshot.json

# 输出指定尺寸的一帧文本界面
mtop --frame 160x40

# 控制颜色模式
mtop --color true
mtop --color 256
```

`--color auto` 会跟随 `COLORTERM`；默认值为 `true`。

## 目标 SoC 与通用回退

`mtop` 主要面向 Rockchip 和 Allwinner Linux 板卡，内置以下配置：

| SoC | CPU | GPU | NPU |
| --- | --- | --- | --- |
| Rockchip RK3588 | 4×A76 + 4×A55 | Mali-G610 MP4 | RKNPU，6 TOPS，3 核心 |
| Rockchip RK3576 | 4×A72 + 4×A53 | Mali-G52 MC3 | RKNPU，6 TOPS，2 核心 |
| Rockchip RK3566 / RK3568 | 4×A55 | Mali-G52 2EE | RKNPU，0.8 TOPS，1 核心 |
| Allwinner A733 | 2×A76 + 6×A55 | IMG BXM-4-64 | VIP9000，3 TOPS，1 核心 |
| Allwinner A527 / T527 | 8×A55 | Mali-G57 MC1 | VIP，2 TOPS，1 核心 |

面板会根据 vendor kernel 暴露的接口，读取 device-tree、cpufreq、devfreq、
debugfs、MPP/VE 和 hwmon 数据。其他 Linux 系统仍然可以使用通用 CPU、内存、
网络、存储、传感器和进程面板；如果内核没有暴露加速器接口，GPU/NPU 卡片会显示
“未检测到”。

部分 GPU/NPU 负载和硬件块使用信息需要 root 权限，因为 debugfs 和其他进程的
fd 信息受内核权限限制。

进程表中的 `HW` 列显示进程当前打开的硬件设备，例如 `/dev/mpp_service`、
`/dev/rga`、`/dev/rknpu`。它按进程权限判断：要查看其他用户的进程请使用
`sudo mtop`。全局 AI/媒体负载即使没有 root 也可能正常显示。

## 参考项目

`mtop` 参考了 `socmon` 的仪表盘组织方式、面板概念、进程列行为，以及针对
Rockchip/Allwinner 的数据源设计。它不是逐行 Go-to-Rust 移植；终端渲染、按键
处理、JSON 数据模型和构建流程均使用 Rust 与 `ratatui` 独立实现。

## 构建

### 本机构建

```bash
cargo build --release
./target/release/mtop
```

### Yocto / Poky ARM64 交叉编译

仓库内置 Poky 6.0.3 的 RK 类 ARM64 配置：

```bash
./build-aarch64.sh
```

生成文件：

```text
target/aarch64-unknown-linux-gnu/release/mtop
```

复制到板卡运行：

```bash
scp target/aarch64-unknown-linux-gnu/release/mtop board:/usr/local/bin/
ssh board 'mtop'
```

如果 SDK 安装路径不同，请修改
[.cargo/config.toml](.cargo/config.toml)，或先 source SDK 环境脚本再执行
`cargo build`。

## 开发检查

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

不进入全屏界面时的调试方式：

```bash
cargo run -- --once --frame 160x40
```

## 许可证

MIT，详见 [LICENSE](LICENSE)。
