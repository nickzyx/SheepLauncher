# SPDX-License-Identifier: GPL-3.0-only
"""Check launcher console preferences and exercise capture with synthetic output."""

from contextlib import contextmanager
from io import BytesIO
import shlex
import time
import uuid

from ax import AXError

from . import open_page
from .playtime import guest
from ..instance_management.copy import fixture
from ..modpacks.archives import checked

LINE_LIMIT = "ConsoleMaxLines", "Console line limit"
FONT = "ConsoleFont", "Font style"
SIZE = "ConsoleFontSize", "Font size"
STOP = "ConsoleOverflowStop", "Stop capturing when the console is full"
PREVIEW = "Starting Minecraft"
STOP_NOTICE = "The console limit was reached."
FIRST = "Sheep fixture first marker"
LAST = "Sheep fixture last marker"


@contextmanager
def saved_console_preferences(ui, app):
    token = "sheep-console-settings-" + uuid.uuid4().hex
    keys = "|".join((LINE_LIMIT[0], FONT[0], SIZE[0], STOP[0], "PrismSettingsMigrated"))
    base = f'token={token}\nkeys="^({keys})="\n' + r"""
        set -eu
        umask 077
        cd "$HOME/SheepQA"
        test -f .guest-only
        backend="$PWD/sheep/sheeplauncher.cfg"
        local_cfg="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/library/launcher.cfg"
        backup="/tmp/$token"
        test -f "$backend"
        test ! -L "$backend"
        test "$(head -1 "$backend")" = '[General]'
        test -f "$local_cfg"
        test ! -L "$local_cfg"
    """
    guest(ui, base + r"""
        mkdir -m 700 "$backup"
        sed -En "/$keys/p" "$backend" > "$backup/backend"
        sed -En "/$keys/p" "$local_cfg" > "$backup/local"
    """)
    try:
        yield base
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        guest(ui, base + r"""
            test ! -L "$backup"
            for name in backend local; do
                test -f "$backup/$name"
                test ! -L "$backup/$name"
            done
            sed -E -i '' "/$keys/d" "$backend"
            sed -i '' "1r $backup/backend" "$backend"
            sed -E -i '' "/$keys/d" "$local_cfg"
            cat "$backup/local" >> "$local_cfg"
            sed -En "/$keys/p" "$backend" | cmp -s - "$backup/backend"
            sed -En "/$keys/p" "$local_cfg" | cmp -s - "$backup/local"
            rm -- "$backup/backend" "$backup/local"
            rmdir "$backup"
        """)


def open_console(ui, app):
    ax = ui.ax(app)
    ax.get_by_id("instance/Seed").wait_until_visible(45)
    open_page(ui, app, "General")
    ax.get_by_id("launcher-settings-search").fill("Console line")
    ax.get_by_id("preferences-navigation/General", name="General").click()
    ax.get_by_id(LINE_LIMIT[0], name=LINE_LIMIT[1]).wait_until_visible()
    return ax


def console_open(ui, app):
    with saved_console_preferences(ui, app):
        ui.launch(app)
        ax = open_console(ui, app)
        ax.get_by_id(FONT[0]).wait_until_actionable()
        ax.get_by_id(SIZE[0], name=SIZE[1]).wait_until_visible()
        ax.get_by_id(f"preferences-toggle/{STOP[0]}", name=STOP[1]).wait_until_actionable()
        ax.get_by_id("console-preview", name="Console preview").wait_until_visible()


def set_field(ui, ax, field, value):
    key, label = field
    item = ax.get_by_id(key, name=label).wait_until_visible()
    item.fill(value)
    return item


def assert_disk(ui, base, field, value, *, mirror=False):
    key, _ = field
    line = shlex.quote(f"{key}={value}")
    command = f'grep -Fqx -- {line} "$local_cfg"'
    if mirror:
        command += f' && grep -Fqx -- {line} "$backend"'
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        if guest(ui, base + f"\nif {command}; then printf saved; fi") == "saved":
            return
        time.sleep(.2)
    raise AssertionError(f"Console setting {key} did not persist as {value}")


def verify_numeric(ui, app, base, field, minimum, maximum, error, *, step=1, mirror=False):
    ui.launch(app)
    ax = open_console(ui, app)
    key, label = field
    decrement = ax.get_by_id(f"{key}/Decrease", name=f"Decrease {label}")
    increment = ax.get_by_id(f"{key}/Increase", name=f"Increase {label}")
    set_field(ui, ax, field, str(minimum))
    assert_disk(ui, base, field, minimum, mirror=mirror)
    decrement.expect_disabled()
    increment.click()
    assert_disk(ui, base, field, minimum + step, mirror=mirror)
    decrement.click()
    assert_disk(ui, base, field, minimum, mirror=mirror)
    if field == SIZE:
        increment.focus()
        ui.key("space")
        ax.get_by_id(key, name=label).run("value", value=str(minimum + step))
        assert_disk(ui, base, field, minimum + step)
        print("One focused Space increased the font size by one.", flush=True)
    set_field(ui, ax, field, str(maximum))
    assert_disk(ui, base, field, maximum, mirror=mirror)
    increment.expect_disabled()
    status = ax.within("preferences-status-dialog").get_by_id("preferences-status", name=error)
    for invalid in (minimum - 1, maximum + 1):
        set_field(ui, ax, field, str(invalid))
        status.wait_until_visible()
        assert_disk(ui, base, field, maximum, mirror=mirror)
        set_field(ui, ax, field, str(maximum))
        ax.get_by_id("preferences-status-dialog").expect_absent()
    set_field(ui, ax, field, str(minimum))
    assert_disk(ui, base, field, minimum, mirror=mirror)
    ui.stop(app, menu=False)
    ui.launch(app)
    ax = open_console(ui, app)
    ax.get_by_id(field[0], name=field[1]).run("value", value=str(minimum))
    assert_disk(ui, base, field, minimum, mirror=mirror)
    print(f"{field[1]}: both boundaries saved, adjacent invalid values rejected, and last value reloaded", flush=True)


def history_limit(ui, app):
    with saved_console_preferences(ui, app) as base:
        verify_numeric(ui, app, base, LINE_LIMIT, 10_000, 1_000_000,
                       "Console line limit must be between 10000 and 1000000.", step=10_000, mirror=True)


def font_size(ui, app):
    with saved_console_preferences(ui, app) as base:
        verify_numeric(ui, app, base, SIZE, 5, 16, "Console font size must be between 5 and 16.")


def choose_font(ui, ax, family):
    ax.get_by_id(FONT[0]).click()
    menu = ax.within("ConsoleFont-options")
    # Type to the matching region of the long system font list before selecting.
    ui.key(family[0].lower())
    menu.get_by_id(f"ConsoleFont/{family}", name=family).click()


def font_family(ui, app):
    with saved_console_preferences(ui, app) as base:
        ui.launch(app)
        ax = open_console(ui, app)
        choose_font(ui, ax, "Arial")
        choose_font(ui, ax, "Menlo")
        assert_disk(ui, base, FONT, "Menlo")
        ax.get_by_id(FONT[0], name="Font style · Menlo").click()
        ax.get_by_id("ConsoleFont-options").wait_until_visible()
        ui.key("esc")
        ax.get_by_id("ConsoleFont-options").expect_absent()
        assert_disk(ui, base, FONT, "Menlo")
        choose_font(ui, ax, "Arial")
        assert_disk(ui, base, FONT, "Arial")
        ui.stop(app, menu=False)
        ui.launch(app)
        ax = open_console(ui, app)
        ax.get_by_id(FONT[0], name="Font style · Arial").wait_until_visible()
        assert_disk(ui, base, FONT, "Arial")


def preview_ink(ui, points):
    from PIL import Image

    # Use the aligned settings label and the preview text itself as anchors.
    x, _ = ui.wait("Font size", exact=True)
    _, y = ui.wait(PREVIEW)
    with Image.open(BytesIO(ui.frame)) as raw:
        image = raw.convert("L").crop((x - 26, y - points // 2 - 2, x + 400, y + points // 2 + 3))
    histogram = image.histogram()
    background = max(range(256), key=histogram.__getitem__)
    points = [
        (col, row)
        for row in range(image.height)
        for col in range(image.width)
        if abs(image.getpixel((col, row)) - background) >= 55
    ]
    if not points:
        raise AssertionError("Could not measure the rendered console preview text")
    xs, ys = zip(*points)
    return max(xs) - min(xs) + 1, max(ys) - min(ys) + 1


def preview(ui, app):
    with saved_console_preferences(ui, app) as base:
        ui.launch(app)
        ax = open_console(ui, app)
        panel = ax.within("console-preview")
        for key, line in (
            ("launcher", "[Launcher] Starting Minecraft 1.21.1"),
            ("info", "[12:41:02] [Render thread/INFO]: Loading mods"),
            ("debug", "[12:41:03] [Render thread/DEBUG]: Atlas 512 × 512"),
            ("warning", "[12:41:03] [Render thread/WARN]: Audio unavailable"),
            ("ready", "[12:41:04] [Render thread/INFO]: ✓ World ready!"),
        ):
            panel.get_by_id(f"console-preview/{key}", name=line).wait_until_visible()
        choose_font(ui, ax, "Arial")
        assert_disk(ui, base, FONT, "Arial")
        choose_font(ui, ax, "Menlo")
        set_field(ui, ax, SIZE, "8")
        assert_disk(ui, base, FONT, "Menlo")
        assert_disk(ui, base, SIZE, "8")
        small_width, small_height = preview_ink(ui, 8)
        set_field(ui, ax, SIZE, "16")
        assert_disk(ui, base, SIZE, "16")
        ui.wait(PREVIEW)
        large_width, large_height = preview_ink(ui, 16)
        if large_width <= small_width * 1.5 or large_height <= small_height:
            raise AssertionError("The rendered preview did not grow with the font size")
        choose_font(ui, ax, "Arial")
        assert_disk(ui, base, FONT, "Arial")
        ui.wait(PREVIEW)
        arial_width, _ = preview_ink(ui, 16)
        if arial_width >= large_width - 8:
            raise AssertionError("The rendered preview did not change to the narrower proportional family")
        print("Console sample grew from 8 to 16 and changed to narrower Arial in memory; glyph metrics measured with visual fallback", flush=True)


def set_overflow(ui, ax, enabled):
    key, label = STOP
    switch = ax.get_by_id(f"preferences-toggle/{key}", name=label).wait_until_actionable()
    try:
        switch.expect_checked(timeout=0)
        actual = True
    except AXError as error:
        if error.reason != "unchecked":
            raise
        actual = False
    if actual != enabled:
        switch.click()
    checked(switch, enabled)


def search_console(ax, text, present):
    ax.get_by_id("console-search").fill(text)
    ax.get_by_id("console-next").click()
    result = "Match 1 of 1" if present else "No matching log lines."
    ax.get_by_id("console-search-status", name=result).wait_until_visible(30)


def overflow_stop(ui, app):
    with saved_console_preferences(ui, app) as base, fixture(ui, app, "shortcut_game") as root:
        source = root + r"""
            test -f "WoolSource/$tag" && test ! -L WoolSource
            cd WoolSource
        """
        guest(ui, source + r"""
            cat >> instance.cfg <<'CFG'
OverrideCommands=true
PreLoadCommand=/bin/sh ./qa-console-lines.sh
OverrideConsole=true
LogPrePostOutput=true
ShowConsole=true
ShowConsoleOnError=true
AutoCloseConsole=false
CFG
            cat > .minecraft/qa-console-lines.sh <<'SCRIPT'
#!/bin/sh
set -eu
printf '%s\n' 'Sheep fixture first marker'
/usr/bin/awk 'BEGIN { for (i = 1; i <= 10500; i++) printf "Sheep fixture line %05d\n", i }'
printf '%s\n' 'Sheep fixture last marker'
touch qa-console-emitted
exit 71
SCRIPT
        """)
        for enabled, limit in ((True, 10_000), (False, 10_000), (False, 11_000)):
            ui.launch(app)
            ax = open_console(ui, app)
            set_field(ui, ax, LINE_LIMIT, str(limit))
            if enabled:
                set_overflow(ui, ax, False)
                assert_disk(ui, base, STOP, "false", mirror=True)
            set_overflow(ui, ax, enabled)
            assert_disk(ui, base, LINE_LIMIT, limit, mirror=True)
            assert_disk(ui, base, STOP, str(enabled).lower(), mirror=True)
            ui.stop(app, menu=False)

            ui.launch(app)
            ax = open_console(ui, app)
            checked(ax.get_by_id(f"preferences-toggle/{STOP[0]}", name=STOP[1]), enabled)
            ax.get_by_id(LINE_LIMIT[0], name=LINE_LIMIT[1]).run("value", value=str(limit))
            ui.stop(app, menu=False)
            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").click(45)
            guest(ui, source + "rm -f -- .minecraft/qa-console-emitted")
            ax.get_by_id("sidebar-launch", name="Launch").click()
            deadline = time.monotonic() + 80
            while guest(ui, source + "\nif test -f .minecraft/qa-console-emitted; then printf ready; fi") != "ready":
                if time.monotonic() >= deadline:
                    raise AssertionError("The tagged pre-load command did not emit its synthetic console stream")
                time.sleep(.25)
            ax.get_by_id("console-search").wait_until_visible(25)
            if enabled:
                search_console(ax, STOP_NOTICE, True)
                search_console(ax, FIRST, True)
                search_console(ax, LAST, False)
            else:
                search_console(ax, LAST, True)
                search_console(ax, FIRST, limit == 11_000)
                search_console(ax, STOP_NOTICE, False)
            ui.stop(app, menu=False)
            guest(ui, source + "test ! -e .minecraft/logs/latest.log")
            print(f"Live console: stop={enabled}, limit={limit}, verified early/late markers and overflow notice", flush=True)
