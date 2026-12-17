# SPDX-License-Identifier: GPL-3.0-only
"""Check wheel routing with guest AX controls and in-memory display samples."""
from io import BytesIO
import time

from .accounts.instance_profile import select_instance
from .instance_content.server_refresh import servers_dat
from .instance_management.copy import fixture
from .instance_settings import quick_play
from .launcher_settings import appearance_packs as packs


def wheel(ui, point, direction, count):
    ui.screen.mouseMove(*point)
    time.sleep(.25)
    for _ in range(count):
        ui.screen.mousePress(direction)
        time.sleep(.09)
    time.sleep(.4)


def frame(ui):
    from PIL import Image
    ui.words()
    return Image.open(BytesIO(ui.frame)).convert("RGB")


def changed(before, after, box):
    from PIL import ImageChops
    diff = ImageChops.difference(before.crop(box), after.crop(box)).convert("L")
    return sum(diff.histogram()[12:]) > 80


def contained(ui, heading, point):
    x, y = heading
    a, b = point
    anchor = (x-35, y-9, x+35, y+9)
    content = (a-45, b-25, a+55, b+30)
    ui.screen.mouseMove(a, b)
    time.sleep(.5)
    start = frame(ui)
    for direction in (5, 4):
        wheel(ui, point, direction, 8)
        after = frame(ui)
        if changed(start, after, anchor):
            raise AssertionError("Outer Settings heading moved while scrolling the child")
        if changed(start, after, content):
            break
    else:
        raise AssertionError("No visible motion inside the nested Settings control")
    reverse = 9 - direction
    wheel(ui, point, reverse, 12)
    returned = frame(ui)
    if changed(start, returned, anchor) or not changed(after, returned, content):
        raise AssertionError("Reverse wheel did not move the nested control independently")
    wheel(ui, point, reverse, 4)
    edge = frame(ui)
    if changed(returned, edge, anchor) or changed(returned, edge, content):
        raise AssertionError("Wheel input at the start of the list did not stay contained")
    print("Child moved with stationary heading in both wheel directions", flush=True)


def outer(ui, heading, point):
    x, y = heading
    ui.screen.mouseMove(*point)
    time.sleep(.5)
    start = frame(ui)
    for direction in (5, 4):
        wheel(ui, point, direction, 4)
        if changed(start, frame(ui), (x-35, y-9, x+35, y+9)):
            print("Outer Settings content responds to wheel input", flush=True)
            return
    raise AssertionError("Outer Settings content did not scroll")


def launcher(ui, app):
    with packs.packs(ui, app, extra_icons=True) as base:
        ax, _ = packs.gallery(ui, app, False)
        # Narrow the 900-point Settings window so the icon grid wraps to three columns.
        left, top = map(int, ui.shell('"$HOME/SheepQA/runtime/window-bounds" prefs-close').split())
        right = left - 14 + 900
        ui.screen.mouseMove(right-1, top+200)
        time.sleep(.3)
        ui.screen.mouseDown(1)
        try:
            for amount in range(5, 101, 5):
                ui.screen.mouseMove(right-amount, top+200)
                time.sleep(.025)
        finally:
            ui.screen.mouseUp(1)
        for title in ("Dark Mode", "Icon Themes"):
            if title == "Icon Themes":
                ax.get_by_id("launcher-settings-search").fill("")
                packs.select_icon_themes(ax)
            time.sleep(.5)
            ui.wait(title)
            # Use the content heading, including when the sidebar has the same title.
            x, y = max(((x, y) for label, x, y in ui.labels + ui.enlarged_words()
                        if title.casefold() in label.casefold()
                        and (title != "Icon Themes" or top - 20 <= y <= top + 100)), key=lambda item: item[0])
            print("Testing", title, "at", x, y, flush=True)
            if title == "Dark Mode":
                selected = ax.within("dark-theme-options").get_by_id("theme-card/dark")
                selected.expect_selected()
                # The horizontal gallery lets vertical wheel input reach Settings.
                outer(ui, (x, y), (x+60, y+77))
            else:
                selected = ax.within("icon-theme-options").get_by_id("icon-theme/workspace")
                selected.expect_selected()
                contained(ui, (x, y), (x+45, y+110))
                preview = ax.get_by_id("icon-theme-preview-grid", name="Icon preview")
                if preview.wait_until_visible().inspect()[:2] != ["AXGroup", "id"]:
                    raise AssertionError("Expected an identified icon preview group")
                contained(ui, (x, y), (x+320, y+110))
                selected.expect_selected()
                ax.get_by_id("apply-icon-theme").expect_disabled()
                ax.get_by_id("icon-theme-search").fill("Wool")
                ax.get_by_id("icon-theme/workspace").expect_absent()
        ui.stop(app, menu=False)
        packs.guest(ui, base + 'grep -qx DarkTheme=dark "$localcfg" && grep -qx IconTheme=workspace "$localcfg" || exit 75')


def instance(ui, app):
    with fixture(ui, app, "scroll", unique=True) as root:
        base = quick_play.fixture_paths(root)
        ui.shell(base + 'cd WoolSource/.minecraft\ntest ! -L servers.dat && test ! -e servers.dat.next\n' +
                 servers_dat([(f"Grove {chr(65+i)*5}", f"127.0.0.1:{26000+i}") for i in range(24)]))
        ax = select_instance(ui, app)
        quick_play.open_editor(ax).click()
        ax.get_by_id("instance-quick-play-choose-server", name="Choose Server").click()
        ax.within(quick_play.LIST).get_by_id("instance-quick-play-destination-0").wait_until_actionable()
        w, h = frame(ui).size
        anchor = (w//2, h//2)
        for direction in (5, 4):
            for _ in range(8):
                try:
                    x, y = ui.wait("Choose Server", timeout=1)
                    if y + 135 < frame(ui).height - 80:
                        break
                except TimeoutError:
                    pass
                wheel(ui, anchor, direction, 3)
            else:
                continue
            break
        else:
            raise AssertionError("Could not reveal the saved server list")
        ui.wait("Grove", timeout=5)
        rows = [(a, b) for label, a, b in ui.labels + ui.enlarged_words()
                if "grove" in label.casefold() and y < b < y+190]
        if not rows:
            raise AssertionError("No synthetic destinations visible under Choose Server")
        point = min(rows, key=lambda row: abs(row[1] - y - 85))
        print("Quick Play heading, row and visible label count", (x, y), point, len(rows), flush=True)
        contained(ui, (x, y), point)
        ax.get_by_id(quick_play.ADDRESS).run("value", value="")
        outer(ui, (x, y), (x-125, y))
        ax.get_by_id("revert-settings").click()
        ax.get_by_id(quick_play.ADDRESS).expect_absent()
        ui.stop(app, menu=False)
        quick_play.check_settings(ui, base, None)
