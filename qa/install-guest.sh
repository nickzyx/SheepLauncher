#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# Executed by tart exec before Sheep starts.
set -euo pipefail
umask 077
archive="/Volumes/My Shared Files/payload/apps.tar"
test -f "$archive"
test ! -L "$HOME/SheepQA"
if [[ ! -d "$HOME/SheepQA" ]]; then
    mkdir "$HOME/SheepQA"
    touch "$HOME/SheepQA/.guest-only"
fi
cd "$HOME/SheepQA"
test -f .guest-only

# LaunchServices can restore the previous QA app on login. Ask only the old
# guest runtime to quit, before moving its files and launching our fresh build.
if test -x runtime/SheepLauncher.app/Contents/MacOS/SheepLauncher; then
    for attempt in {1..12}; do
        previous=$(osascript -l JavaScript -e '
            ObjC.import("AppKit");
            const expected = ObjC.unwrap($.NSHomeDirectory()) + "/SheepQA/runtime/SheepLauncher.app/Contents/MacOS/SheepLauncher";
            const apps = $.NSWorkspace.sharedWorkspace.runningApplications;
            let count = 0;
            for (let i = 0; i < apps.count; i++) {
                const app = apps.objectAtIndex(i);
                if (ObjC.unwrap(app.executableURL.path) === expected) {
                    app.terminate;
                    count++;
                }
            }
            count;')
        if [[ "$previous" == 0 ]]; then break; fi
        sleep 2
    done
    if [[ "$previous" != 0 ]]; then echo "Previous QA app still running" >&2; exit 1; fi
fi

# Recover an interrupted swap. Only runtime directories belong to this installer.
if [[ -d runtime.previous && ! -e runtime ]]; then
    mv runtime.previous runtime
fi
rm -rf -- runtime.next runtime.previous
mkdir runtime.next
trap 'rm -rf -- runtime.next' EXIT
tar -xf "$archive" -C runtime.next
for app in runtime.next/*.app; do
    case "$app" in
        runtime.next/SheepLauncher.app|runtime.next/SheepAX.app) test ! -L "$app" ;;
        *) echo "Unexpected app in QA runtime" >&2; exit 1 ;;
    esac
done
for file in SheepLauncher.app/Contents/MacOS/{SheepLauncher,sheep-backend}; do
    test -x "runtime.next/$file" || { echo "Missing executable: $file" >&2; exit 1; }
done
test -f runtime.next/guest.sh
test -d runtime.next/lib
test -f runtime.next/plugins/platforms/libqcocoa.dylib
test -f runtime.next/plugins/platforms/libqoffscreen.dylib

if [[ -d runtime ]]; then mv runtime runtime.previous; fi
if ! mv runtime.next runtime; then
    if [[ -d runtime.previous ]]; then mv runtime.previous runtime; fi
    exit 1
fi
rm -rf -- runtime.previous
