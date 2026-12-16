# SPDX-License-Identifier: GPL-3.0-only
"""Instance-only profile tests. Profiles and player comparisons stay inside Tart."""
import subprocess
import uuid

from . import verify_profiles
from ..launching import expect_console_diagnostic
from ..instance_management import shortcut, shortcut_game as game
from ..instance_management.copy import fixture


def shell_check(ui, command):
    try:
        ui.shell(command)
    except subprocess.CalledProcessError as exc:
        if exc.returncode == 61:
            raise AssertionError("Saved instance profile did not match the requested choice.") from None
        if exc.returncode == 62:
            raise AssertionError("The original launcher default changed.") from None
        if exc.returncode == 63:
            raise AssertionError("The missing-profile guard unexpectedly started the game.") from None
        raise RuntimeError(f"Guest profile fixture check blocked ({exc.returncode}).") from None


def verify(ui, base, pinned):
    verify_profiles(ui)
    condition = r'''
        grep -iqx UseAccountForInstance=true "$cfg" || exit 61
        grep -iqx "InstanceAccountId=$profile" "$cfg" || exit 61
    ''' if pinned else r'''
        if grep -iqx UseAccountForInstance=true "$cfg" || grep -q '^InstanceAccountId=.' "$cfg"; then exit 61; fi
    '''
    shell_check(ui, base + game.profile_settings(True) + '''
        test "$active" = "$original" || exit 62
        test -f "WoolSource/$tag" && test ! -L "$cfg" || exit 64
    ''' + condition)


def select_instance(ui, app):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/WoolSource").click(45)
    ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
    return ax


def sheep_editor(ax):
    ax.get_by_id("sidebar-overview").click()
    ax.get_by_id("editor-nav-Minecraft").click()
    ax.get_by_id("instance-account-selection").wait_until_visible()
    print("Sheep instance profile controls exposed", flush=True)
    return ax.within("instance-account-selection")


def sheep_settings(ax, row, old=None, missing=False):
    group = sheep_editor(ax)
    def choice(index):
        return group.get_by_id("instance-account-default" if index is None else f"instance-account-profile/{index}")
    if missing:
        ax.get_by_id("instance-account-unavailable").wait_until_visible()
    else:
        choice(old).expect_checked()
    ax.get_by_id("save-settings").expect_disabled()
    desired = choice(row)
    desired.wait_until_actionable()
    traits = desired.inspect()
    if "AXRadioButton" not in traits or "AXPress" not in traits:
        raise AssertionError("The profile choice is not an actionable radio button.")
    desired.click()
    desired.expect_checked()
    print("Sheep profile selection checked", flush=True)
    ax.get_by_id("save-settings").click()
    ax.get_by_id("settings-feedback", name="Instance settings saved.").wait_until_visible()
    ax.get_by_id("save-settings").expect_disabled()
    print("Sheep settings save acknowledged", flush=True)
    if missing:
        ax.get_by_id("instance-account-unavailable").expect_absent()


def change(ui, app, base, row, old=None, missing=False):
    ax = select_instance(ui, app)
    sheep_settings(ax, row, old, missing)
    ui.stop(app, menu=False)
    verify(ui, base, row is not None)


def launch(ui, app, base):
    ax = select_instance(ui, app)
    verify(ui, base, True)
    shell_check(ui, base + '''
        test ! -e "$log" && test ! -L "$log" || exit 64
    ''')
    game.mark_launch(ui, base)
    ax.get_by_id("sidebar-launch").click()
    game.wait_for(ui, base, """grep -q 'Setting user: ' "$log" && /usr/sbin/lsof -t "$log" 2>/dev/null | grep -q .""",
                  "No fresh Minecraft client startup for the pinned instance.", 180, starting=True)
    ui.wait("Singleplayer", timeout=120)
    ui.wait("Quit Game")
    try:
        game.check_player(ui, base, True)
        print(f"{app} pinned player verified at title screen", flush=True)
    finally:
        ui.click("Quit Game")
        game.wait_for(ui, base, """grep -q 'Stopping!' "$log" && ! /usr/sbin/lsof -t "$log" >/dev/null 2>&1""",
                      "Pinned game did not quit cleanly", 60)
    ui.stop(app, menu=False)
    verify(ui, base, True)


def missing_profile(ui, app, base):
    shell_check(ui, base + game.profile_settings(True) + r'''
        unavailable=00000000000000000000000000000001
        test "$unavailable" != "$profile" && test "$unavailable" != "$default_id" || exit 64
        # Open the console from the library after the failed launch.
        printf 'OverrideConsole=true\nShowConsoleOnError=false\n' >> "$cfg"
        printf 'UseAccountForInstance=true\nInstanceAccountId=%s\n' "$unavailable" >> "$cfg"
    ''')
    ax = select_instance(ui, app)
    ax.get_by_id("sidebar-launch").click()
    expect_console_diagnostic(ax, "The account selected for this instance is unavailable. Choose a saved account in instance settings or use the launcher account.")
    print("Sheep unavailable instance profile rejected", flush=True)
    ui.stop(app, menu=False)
    shell_check(ui, base + 'test ! -e "$log" || exit 63')
    change(ui, app, base, None, missing=True)


def shortcut_override(ui, app, base):
    name = "WoolPin-" + uuid.uuid4().hex[:12]
    previous = ui.shell(base + '''if test -e "$HOME/Desktop/WoolSource.app" || test -L "$HOME/Desktop/WoolSource.app"; then echo occupied; fi''')
    if previous == "occupied":
        print("Sheep previous fixture filename occupied, leaving it untouched", flush=True)
    base += f'''
        bundle="$HOME/Desktop/{name}.app"
        script="$bundle/Contents/MacOS/Run.command"
    '''
    shell_check(ui, base + 'test ! -e "$bundle" && test ! -L "$bundle" || exit 65')
    try:
        shortcut.create(ui, base, app, "options", game.account_row(ui, base, False), name=name)
        print("Sheep explicit shortcut command and ownership verified", flush=True)
        game.run_game(ui, app, base, "launch")
        verify(ui, base, True)
    finally:
        shell_check(ui, base + '''
            if test -d "$bundle" && test ! -L "$bundle" && test -f "$script" && test ! -L "$script" && grep -Fq "$id" "$script"; then
                rm -rf -- "$bundle"
            fi
            test ! -e "$bundle" && test ! -L "$bundle" || exit 66
        ''')


def exercise(ui, app, mode):
    with fixture(ui, app, "shortcut_game" if mode in ("launch", "precedence") else "shortcut") as root:
        primary = game.account_row(ui, root, False)
        other = game.account_row(ui, root, True)
        base = root + f'''
            id={uuid.uuid4().hex}
            original={primary}
            cfg=WoolSource/instance.cfg
            log=WoolSource/.minecraft/logs/latest.log
            test -f "WoolSource/$tag" && test ! -L "$cfg" || exit 64
        '''
        shell_check(ui, base + r'''printf 'uuid=%s\n' "$id" >> "$cfg"''')
        verify(ui, base, False)
        if mode == "missing":
            missing_profile(ui, app, base)
            return
        change(ui, app, base, other)
        print(f"{app} instance pin persisted, launcher default unchanged", flush=True)
        if mode == "launch":
            launch(ui, app, base)
        elif mode == "precedence":
            shortcut_override(ui, app, base)
        else:
            change(ui, app, base, None, old=other)
            print(f"{app} restored launcher inheritance after restart", flush=True)
