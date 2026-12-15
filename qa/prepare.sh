#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
cd "$(dirname "$0")/.."
build="$PWD/build/qa"
mkdir -p "$build"
if [[ ! -x "$build/venv/bin/python" ]]; then
    uv --no-config venv --python 3.13 "$build/venv"
fi
uv --no-config pip install --python "$build/venv/bin/python" 'vncdotool==1.2.0'
swiftc -O -module-cache-path "$build/swift-cache" qa/vision.swift -o "$build/vision"
qa/build-sheep.sh "$@"
