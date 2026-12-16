# SPDX-License-Identifier: GPL-3.0-only
"""Test profiler launch orchestration with trusted guest-local stand-ins."""
from contextlib import contextmanager
import time

from ax import AXError

from . import expect_console_diagnostic
from ..instance_management import shortcut_game as game
from ..launcher_settings.profilers import guest
from .stop import preserve_workspace


@contextmanager
def profiler_fixture(ui, app, tool):
    with preserve_workspace(ui, app) as root:
        base = root + f"\ntool={tool}\n" + r'''
            test -f "WoolSource/$tag"
            cfg=../sheeplauncher.cfg
            test -f "$cfg" && test ! -L "$cfg"
            test "$(head -1 "$cfg")" = '[General]'
            probe="$PWD/WoolSource/profiler-fixture"
            instance=WoolSource/instance.cfg
            log=WoolSource/.minecraft/logs/latest.log
            key=JVisualVMPath
            executable="$probe/visualvm"
            if [[ "$tool" == jprofiler ]]; then
                key=JProfilerPath
                executable="$probe/bin/jpenable"
            fi
            keys="$key|JProfilerPort"
            saved="$probe/settings"
        '''
        guest(ui, base + r'''
            umask 077
            mkdir -p "$probe/bin"
            sed -n -E "/^($keys)=/p" "$cfg" > "$saved"
        ''')
        try:
            guest(ui, base + r'''
                printf 'OverrideConsole=true\nShowConsole=false\nShowConsoleOnError=false\n' >> "$instance"
                touch "$probe/bin/jprofiler" "$probe/bin/agent.jar"
                printf '#!/bin/bash\nprobe=%q\n' "$probe" > "$executable"
                cat >> "$executable" <<'SCRIPT'
set -eu
set -C
printf '%s\n' "$$" "$@" > "$probe/invocation"
exec /bin/sleep 90
SCRIPT
                chmod u+x "$executable"
                path="$executable"
                if [[ "$tool" == jprofiler ]]; then path="$probe"; fi
                sed -i '' -E "/^($keys)=/d" "$cfg"
                sed -i '' "1a\\
$key=$path\\
JProfilerPort=43172
" "$cfg"
            ''')
            yield base
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            guest(ui, base + r'''
                test -f "$saved" && test ! -L "$saved"
                sed -i '' -E "/^($keys)=/d" "$cfg"
                sed -i '' "1r $saved" "$cfg"
                sed -n -E "/^($keys)=/p" "$cfg" | cmp -s - "$saved"
            ''')


@contextmanager
def paused_backend(ui):
    # Pause only the installed backend for this dedicated QA guest.
    selector = r'''
        set -eu
        cd "$HOME/SheepQA"
        test -f .guest-only
        exe="$PWD/runtime/SheepLauncher.app/Contents/MacOS/sheep-backend"
        pid=$(pgrep -x sheep-backend)
        [[ "$pid" =~ ^[1-9][0-9]*$ ]]
        /usr/sbin/lsof -a -p "$pid" -d txt -t "$exe" | grep -qx "$pid"
    '''
    pid = guest(ui, selector + 'printf "%s" "$pid"')
    if not pid.isdecimal():
        raise RuntimeError("Could not identify the QA backend uniquely.")
    guard = selector + f'test "$pid" = {pid}\n'
    try:
        guest(ui, guard + 'kill -STOP "$pid"')
        yield
    finally:
        guest(ui, guard + 'kill -CONT "$pid"')


def select_instance(ui, app):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/WoolSource").click(45)
    ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
    return ax


def choose(ax, choice, *, apply=False):
    ax.get_by_id("sidebar-profiler").click()
    dialog = ax.within("instance-profiler-dialog")
    option = dialog.get_by_id("instance-profiler-" + choice)
    option.wait_until_visible()
    if apply:
        if "AXPress" not in option.inspect():
            raise AssertionError("Profiler choice did not expose AXPress")
        option.click()
        option.expect_checked()
        dialog.get_by_id("instance-profiler-apply").click()
    else:
        option.expect_checked()
        dialog.get_by_id("instance-profiler-apply").expect_disabled()
        dialog.get_by_id("instance-profiler-cancel").click()
    ax.get_by_id("instance-profiler-dialog").expect_absent()


def wait_for_ax(ui, base, poll, description):
    deadline = time.monotonic() + 600
    while time.monotonic() < deadline:
        try:
            poll(4)
            return
        except AXError as error:
            if error.reason not in ("missing", "starting", "window"):
                raise
            if game.rate_limit(ui, base) == "terminal":
                ui.qa_rate_limited = True
                raise RuntimeError("The launcher reported a terminal service rate limit.") from None
    raise TimeoutError(description)


def wait_for_profiler(ui, ax, base, title):
    game.mark_launch(ui, base)
    ax.get_by_id("sidebar-launch").click()
    wait = ax.within("profiler-wait")
    wait_for_ax(ui, base, wait.get_by_id("profiler-wait-launch").wait_until_actionable,
                "No profiler confirmation during launch.")
    detail = "JProfiler port: 43172" if title == "JProfiler" else "VisualVM started"
    ax.get_by_id("profiler-wait", name=f"Waiting for {title}. {detail}").wait_until_visible()
    for identifier in ("profiler-wait-launch", "profiler-wait-cancel"):
        if not {"AXButton", "AXPress"}.issubset(wait.get_by_id(identifier).inspect()):
            raise AssertionError("Profiler wait action did not expose an accessible button")
    # Confirm the game is still suspended after the prompt has been available.
    time.sleep(2)
    guest(ui, base + r'''
        test -s "$probe/invocation" && test ! -L "$probe/invocation"
        helper=$(head -1 "$probe/invocation")
        pid=$(sed -n '3p' "$probe/invocation")
        [[ "$pid" =~ ^[1-9][0-9]*$ && "$helper" =~ ^[1-9][0-9]*$ ]]
        kill -0 "$pid" && kill -0 "$helper"
        /usr/sbin/lsof -a -p "$pid" -d cwd -t "$PWD/WoolSource/.minecraft" | grep -qx "$pid"
        if [[ "$tool" == jprofiler ]]; then
            printf '%s\n' -d "$pid" --gui -p 43172 > "$probe/expected"
        else
            printf '%s\n' --openpid "$pid" > "$probe/expected"
        fi
        tail -n +2 "$probe/invocation" | cmp -s - "$probe/expected"
        test ! -e "$log"
    ''')
    return wait


def wait_for_processes(ui, base):
    deadline = time.monotonic() + 45
    while time.monotonic() < deadline:
        if guest(ui, base + r'''
            helper=$(head -1 "$probe/invocation")
            pid=$(sed -n '3p' "$probe/invocation")
            [[ "$pid" =~ ^[1-9][0-9]*$ && "$helper" =~ ^[1-9][0-9]*$ ]]
            if ! kill -0 "$pid" 2>/dev/null && ! kill -0 "$helper" 2>/dev/null; then
                echo released
            fi
        ''') == "released":
            return
        time.sleep(.5)
    raise TimeoutError("The game bootstrap or profiler remained running.")


def exercise(ui, app, *, tool):
    title = "JProfiler" if tool == "jprofiler" else "VisualVM"
    choice = "jprofiler" if tool == "jprofiler" else "visualvm"
    with profiler_fixture(ui, app, tool) as base:
        ax = select_instance(ui, app)
        choose(ax, "none")
        choose(ax, choice, apply=True)
        ui.stop(app, menu=False)
        guest(ui, base + f'grep -qx "Profiler={tool}" "$instance"')
        ax = select_instance(ui, app)
        choose(ax, choice)

        wait = wait_for_profiler(ui, ax, base, title)
        disable = wait.get_by_id("profiler-wait-disable")
        disable.click()
        disable.expect_checked()
        if tool == "jprofiler":
            with paused_backend(ui):
                wait.get_by_id("profiler-wait-cancel").click()
                wait.get_by_id("profiler-wait-progress", name="Responding…").wait_until_visible(5)
                for identifier in ("profiler-wait-cancel", "profiler-wait-launch", "profiler-wait-disable"):
                    wait.get_by_id(identifier).expect_disabled()
            ax.get_by_id("profiler-wait").expect_absent()
            ax.get_by_id("sidebar-launch").wait_until_actionable(45)
            wait_for_processes(ui, base)
            guest(ui, base + 'test ! -e "$log" && grep -qx "Profiler=jprofiler" "$instance"')
            choose(ax, choice)
            print("JProfiler received the expected PID and port, waited, and cancelled with its preference intact.", flush=True)
        else:
            wait.get_by_id("profiler-wait-launch").click()
            game.wait_for(ui, base, r'''grep -q 'Setting user: ' "$log" && /usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | grep -q .''',
                          "No game startup after profiler confirmation", 600, starting=True)
            game.check_player(ui, base, False)
            ui.wait("Singleplayer", timeout=180)
            ui.click("Quit Game")
            game.wait_for(ui, base, r'''grep -q 'Stopping!' "$log" && ! /usr/sbin/lsof -t "$log" >/dev/null 2>&1''',
                          "Minecraft did not exit cleanly", 60)
            wait_for_processes(ui, base)
            ui.stop(app, menu=False)
            guest(ui, base + r'''! grep -q '^Profiler=jvisualvm$' "$instance"''')
            ax = select_instance(ui, app)
            choose(ax, "none")
            print("VisualVM received the expected PID; confirmation started the signed-in game and cleared the preference.", flush=True)
        ui.stop(app, menu=False)


def failures(ui, app):
    with profiler_fixture(ui, app, "jprofiler") as base:
        ax = select_instance(ui, app)
        choose(ax, "jprofiler", apply=True)
        guest(ui, base + 'rm "$executable"')
        dialog = ax.within("instance-profiler-dialog")
        with paused_backend(ui):
            ax.get_by_id("sidebar-profiler").click()
            dialog.get_by_id("instance-profiler-progress", name="Checking installed profilers…").wait_until_visible(5)
            dialog.get_by_id("instance-profiler-apply").expect_disabled()
        dialog.get_by_id("instance-profiler-jprofiler").expect_checked()
        dialog.get_by_id("instance-profiler-jprofiler").expect_disabled()
        dialog.get_by_id("instance-profiler-cancel").click()
        ax.get_by_id("sidebar-launch").click()
        wait_for_ax(ui, base, ax.get_by_id("sidebar-launch", name="Launch").wait_until_actionable,
                    "Profiler failure did not release the instance.")
        ax.get_by_id("profiler-wait").expect_absent()
        expect_console_diagnostic(ax, "Couldn't start JProfiler: JProfiler's attachment helper is missing or is not executable.")
        ui.stop(app, menu=False)
        ax = select_instance(ui, app)
        guest(ui, base + r'''
            test ! -e "$log" && test ! -e "$probe/invocation"
            grep -qx "Profiler=jprofiler" "$instance"
            printf '#!%s/absent-interpreter\n' "$probe" > "$executable"
            chmod u+x "$executable"
        ''')
        game.mark_launch(ui, base)
        ax.get_by_id("sidebar-launch").click()
        wait_for_ax(ui, base, ax.get_by_id("sidebar-launch", name="Launch").wait_until_actionable,
                    "Profiler failure did not release the instance.")
        ax.get_by_id("profiler-wait").expect_absent()
        expect_console_diagnostic(ax, "Couldn't start JProfiler: The profiler process could not be started. Check its installation in Settings.")
        ui.stop(app, menu=False)
        ax = select_instance(ui, app)
        guest(ui, base + r'''
            test ! -e "$log" && test ! -e "$probe/invocation"
            ! /usr/sbin/lsof -a -c java -d cwd -t "$PWD/WoolSource/.minecraft" >/dev/null 2>&1
            grep -qx "Profiler=jprofiler" "$instance"
        ''')
        guest(ui, base + r'''printf '#!/bin/sh\nexit 7\n' > "$executable"''')
        game.mark_launch(ui, base)
        ax.get_by_id("sidebar-launch").click()
        wait_for_ax(ui, base, ax.get_by_id("sidebar-launch", name="Launch").wait_until_actionable,
                    "Profiler failure did not release the instance.")
        ax.get_by_id("profiler-wait").expect_absent()
        expect_console_diagnostic(ax, "Couldn't start JProfiler: The profiler process exited unsuccessfully.")
        ui.stop(app, menu=False)
        ax = select_instance(ui, app)
        guest(ui, base + r'''
            test ! -e "$log"
            ! /usr/sbin/lsof -a -c java -d cwd -t "$PWD/WoolSource/.minecraft" >/dev/null 2>&1
            grep -qx "Profiler=jprofiler" "$instance"
        ''')
        choose(ax, "none", apply=True)
        ui.stop(app, menu=False)
        guest(ui, base + r'''! grep -q '^Profiler=jprofiler$' "$instance"''')
        print("Missing helper, failed process start and unsuccessful exit all left a reusable instance.", flush=True)
