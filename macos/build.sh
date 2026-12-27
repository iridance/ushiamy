#!/bin/bash
# 在 macOS 上建置 dist/Ushiamy.pkg（Apple 晶片與 Intel 通用）。需要 Xcode Command Line Tools。
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=12.0
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
targets=(aarch64-apple-darwin x86_64-apple-darwin)

cargo build --locked --release -p ushiamy-mac --bin Ushiamy "${targets[@]/#/--target=}"

work=target/mac
rm -rf "$work"
app="$work/root/Ushiamy.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist
lipo -create $(printf 'target/%s/release/Ushiamy ' "${targets[@]}") -output "$app/Contents/MacOS/Ushiamy"
sed "s/VERSION/$version/" macos/bundle/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
# 引擎內嵌小麥注音的詞庫（MIT），散布時要附上聲明
cp -R assets/Ushiamy.icns LICENSE engine/data/LICENSE-McBopomofo.txt macos/bundle/*.lproj "$app/Contents/Resources/"
tiffutil -cathidpicheck assets/menu.png assets/menu@2x.png -out "$app/Contents/Resources/menu.tiff"
# 沒有開發者憑證，用 ad-hoc 簽章（Apple 晶片必須有簽章才能執行）
codesign --force --sign - "$app"
codesign --verify --strict "$app"

# 不允許 Installer 把新版裝到別處的同名 .app 上
pkgbuild --analyze --root "$work/root" "$work/component.plist"
plutil -replace 0.BundleIsRelocatable -bool NO "$work/component.plist"
pkgbuild --root "$work/root" --component-plist "$work/component.plist" --scripts macos/pkg/scripts \
  --identifier io.github.iridance.inputmethod.Ushiamy --version "$version" \
  --install-location "/Library/Input Methods" "$work/component.pkg"
productbuild --distribution macos/pkg/distribution.xml --resources macos/pkg/resources \
  --package-path "$work" dist/Ushiamy.pkg
ls -lh dist/Ushiamy.pkg
