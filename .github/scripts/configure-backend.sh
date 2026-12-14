#!/usr/bin/env bash
set -euo pipefail

git submodule update --init libraries/libnbtplusplus
if [[ "$(uname -s)" == Linux ]]; then
  # Match Homebrew LLVM 23. Older checks conflict over const and automatic moves.
  key="$(mktemp)"
  curl -fsSL https://apt.llvm.org/llvm-snapshot.gpg.key -o "$key"
  echo "8b2a587ffd672c4687e7581dad4b2f6c1bb2ad6b480cd9771ba2ff48e0b8c75d  $key" | sha256sum -c -
  sudo install -m 644 "$key" /etc/apt/keyrings/llvm.asc
  echo 'deb [signed-by=/etc/apt/keyrings/llvm.asc] https://apt.llvm.org/resolute/ llvm-toolchain-resolute-23 main' |
    sudo tee /etc/apt/sources.list.d/llvm.list
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends clang-23 clang-tidy-23 ninja-build extra-cmake-modules \
    qt6-base-dev qt6-networkauth-dev libqt6opengl6-dev cmark libcmark-dev libqrencode-dev \
    libtomlplusplus-dev libarchive-dev pkg-config
  export JAVA_HOME="${JAVA_HOME_17_X64}"
  export CC=clang-23 CXX=clang++-23
  echo /usr/lib/llvm-23/bin >> "$GITHUB_PATH"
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
