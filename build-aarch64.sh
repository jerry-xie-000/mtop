#!/usr/bin/env bash
set -euo pipefail

# Make the Poky compiler wrapper's sysroot and tool environment explicit.
# shellcheck disable=SC1091
source /opt/poky/6.0.3/environment-setup-cortexa76-cortexa55-poky-linux
export PATH="/opt/poky/6.0.3/sysroots/x86_64-pokysdk-linux/usr/bin:$PATH"
export RUSTUP_TOOLCHAIN=stable

cargo build --release --target aarch64-unknown-linux-gnu
