# SPDX-License-Identifier: GPL-3.0-only
"""Exercise Java pin resolution against synthetic executable names in the guest."""

from contextlib import contextmanager
import uuid

from .instance_detect import guest_check
from ..launcher_settings import open_page


@contextmanager
def isolated_pins(ui, app, *, custom=False):
    token = "WoolPin" + uuid.uuid4().hex[:12]
    base = f"token={token}\n" + r"""
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only
        cfg=sheeplauncher.cfg
        guard=".$token"
        test -f "$cfg" && test ! -L "$cfg" && test ! -L "$guard"
        keys='^(AutomaticJavaSwitch|AutomaticJavaDownload|AutomaticJavaUpdate|PinnedJavaPaths)='
    """
    guest_check(ui, base + r"""
        test "$(head -1 "$cfg")" = '[General]'
        mkdir "$guard"
        sed -En "/$keys/p" "$cfg" > "$guard/saved"
        test ! -e "$token" && test ! -L "$token"
        if command -v "$token" >/dev/null; then exit 87; fi
        ln -s /bin/sh "$token"
        touch "$guard/plain"
        test ! -x "$guard/plain"
    """)
    try:
        initial = r'PinnedJavaPaths={\"97\":\"/bin/sh\"}' if custom else ""
        guest_check(ui, base + "initial='" + initial + "'\n" + r"""
            sed -Ei '' "/$keys/d" "$cfg"
            printf 'AutomaticJavaSwitch=false\n' > "$guard/initial"
            if test -n "$initial"; then printf '%s\n' "$initial" >> "$guard/initial"; fi
            sed -i '' "1r $guard/initial" "$cfg"
        """)
        yield token
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        guest_check(ui, base + r"""
            test -f "$guard/saved" && test ! -L "$guard/saved"
            sed -Ei '' "/$keys/d" "$cfg"
            sed -i '' "1r $guard/saved" "$cfg"
            sed -En "/$keys/p" "$cfg" | cmp -s - "$guard/saved" || exit 88
            test "$(readlink "$token")" = /bin/sh
            rm "$token" "$guard/initial" "$guard/plain" "$guard/saved"
            rmdir "$guard"
        """)


def button(ax, identifier):
    label = {"edit/17": "Edit Java 17 pin", "save": "Save", "cancel": "Cancel",
             "browse": "Browse…", "detect": "Detect"}[identifier]
    control = ax.get_by_id("java-pin-" + identifier, name=label).wait_until_actionable()
    if not {"AXButton", "AXPress", "id"}.issubset(control.inspect()):
        raise AssertionError("Expected an actionable pin button")
    return control


def preferences(ui, app, first=False):
    ui.launch(app)
    ui.ax(app).get_by_id("instance/Seed", name="WoolTest").wait_until_visible(45)
    open_page(ui, app, "Java")
    ax = ui.ax(app)
    toggle = ax.get_by_id("java-pin-auto-detect", name="Auto-detect Java version").wait_until_actionable()
    if not {"AXCheckBox", "AXPress", "id"}.issubset(toggle.inspect()):
        raise AssertionError("Expected an actionable automatic Java switch")
    if first:
        ax.get_by_id("java-pin-disabled").wait_until_visible()
        ax.get_by_id("java-pin-edit/17").expect_absent()
        toggle.click()
    toggle.expect_checked()
    return ax


def edit(ax, before):
    button(ax, "edit/17").click()
    field = ax.get_by_id("java-pin-path", name="Pinned Java executable").wait_until_visible()
    if field.inspect()[:2] != ["AXTextField", "id"]:
        raise AssertionError("Expected the pin editor to expose its text field")
    field.run("value", value=before)
    return field


def save(ax, before, value, status):
    field = edit(ax, before)
    field.fill(value)
    button(ax, "save").click()
    field.expect_absent()
    path = value.strip()
    label = {
        "resolved": f"Java 17 executable found at {path}",
        "missing": f"Java 17 could not be found at {path}. The pin was saved. Instances can use automatic detection.",
        "automatic": "Automatic",
    }[status]
    result = ax.get_by_id("java-pin-" + status + "/17", name=label).wait_until_visible(20)
    if result.inspect() != ["AXGroup", "id"]:
        raise AssertionError("Expected a non-interactive pin status")
    for other in {"automatic", "missing", "resolved"} - {status}:
        ax.get_by_id("java-pin-" + other + "/17").expect_absent()
    print("Pin outcome checked:", status, flush=True)


def exercise(ui, app, mode):
    with isolated_pins(ui, app) as token:
        ax = preferences(ui, app, first=True)
        if mode == "edit":
            save(ax, "", "  /bin/sh  ", "resolved")
            save(ax, "/bin/sh", "sh", "resolved")
            save(ax, "sh", "./" + token, "resolved")
            expected = "./" + token
            edit(ax, expected).fill("canceled")
            button(ax, "browse")
            button(ax, "detect")
            button(ax, "cancel").click()
            ax.get_by_id("java-pin-path").expect_absent()
        elif mode == "clear":
            save(ax, "", "/bin/sh", "resolved")
            save(ax, "/bin/sh", "   ", "automatic")
            expected = ""
        else:
            save(ax, "", "./" + token + "-absent", "missing")
            save(ax, "./" + token + "-absent", "." + token + "/plain", "missing")
            plain = "." + token + "/plain"
            guest_check(ui, f"""
                set -eu
                cd "$HOME/SheepQA/sheep"
                test -f ../.guest-only
                test -f "{plain}" && test ! -L "{plain}" || exit 86
                chmod u+x "{plain}"
            """)
            save(ax, plain, plain, "resolved")
            save(ax, plain, token, "missing")
            expected = token
        ui.stop(app, menu=False)
        ax = preferences(ui, app)
        edit(ax, expected)
        button(ax, "cancel").click()
        ui.stop(app, menu=False)
        print("Java pin survived restart with expected value.", flush=True)
