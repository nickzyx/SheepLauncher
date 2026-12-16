# SPDX-License-Identifier: GPL-3.0-only
"""Observe the caret on the signed-in guest without saving frames."""

from io import BytesIO
import time

from ..instance_management.copy import fixture


def frame(ui):
    from PIL import Image
    for _ in range(3):
        buffer = BytesIO()
        buffer.name = "frame.png"
        try:
            ui.screen.captureScreen(buffer)
            if buffer.tell():
                buffer.seek(0)
                return Image.open(buffer).convert("L")
        except TimeoutError:
            pass
        ui.screen.disconnect()
        ui.screen = ui.connect()
    raise TimeoutError("Could not obtain a fresh caret frame")


def caret_contrast(image, strip, *, empty=False):
    x, y, right, bottom = strip
    background = image.getpixel((x - 2 if empty else right + 2, (y + bottom) // 2))
    return max(abs(pixel - background) for pixel in image.crop(strip).getextrema())


def wait_for_hidden(ui, strip):
    for _ in range(12):
        if caret_contrast(frame(ui), strip) < 30:
            return
        time.sleep(.07)
    raise AssertionError("Caret did not enter the hidden phase before typing")


def check_height(image, strip):
    x, y, _, bottom = strip
    region = image.crop((x - 35, y - 5, x - 2, bottom + 5))
    background = region.getpixel((0, 0))
    glyphs = region.point(lambda pixel: 255 if abs(pixel - background) > 35 else 0)
    bounds = glyphs.getbbox()
    if not bounds:
        raise AssertionError("Could not locate the glyphs next to the caret")
    text_height = bounds[3] - bounds[1]
    text_center = y - 5 + (bounds[1] + bounds[3]) / 2
    if not text_height <= bottom - y <= text_height + 8 or abs(text_center - (y + bottom) / 2) > 4:
        raise AssertionError("Caret height or vertical position does not align with the text")


def blink(ui, label, *, after_key=False, check_fade=False, empty=False):
    from PIL import ImageChops
    # Locate the caret by looking for a thin, repeating vertical change.
    start = time.monotonic()
    first = frame(ui)
    initial_delay = time.monotonic() - start
    previous = first
    strip = None
    samples = []
    contrast = []
    brightest = None
    for _ in range(38):
        time.sleep(.04)
        current = frame(ui)
        if strip:
            level = caret_contrast(current, strip, empty=empty)
            if level > max(contrast):
                brightest = current
            contrast.append(level)
            peak = max(contrast)
            hidden = min(contrast)
            span = peak - hidden
            low = hidden + span * .15 if empty else 12
            high = peak - span * .15
            solid = [value >= high for value in contrast if value <= low or value >= high]
            changes = sum(old != new for old, new in zip(solid, solid[1:]))
            intermediate = any(hidden + span * .2 < value < hidden + span * .8 for value in contrast)
            if span >= 40 and changes >= 2 and (intermediate or not check_fade):
                if after_key:
                    if initial_delay > .35:
                        raise AssertionError("First post-edit frame arrived too late to verify reset")
                    if contrast[0] < high:
                        raise AssertionError("Insertion caret was hidden immediately after typing")
                if check_fade:
                    check_height(brightest, strip)
                print(f"Verified {label} caret {'fade and height' if check_fade else 'blink'}.", flush=True)
                return strip
            continue
        difference = ImageChops.difference(previous, current)
        difference.paste(0, (0, 0, current.width, 40))
        # Intersect shifted masks to isolate uninterrupted vertical runs.
        mask = difference.point(lambda n: 255 if n > 22 else 0)
        for distance in (1, 2, 4):
            mask = ImageChops.darker(mask, ImageChops.offset(mask, 0, -distance))
        bounds = mask.getbbox()
        if bounds:
            bounds = (*bounds[:3], bounds[3] + 7)
        if len(samples) < 8:
            samples.append((difference.getextrema()[1], bounds))
        previous = current
        if not bounds:
            continue
        x, y, right, bottom = bounds
        if not (1 <= right - x <= 3 and 10 <= bottom - y <= 55):
            continue
        strip = bounds
        contrast = [caret_contrast(image, strip, empty=empty) for image in (first, current)]
        brightest = first if contrast[0] >= contrast[1] else current
    raise AssertionError(f"No repeating {label} caret detected (mask samples {samples}, contrast {contrast})")


def steady(ui, strip, label):
    time.sleep(.25)
    image = frame(ui)
    # Selection may change the background on the left of the insertion point.
    # A solid caret would still contrast with the unselected background to its right.
    if caret_contrast(image, strip) > 60:
        raise AssertionError(f"Visible insertion caret during {label}")
    before = image.crop(strip).tobytes()
    for _ in range(8):
        time.sleep(.1)
        if frame(ui).crop(strip).tobytes() != before:
            raise AssertionError(f"Caret changed during {label}")


def exercise(ui, app):
    with fixture(ui, app, "caret", unique=True) as root:
        ui.launch(app)
        ax = ui.ax(app)
        instance = ax.get_by_id("instance/WoolSource", name="WoolSource")
        instance.click(45)
        ax.get_by_id("sidebar-rename").click()
        dialog = ax.get_by_id("confirm-dialog", name="Rename").wait_until_visible()
        motion = ui.shell("""osascript -l JavaScript -e 'ObjC.import("AppKit"); $.NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion'""")
        if motion != "false":
            raise RuntimeError("The guest requests reduced motion. Blinking is disabled.")
        name = ax.get_by_id("rename-instance-name", name="Name").wait_until_visible()
        ui.type("woolproof")
        name.run("value", value="woolproof")
        before = blink(ui, "rename", check_fade=True)
        wait_for_hidden(ui, before)
        ui.screen.keyPress("w")
        time.sleep(.05)
        after = blink(ui, "typed", after_key=True)
        if after[0] <= before[0] or after[1] != before[1]:
            raise AssertionError("Caret did not advance after typing")
        # Select the synthetic word with a double click. VNC Meta is not
        # reliably mapped to the guest Command key on every Tart version.
        ui.screen.mouseMove(after[0] - 10, (after[1] + after[3]) // 2)
        time.sleep(.2)
        ui.screen.mousePress(1)
        time.sleep(.08)
        ui.screen.mousePress(1)
        ui.screen.mouseMove(30, 70)
        steady(ui, after, "selection")
        ui.key("right")
        if blink(ui, "collapsed selection") != after:
            raise AssertionError("Collapsing selection did not restore the insertion point")
        ui.key("esc")
        dialog.expect_absent()
        instance.wait_until_visible()
        ui.shell(root + 'grep -qx name=WoolSource WoolSource/instance.cfg')
        ax.get_by_id("open-command-palette").click()
        ax.get_by_id("command-palette").wait_until_visible()
        blink(ui, "empty palette", empty=True)
        ui.type("launcher settings")
        query = ax.get_by_id("palette-command-search", name="Search commands")
        query.run("value", value="launcher settings")
        blink(ui, "palette")
        query.run("value", value="launcher settings")
        ax.get_by_id("palette-settings").click()
        search = ax.get_by_id("launcher-settings-search", name="Search launcher settings")
        search.wait_until_visible().focus()
        ui.type("sort")
        search.run("value", value="sort")
        blink(ui, "inline")
        search.run("value", value="sort")
        search.fill("Light Mode")
        ax.get_by_id("preferences-navigation/Appearance", name="Appearance").click()
        ax.get_by_id("new-light-theme", name="New light theme").click()
        name = ax.get_by_id("theme-name", name="Theme name").wait_until_visible()
        name.fill("Wool draft")
        name.focus()
        ui.type("w")
        name.run("value", value="Wool draftw")
        blink(ui, "inset theme name")
        ax.get_by_id("cancel-theme", name="Cancel").click()
        name.expect_absent()
        ax.get_by_id("launcher-settings-page", name="Appearance").wait_until_visible()
        ui.stop(app, menu=False)

        def open_notes():
            ui.launch(app)
            instance.click(45)
            ax.get_by_id("sidebar-overview").click()
            ax.get_by_id("editor-nav-Notes", name="Notes").click()
            return ax.get_by_id("instance-notes-field", name="Instance notes").wait_until_visible()

        notes = open_notes()
        notes.fill("first\nsecond")
        notes.focus()
        ui.key("end")
        position = blink(ui, "multiline")
        notes.run("value", value="first\nsecond")
        save = ax.get_by_id("instance-notes-save", name="Save Notes")
        save.focus()
        steady(ui, position, "blur")
        notes.focus()
        if blink(ui, "refocused") != position:
            raise AssertionError("Refocusing notes lost the insertion point")
        save.click()
        ax.get_by_id("instance-notes-result", name="Notes saved.").wait_until_visible()
        ui.stop(app, menu=False)
        open_notes().run("value", value="first\nsecond")
        save.expect_disabled()
        ui.stop(app, menu=False)
