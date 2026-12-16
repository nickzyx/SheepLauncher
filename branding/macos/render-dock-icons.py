from copy import deepcopy
import json
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET


ROOT = Path(__file__).resolve().parent
BASE = ROOT / "SheepLauncher.icon"
SVG = "http://www.w3.org/2000/svg"
APPEARANCES = ("Default", "Dark", "ClearLight", "ClearDark")
COLORS = ("sky", "blue", "coral", "gold", "green", "marshmallow", "midnight", "noir")


def srgb(hex_color):
    channels = [int(hex_color[index:index + 2], 16) / 255 for index in (1, 3, 5)]
    return "extended-srgb:" + ",".join(f"{channel:.6f}" for channel in channels) + ",1"


def color_project(directory, name):
    project = directory / f"{name}.icon"
    shutil.copytree(BASE, project)
    source = ET.parse(ROOT.parent / "artwork" / f"{name}.svg").getroot()
    background, wool, neck = (
        source.find(f".//*[@id='{identifier}']") for identifier in ("tile", "wool", "neck")
    )
    colors = [stop.attrib["stop-color"] for stop in background]

    manifest = project / "icon.json"
    data = json.loads(manifest.read_text())
    data["fill-specializations"][0]["value"]["linear-gradient"] = [srgb(colors[0]), srgb(colors[-1])]
    manifest.write_text(json.dumps(data, indent=2) + "\n")

    foreground_file = project / "Assets" / "Sky.svg"
    foreground = ET.parse(foreground_file)
    definitions = foreground.getroot().find(f"{{{SVG}}}defs")
    definitions[:] = [deepcopy(wool), deepcopy(neck)]
    foreground.write(foreground_file, encoding="unicode")

    eyes_file = project / "Assets" / "Eyes.svg"
    eyes = ET.parse(eyes_file)
    original_eyes = source.find(".//*[@id='eyes']")
    eye_color = original_eyes.attrib["fill"] if original_eyes is not None else colors[len(colors) // 2]
    eyes.getroot().find(f"{{{SVG}}}path").set("fill", eye_color)
    eyes.write(eyes_file, encoding="unicode")
    return project


def render(composer, project, rendition, output):
    artwork = output.with_suffix(".artwork.png")
    subprocess.run(
        [
            composer, project, "--export-image", "--output-file", artwork,
            "--platform", "macOS", "--rendition", rendition,
            "--width", "824", "--height", "824", "--scale", "1",
            "--design-generation", "26",
        ],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    subprocess.run(
        ["sips", "--padToHeightWidth", "1024", "1024", artwork, "--out", output],
        check=True,
        stdout=subprocess.DEVNULL,
    )


def main():
    ET.register_namespace("", SVG)
    developer = Path(subprocess.check_output(["xcode-select", "-p"], text=True).strip())
    composer = developer.parent / "Applications" / "Icon Composer.app" / "Contents" / "Executables" / "ictool"
    if not composer.is_file():
        raise SystemExit("Select an Xcode installation that includes Icon Composer.")

    with TemporaryDirectory() as temporary:
        directory = Path(temporary)
        for appearance in APPEARANCES:
            render(composer, BASE, appearance, directory / f"{appearance}.png")
        for name in COLORS:
            render(composer, color_project(directory, name), "Default", directory / f"{name}.png")
        destination = ROOT / "dock"
        destination.mkdir(exist_ok=True)
        for name in (*APPEARANCES, *COLORS):
            shutil.copyfile(directory / f"{name}.png", destination / f"{name}.png")


if __name__ == "__main__":
    main()
