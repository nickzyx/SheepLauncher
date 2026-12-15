# SPDX-License-Identifier: GPL-3.0-only
"""Verify the two deletion outcomes before fixture cleanup is allowed to run."""
import subprocess
import time


def confirm(ui, app, base, *, cancel):
    # The fixture must be the only instance by this name. Require that the
    # destructive confirmation itself names it, not just the library behind it.
    ui.shell(base + r'''
        test -f "WoolSource/$tag" && test ! -L WoolSource || exit 55
        grep -Fxq "uuid=$id" "$cfg"
        test "$(grep -ilx name=WoolSource ./*/instance.cfg | wc -l)" -eq 1
        grep -Fq "$id" "$script"
    ''')
    ax = ui.ax(app)
    ax.get_by_id("instance/WoolSource").click(timeout=45)
    ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
    ax.get_by_id("sidebar-delete").click()
    dialog = ax.within("delete-instance-dialog")
    ax.get_by_id("delete-instance-dialog", name="Remove Instance: WoolSource").wait_until_visible()
    dialog.get_by_id("delete-instance-cancel" if cancel else "delete-instance-confirm").click()


def exercise(ui, app, base):
    base += '''
        guard="$HOME/Desktop/wool-guard-$id.txt"
        test -f ../../.guest-only
    '''
    ui.shell(base + 'set -C; printf "%s" "$id" > "$guard"')
    try:
        ui.launch(app)
        confirm(ui, app, base, cancel=True)
        ui.ax(app).get_by_id("delete-instance-dialog").expect_absent()
        ui.shell(base + '''
            test -f "WoolSource/$tag" && test -x "$script" || exit 56
            grep '^shortcuts=' "$cfg" | grep -Fq -- "$bundle" || exit 56
        ''')
        confirm(ui, app, base, cancel=False)
        deadline = time.monotonic() + 25
        while time.monotonic() < deadline:
            if ui.shell(base + 'if [[ ! -e WoolSource && ! -e "$bundle" ]]; then echo gone; fi') == "gone":
                break
            time.sleep(.5)
        else:
            raise AssertionError("The instance or its registered Desktop app survived confirmed deletion.")
        ui.stop(app, menu=False)
        ui.launch(app)
        ui.ax(app).get_by_id("instance/Seed").wait_until_visible(45)
        ui.ax(app).get_by_id("instance/WoolSource").expect_absent()
        ui.stop(app, menu=False)
        ui.shell(base + '''
            test ! -e WoolSource && test ! -e "$bundle" && test -f Seed/instance.cfg || exit 57
            test -f "$guard" && test "$(cat "$guard")" = "$id" || exit 57
        ''')
    except subprocess.CalledProcessError as error:
        if error.returncode in (56, 57):
            raise AssertionError("Cancel, persisted deletion or preservation of unrelated files failed.") from None
        raise RuntimeError("Unable to verify synthetic shortcut ownership in the guest.") from None
    finally:
        ui.shell(base + '''
            if [[ -f "$guard" && ! -L "$guard" && "$(cat "$guard")" == "$id" ]]; then rm -- "$guard"; fi
        ''')
