# SPDX-License-Identifier: GPL-3.0-only
"""Vary one copy setting at a time and inspect the committed files."""
import subprocess
from functools import partial
from .copy import destination, fixture, open_copy

CONTENT = {
    "playtime": ("keepPlaytime", ()),
    "mods": ("copyMods", ("mods/check", "config/check")),
    "resource_packs": ("copyResourcePacks", ("resourcepacks/check",)),
    "shader_packs": ("copyShaderPacks", ("shaderpacks/check",)),
    "options_file": ("copyGameOptions", ("options.txt",)),
    "servers": ("copyServers", ("servers.dat",)),
    "worlds": ("copySaves", ("saves/Example/check",)),
    "screenshots": ("copyScreenshots", ("screenshots/check",)),
}
LINKS = {
    "link": "Share a directory when recursive linking and save protection are off",
    "link_recursive": "Link individual files, including the disposable save",
    "exclude_save_links": "Keep saves independent while sharing other files",
}


def cases(scenario):
    for option in (*CONTENT, *LINKS):
        yield scenario("instance_management.copy_" + option,
                       LINKS.get(option, f"Omit only {option} and verify the remaining copy"),
                       partial(exercise, option=option), manages_app=True)


def exercise(ui, app, option):
    with fixture(ui, app, "options", unique=True) as root:
        name = destination(root)
        ax = open_copy(ui, app, name)
        if option in CONTENT:
            toggle = ax.get_by_id("copy-content/" + CONTENT[option][0])
            toggle.expect_checked()
            toggle.click()
        else:
            links = ax.get_by_id("copy-symbolic-links")
            links.click()
            links.expect_checked()
            protect = ax.get_by_id("copy-protect-saves")
            recursive = ax.get_by_id("copy-recursive")
            protect.expect_checked()
            recursive.expect_checked()
            if option != "exclude_save_links":
                protect.click()
                recursive.wait_until_actionable()
                if option == "link_recursive":
                    recursive.click()
                    recursive.expect_checked()
        ui.key("enter")
        ax.get_by_id("instance/" + name).wait_until_visible(25)
        ui.stop(app, menu=False)
        verify(ui, root, option)


def verify(ui, root, option):
    checks = [r'''
        test -f "wooltwin/$tag"
        src=WoolSource/.minecraft
        dst=wooltwin/.minecraft
        grep -qx name=wooltwin wooltwin/instance.cfg
        grep -qx name=WoolSource WoolSource/instance.cfg
        grep -qx totalTimePlayed=123 WoolSource/instance.cfg
        [[ ! wooltwin/instance.cfg -ef WoolSource/instance.cfg ]]
        test -f wooltwin/mmc-pack.json
        test ! -L "$dst" && test ! -e "$src/allowed_symlinks.txt" || exit 57
        [[ ! wooltwin/mmc-pack.json -ef WoolSource/mmc-pack.json ]]
    ''']
    if option == "playtime":
        checks.append("if grep -Eq '^totalTimePlayed=[1-9]' wooltwin/instance.cfg; then exit 51; fi")
    else:
        checks.append("grep -qx totalTimePlayed=123 wooltwin/instance.cfg")
    for kind, (_, paths) in CONTENT.items():
        for path in paths:
            checks.append(f'a="$src/{path}"; b="$dst/{path}"; test "$(cat "$a")" = original')
            if kind == option:
                checks.append('[[ ! -e "$b" && ! -L "$b" ]] || exit 52')
                continue
            checks.append('cmp -s "$a" "$b" || exit 53')
            if option not in LINKS or (kind == "worlds" and option == "exclude_save_links"):
                checks.append('[[ ! -L "$b" && ! "$a" -ef "$b" ]] || exit 54')
            elif option == "link":
                checks.append('[[ "$a" -ef "$b" ]] || exit 55')
            else:
                checks.append('[[ -L "$b" && "$a" -ef "$b" ]] || exit 56')
    if option == "link":
        checks.append('[[ -L "$dst/mods" ]] || exit 57')
    if option == "exclude_save_links":
        checks.append('echo changed > "$dst/saves/Example/check"; grep -qx original "$src/saves/Example/check"')
    try:
        ui.shell(root + "\n".join(checks).replace("wooltwin", destination(root)))
    except subprocess.CalledProcessError as error:
        reason = {51: "playtime", 52: "excluded file", 53: "included file", 54: "independence",
                  55: "sharing", 56: "recursive symlink", 57: "directory link"}
        raise AssertionError(f"Copy {option} mismatch in {reason.get(error.returncode, 'metadata or source')}") from None
