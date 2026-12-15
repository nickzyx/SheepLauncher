# SPDX-License-Identifier: GPL-3.0-only
"""Read-only account avatar presentation and optional synthetic pixel probe."""
from .launch_account import menu, stop
from . import verify_profiles


def exercise(ui, app):
    probe = ui.shell(r'''
        set -eu
        cd "$HOME/SheepQA/runtime"
        test -f ../.guest-only
        if test -x ./account-avatars-test; then
            export SHEEP_TEST_BACKEND="$PWD/SheepLauncher.app/Contents/MacOS/sheep-backend"
            test -x "$SHEEP_TEST_BACKEND"
            export DYLD_FRAMEWORK_PATH="$PWD/lib" DYLD_LIBRARY_PATH="$PWD/lib"
            export QT_PLUGIN_PATH="$PWD/plugins" QT_QPA_PLATFORM_PLUGIN_PATH="$PWD/plugins/platforms"
            result=$(./account-avatars-test --exact backend::cross_process::account_avatars_use_prism_faces 2>&1) || {
                echo synthetic-failed
                printf '%s\n' "$result" | sed -nE 's|^.*cross_process.rs:([0-9]+):.*$|line \1|p'
                exit 0
            }
            if [[ "$result" == *"test result: ok. 1 passed"* ]]; then echo passed; else echo synthetic-failed; fi
        fi
    ''', timeout=60)
    if probe.startswith("synthetic-failed"):
        raise AssertionError("Synthetic avatar test failed " + probe.removeprefix("synthetic-failed").strip())
    if probe:
        if probe != "passed":
            raise AssertionError("Unexpected synthetic avatar status")
        print("PASS Sheep avatar synthetic backend to GPUI pixel and cache checks", flush=True)
    else:
        print("No optional synthetic avatar test binary supplied", flush=True)
    status = ui.shell(r'''
        set -eu
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only && test -f accounts.json && test ! -L accounts.json
        i=0
        while plutil -extract "accounts.$i.type" raw accounts.json >/dev/null 2>&1; do
            if [[ $(plutil -extract "accounts.$i.active" raw accounts.json 2>/dev/null || true) == true ]]; then
                if plutil -extract "accounts.$i.profile.skin.data" raw accounts.json 2>/dev/null | grep -q '^iVBOR'; then
                    echo skin
                else
                    echo default
                fi
                break
            fi
            i=$((i+1))
        done
    ''')
    assert status in ('skin', 'default'), "No active profile to check"
    description = 'Profile avatar' if status == 'skin' else 'Default account icon'
    for attempt in range(2):
        ui.launch(app)
        try:
            ax = ui.ax(app)
            button = ax.get_by_id('account-manager', name=description).wait_until_actionable(45)
            assert 'AXButton' in button.inspect(), "Account control must remain a button"
            button.click()
            menu(ui, 'Manage Accounts')
            ax.get_by_role('AXButton', 'Signed In, Default Account').wait_until_actionable(20)
            ax.get_by_id('account-profile/0').wait_until_actionable()
        finally:
            stop(ui)
        verify_profiles(ui)
    print("PASS Sheep toolbar " + description + " and account controls after restart", flush=True)
