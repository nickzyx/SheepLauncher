#!/bin/bash
# Called only after integration_build.py prepares the preview source.
set -euo pipefail
src=$1
cache=$2
build="$cache/objects"
prefix=$(brew --prefix)
export JAVA_HOME="${SHEEP_BUILD_JDK:-$prefix/opt/openjdk@17/libexec/openjdk.jdk/Contents/Home}"
if [[ -z "${LAUNCHER_MSA_CLIENT_ID:-}" && -f build/sheep/CMakeCache.txt ]]; then
    LAUNCHER_MSA_CLIENT_ID=$(sed -n 's/^Launcher_MSA_CLIENT_ID:STRING=//p' build/sheep/CMakeCache.txt)
    export LAUNCHER_MSA_CLIENT_ID
fi
: "${LAUNCHER_MSA_CLIENT_ID:?Configure the local public Microsoft application ID first}"
unset SHEEP_CURSEFORGE_API_KEY SHEEP_IMGUR_CLIENT_ID
cd "$src"
cmake -S . -B "$build" -G Ninja -DSHEEP_BACKEND=ON -DBUILD_TESTING=OFF \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="$prefix/opt/libarchive" \
    -DCMAKE_POLICY_VERSION_MINIMUM=3.5
cmake --build "$build" --target sheep-backend --parallel "${CMAKE_BUILD_PARALLEL_LEVEL:-6}"
cargo build --locked --offline --manifest-path launcher/minecraft-workspace/Cargo.toml \
    --target-dir "$build/cargo" --bin minecraft-workspace
stage=$(mktemp -d "$cache/package.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
install -m755 "$build/cargo/debug/minecraft-workspace" "$stage/SheepLauncher"
install -m755 "$build/sheep-backend" "$stage/sheep-backend"
ln -s "$build/jars" "$stage/jars"
make -s -C branding/macos BUILD="$stage" app
app=SheepLauncher.app
contents="$stage/$app/Contents"
mv "$contents/MacOS/jars" "$contents/Resources/jars"
ln -s ../Resources/jars "$contents/MacOS/jars"
for jar in JavaCheck NewLaunch NewLaunchLegacy; do
    test -s "$contents/MacOS/jars/$jar.jar"
done
for exe in SheepLauncher sheep-backend; do
    test -x "$contents/MacOS/$exe"
    cmp "$stage/$exe" "$contents/MacOS/$exe"
done
plutil -lint "$contents/Info.plist"
codesign --force --sign - "$stage/$app"
codesign --verify --strict "$stage/$app"
if [[ -d "$cache/$app" ]]; then
    mv "$cache/$app" "$stage/previous.app"
fi
if ! mv "$stage/$app" "$cache/$app"; then
    if [[ -d "$stage/previous.app" ]]; then mv "$stage/previous.app" "$cache/$app"; fi
    exit 1
fi
