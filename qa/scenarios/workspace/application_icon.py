# SPDX-License-Identifier: GPL-3.0-only
"""Inspect the installed Sheep bundle and its AppKit icon in memory only."""
from base64 import b64decode
from hashlib import sha256
from io import BytesIO
import json
import plistlib
import subprocess

from package import BUILD
from . import open_creation
from ..launcher_settings import open_page


def check_workspace(ui, app, ax):
    status = ax.get_by_id("library-backend-status", name="Sheep backend").wait_until_visible()
    if status.inspect() != ["AXGroup", "id"]:
        raise AssertionError("Expected an identified, noninteractive Sheep backend status")
    for label in ("Main Toolbar", "Instance Toolbar", "News Toolbar", "Lock Toolbars", "Meow", "Cat Packs"):
        ax.get_by_name(label).expect_absent()

    panel = open_creation(ax)
    ftb = panel.get_by_id("creation-source/ftb", name="FTB").wait_until_actionable()
    panel.get_by_name("FTB Legacy").expect_absent()
    ftb.click()
    panel.get_by_id("creation-source/ftb", name="FTB, selected").wait_until_visible()
    panel.get_by_id("pack-query", name="Search modpacks").wait_until_visible()
    for label in ("Private", "Add pack", "Remove selected pack", "Enter pack code:"):
        panel.get_by_name(label).expect_absent()
    panel.get_by_id("close-dialog", name="Cancel").click()
    ax.get_by_id("creation-dialog").expect_absent()

    open_page(ui, app, "General")
    ax.get_by_name("Replace toolbar with menubar").expect_absent()
    ax.get_by_id("preferences-navigation/Appearance", name="Appearance").click()
    ax.get_by_id("launcher-settings-page", name="Appearance").wait_until_visible()
    for label in ("Enable cat", "Cat Opacity", "Cat Scaling", "Cat Pack", "Cat Pack:", "Cat Packs",
                  "View cat packs folder."):
        ax.get_by_name(label).expect_absent()


def normalize(icon):
    from PIL import Image

    icon = icon.convert("RGBA")
    box = icon.getchannel("A").point(lambda a: 255 if a > 180 else 0).getbbox()
    if not box:
        raise AssertionError("Empty application artwork")
    return icon.crop(box).resize((128,128), Image.Resampling.LANCZOS).convert("RGB")


def distance(a,b):
    from PIL import ImageChops, ImageStat

    return round(sum(ImageStat.Stat(ImageChops.difference(a,b).crop((12,12,116,116))).mean)/3,2)


def exercise(ui,app):
    from PIL import Image

    mac = BUILD.parents[1] / "branding/macos"
    contents = BUILD / "account-sheep/SheepLauncher.app/Contents"
    catalog = contents / "Resources/Assets.car"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    for key in ("CFBundleIconName","CFBundleIconFile"):
        if info.get(key) != "SheepLauncher":
            raise AssertionError("Missing icon binding in built bundle")
    entries = json.loads(subprocess.check_output(["assetutil","--info",catalog]))
    for kind in ("IconGroup","IconImageStack"):
        appearances = {entry.get("Appearance"):entry.get("SHA1Digest") for entry in entries
                       if entry.get("AssetType") == kind}
        if not all(appearances.get(n) for n in ("NSAppearanceNameDarkAqua","NSAppearanceNameAqua")):
            raise AssertionError("Both icon appearances must be compiled")
        if appearances["NSAppearanceNameDarkAqua"] == appearances["NSAppearanceNameAqua"]:
            raise AssertionError("Identical appearance variants")
    vectors = {entry.get("Name") for entry in entries if entry.get("AssetType")=="Vector"}
    if not {"SheepLauncher_Assets/"+s for s in ("Sky","Midnight","Eyes")} <= vectors:
        raise AssertionError("Required vector layers missing from compiled icon")
    executable = (contents / "MacOS/SheepLauncher").read_bytes()
    refs = {}
    offsets = {}
    for mode,suffix in (("Default",""),("Dark","-dark")):
        path = mac / ("SheepLauncher"+suffix+".icns")
        if path.read_bytes() not in executable:
            raise AssertionError("Development icon was not embedded")
        offsets[mode] = (executable.index(path.read_bytes()), path.stat().st_size)
        refs[mode] = normalize(Image.open(path))
        error = distance(refs[mode],normalize(Image.open(mac / "previews" / (mode+".png"))))
        print("Branding ICNS reference",mode,error,flush=True)
        if error > 28:
            raise AssertionError("Fallback artwork differs from intended preview")
    if distance(*refs.values()) < 45:
        raise AssertionError("Light and dark artwork should be visually distinct")
    if (contents / "Resources/SheepLauncher.icns").read_bytes() != (mac / "SheepLauncher.icns").read_bytes():
        raise AssertionError("Packaged fallback differs from approved source")
    for relative in ("Resources/Assets.car","Resources/SheepLauncher.icns","MacOS/SheepLauncher","MacOS/sheep-backend"):
        expected = sha256((contents/relative).read_bytes()).hexdigest()
        actual = ui.shell('cd "$HOME/SheepQA/runtime/SheepLauncher.app/Contents" && shasum -a 256 '+relative+" | cut -d' ' -f1")
        if actual != expected:
            raise AssertionError("Guest bundle differs from tested host build")
    ui.launch(app)
    try:
        ax = ui.ax(app)
        ax.get_by_id("instance/Seed",name="WoolTest").wait_until_actionable(45)
        for mode in ("Running","Default","Dark"):
            raw=ui.shell('cd "$HOME/SheepQA/runtime" && ./application-icon '+mode)
            image=normalize(Image.open(BytesIO(b64decode(raw,validate=True))))
            errors={name:distance(image,icon) for name,icon in refs.items()}
            print("Branding guest AppKit",mode,errors,flush=True)
            if min(errors.values())>30 or abs(errors["Default"]-errors["Dark"])<25:
                raise AssertionError("Guest AppKit icon does not match either intended variant")
        # The installed icon follows the system icon style, independent of
        # AppKit drawing overrides. Also render both embedded development
        # fallbacks directly without changing any guest appearance preference.
        for mode,(start,length) in offsets.items():
            result=ui.shell(f'cd "$HOME/SheepQA/runtime" && ./application-icon {mode} {start} {length}')
            image=normalize(Image.open(BytesIO(b64decode(result,validate=True))))
            error=distance(image,refs[mode])
            print("Branding guest embedded fallback",mode,error,flush=True)
            if error > 20:
                raise AssertionError("Guest fallback rendering differs from staged artwork")
        check_workspace(ui, app, ax)
        if ui.instance_name(app)!="WoolTest":
            raise AssertionError("Unexpected change to the seed")
    finally:
        ui.stop(app,menu=False)
