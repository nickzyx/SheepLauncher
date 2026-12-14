#!/usr/bin/env bash
set -euo pipefail

git submodule update --init libraries/libnbtplusplus
if [[ "$(uname -s)" == Linux ]]; then
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends ninja-build extra-cmake-modules \
    qt6-base-dev qt6-networkauth-dev libqt6opengl6-dev cmark libcmark-dev libqrencode-dev \
    libtomlplusplus-dev libarchive-dev pkg-config
  export JAVA_HOME="${JAVA_HOME_17_X64}"
  export CC=clang CXX=clang++
else
  brew install cmake ninja qtbase qtnetworkauth extra-cmake-modules cmark \
    qrencode tomlplusplus libarchive pkgconf openjdk@17
  JAVA_HOME="$(brew --prefix openjdk@17)/libexec/openjdk.jdk/Contents/Home"
  export JAVA_HOME
  set -- -DCMAKE_PREFIX_PATH="$(brew --prefix libarchive)" "$@"
fi
cmake -S . -B build/sheep -G Ninja \
  -DSHEEP_BACKEND=ON -DBUILD_TESTING=OFF -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_POLICY_VERSION_MINIMUM=3.5 "$@"
