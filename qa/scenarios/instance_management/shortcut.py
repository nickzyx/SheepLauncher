# SPDX-License-Identifier: GPL-3.0-only
"""Create actual app bundles on the guest desktop. Never copy launcher data out."""
import subprocess
import uuid
from .copy import SOURCE, fixture
from . import shortcut_delete, shortcut_game


def create_sheep(ui, mode, row, name=None):
    ax = ui.ax("sheep")
    ax.get_by_id("instance/WoolSource").click(timeout=45)
    ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
    ax.get_by_id("sidebar-create-shortcut").click()
    ax.get_by_id("shortcut-dialog").wait_until_visible()
    dialog = ax.within("shortcut-dialog")
    control = dialog.get_by_id
    control("shortcut-desktop").expect_checked()
    if mode == "desktop":
        control("shortcut-icon").click()
        control("shortcut-icon-built-in/grass", name="Grass · Default, selected").wait_until_visible()
        control("shortcut-icon-built-in/stone").expect_absent()
        control("shortcut-icon").click()
    if name:
        print("Sheep shortcut dialog ready for independent fixture name", flush=True)
        control("shortcut-name").fill(name)
        print("Sheep shortcut name readback passed", flush=True)
    if mode == "target":
        control("shortcut-quick-play-server").click()
        control("shortcut-quick-play-server").expect_checked()
        control("shortcut-submit").expect_disabled()
        control("shortcut-server-address").fill("example.invalid")
    elif mode == "world":
        control("shortcut-quick-play-world").click()
        control("shortcut-quick-play-world").expect_checked()
        # The only save was verified inside the guest. Validate the actual
        # folder in the generated command and the running game separately.
        control("shortcut-world/0").expect_checked()
    elif mode in ("options", "secondary"):
        control("shortcut-account").click()
        control(f"shortcut-profile/{row + 1}").click()
    control("shortcut-submit").click()
    control("shortcut-created").wait_until_visible()
    control("shortcut-close").click()


def exercise(ui, app, mode):
    game = mode in ("world", "launch", "secondary")
    with fixture(ui, app, "shortcut_game" if game else "shortcut") as root:
        ident = uuid.uuid4().hex
        name = SOURCE + (" - Server example.invalid" if mode == "target" else "")
        if mode == "delete":
            name = "WoolDelete" + ident[:12]
        custom = mode == "delete"
        if not custom and ui.shell(root + f'if test -e "$HOME/Desktop/{name}.app" || test -L "$HOME/Desktop/{name}.app"; then echo occupied; fi') == "occupied":
            print("Target QA occupied default path, using unique fixture", flush=True)
            name = "WoolRoute-" + ident[:12]
            custom = True
        base = root + f'''
            bundle="$HOME/Desktop/{name}.app"
            script="$bundle/Contents/MacOS/Run.command"
            id={ident}
            cfg=WoolSource/instance.cfg
        '''
        world_name = "WoolSource - New World"
        if mode == "world":
            ui.shell(base + f'''
                world_bundle="$HOME/Desktop/{world_name}.app"
                test ! -e "$world_bundle" && test ! -L "$world_bundle" || exit 30
            ''')
        world_base = base + f'''
            bundle="$HOME/Desktop/{world_name}.app"
            script="$bundle/Contents/MacOS/Run.command"
        '''
        ui.shell(base + '''
            test ! -e "$bundle" && test ! -L "$bundle" || exit 30
            printf 'uuid=%s\\n' "$id" >> "$cfg"
        ''')
        try:
            row = shortcut_game.account_row(ui, base, mode == "secondary") if mode in ("options", "secondary") else 0
            if mode == "world":
                # A normal first launch prepares the client and creates the
                # only world. The second, distinct shortcut must open it directly.
                create(ui, base, app, "launch", name=name if custom else None)
                shortcut_game.run_game(ui, app, base, "create_world")
                ui.shell(base + '''
                    cd WoolSource/.minecraft/saves
                    test -s "New World/level.dat" && test ! -L "New World" || exit 55
                    set -- */level.dat
                    test "$#" = 1 && test "$1" = "New World/level.dat" || exit 55
                ''')
                create(ui, world_base, app, "world")
                shortcut_game.run_game(ui, app, world_base, "world")
            else:
                create(ui, base, app, mode, row, name=name if custom else None)
                if mode == "desktop":
                    check_activation(ui, base)
                elif mode == "delete":
                    shortcut_delete.exercise(ui, app, base, name)
                elif game:
                    shortcut_game.run_game(ui, app, base, mode)
        finally:
            for owned in ([base, world_base] if mode == "world" else [base]):
                ui.shell(owned + '''
                    if test -d "$bundle" && test ! -L "$bundle" && test -f "$script" && grep -Fq "$id" "$script"; then
                        rm -rf -- "$bundle"
                    fi
                ''')


def create(ui, base, app, mode, row=0, *, name=None):
    ui.launch(app)
    create_sheep(ui, mode, row, name)
    if ui.shell(base + 'if test -x "$script"; then echo created; fi') != 'created':
        raise AssertionError("Sheep reported success without the expected executable")
    ui.stop(app, menu=False)
    verify(ui, base, app, mode)


def verify(ui, base, app, mode):
    check = base + r'''
        test "$(head -c 4 "$bundle/Contents/Resources/Icon.icns")" = icns || exit 31
        plutil -lint "$bundle/Contents/Info.plist" >/dev/null || exit 32
        grep -Fq -- '"--launch" "'"$id"'"' "$script" || exit 33
        grep '^shortcuts=' "$cfg" | grep -Fq -- "$bundle" || exit 34
    '''
    if mode in ("launch", "secondary", "world"):
        check += r'''
            if grep -Fq -- '"--server"' "$script"; then exit 41; fi
        '''
    check += r'''
        grep -Fq '/SheepLauncher.app/Contents/MacOS/SheepLauncher"' "$script" || exit 35
        grep -Fq -- '"--data" "'"$HOME/SheepQA/sheep"'"' "$script" || exit 36
    '''
    if mode == 'target':
        check += """grep -Fq -- '--server' "$script" && grep -Fq 'example.invalid' "$script" || exit 37\n"""
    if mode == "world":
        check += r'''
            grep -Fq -- '"--world" "New World"' "$script" || exit 40
        '''
    if mode in ("options", "secondary"):
        check += shortcut_game.profile_settings(mode == "secondary")
        check += r'''
            grep -Fq -- '"--profile" "'"$profile"'"' "$script" || exit 39
        '''
    try:
        ui.shell(check)
    except subprocess.CalledProcessError as error:
        if error.returncode == 40:
            raise AssertionError("The shortcut did not specify the selected New World save.") from None
        raise AssertionError(f"Bundle or registration check {error.returncode} failed") from None


def check_activation(ui, base):
    # Verify the real saved script on a stale reference. An identically named instance
    # with a different UUID must never start a game. No downloads or network joins.
    ui.shell(base + '''sed -i '' "s/^uuid=$id/uuid=11111111111111111111111111111111/" "$cfg"''')
    command = shortcut_game.launch_command(base)
    ui.process = subprocess.Popen([*ui.remote, command], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    ui.ax("sheep").get_by_id(
        "launcher-error", name="Shortcut instance not found. It may have been removed.").wait_until_visible(40)
    ui.stop('sheep', menu=False)
    ui.launch('sheep')
    ui.ax("sheep").get_by_id("instance/WoolSource").wait_until_visible(40)
    ui.shell(command, timeout=12)
    ui.ax("sheep").get_by_id(
        "launcher-error", name="Shortcut instance not found. It may have been removed.").wait_until_visible(40)
    ui.stop('sheep', menu=False)
    # With the original UUID restored, verify that the same bundle reaches
    # the launch controller after a rename. An invalid synthetic JVM memory
    # argument stops the launch at validation before login or game preparation.
    ui.shell(base + r'''
        sed -i '' "s/^uuid=.*/uuid=$id/;s/^name=.*/name=WoolRenamed/" "$cfg"
        printf 'OverrideConsole=true\nShowConsoleOnError=false\nOverrideJavaArgs=true\nJvmArgs=-Xmx64M\n' >> "$cfg"
        grep -qx 'JvmArgs=-Xmx64M' "$cfg"
    ''')
    ui.launch('sheep')
    ui.ax("sheep").get_by_role("AXButton", name="WoolRenamed").wait_until_visible(40)
    ui.shell(command, timeout=12)
    error = ('You tried to manually set a JVM memory option (using "-XX:PermSize", "-XX-MaxHeapSize", '
             '"-XX:InitialHeapSize", "-Xmx" or "-Xms").\n'
             'There are dedicated boxes for these in the settings (Java tab, in the Memory group at the top).\n'
             'This message will be displayed until you remove them from the JVM arguments.')
    from ..launching import expect_console_diagnostic
    ax = ui.ax("sheep")
    ax.get_by_id("instance/WoolSource").click()
    first, *remaining = error.splitlines()
    expect_console_diagnostic(ax, first)
    for line in remaining:
        ax.get_by_id("console-search").fill(line)
        ax.get_by_id("console-next").click()
        ax.get_by_id("console-search-status", name="Match 1 of 1").wait_until_visible()
    ui.shell(base + 'test ! -e WoolSource/.minecraft/logs/latest.log')
    ui.stop('sheep', menu=False)
