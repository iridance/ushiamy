#!/usr/bin/env bash
# 建置 dist/UshiamySetup.exe。需要 rustup 與 llvm-mingw（見 README）。
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:${LLVM_MINGW:-$HOME/.local/opt/llvm-mingw}/bin:$PATH"
cargo build --release -p ushiamy-tip \
  --target x86_64-pc-windows-gnullvm --target i686-pc-windows-gnullvm
cargo build --release -p ushiamy-setup -p ushiamy-ai --target x86_64-pc-windows-gnullvm
mkdir -p dist
cp target/x86_64-pc-windows-gnullvm/release/ushiamy-setup.exe dist/UshiamySetup.exe
cp target/x86_64-pc-windows-gnullvm/release/ushiamy-ai.exe dist/
ls -l dist
