#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# Only invoked inside the Tart guest, through tart exec.
set -euo pipefail
umask 077
test -f "$HOME/SheepQA/.guest-only"
cd "$HOME/SheepQA/runtime"
[[ "${1:-}" == sheep ]] || exit 2
exe="$PWD/SheepLauncher.app/Contents/MacOS/SheepLauncher"
data="$HOME/SheepQA/sheep"
instance="$data/instances/Seed"
if [[ "${2:-}" == reset && -f "$instance/instance.cfg" ]]; then
  # Only reset the display name of the runner's synthetic fixture, never the account.
  grep -Eq '^name=(WoolTest|woolproof)$' "$instance/instance.cfg"
  sed -i '' 's/^name=woolproof$/name=WoolTest/' "$instance/instance.cfg"
fi
if [[ ! -e "$instance/instance.cfg" ]]; then
  mkdir -p "$instance/.minecraft" "$data/meta/net.minecraft"
  chmod 700 "$data"
  printf 'InstanceType=OneSix\nname=WoolTest\niconKey=grass\n' > "$instance/instance.cfg"
  printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1","important":true}]}' > "$instance/mmc-pack.json"
  printf '%s\n' '{"formatVersion":1,"uid":"net.minecraft","name":"Minecraft","versions":[{"version":"1.21.1","type":"release","recommended":true,"releaseTime":"2024-08-08T00:00:00Z"}]}' > "$data/meta/net.minecraft/index.json"
fi

# Preserve existing Sheep settings.
prefs="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/library"
mkdir -p "$prefs"
if [[ ! -e "$prefs/launcher.cfg" ]]; then
  printf 'InstRenamingMode=MetadataOnly\n' > "$prefs/launcher.cfg"
fi
if [[ ! -e "$data/sheeplauncher.cfg" ]]; then
  printf '[General]\nInstRenamingMode=MetadataOnly\n' > "$data/sheeplauncher.cfg"
fi
if [[ "${2:-}" == reset ]]; then exit 0; fi
export SHEEP_DATA_DIR="$HOME/SheepQA/sheep"
export DYLD_FRAMEWORK_PATH="$PWD/lib"
export DYLD_LIBRARY_PATH="$PWD/lib"
export QT_PLUGIN_PATH="$PWD/plugins"
export QT_QPA_PLATFORM_PLUGIN_PATH="$PWD/plugins/platforms"
exec "$exe"
