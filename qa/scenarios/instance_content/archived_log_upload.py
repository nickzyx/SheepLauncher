# SPDX-License-Identifier: GPL-3.0-only
"""Exercise archived-log upload using only a tagged loopback HTTP mock."""

from .screenshot_upload import confirm, mock_upload, open_page
from .world_refresh import guest_check


def exercise(ui, app):
    with mock_upload(ui, app, "archived_log_upload") as (base, host):
        guest_check(ui, base + r'''
            mkdir logs
            printf 'Synthetic sky marker\n/%s/SyntheticPrivateName/fixture\n' Users > logs/fixture.log
            cp logs/fixture.log original-log
        ''', "Could not create the disposable archive log")
        ax = open_page(ui, app, host, "Other Logs")
        ui.click("fixture.log", exact=True)
        ui.click("View Log", exact=True)
        print("Opened the synthetic log with existing visible controls.", flush=True)
        upload = ax.get_by_id("archived-log-upload", name="Upload Log")
        title = f"Upload the archived log to {host}?"
        ax.get_by_id("archived-log-filter").fill("no matching synthetic line")
        ax.get_by_id("archived-log-empty", name="No matching lines").wait_until_visible()
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        confirm(ax, title)
        ui.wait("entire log")
        print("Upload full-log warning verified.", flush=True)
        ax.get_by_id("instance-upload-cancel", name="Cancel").click()
        guest_check(ui, base + "test ! -e upload-count", "Cancel reached the upload mock")
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        confirm(ax, title)
        guest_check(ui, base + "printf 'Synthetic external change\n' >> logs/fixture.log",
                    "Could not change the disposable log after confirmation")
        confirm(ax, title)
        print("Upload confirmed exact loopback host.", flush=True)
        submit = ax.get_by_id("instance-upload-submit", name="Upload")
        submit.wait_until_actionable()
        confirm(ax, title)
        submit.click()
        print("Upload submitted.", flush=True)
        ax.get_by_id(
            "instance-upload-result", name="The archived log changed. Reload it before uploading."
        ).wait_until_visible()
        guest_check(ui, base + "test ! -e upload-count && cp original-log logs/fixture.log",
                    "Changed content reached the upload mock or the fixture could not be restored")
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        confirm(ax, title)
        guest_check(ui, base + "touch force-upload-error", "Could not prepare a mock upload failure")
        confirm(ax, title)
        print("Upload confirmed exact loopback host.", flush=True)
        submit = ax.get_by_id("instance-upload-submit", name="Upload")
        submit.wait_until_actionable()
        confirm(ax, title)
        submit.click()
        print("Upload submitted.", flush=True)
        ax.get_by_id(
            "instance-upload-result", name="The upload service did not return a valid hosted link."
        ).wait_until_visible(20)
        print("Upload checking mock service failure.", flush=True)
        guest_check(ui, base + r'''
            test "$(cat upload-count)" = paste
            cmp -s logs/fixture.log original-log
            rm -- force-upload-error
        ''', "Upload failure retried automatically, sent unredacted data, or changed the file")
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        confirm(ax, title)
        print("Upload confirmed exact loopback host.", flush=True)
        submit = ax.get_by_id("instance-upload-submit", name="Upload")
        submit.wait_until_actionable()
        confirm(ax, title)
        submit.click()
        print("Upload submitted.", flush=True)
        ax.get_by_id("instance-upload-result", name="Upload finished. Copied hosted links.").wait_until_visible(20)
        guest_check(ui, base + f'''
            test "$(wc -l < upload-count | tr -d ' ')" = 2
            test "$(/usr/bin/pbpaste)" = http://{host}/hosted-paste ||
                test "$(/usr/bin/pbpaste)" = http://{host}/p/anonymous/hosted-paste
            cmp -s logs/fixture.log original-log
        ''', "The local paste link or unchanged archive check failed")
        guest_check(ui, base + "touch force-redirect", "Could not prepare loopback redirect")
        print("Upload requesting confirmation.", flush=True)
        upload.click()
        confirm(ax, title)
        print("Upload confirmed exact loopback host.", flush=True)
        submit = ax.get_by_id("instance-upload-submit", name="Upload")
        submit.wait_until_actionable()
        confirm(ax, title)
        submit.click()
        print("Upload submitted.", flush=True)
        ax.get_by_id("instance-upload-result", name="The upload service did not return a valid hosted link.").wait_until_visible(20)
        guest_check(ui, base + """
            test "$(wc -l < upload-count | tr -d ' ')" = 3
            test "$(tail -1 upload-count)" = paste
            cmp -s logs/fixture.log original-log
        """, "The local redirect was followed or changed the file")
        print("Upload loopback redirect refused.", flush=True)
        upload.click()
        confirm(ax, title)
        ax.get_by_id("instance-upload-cancel", name="Cancel").click()
        upload.wait_until_actionable()
        print("Upload backend still responsive.", flush=True)
        ui.stop(app, menu=False)
        print("Verified confirmation, cancellation, changed-content rejection, known-path anonymization, failure without retry, "
              "and an explicit retry that copied the loopback link.", flush=True)
