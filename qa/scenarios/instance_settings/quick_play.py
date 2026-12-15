# SPDX-License-Identifier: GPL-3.0-only
"""Exercise saved Quick Play targets on a signed-in synthetic instance."""

from ..accounts.instance_profile import select_instance
from ..instance_content.server_refresh import servers_dat
from ..instance_management import shortcut_game as game
from ..launching.stop import preserve_workspace
from .window_layout_guards import fixture_paths, launch, quit_game
from .window_size import guest_check, save


ENABLE = "instance-quick-play-enable"
WORLD = "instance-quick-play-world"
SERVER = "instance-quick-play-server"
ADDRESS = "instance-quick-play-server-address"
CHOOSE_WORLD = "instance-quick-play-choose-world"
LIST = "instance-quick-play-destination-list"
STATUS = "instance-quick-play-destination-status"
SAVED = "instance-quick-play-selected-world"
ERROR = "Choose a saved world or enter a server address for Quick Play."
TARGET = "New World"
EXAMPLE = "example.invalid"


def open_editor(ax):
    ax.get_by_id("sidebar-overview").click()
    ax.get_by_id("editor-nav-Minecraft").click()
    enable = ax.get_by_id(ENABLE, name="Enable Quick Play")
    enable.wait_until_actionable()
    if not {"AXCheckBox", "id", "AXPress"}.issubset(enable.inspect()):
        raise AssertionError("Expected an identified, actionable Quick Play switch.")
    return enable


def confirm_choice(ax, index, name):
    option = ax.within(LIST).get_by_id(f"instance-quick-play-destination-{index}", name=name)
    option.wait_until_actionable()
    if not {"id", "AXPress"}.issubset(option.inspect()):
        raise AssertionError("Expected an identified, actionable saved destination.")
    option.click()


def leave_world(ui, base):
    for attempt in range(5):
        try:
            ui.click("Save and Quit", timeout=4)
            break
        except TimeoutError:
            if attempt == 4:
                raise
            ui.key("esc")
    ui.wait("Singleplayer", timeout=90)
    game.wait_for(ui, base, r'''test -s "$world/level.dat" &&
        ! /usr/sbin/lsof -t "$world/session.lock" >/dev/null 2>&1''',
        "The selected save remained locked after leaving it.", 30)


def check_settings(ui, base, target):
    if target == "world":
        condition = r'''
            grep -iqx JoinServerOnLaunch=true "$cfg" &&
            grep -qx 'JoinWorldOnLaunch=New World' "$cfg" &&
            ! grep -q '^JoinServerOnLaunchAddress=.' "$cfg"
        '''
    elif target == "server":
        condition = r'''
            grep -iqx JoinServerOnLaunch=true "$cfg" &&
            grep -qx 'JoinServerOnLaunchAddress=example.invalid' "$cfg" &&
            ! grep -q '^JoinWorldOnLaunch=.' "$cfg"
        '''
    else:
        condition = r'''
            ! grep -iqx JoinServerOnLaunch=true "$cfg" &&
            ! grep -q '^JoinWorldOnLaunch=.' "$cfg" &&
            ! grep -q '^JoinServerOnLaunchAddress=.' "$cfg"
        '''
    guest_check(ui, base + condition, "Saved Quick Play settings did not match the selected target")


def exercise(ui, app):
    with preserve_workspace(ui, app) as root:
        base = fixture_paths(root) + r'''
            world="WoolSource/.minecraft/saves/New World"
            spare="WoolSource/save-$tag"
        '''
        ax = select_instance(ui, app)
        launch(ui, ax, base)
        print("Quick QA create world", flush=True)
        game.create_world(ui)
        game.wait_for(ui, base, r'''test -s "$world/level.dat" && grep -q 'joined the game' "$log" &&
            /usr/sbin/lsof -a -c java -t "$world/session.lock" 2>/dev/null | grep -q .''',
            "The disposable save did not start.", 240)
        print("Quick QA leave world", flush=True)
        leave_world(ui, base)
        quit_game(ui, base)
        ui.stop(app, menu=False)

        guest_check(ui, base + r'''
            test -d "$world" && test ! -L "$world" && test ! -e "$spare" && test ! -L "$spare"
            mv "$world" "$spare"
            mv "$log" "WoolSource/creation-$tag.log"
        ''', "Could not prepare the empty world picker fixture")
        print("Quick QA edit settings", flush=True)
        ax = select_instance(ui, app)
        enable = open_editor(ax)
        enable.click()
        enable.expect_checked()
        ax.get_by_id(SERVER, name="Server").expect_checked()
        mode = ax.get_by_id(WORLD, name="World")
        mode.wait_until_actionable()
        if not {"AXRadioButton", "id", "AXPress"}.issubset(mode.inspect()):
            raise AssertionError("Expected a Quick Play world radio button.")
        mode.click()
        mode.expect_checked()
        choose = ax.get_by_id(CHOOSE_WORLD, name="Choose World")
        choose.click()
        ax.get_by_id(STATUS, name="No saved worlds in this instance.").wait_until_visible()
        ax.get_by_id("save-settings").click()
        ax.get_by_id("settings-feedback", name=ERROR).wait_until_visible()
        check_settings(ui, base, None)

        guest_check(ui, base + 'test -d "$spare" && test ! -e "$world" && mv "$spare" "$world"',
                    "Could not restore the disposable save")
        choose.click()
        ax.within(LIST).get_by_id("instance-quick-play-destination-0", name=TARGET).wait_until_actionable()
        guest_check(ui, base + 'test -d "$world" && test ! -e "$spare" && mv "$world" "$spare"',
                    "Could not make the picker selection stale")
        print("Quick QA choose world", flush=True)
        confirm_choice(ax, 0, TARGET)
        ax.get_by_id("save-settings").click()
        ax.get_by_id("settings-feedback", name="The Quick Play world is no longer available. Choose a saved world.").wait_until_visible()
        check_settings(ui, base, None)

        guest_check(ui, base + 'test -d "$spare" && test ! -e "$world" && mv "$spare" "$world"',
                    "Could not restore the disposable save after validating the stale selection")
        choose.click()
        ax.within(LIST).get_by_id("instance-quick-play-destination-0", name=TARGET).expect_selected()
        print("Quick QA choose world", flush=True)
        confirm_choice(ax, 0, TARGET)
        save(ax)
        check_settings(ui, base, "world")

        ax.get_by_id(SERVER, name="Server").click()
        ax.get_by_id(SERVER).expect_checked()
        ax.get_by_id(CHOOSE_WORLD).expect_absent()
        ax.get_by_id(ADDRESS).fill(EXAMPLE)
        ax.get_by_id("revert-settings", name="Revert").click()
        mode.expect_checked()
        ax.get_by_id(ADDRESS).expect_absent()
        ax.get_by_id("save-settings").expect_disabled()
        ui.stop(app, menu=False)
        check_settings(ui, base, "world")

        ax = select_instance(ui, app)
        open_editor(ax).expect_checked()
        ax.get_by_id(WORLD, name="World").expect_checked()
        ax.get_by_id(SAVED, name=TARGET).wait_until_visible()
        ui.stop(app, menu=False)

        ax = select_instance(ui, app)
        print("Quick QA ordinary launch", flush=True)
        game.mark_launch(ui, base)
        ax.get_by_id("sidebar-launch").click()
        game.wait_for(ui, base, r'''grep -q 'Setting user: ' "$log" && grep -q 'joined the game' "$log" &&
            test -s "$world/level.dat" &&
            log_owner=$(/usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | sort -u) &&
            save_owner=$(/usr/sbin/lsof -a -c java -t "$world/session.lock" 2>/dev/null | sort -u) &&
            test -n "$log_owner" && test "$log_owner" = "$save_owner"''',
            "An ordinary launch did not enter the persisted world.", 600, starting=True)
        game.check_player(ui, base, False)
        print("Quick QA leave world", flush=True)
        leave_world(ui, base)
        quit_game(ui, base)
        ui.stop(app, menu=False)

        print("Quick QA edit settings", flush=True)
        ax = select_instance(ui, app)
        enable = open_editor(ax)
        enable.expect_checked()
        ax.get_by_id(SERVER).click()
        ui.shell(base + 'cd WoolSource/.minecraft\ntest ! -L servers.dat && test ! -L servers.dat.next || exit 91\n' +
                 servers_dat([("Fixture Grove", "127.0.0.1:25565")]))
        choose_server = ax.get_by_id("instance-quick-play-choose-server", name="Choose Server")
        choose_server.click()
        confirm_choice(ax, 0, "Fixture Grove · 127.0.0.1:25565")
        ax.get_by_id(ADDRESS).run("value", value="127.0.0.1:25565")
        choose_server.click()
        ax.within(LIST).get_by_id("instance-quick-play-destination-0").expect_selected()
        confirm_choice(ax, 0, "Fixture Grove · 127.0.0.1:25565")
        print("Quick QA server choice", flush=True)
        ax.get_by_id(ADDRESS).fill(EXAMPLE)
        save(ax)
        print("Quick QA verify server", flush=True)
        check_settings(ui, base, "server")
        enable.click()
        ax.get_by_id(ADDRESS).expect_absent()
        save(ax)
        ui.stop(app, menu=False)
        check_settings(ui, base, None)

        guest_check(ui, base + r'''
            test ! -e WoolSource/patches && test ! -L WoolSource/patches
            mkdir WoolSource/patches
            printf '%s\n' '{"formatVersion":1,"uid":"net.minecraft","name":"Synthetic version with no Quick Play trait","version":"1.20.1"}' \
                > WoolSource/patches/net.minecraft.json
        ''', "Could not install the synthetic no-trait component patch")
        print("Quick QA edit settings", flush=True)
        ax = select_instance(ui, app)
        enable = open_editor(ax)
        enable.click()
        ax.get_by_id(ADDRESS).wait_until_visible()
        print("Quick QA verify unsupported", flush=True)
        ax.get_by_id(WORLD).expect_absent()
        ax.get_by_id(CHOOSE_WORLD).expect_absent()
        ax.get_by_id("revert-settings", name="Revert").click()
        ax.get_by_id(ADDRESS).expect_absent()
        ui.stop(app, menu=False)
        check_settings(ui, base, None)


def combined(ui, app):
    if not hasattr(ui, "settings_quick_play_result"):
        try:
            exercise(ui, app)
        except (AssertionError, RuntimeError, TimeoutError) as error:
            ui.settings_quick_play_result = error
            raise
        ui.settings_quick_play_result = True
    elif ui.settings_quick_play_result is not True:
        raise ui.settings_quick_play_result
