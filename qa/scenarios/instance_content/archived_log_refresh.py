# SPDX-License-Identifier: GPL-3.0-only
"""Check plain and compressed archived-log reload in a tagged instance."""

from ax import AXError
from .world_refresh import guest_check
from ..instance_management.copy import fixture


def exercise(ui, app):
    with fixture(ui, app, "archived_log_refresh") as root:
        base = root + r'''
            test -d WoolSource && test ! -L WoolSource && test -f "WoolSource/$tag"
            cd WoolSource/.minecraft
            set -o pipefail
        '''
        guest_check(ui, base + r'''
            mkdir logs
            printf 'Initial synthetic line\n' > logs/first.log
            printf 'Initial synthetic line\n' | gzip -c > logs/second.log.gz
        ''', "Could not create the disposable plain and gzip logs")
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/WoolSource").click(45)
        ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Other Logs", name="Other Logs").click()
        ax.get_by_id("editor-nav-Other Logs", name="Other Logs, selected").wait_until_visible()
        print("Used the visible existing log row and viewer launch controls.", flush=True)
        reload = ax.get_by_id("archived-log-reload", name="Reload")
        filter_field = ax.get_by_id("archived-log-filter", name="Filter log lines")
        no_match = ax.get_by_id("archived-log-empty", name="No matching lines")
        error = ax.get_by_id("archived-log-error")
        for name, writer in (("first.log", "cat"), ("second.log.gz", "gzip -c")):
            print("Archive opening", "plain" if writer == "cat" else "gzip", flush=True)
            ui.click(name, exact=True)
            ui.click("View Log", exact=True)
            reload.wait_until_actionable()
            print("Archive viewer active.", flush=True)
            if not {"AXButton", "id", "AXPress"}.issubset(reload.inspect()):
                raise AssertionError("Reload should be an identified, actionable AX button.")
            filter_field.fill("synthetic revision")
            no_match.wait_until_visible()
            guest_check(ui, base + f'''
                printf 'Updated synthetic revision\n' | {writer} > logs/{name}
                cp logs/{name} saved-log
            ''', "Could not replace the disposable log")
            no_match.wait_until_visible()
            reload.click()
            try:
                ax.get_by_id("archived-log-loading", name="Loading log…").wait_until_visible(0)
                reload.expect_disabled()
                print("Archive busy state observed.", flush=True)
            except AXError as error_probe:
                if error_probe.reason != "missing":
                    raise
                print("Archive finished before loading probe.", flush=True)
            no_match.expect_absent()
            filter_field.run("value", value="synthetic revision")
            reload.wait_until_actionable()
            guest_check(ui, base + f"cmp -s saved-log logs/{name}", "Reload changed the archived log")

            guest_check(ui, base + f"mv logs/{name} parked-log", "Could not park the disposable log")
            reload.click()
            error.wait_until_visible()
            print("Archive error visible.", flush=True)
            if "AXGroup" not in error.inspect():
                raise AssertionError("A failed log reload should expose an accessible alert.")
            reload.wait_until_actionable()
            filter_field.run("value", value="synthetic revision")
            no_match.expect_absent()
            filter_field.fill("synthetic recovery")
            no_match.wait_until_visible()
            guest_check(ui, base + f'''
                printf 'Restored synthetic recovery\n' | {writer} > parked-log
                mv parked-log logs/{name}
                cp logs/{name} saved-log
            ''', "Could not restore the disposable log")
            reload.click()
            error.expect_absent()
            reload.wait_until_actionable()
            no_match.expect_absent()
            guest_check(ui, base + f"cmp -s saved-log logs/{name}", "Retry changed the archived log")
            filter_field.run("value", value="synthetic recovery")
            if writer == "cat":
                filter_field.fill("")
                guest_check(ui, base + f": > logs/{name}", "Could not empty the disposable file")
                reload.click()
                ax.get_by_id("archived-log-empty", name="Empty log").wait_until_visible()
                guest_check(ui, base + f"test -f logs/{name} && test ! -s logs/{name}", "Empty file changed")
                print("Archive empty status verified.", flush=True)
            ui.click("All Logs", exact=True)

        print("Plain and gzip reload preserved the filter and disk contents, and retried after a missing file.",
              flush=True)
        ui.stop(app, menu=False)
