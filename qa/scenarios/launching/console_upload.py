# SPDX-License-Identifier: GPL-3.0-only
"""Keep a signed-in launch in its pre-load step and publish only to loopback."""
import subprocess

from ..instance_content.screenshot_upload import mock_upload
from ..instance_content.world_refresh import guest_check


def exercise(ui, app):
    with mock_upload(ui, app, "shortcut_game") as (base, host):
        guest_check(ui, base + r'''
            cat >> ../instance.cfg <<'CFG'
OverrideCommands=true
PreLoadCommand=/bin/sh ./console-fixture.sh
OverrideConsole=true
LogPrePostOutput=true
ShowConsole=true
ShowConsoleOnError=true
AutoCloseConsole=false
CFG
            cat > console-fixture.sh <<'SCRIPT'
printf 'Synthetic sky marker\n/%s/SyntheticPrivateName/fixture\n' Users
touch console-ready
for i in $(seq 1 180); do
    if test -f console-exit; then break; fi
    sleep 1
done
exit 1
SCRIPT
        ''', "Could not prepare the synthetic live output")
        ui.app = app
        command = (f"SHEEP_UPLOAD_MOCK_BASE=http://{host} "
                   '/bin/bash "$HOME/SheepQA/runtime/guest.sh" sheep')
        ui.process = subprocess.Popen([*ui.remote, command], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        ax = ui.ax(app)
        try:
            ax.get_by_id("instance/WoolSource").click(45)
            ax.get_by_id("sidebar-launch").click()
            ui.shell(base + r'''
                for attempt in {1..90}; do
                    if test -f console-ready; then exit 0; fi
                    sleep 1
                done
                exit 72
            ''', timeout=100)
            upload = ax.get_by_id("console-upload", name="Upload Log")
            if not {"AXButton", "id", "AXPress"}.issubset(upload.wait_until_actionable(30).inspect()):
                raise AssertionError("Missing console upload action")
            ax.get_by_id("console-search").fill("Synthetic sky marker")
            ax.get_by_id("console-next").click()
            ax.get_by_id("console-search-status", name="Match 1 of 1").wait_until_visible()

            def prepare():
                upload.click()
                title = f"Upload this console snapshot to {host}? Check for personal information first."
                ax.get_by_id("console-upload-status", name=title).wait_until_visible()
                upload.expect_disabled()

            prepare()
            ax.get_by_id("console-upload-cancel", name="Cancel").click()
            guest_check(ui, base + "test ! -e upload-count && touch force-upload-error", "Cancel sent data")
            prepare()
            submit = ax.get_by_id("console-upload-submit", name="Upload")
            submit.click()
            ax.get_by_id("console-upload-status", name="The upload service did not return a valid hosted link.").wait_until_visible(20)
            guest_check(ui, base + 'test "$(cat upload-count)" = paste && rm -- force-upload-error',
                        "Failed upload leaked a synthetic path, omitted the marker or retried")
            prepare()
            submit.click()
            guest_check(ui, base + f'''
                for attempt in {{1..50}}; do
                    link=$(/usr/bin/pbpaste)
                    if test "$link" = http://{host}/hosted-paste || test "$link" = http://{host}/p/anonymous/hosted-paste; then
                        test "$(grep -c '^paste$' upload-count)" = 2
                        exit 0
                    fi
                    sleep 0.2
                done
                exit 73
            ''', "Expected two anonymized pastes and the local hosted link")
            link = ui.shell(base + f'''
                case "$(/usr/bin/pbpaste)" in
                    http://{host}/hosted-paste) echo hosted-paste ;;
                    http://{host}/p/anonymous/hosted-paste) echo p/anonymous/hosted-paste ;;
                    *) exit 74 ;;
                esac
            ''')
            ax.get_by_id("console-upload-status", name=f"Copied log link: http://{host}/{link}").wait_until_visible()
            upload.wait_until_actionable()
            print("Verified live marker, cancellation, failed paste, explicit retry and copied local link", flush=True)
        finally:
            ui.shell(base + "touch console-exit")
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
