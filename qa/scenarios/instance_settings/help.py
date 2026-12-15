# SPDX-License-Identifier: GPL-3.0-only
"""Check the context help target and its external browser handoff in Sheep."""

import time

from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture


HELP_URL = "https://prismlauncher.org/wiki/help-pages/{}-settings/"


def help_button(ax, page):
    control = ax.get_by_id("instance-settings-help", name="Instance Settings Help")
    control.wait_until_actionable()
    if not {"AXButton", "id", "AXPress"}.issubset(control.inspect()):
        raise AssertionError("Expected an identified Help button with AXPress.")
    ax.get_by_id("instance-settings-help", name=HELP_URL.format(page)).wait_until_visible()
    print("Help AX role, action, target and label verified.", flush=True)
    return control


def verify_browser(ui, page):
    deadline = time.monotonic() + 15
    while ui.shell('''osascript -l JavaScript -e '
        ObjC.import("AppKit");
        const workspace = $.NSWorkspace.sharedWorkspace;
        const page = $.NSURL.URLWithString("https://prismlauncher.org");
        const handler = workspace.URLForApplicationToOpenURL(page);
        const bundle = ObjC.unwrap($.NSBundle.bundleWithURL(handler).bundleIdentifier);
        const active = ObjC.unwrap(workspace.frontmostApplication.bundleIdentifier);
        active && active === bundle ? "browser" : "other"' ''') != "browser":
        if time.monotonic() >= deadline:
            raise AssertionError("Instance help did not activate the default browser.")
        time.sleep(.25)
    print("Help default browser active.", flush=True)
    import re
    target = HELP_URL.format(page).rstrip("/").lower()
    for attempt in range(6):
        key = ("meta", "super")[attempt % 2]
        ui.key(key + "-l")
        ui.key(key + "-c")
        match = ui.shell(f"""
            link=$(/usr/bin/pbpaste | tr '[:upper:]' '[:lower:]')
            if test "$link" = "{target}" || test "$link" = "{target}/"; then echo yes; else echo no; fi
        """)
        if match == "yes":
            print("Help exact address matched.", flush=True)
            break
        words = ui.words() + ui.enlarged_words()
        expected = "prismlauncherorgwikihelppages" + page.lower() + "settings"
        exact = any(expected in re.sub("[^a-z]", "", word.lower()) for word,_,_ in words)
        title = any((page + " Settings").lower() in word.lower() for word,_,_ in words)
        site = any("prismlauncher.org" in word.lower() or "prism launcher" in word.lower() for word,_,_ in words)
        if exact or (site and title):
            print("Help official destination verified visually.", flush=True)
            break
        time.sleep(.5)
    else:
        raise AssertionError("Could not verify browser address.")
    ui.key("esc")
    ui.key(key + "-w")
    print("The browser opened the instance settings help URL.", flush=True)


def exercise(ui, app):
    with fixture(ui, app, "settings_help") as root:
        base = root + '''
            test -d WoolSource && test ! -L WoolSource && test -f "WoolSource/$tag"
            cfg=WoolSource/instance.cfg
            baseline=WoolSource/config-before-help
            test -f "$cfg" && test ! -L "$cfg" && test ! -L "$baseline"
        '''
        ui.shell(base + """printf 'OverrideMemory=true\nMinMemAlloc=512\nMaxMemAlloc=2048\n' >> "$cfg" """)
        ax = select_instance(ui, app)
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Minecraft").click()
        help_button(ax, "Minecraft").click()
        verify_browser(ui, "Minecraft")
        ax.get_by_id("editor-nav-Java").click()
        draft = ax.get_by_id("instance-memory-maximum")
        draft.run("value", value="2048")
        ui.shell(base + 'cp "$cfg" "$baseline"')
        draft.fill("1792")
        ax.get_by_id("save-settings").wait_until_actionable()
        help_button(ax, "Java").click()
        verify_browser(ui, "Java")
        draft.run("value", value="1792")
        ui.shell(base + 'cmp -s "$cfg" "$baseline"')
        draft.fill("2048")
        ax.get_by_id("save-settings").expect_disabled()
        print("Help draft retained and config unchanged.", flush=True)
        ui.stop(app, menu=False)
        ui.shell(base + 'cmp -s "$cfg" "$baseline"')
