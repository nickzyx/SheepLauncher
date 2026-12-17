# SPDX-License-Identifier: GPL-3.0-only
"""Observe mapped libraries and crash behavior in the disposable real client."""

import re
import time
from contextlib import contextmanager

from . import expect_console_diagnostic
from .console_lifecycle import editor_window_state
from .stop import preserve_workspace
from ..accounts.instance_profile import select_instance
from ..instance_management import shortcut_game as game
from ..instance_settings.window_layout_guards import fixture_paths, launch
from ..instance_settings.window_size import guest_check
from ..launcher_settings.console_settings import search_console


FATAL_LOG = "WoolSource stopped. Game crashed."

# These filters run entirely in Tart. For live checks, require one Java owner
# with a writable log descriptor and with the disposable game as its cwd.
PROCESS = r'''
    test ! -L ../instances && test ! -L WoolSource || exit 70
    test -f "WoolSource/$tag" && test ! -L "WoolSource/$tag" || exit 70
    test -d WoolSource/.minecraft && test ! -L WoolSource/.minecraft || exit 70
    instance_dir=$(cd -P WoolSource && pwd)
    game_dir="$instance_dir/.minecraft"
    test ! -L "$game_dir/logs" && test ! -L "$log" || exit 70
    cwd_owner() { /usr/sbin/lsof -a -c java -d cwd -t "$game_dir" 2>/dev/null | sort -u; }
    game_owner() {
        test -f "$log" && test ! -L "$log" || return 1
        pid=$(/usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | sort -u)
        [[ "$pid" =~ ^[0-9]+$ && "$pid" -gt 1 ]] || return 1
        test "$pid" = "$(cwd_owner)" || return 1
        test "$pid" = "$(/usr/sbin/lsof -a -p "$pid" -d txt -t "$runtime/java17/bin/java" 2>/dev/null)" || return 1
        /usr/sbin/lsof -a -p "$pid" -Ffa "$log" 2>/dev/null |
            awk '/^f/ { file = ($0 ~ /^f[0-9]+$/) } /^a[uw]$/ && file { found = 1 }
                 END { exit !found }' || return 1
    }
    runtime=$(cd -P "$HOME/SheepQA/runtime" && pwd)
    glfw="$runtime/qa-software-glfw.dylib"
    openal="$instance_dir/qa-custom-native/libopenal.dylib"
    world="$game_dir/saves/New World"
    owner_record="WoolSource/crashed-owner-$tag"
    world_owner() { /usr/sbin/lsof -a -c java -t "$world/session.lock" 2>/dev/null | sort -u; }
'''


def prepare(ui, base, *, show_error=False):
    guest_check(ui, base + f'''
        test ! -e "$log" && test -z "$(cwd_owner)" || exit 71
        test -s "$glfw" && test ! -L "$glfw" || exit 72
        grep -Fxq 'UseNativeGLFW=true' "$cfg" || exit 73
        printf '%s\\n' 'OverrideMiscellaneous=true' 'CloseAfterLaunch=false' \\
            'QuitAfterGameStop=false' 'OverrideConsole=true' 'ShowConsole=false' \\
            'ShowConsoleOnError={str(show_error).lower()}' 'AutoCloseConsole=true' \\
            'UseNativeOpenAL=false' 'UseNativeSDL=false' >> "$cfg"
    ''', "Could not prepare a fresh tagged game with the trusted software GLFW build")


def mapped(ui, base, name):
    if name not in ("glfw", "openal"):
        raise ValueError("Unknown native library")
    game.wait_for(ui, base, f'''
        game_owner &&
        library="${name}" &&
        /usr/sbin/lsof -a -p "$pid" -d txt -Fn "$library" 2>/dev/null |
            awk -v expected="n$library" '$0 == expected {{ found = 1 }} END {{ exit !found }}'
    '''.strip(), f"The signed-in Minecraft JVM did not map the exact custom {name.upper()} path.", 20)


def stage_openal(ui, base):
    # Stage exactly the bundled native mapped by this game's sound engine.
    # Sheep may unpack the native itself, or LWJGL may unpack it from its JAR.
    game.wait_for(ui, base, r"""grep -q 'OpenAL initialized' "$log" """,
                  "The game did not initialize sound with the default OpenAL library.", 30)
    guest_check(ui, base + r'''
        game_owner
        stock=$(/usr/sbin/lsof -a -p "$pid" -d txt -Fn 2>/dev/null |
            awk -v natives="n$instance_dir/natives/" -v extracted="n$instance_dir/qa-lwjgl-extract/" '
                (index($0, natives) == 1 || index($0, extracted) == 1) && /\/libopenal\.dylib$/ {
                    path = substr($0, 2)
                    seen[path] = 1
                }
                END { if (length(seen) == 1) for (path in seen) print path; else exit 1 }')
        test -s "$stock" && test ! -L "$stock" && test ! -e "$openal" && test ! -L "$openal" || exit 75
        parent=$(cd -P "$(dirname "$stock")" && pwd)
        case "$parent/" in
            "$instance_dir/natives/"*|"$instance_dir/qa-lwjgl-extract/"*) ;;
            *) exit 75 ;;
        esac
        (umask 077; set -C; cat "$stock" > "$openal")
        cmp -s "$stock" "$openal"
    ''', "Could not stage the stock OpenAL image mapped by the fixture JVM")


def native_startup_state(ui, base):
    return guest_check(ui, base + r'''
        if game_owner; then echo 'owned JVM running'; fi
        if test -f "$log" && test ! -L "$log"; then
            if grep -Fq 'Setting user: ' "$log"; then echo 'game startup recorded'; fi
            if grep -Fq 'OpenAL initialized' "$log"; then echo 'OpenAL initialization recorded'; fi
            if grep -Eiq 'UnsatisfiedLinkError|Failed to load (a )?(native )?library|OpenAL error' "$log"; then
                echo 'native-load diagnostic recorded'
            fi
        fi
    ''', "Could not inspect the fixture's native startup state")


@contextmanager
def native_client(ui, ax, base, stage):
    from ..modpacks.import_launch import request_client_quit

    guest_check(ui, base + 'test ! -e "$log" && test -z "$(cwd_owner)"',
                "The fixture game did not have a fresh log before native verification")
    game.mark_launch(ui, base)
    checked = False
    try:
        ax.get_by_id("sidebar-launch").click()
        print(f"Started the {stage} fixture launch.", flush=True)
        game.wait_for(ui, base, "grep -Fq 'Setting user: ' \"$log\" && game_owner",
                      f"The {stage} fixture did not reach signed-in Minecraft startup.", 600, starting=True)
        game.check_player(ui, base, False)
        yield
        checked = True
    except (AssertionError, RuntimeError, TimeoutError):
        try:
            states = native_startup_state(ui, base).splitlines()
        except AssertionError:
            states = ["fixture state unavailable"]
        if states:
            print(f"Observed during {stage} verification ({', '.join(states)}).", flush=True)
        raise
    finally:
        try:
            if guest_check(ui, base + 'if game_owner; then echo yes; fi',
                           "Could not check for the native fixture JVM") == "yes":
                request_client_quit(ui, base)
            if checked:
                game.wait_for(ui, base, r"""test -z "$(cwd_owner)" &&
                    ! /usr/sbin/lsof -a -c java -t "$log" >/dev/null 2>&1""",
                    f"The {stage} fixture did not release the Java process and log.", 60)
        except (AssertionError, RuntimeError, TimeoutError):
            if checked:
                raise
            print(f"Could not confirm clean shutdown after the {stage} failure.", flush=True)


def native_libraries(ui, app):
    with preserve_workspace(ui, app) as root:
        base = fixture_paths(root) + PROCESS
        prepare(ui, base)
        guest_check(ui, base + r'''
            mkdir -m 700 "$instance_dir/qa-lwjgl-extract" "$instance_dir/qa-custom-native"
            printf '%s\n' 'OverrideJavaArgs=true' \
                "JvmArgs=-Dorg.lwjgl.system.SharedLibraryExtractPath=$instance_dir/qa-lwjgl-extract" >> "$cfg"
        ''', "Could not reserve a disposable LWJGL native extraction directory")
        ax = select_instance(ui, app)
        with native_client(ui, ax, base, "stock OpenAL"):
            mapped(ui, base, "glfw")
            print("The signed-in client mapped the trusted custom GLFW library.", flush=True)
            stage_openal(ui, base)
            print("The signed-in client initialized bundled OpenAL and staged its mapped image.", flush=True)
        ui.stop(app, menu=False)
        guest_check(ui, base + r'''
            test -z "$(cwd_owner)" && test -s "$openal" && test ! -L "$openal" || exit 76
            mv "$log" "WoolSource/stock-audio-$tag.log"
            sed -i '' 's/^UseNativeOpenAL=false$/UseNativeOpenAL=true/' "$cfg"
            printf 'CustomOpenALPath=%s\n' "$openal" >> "$cfg"
            grep -Fxq 'UseNativeOpenAL=true' "$cfg" && grep -Fxq "CustomOpenALPath=$openal" "$cfg"
        ''', "Could not prepare the fresh custom OpenAL launch")
        ax = select_instance(ui, app)
        with native_client(ui, ax, base, "custom OpenAL"):
            mapped(ui, base, "glfw")
            mapped(ui, base, "openal")
            game.wait_for(ui, base, r"""grep -q 'OpenAL initialized' "$log" """,
                          "The game did not initialize sound with the custom OpenAL library.", 30)
            print("The signed-in client mapped the exact custom OpenAL library and initialized sound.", flush=True)
            print("Vanilla Minecraft 1.20.1 provides no SDL consumer for a live load check.", flush=True)
        ui.stop(app, menu=False)


def create_world(ui):
    # Embedded Minecraft can consume the first press to take focus. Keep
    # trying the title action while the fresh frame still shows the title.
    from ..modpacks.import_launch import click

    deadline = time.monotonic() + 60
    stage = "title"
    while time.monotonic() < deadline:
        words = ui.words() + ui.enlarged_words()
        labels = [(re.sub(r'[^a-z0-9 ]', '', label.casefold()).strip().replace("worid", "world"), x, y)
                  for label, x, y in words]
        def matches(label):
            return [(x, y) for text, x, y in labels if text == label]

        singleplayer = matches("singleplayer") or matches("single player")
        if singleplayer and matches("quit game"):
            click(ui, singleplayer[0])
            time.sleep(.6)
            continue
        cancel = matches("cancel")
        create = matches("create new world")
        name = matches("world name") or matches("new world")
        tab = matches("world")
        if (name or tab) and (cancel or create):
            stage = "world setup"
            # The creation screen has a heading and footer with the same
            # wording. Use only the footer beside the Cancel control.
            for x, y in sorted(create, key=lambda point: point[1], reverse=True):
                if any(x < right and abs(y - row) <= 15 for right, row in cancel):
                    click(ui, (x, y))
                    return
            for center, top in tab:
                for right, row in cancel:
                    if 40 < right - center < 260 and row - top > 80:
                        click(ui, (2 * center - right, row))
                        return
        elif create and matches("select world"):
            stage = "world picker"
            click(ui, max(create, key=lambda point: point[1]))
        time.sleep(.4)
    raise TimeoutError(f"Could not submit creation of the disposable world from the {stage} screen.")


def crash_client(ui, base):
    guest_check(ui, base + r'''
        test ! -L "$game_dir/saves"
        if test -e "$game_dir/saves"; then
            test -d "$game_dir/saves" && test -z "$(find "$game_dir/saves" -mindepth 1 -print -quit)" || exit 77
        fi
    ''', "The disposable game unexpectedly had an existing save")
    create_world(ui)
    game.wait_for(ui, base, r'''
        test -s "$world/level.dat" && grep -q 'joined the game' "$log" &&
        game_owner && test "$pid" = "$(world_owner)"
    '''.strip(), "The game did not enter and hold the lock on its newly generated disposable world.", 240)
    # Verify Minecraft owns input by observing its pause menu, then unpause so
    # the built-in debug shortcut is handled by the active gameplay screen.
    for attempt in range(3):
        try:
            ui.wait("Save and Quit", timeout=5)
            break
        except TimeoutError:
            if attempt == 2:
                raise TimeoutError("Could not verify focus in the disposable gameplay window.") from None
            ui.key("esc")
    ui.key("esc")
    ui.wait_gone("Save and Quit")
    guest_check(ui, base + r'''
        test ! -e "$owner_record" && test ! -L "$owner_record" || exit 78
        test ! -L "$game_dir/saves" && test -d "$world" && test ! -L "$world" || exit 79
        test -f "$world/session.lock" && test ! -L "$world/session.lock" || exit 79
        reports="$game_dir/crash-reports"
        test ! -L "$reports" || exit 79
        if test -e "$reports"; then
            test -d "$reports" && test -z "$(find "$reports" -mindepth 1 -print -quit)" || exit 79
        fi
        game_owner
        test "$pid" = "$(world_owner)"
        (umask 077; set -C; printf '%s\n' "$pid" > "$owner_record")
    ''', "Could not verify fixture ownership before requesting Minecraft's debug crash")
    try:
        ui.screen.keyDown("f3")
        try:
            ui.screen.keyDown("c")
            time.sleep(11)
        finally:
            ui.screen.keyUp("c")
    finally:
        ui.screen.keyUp("f3")
    print("Held Minecraft's debug crash shortcut in the verified disposable world.", flush=True)
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        held = guest_check(ui, base + r'''
            test -s "$owner_record" && test ! -L "$owner_record" || exit 80
            test -f "$log" && test ! -L "$log" || exit 81
            recorded=$(cat "$owner_record")
            [[ "$recorded" =~ ^[0-9]+$ && "$recorded" -gt 1 ]] || exit 80
            if kill -0 "$recorded" 2>/dev/null; then echo 'fixture JVM'; fi
            if test -n "$(cwd_owner)"; then echo 'fixture Java cwd'; fi
            if /usr/sbin/lsof -a -c java -t "$log" >/dev/null 2>&1; then echo 'Java log descriptor'; fi
            if /usr/sbin/lsof -t "$world/session.lock" >/dev/null 2>&1; then echo 'world session lock'; fi
        ''', "Could not inspect the disposable game's crash cleanup")
        if not held:
            break
        time.sleep(1)
    else:
        raise TimeoutError("After the debug crash shortcut, the fixture still held "
                           + ", ".join(held.splitlines()) + ".")

    guest_check(ui, base + r'''
        reports="$game_dir/crash-reports"
        test -d "$reports" && test ! -L "$reports" || exit 82
        for report in "$reports"/crash-*-client.txt; do
            test -f "$report" && test ! -L "$report" || continue
            if grep -Fq 'Manually triggered debug crash' "$report"; then exit 0; fi
        done
        exit 82
    ''', "Minecraft did not write its expected in-game debug crash report")


def in_game_crash(ui, app):
    from ..modpacks.import_launch import request_client_quit

    for enabled in (False, True):
        with preserve_workspace(ui, app) as root:
            base = fixture_paths(root) + PROCESS
            prepare(ui, base, show_error=enabled)
            ax = select_instance(ui, app)
            console = ax.get_by_id("console-search")
            console.expect_absent()
            launch(ui, ax, base)
            editor_state = editor_window_state(base)
            try:
                if guest_check(ui, editor_state, "Could not inspect the Logs window") != "closed":
                    raise AssertionError("Logs opened before the configured crash trigger.")
                crash_client(ui, base)
            finally:
                if guest_check(ui, base + 'if game_owner; then echo alive; fi',
                               "Could not inspect the fixture after the debug crash shortcut") == "alive":
                    request_client_quit(ui, base)
            if enabled:
                console.wait_until_visible(30)
                search_console(ax, "[Launcher] " + FATAL_LOG, True)
            else:
                ax.get_by_id("sidebar-launch", name="Launch").wait_until_actionable(60)
                console.expect_absent(3)
                if guest_check(ui, editor_state, "Could not inspect the Logs window") != "closed":
                    raise AssertionError("The crash opened Logs while ShowConsoleOnError was disabled.")
                expect_console_diagnostic(ax, FATAL_LOG)
            print(f"Minecraft's in-game debug crash verified with ShowConsoleOnError={enabled}.", flush=True)
