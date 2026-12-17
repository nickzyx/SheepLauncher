# SPDX-License-Identifier: GPL-3.0-only
from subprocess import CalledProcessError
import time


def quit_with_settings(ui, app):
    from ..java.instance_download import editor_close_position
    from ..launcher_settings import open_page

    try:
        ui.shell('"$HOME/SheepQA/runtime/window-kvo"')
    except CalledProcessError as error:
        raise AssertionError(f"AppKit window observation check exited with status {error.returncode}") from None
    ax = ui.ax(app)
    try:
        for page in ("General", "Shortcuts"):
            ui.launch(app)
            ax.get_by_id("pane/0/library").wait_until_visible(45)
            open_page(ui, app, page)
            ui.stop(app)
        ui.launch(app)
        ax.get_by_id("pane/0/library").wait_until_visible(45)
        open_page(ui, app, "General")
        ui.screen.mouseMove(*editor_close_position(ui, preferences=True))
        ui.screen.mousePress(1)
        ax.get_by_id("launcher-settings-search").expect_absent(20)
        ax.get_by_id("pane/0/library").wait_until_visible(20)
        open_page(ui, app, "General")
        ui.stop(app)
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)


def library_menu(ax, item, name, *, pane=0):
    library = ax.get_by_id(f"pane/{pane}/library", name="Installed instances")
    if not {"AXGroup", "id", "AXPress"}.issubset(library.wait_until_actionable(45).inspect()):
        raise AssertionError("Library pane lacks the context-menu accessibility action")
    library.click()
    menu = f"pane/{pane}/library-menu"
    ax.get_by_id(menu).wait_until_visible()
    option = ax.within(menu).get_by_id(f"{menu}/{item}", name=name)
    if not {"AXMenuItem", "id", "AXPress"}.issubset(option.wait_until_actionable().inspect()):
        raise AssertionError("Library menu item lacks accessible action semantics")
    option.click()


def open_creation(ax):
    library_menu(ax, "new-instance", "New Instance")
    ax.get_by_id("creation-dialog", name="Create Instance").wait_until_visible()
    return ax.within("creation-dialog")


def window_controls(ui):
    return tuple(map(int, ui.shell('"$HOME/SheepQA/runtime/window-bounds" fullscreen-control').split()))


def tab_count(ui, expected):
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        _, y = window_controls(ui)
        ui.words()
        count = sum("sheep launcher" in label.casefold() and abs(row - y) < 14
                    for label, _, row in ui.labels)
        if count == expected:
            return
        time.sleep(.25)
    raise AssertionError(f"Expected {expected} library tabs, found {count}")


def new_tab(ui, app):
    tab_count(ui, 1)
    ui.click("Tab", exact=True)
    ui.click("New Tab")
    tab_count(ui, 2)
    ui.click("Tab", exact=True)
    ui.click("Close Tab")
    tab_count(ui, 1)


def library_tab_center(ui):
    _, top = window_controls(ui)
    ui.words()
    titles = [(x, y) for title, x, y in ui.labels if "sheep launcher" in title.casefold() and abs(y - top) < 14]
    if len(titles) != 1:
        raise RuntimeError("Expected one visible library tab label")
    return titles[0]


def icon_match(ui, light, general=False):
    """Compare only the pixels left of a fixed label. Never save guest frames."""
    from io import BytesIO
    from pathlib import Path
    from PIL import Image, ImageChops, ImageStat

    root = Path(__file__).resolve().parents[3]
    dock = root / "branding/macos/dock"
    paths = (dock / "sky.png", dock / "midnight.png")
    if not light:
        paths = paths[::-1]
    if general:
        x, y = ui.wait("General", exact=True, leftmost=True)
        offsets, sizes = range(26, 61), range(13, 26)
    else:
        x, y = library_tab_center(ui)
        offsets, sizes = range(42, 93), [20]
    frame = Image.open(BytesIO(ui.frame)).convert("L")
    if not general:
        brightness = ImageStat.Stat(frame.crop((x-35, y+10, x+35, y+14))).median[0]
        if (brightness > 128) != light:
            raise AssertionError("Library tab has the wrong appearance")
    def best(path, alternate):
        source = Image.open(path).convert("RGBA")
        error, opposite = 255, 255
        other = Image.open(alternate).convert("RGBA")
        if not general:
            source = source.crop(source.getchannel("A").point(lambda a: 255 if a >= 64 else 0).getbbox())
            other = other.crop(other.getchannel("A").point(lambda a: 255 if a >= 64 else 0).getbbox())
        for size in sizes:
            target = source.resize((size, size), Image.Resampling.LANCZOS)
            alpha = target.getchannel("A")
            mask = alpha.point(lambda a: 255 if a > 210 else 0)
            clear = alpha.point(lambda a: 255 if a < 16 else 0)
            if general and ImageStat.Stat(clear).mean[0] < 55:
                raise AssertionError("Expected transparent margins around the Dock icon")
            target = target.convert("L")
            alternate_ink = other.resize((size, size), Image.Resampling.LANCZOS).convert("L")
            for offset in offsets:
                left = int(x - offset - size//2)
                for dy in range(-4, 5):
                    top = int(y + dy - size//2)
                    region = frame.crop((left, top, left+size, top+size))
                    diff = ImageChops.difference(target, region)
                    if general:
                        surface = ImageStat.Stat(region, clear)
                        if surface.stddev[0] > 25 or (surface.median[0] > 128) != light:
                            continue
                    score = ImageStat.Stat(diff, mask).mean[0]
                    if score < error:
                        error = score
                        opposite = ImageStat.Stat(ImageChops.difference(alternate_ink, region), mask).mean[0]
        return error, opposite
    expected, opposite = best(*paths)
    print("Icon comparison", "General" if general else "library", "light" if light else "dark",
          round(expected, 1), round(opposite, 1), flush=True)
    if expected > 45 or expected + 10 >= opposite:
        raise AssertionError("Icon does not clearly match the expected appearance artwork")


def library_icon(ui, app):
    import uuid
    from ..launcher_settings import general
    setup = r'''
        set -eu
        cd "$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/library"
        test ! -L launcher.cfg && test -f launcher.cfg || exit 61
    ''' + "backup=.qa-theme-" + uuid.uuid4().hex + "\n"
    ui.shell(setup + 'test ! -e "$backup" && test ! -L "$backup" && cp -p launcher.cfg "$backup"')
    try:
        for scheme in ("light", "dark"):
            dock_icon = "sky" if scheme == "light" else "midnight"
            ui.shell(setup + r'''
                test -f "$backup" && test ! -L "$backup" || exit 61
                sed '/^ColorScheme=/d; /^IconTheme=/d; /^DockIcon=/d' "$backup" > launcher.cfg
            ''' + f"printf '\\nIconTheme=workspace\\nColorScheme={scheme}\\nDockIcon={dock_icon}\\n' >> launcher.cfg")
            ui.launch(app)
            try:
                ui.ax(app).get_by_id("instance/Seed", name="WoolTest").wait_until_actionable(45)
                time.sleep(.8)
                icon_match(ui, scheme == "light")
                general(ui, app)
                time.sleep(.6)
                icon_match(ui, scheme == "light", general=True)
                plain_java(ui, scheme)
            finally:
                if ui.process and ui.process.poll() is None:
                    ui.stop(app, menu=False)
    finally:
        ui.shell(setup + 'test -f "$backup" && test ! -L "$backup" && cp -p "$backup" launcher.cfg && cmp -s "$backup" launcher.cfg && rm -- "$backup"')
        print("Original Sheep workspace preferences restored", flush=True)


def plain_glyph(ui, label, center, *, danger=False):
    """Inspect the 20px glyph slot in memory. A solid tile must not fill the slot."""
    from io import BytesIO
    from PIL import Image
    x, y = center
    frame = Image.open(BytesIO(ui.frame)).convert("RGB")
    area = frame.crop((x-11, y-11, x+11, y+11))
    background = max(area.getcolors(484))[1]
    ink = [rgb for count, rgb in area.getcolors(484)
           if max(abs(a-b) for a,b in zip(rgb, background)) > 45
           for _ in range(count)]
    red = sum(r > max(g, b) + 35 for r, g, b in ink)
    print("Glyph", label, "contrasting pixels", len(ink), "red", red, flush=True)
    if not 24 <= len(ink) <= 224 or (red >= 15) != danger:
        raise AssertionError("Missing, filled or incorrectly tinted glyph for " + label)
    # Fully covered stroke pixels preserve the foreground despite antialiased edges.
    return max(ink, key=lambda rgb: sum(abs(a-b) for a, b in zip(rgb, background)))


def plain_java(ui, scheme):
    x, y = ui.wait("Java", exact=True, leftmost=True)
    plain_glyph(ui, "Java " + scheme, (x-31, y))


def check_download(ui, x, y):
    """Compare the visible arrow, shaft and tray to the bundled 17px Lucide download."""
    from io import BytesIO
    from PIL import Image, ImageDraw
    frame = Image.open(BytesIO(ui.frame)).convert("RGB")
    crop = frame.crop((x-11, y-11, x+11, y+11))
    bg = max(crop.getcolors(484))[1]
    actual = {(i,j) for i in range(22) for j in range(22)
              if max(abs(a-b) for a,b in zip(crop.getpixel((i,j)), bg)) > 45}
    ref = Image.new("1", (17,17))
    draw = ImageDraw.Draw(ref)
    draw.line([(8,2),(8,10)],1,2)
    draw.line([(5,7),(8,10),(12,7)],1,2)
    draw.line([(2,10),(2,14),(14,14),(14,10)],1,2)
    template = {(i,j) for i in range(17) for j in range(17) if ref.getpixel((i,j))}
    score = max(2*len(actual & {(i+dx,j+dy) for i,j in template})/(len(actual)+len(template))
                for dx in range(-2,8) for dy in range(-2,8))
    print("Export download glyph overlap", round(score, 3), flush=True)
    if score < .55:
        raise AssertionError("Export icon does not match the download arrow and tray")


def sidebar_details(ui, app):
    from ..instance_management.restore_selection import selected
    ui.launch(app)
    ax = ui.ax(app)
    selected(ax, "Seed", "WoolTest", click=True)
    sidebar = ax.within("instance-sidebar")
    rows = (
        ("rename", "Rename", "confirm-dialog", "Rename"),
        ("group", "Change Group", "confirm-dialog", "Ungroup Instance"),
        ("copy", "Copy Instance", "confirm-dialog", "Copy Instance"),
        ("export-instance", "Export Instance…", "export-instance-dialog", "Export Instance: WoolTest"),
        ("create-shortcut", "Create Shortcut", "shortcut-dialog", None),
        ("delete", "Delete", "delete-instance-dialog", "Remove Instance: WoolTest"),
    )
    folders = ("Minecraft", "Instance", "Mods", "Config")
    actions = [(key, label) for key, label, _, _ in rows]
    actions.extend((name.lower() + "-folder", name + " Folder") for name in folders)
    for key, label in actions:
        button = sidebar.get_by_id("sidebar-" + key, name=label).wait_until_actionable()
        if not {"AXButton", "id", "AXPress"}.issubset(button.inspect()):
            raise AssertionError("Missing sidebar button semantics for " + label)
    x, y = ui.wait("Rename", sidebar=True)
    # A sixth management row can put Delete below the viewport on compact windows.
    from ax import AXError
    from io import BytesIO
    from PIL import Image
    width, height = map(int, ui.shell('"$HOME/SheepQA/runtime/window-bounds" sheep').split())
    origin, top = map(int, ui.shell('"$HOME/SheepQA/runtime/window-bounds" fullscreen-control').split())
    right, lower = origin-54+width, top-15+height
    print("Glyph sidebar bounds", x, y, right, lower, flush=True)
    start_y = y
    for direction in (5, 4):
        ui.screen.mouseMove(x, y)
        time.sleep(.4)
        ui.words()
        hover = Image.open(BytesIO(ui.frame)).convert("RGB").getpixel((x+64,y))
        for _ in range(8):
            ui.screen.mousePress(direction)
            time.sleep(.12)
        time.sleep(.5)
        ui.screen.mouseMove(x-120, y)
        time.sleep(.3)
        x, y = ui.wait("Rename", sidebar=True)
        resting = Image.open(BytesIO(ui.frame)).convert("RGB").getpixel((x+64,y))
        print("Glyph wheel", direction, "movement", y-start_y, "hover changed", hover != resting, flush=True)
        if y < start_y:
            break
    if y == start_y:
        ui.screen.mouseMove(right-14, y)
        time.sleep(.4)
        ui.screen.mouseDown(1)
        try:
            ui.screen.mouseDrag(right-14, lower-18, step=5)
        finally:
            ui.screen.mouseUp(1)
        time.sleep(.5)
        x, y = ui.wait("Rename", sidebar=True)
        print("Glyph drag movement", y-start_y, flush=True)
    if y == start_y:
        try:
            sidebar.get_by_id("sidebar-delete").focus(2)
        except AXError as error:
            print("Glyph focus", error.reason, flush=True)
        time.sleep(.5)
        x, y = ui.wait("Rename", sidebar=True)
        print("Glyph focus movement", y-start_y, flush=True)
    # Verify the destructive label by its red foreground. Vision sometimes
    # merges the glyph with "Delete", whose full name is asserted via AX.
    from io import BytesIO
    from PIL import Image
    frame = Image.open(BytesIO(ui.frame)).convert("RGB")
    red_rows = []
    for row in range(y+120, min(y+160, frame.height)):
        reds = sum(r > max(g,b) + 35 for r,g,b in
                   frame.crop((x-23,row,x+26,row+1)).getdata())
        if reds >= 2:
            red_rows.append(row)
    print("Glyph destructive text rows", len(red_rows), "vertical space", frame.height-y, flush=True)
    print("Glyph Rename post-scroll", x, y, "red offsets", [r-y for r in red_rows], flush=True)
    for label in ("Change Group", "Copy Instance", "Export Instance", "Create Shortcut", "Delete"):
        print("Glyph", label, "offsets", [(a-x,b-y) for text,a,b in ui.labels+ui.enlarged_words() if label in text and a>850], flush=True)
    if len(red_rows) < 5:
        raise AssertionError("Missing red Delete label")
    _, bottom = ui.wait("Delete", sidebar=True)
    if abs(bottom-y-140)>6 or abs((red_rows[0]+red_rows[-1])/2 - bottom)>5:
        raise AssertionError("Unexpected red Delete text position or sidebar spacing")
    if not any(abs(b-y-112) <= 5 and a>850 and "Create Shortcut" in text for text,a,b in ui.labels+ui.enlarged_words()):
        raise AssertionError("Unexpected spacing of sidebar management rows")
    for index, (_, label, _, _) in enumerate(rows):
        ink = plain_glyph(ui, label, (x-42, round(y + index*(bottom-y)/5)), danger=index == 5)
        if label == "Rename":
            # One 8px divider separates the four folder rows from Rename.
            for offset, name in enumerate(reversed(folders), 1):
                center = (x-43, round(y - 8 - offset*(bottom-y)/5))
                folder = plain_glyph(ui, name + " Folder", center)
                if max(abs(a-b) for a, b in zip(ink, folder)) > 15:
                    raise AssertionError(f"{name} Folder ink {folder} differs from Rename {ink}")
        if label == "Export Instance…":
            check_download(ui, x-42, round(y + index*(bottom-y)/5))
    for key, label, target, name in rows:
        print("Checking sidebar dialog", key, flush=True)
        sidebar.get_by_id("sidebar-" + key, name=label).click()
        if key == "group":
            ax.get_by_role("AXRadioButton", name="Ungrouped").expect_checked()
            print("Glyph group picker confirmed ungrouped Seed", flush=True)
        dialog = ax.get_by_id(target, name=name).wait_until_visible()
        print("Glyph confirmed dialog", key, flush=True)
        if key == "delete":
            ax.get_by_id("delete-instance-cancel").click()
        elif key == "export-instance":
            ax.get_by_id("export-instance-cancel", name="Cancel").click()
        elif key == "create-shortcut":
            ax.get_by_id("shortcut-close").click()
        else:
            ui.key("esc")
        dialog.expect_absent()
        ax.get_by_id("instance-sidebar", name="Selected instance: WoolTest").wait_until_visible()
        print("Opened and canceled", label, flush=True)
    ui.stop(app, menu=False)
    ui.launch(app)
    selected(ax, "Seed", "WoolTest")
    if ui.instance_name(app) != "WoolTest":
        raise AssertionError("Canceled action changed the seed")
    ui.stop(app, menu=False)
