# SPDX-License-Identifier: GPL-3.0-only
"""Sheep-only chooser tests. No account preferences are written outside the UI."""
import subprocess
import time
from contextlib import contextmanager

from ax import AXError
from .instance_profile import select_instance
from ..instance_management.copy import fixture
from ..instance_management import shortcut_game as game


# Only an opaque, salted comparison digest lives in the tagged guest fixture.
# Re-resolve both rows on every read, including after a possible reordering.
IDENTITY = r'''
    set -eu
    umask 077
    store=../accounts.json
    test -f "$store" && test ! -L "$store" && test -f "WoolSource/$tag" || exit 71
    marker="WoolSource/original-$tag"
    test ! -L "$marker" || exit 71
    [[ $(plutil -extract sheepDemoSelected raw "$store" 2>/dev/null || true) != true ]] || exit 72
    i=0
    active=-1
    original=-1
    while kind=$(plutil -extract "accounts.$i.type" raw "$store" 2>/dev/null); do
        test "$kind" = MSA || exit 73
        profile=$(plutil -extract "accounts.$i.profile.id" raw "$store" | tr A-F a-f)
        [[ "$profile" =~ ^[0-9a-f]{32}$ ]] || exit 73
        digest=$(printf '%s:%s' "$tag" "$profile" | shasum -a 256 | cut -d' ' -f1)
        if [[ $(plutil -extract "accounts.$i.active" raw "$store" 2>/dev/null) == true ]]; then
            test "$active" = -1 || exit 73
            active=$i
            if [[ "$snapshot" == true ]]; then
                (set -C; printf '%s' "$digest" > "$marker") || exit 71
            fi
        fi
        if [[ -f "$marker" && "$(cat "$marker")" == "$digest" ]]; then
            test "$original" = -1 || exit 73
            original=$i
        fi
        i=$((i+1))
    done
    test "$i" = 2 && test "$original" != -1 || exit 73
    other=$((1-original))
'''


def identity(ui, base, *, snapshot=False):
    try:
        state = ui.shell(base + "snapshot=" + ("true" if snapshot else "false") +
                         IDENTITY + 'echo "$original $active"')
        original, active = map(int, state.split())
    except (ValueError, subprocess.CalledProcessError):
        raise RuntimeError("Cannot safely resolve the two Sheep profiles and original default in the guest.") from None
    if original not in (0, 1) or active not in (-1, 0, 1):
        raise RuntimeError("Unexpected saved account state")
    return original, active


def expect_mode(ui, base, *, ask=False):
    deadline = time.monotonic() + 8
    while True:
        original, active = identity(ui, base)
        if active == (-1 if ask else original):
            return original
        if time.monotonic() >= deadline:
            raise AssertionError("The expected launch preference did not persist.")
        time.sleep(.25)


def menu(ui, label):
    # Native menus are hosted outside the focused GPUI window on some guests.
    item = ui.ax("sheep").get_by_role("AXMenuItem", label)
    try:
        item.wait_until_actionable(1)
    except AXError as exc:
        if exc.reason not in ("missing", "unsupported", "window"):
            raise
        print(f"Sheep native menu uses visual input for {label} ({exc.reason})", flush=True)
        ui.click(label, exact=True)
    else:
        item.click()


def account_window(ui):
    ui.launch("sheep")
    ax = ui.ax("sheep")
    ax.get_by_id("account-manager").click(45)
    menu(ui, "Manage Accounts")
    ax.get_by_id("demo-account").wait_until_actionable()
    return ax


def prepare_restore(ui, base, *, apply):
    # Prove this exact UI path is reachable before clearing anything.
    ax = account_window(ui)
    original, active = identity(ui, base)
    if apply and active == original:
        return
    if not apply and active != original:
        raise RuntimeError("The original account is no longer selected")
    ax.get_by_id(f"account-profile/{original}").click()
    ax.get_by_id("account-options").click()
    ui.wait("Set Default")
    if apply:
        menu(ui, "Set Default")
        expect_mode(ui, base)
    else:
        ui.key("esc")
        print("Sheep original account recovery controls verified", flush=True)


def stop(ui):
    if ui.process is not None:
        if ui.process.poll() is None:
            ui.stop("sheep", menu=False)
        else:
            ui.process = None


@contextmanager
def ask_mode(ui, base, *, quick):
    original, active = identity(ui, base, snapshot=True)
    if active != original:
        raise RuntimeError("A signed-in Sheep default is required")
    try:
        prepare_restore(ui, base, apply=False)
        if quick:
            stop(ui)
            ui.launch("sheep")
            ui.ax("sheep").get_by_id("account-manager").click(45)
            menu(ui, "Ask Each Time")
        else:
            ax = ui.ax("sheep")
            # Navigate to the panel only. Never select its demo launch option.
            ax.get_by_id("demo-account").click()
            choice = ax.get_by_id("account-default-mode-ask", name="Ask Each Time")
            choice.click()
            choice.expect_checked()
            ax.get_by_id("accounts-status", name="The launcher will ask for an account at launch.").wait_until_visible()
        expect_mode(ui, base, ask=True)
        stop(ui)
        expect_mode(ui, base, ask=True)
        print("Sheep ask mode saved, no active profile and no demo marker", flush=True)
        yield
    finally:
        try:
            stop(ui)
        finally:
            original, active = identity(ui, base)
            if active != original:
                try:
                    prepare_restore(ui, base, apply=True)
                finally:
                    stop(ui)
            expect_mode(ui, base)
            print("Sheep original default identity verified after cleanup", flush=True)


def picker(ui, base, *, primary):
    ax = select_instance(ui, "sheep")
    original = expect_mode(ui, base, ask=True)
    ax.get_by_id("sidebar-launch").click()
    ax.get_by_id("launch-account-dialog", name="Choose Minecraft Account: WoolSource").wait_until_visible()
    dialog = ax.within("launch-account-dialog")
    submit = dialog.get_by_id("launch-account-submit")
    remember = dialog.get_by_id("launch-account-set-default")
    submit.expect_disabled()
    remember.expect_disabled()
    for index in (0, 1):
        dialog.get_by_id(f"launch-account-profile/{index}").wait_until_actionable()
    choice = dialog.get_by_id(f"launch-account-profile/{original if primary else 1 - original}")
    choice.click()
    choice.expect_checked()
    remember.wait_until_actionable()
    submit.wait_until_actionable()
    print("Sheep chooser disabled and selected states verified", flush=True)
    return dialog


def cancel(ui, base):
    dialog = picker(ui, base, primary=False)
    remember = dialog.get_by_id("launch-account-set-default")
    remember.click()
    remember.expect_checked()
    dialog.get_by_id("launch-account-cancel").click()
    ui.ax("sheep").get_by_id("launch-account-dialog").expect_absent()
    stop(ui)
    expect_mode(ui, base, ask=True)
    ui.shell(base + 'test ! -e "$log" || exit 74')
    print("Sheep cancellation retained ask mode without starting Minecraft", flush=True)


def check_bypass(ui, base, *, pinned):
    # Reuse the invalid JVM option guard to stop before game or network setup.
    if pinned:
        ui.shell(base + 'snapshot=false\n' + IDENTITY + r'''
            test "$active" = -1 || exit 75
            pin=$(plutil -extract "accounts.$other.profile.id" raw "$store")
            printf 'UseAccountForInstance=true\nInstanceAccountId=%s\n' "$pin" >> WoolSource/instance.cfg
        ''')
    ui.shell(base + r'''
        test ! -L "$log" && test ! -L WoolSource/instance.cfg || exit 75
        if test -f "$log"; then mv "$log" "WoolSource/remembered-$tag.log"; fi
        printf 'OverrideConsole=true\nShowConsoleOnError=false\nOverrideJavaArgs=true\nJvmArgs=-Xmx64M\n' >> WoolSource/instance.cfg
    ''')
    ax = select_instance(ui, "sheep")
    ax.get_by_id("sidebar-launch").click()
    ui.wait("JVM memory option", timeout=25)
    ax.get_by_id("launch-account-dialog").expect_absent()
    stop(ui)
    expect_mode(ui, base, ask=pinned)
    ui.shell(base + 'test ! -e "$log" || exit 74')
    print("Sheep bypassed chooser and reached JVM validation after restart", flush=True)


def launch(ui, base, *, remember):
    dialog = picker(ui, base, primary=remember)
    if remember:
        checkbox = dialog.get_by_id("launch-account-set-default")
        checkbox.click()
        checkbox.expect_checked()
    ui.shell(base + '''
        test ! -L "$log" && test ! -L WoolSource/.minecraft/logs || exit 75
        if test -f "$log"; then mv "$log" "WoolSource/previous-$tag.log"; fi
    ''')
    game.mark_launch(ui, base)
    dialog.get_by_id("launch-account-submit").click()
    ui.ax("sheep").get_by_id("launch-account-dialog").expect_absent()
    game.wait_for(ui, base, """grep -q 'Setting user: ' "$log" && /usr/sbin/lsof -t "$log" 2>/dev/null | grep -q .""",
                  "No fresh client startup from the Sheep chooser.", 180, starting=True)
    ui.wait("Singleplayer", timeout=130)
    ui.wait("Quit Game")
    try:
        expect_mode(ui, base, ask=not remember)
        ui.shell(base + 'snapshot=false\n' + IDENTITY +
                 ('row=$original\n' if remember else 'row=$other\n') + r'''
            player=$(plutil -extract "accounts.$row.profile.name" raw "$store")
            test -n "$player" && awk -v who="$player" '/Setting user: / {seen=($NF==who)} END {exit !seen}' "$log" || exit 76
        ''')
        print("Sheep game player and preference verified at title", flush=True)
    finally:
        time.sleep(2)
        ui.screen.mouseMove(40, 100)
        time.sleep(.5)
        ui.click("Quit Game")
        time.sleep(4)
        if ui.shell(base + '''if ! grep -q 'Stopping!' "$log" && /usr/sbin/lsof -t "$log" >/dev/null 2>&1; then echo active; fi''') == "active":
            ui.wait("Singleplayer", timeout=8)
            ui.click("Quit Game", timeout=8)
        state = ui.shell(base + r'''
            if grep -q 'Stopping!' "$log"; then echo stopping; fi
            if /usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | grep -q .; then echo java; fi
            if /usr/sbin/lsof -t "$log" 2>/dev/null | grep -q .; then echo open; fi
        ''')
        print("Sheep quit markers", "Stopping!" if "stopping" in state else "no stop marker",
              "java" if "java" in state else "other" if "open" in state else "closed", flush=True)
        game.wait_for(ui, base, """grep -q 'Stopping!' "$log" && ! /usr/sbin/lsof -a -c java -t "$log" 2>/dev/null | grep -q .""",
                      "Minecraft did not shut down cleanly.", 60)
    stop(ui)
    expect_mode(ui, base, ask=not remember)
    print("Sheep remembered original player verified" if remember else "Sheep one-time secondary player verified", flush=True)


def exercise(ui, app, *, games, remember=True):
    try:
        with fixture(ui, app, "shortcut_game" if games else "shortcut") as root:
            base = root + '''
                log=WoolSource/.minecraft/logs/latest.log
                test -f "WoolSource/$tag" && test ! -L WoolSource || exit 75
            '''
            with ask_mode(ui, base, quick=games):
                if games:
                    launch(ui, base, remember=remember)
                    if remember:
                        check_bypass(ui, base, pinned=False)
                else:
                    cancel(ui, base)
                    check_bypass(ui, base, pinned=True)
    except subprocess.CalledProcessError as exc:
        if exc.returncode in (74, 76):
            raise AssertionError("Unexpected game process or player in the chooser check.") from None
        raise RuntimeError(f"Guest chooser check blocked ({exc.returncode}).") from None
