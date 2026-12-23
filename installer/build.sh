#!/usr/bin/env sh
# Builds the Windows installer: target/installer/printai-setup-<version>.exe.
# Needs NSIS (`sudo apt install nsis`) and the x86_64-pc-windows-gnu target.
set -eu
cd "$(dirname "$0")/.."
version=$(cargo pkgid -p printai | sed 's/.*[#@]//')
cargo build --release --target x86_64-pc-windows-gnu -p printai
mkdir -p target/installer
out="$PWD/target/installer/printai-setup-$version.exe"
makensis -V2 -INPUTCHARSET UTF8 \
  -DVERSION="$version" \
  -DEXE="$PWD/target/x86_64-pc-windows-gnu/release/printai.exe" \
  -DICON="$PWD/assets/icon/printai.ico" \
  -DOUT="$out" \
  installer/printai.nsi
echo "$out"
