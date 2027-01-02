#!/usr/bin/env bash
# 從 WSL 在 Windows 上跑端對端測試（64 位元測全部，32 位元只測能不能打開）。不登錄、不需管理員。
# 設定 USHIAMY_AI_DIR（Windows 路徑，要和 %TEMP% 同一個磁碟）時，也測真的 AI 背景程式。
# 截圖留在 %TEMP%\ushiamy-e2e\shots-x86_64。字根表取自已安裝的官方嘸蝦米。
set -uo pipefail
export WSLENV="${WSLENV:-}:USHIAMY_AI_DIR"
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:${LLVM_MINGW:-$HOME/.local/opt/llvm-mingw}/bin:$PATH"
win=$(cd /mnt/c && cmd.exe /c 'echo %TEMP%' 2>/dev/null | tr -d '\r')\\ushiamy-e2e
dir=$(wslpath "$win"); mkdir -p "$dir"/{tables,app-test,shots-x86_64}
cargo build -q --release -p ushiamy-tip -p ushiamy-e2e \
  --target x86_64-pc-windows-gnullvm --target i686-pc-windows-gnullvm || exit 1
cargo run -q -p ushiamy-engine --example compile -- "${USHIAMY_TAB_DIR:-/mnt/c/Program Files/BoshiamyTIP}" "$dir/tables" || exit 1
status=0
# 代替設定程式，只記下參數。和正式版一樣固定用 64 位元：32 位元的程式檔名有 setup 時，Windows 會要求授權
cp target/x86_64-pc-windows-gnullvm/release/ushiamy-e2e.exe "$dir/app-test/UshiamySetup.exe"
# 兩種架構共用暫用機碼與鍵盤焦點，必須依序執行
for run in "x86_64 full" "x86_64 rich" "i686 open"; do
  read -r arch mode <<< "$run"
  echo "=== $arch $mode"
  cp "target/$arch-pc-windows-gnullvm/release/ushiamy.dll" "$dir/app-test/$arch.dll"
  cp "target/$arch-pc-windows-gnullvm/release/ushiamy-e2e.exe" "$dir/e2e-$arch.exe"
  (cd "$dir" && timeout 60 "./e2e-$arch.exe" "$win\\app-test\\$arch.dll" "$win\\shots-$arch" $mode) || status=1
done
exit $status
