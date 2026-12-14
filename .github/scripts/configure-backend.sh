#!/usr/bin/env bash
set -euo pipefail

git submodule update --init libraries/libnbtplusplus
brew install cmake ninja qtbase qtnetworkauth extra-cmake-modules cmark \
  qrencode tomlplusplus libarchive pkgconf openjdk@17
JAVA_HOME="$(brew --prefix openjdk@17)/libexec/openjdk.jdk/Contents/Home"
export JAVA_HOME
cmake -S . -B build/sheep -G Ninja \
  -DSHEEP_BACKEND=ON -DBUILD_TESTING=OFF -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_PREFIX_PATH="$(brew --prefix libarchive)" -DCMAKE_POLICY_VERSION_MINIMUM=3.5 "$@"
