#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
cd "$(dirname "$0")/.."
prefix=$(brew --prefix)
export JAVA_HOME="${SHEEP_BUILD_JDK:-$prefix/opt/openjdk@17/libexec/openjdk.jdk/Contents/Home}"
unset SHEEP_MSA_APP_NAME SHEEP_IMGUR_CLIENT_ID SHEEP_CURSEFORGE_API_KEY
build="$PWD/build/qa/sheep"
case "${1:---accounts}" in
  --offline) unset LAUNCHER_MSA_CLIENT_ID ;;
  --accounts)
    build="$PWD/build/qa/account-sheep"
    # The OAuth application ID is public. Never import a user's account file.
    if [[ -z "${LAUNCHER_MSA_CLIENT_ID:-}" && -f build/sheep/CMakeCache.txt ]]; then
      LAUNCHER_MSA_CLIENT_ID=$(sed -n 's/^Launcher_MSA_CLIENT_ID:STRING=//p' build/sheep/CMakeCache.txt)
    fi
    : "${LAUNCHER_MSA_CLIENT_ID:?Set your registered Microsoft public client ID}"
    export LAUNCHER_MSA_CLIENT_ID
    ;;
  *) echo "Usage: $0 [--accounts|--offline]" >&2; exit 2 ;;
esac
cmake -S . -B "$build" -G Ninja -DSHEEP_BACKEND=ON -DSHEEP_QA_PACK_FIXTURES=ON -DBUILD_TESTING=OFF \
    -DCMAKE_PREFIX_PATH="$prefix/opt/libarchive" -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
    -DCMAKE_BUILD_TYPE=Release -DLauncher_MSA_CLIENT_ID= -DLauncher_CURSEFORGE_API_KEY= \
    -DLauncher_IMGUR_CLIENT_ID= -DMACOSX_SPARKLE_UPDATE_FEED_URL=
cmake --build "$build" --target sheep-backend --parallel "${CMAKE_BUILD_PARALLEL_LEVEL:-5}"
cargo build --locked --offline --manifest-path launcher/minecraft-workspace/Cargo.toml \
    --target-dir build/sheep/cargo --bin minecraft-workspace
install -m755 build/sheep/cargo/debug/minecraft-workspace "$build/SheepLauncher"
rm -rf -- "$build/SheepLauncher.app"
make -s -C branding/macos BUILD="$build" app
