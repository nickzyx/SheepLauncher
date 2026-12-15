# SPDX-License-Identifier: GPL-3.0-only
"""Check Sheep's component color coverage and optionally compare Mac renders."""
from argparse import ArgumentParser
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1] / "launcher/minecraft-workspace/src/workspace"
SURFACES = ("library", "appearance", "tabs", "dialog", "palette")
# Exceptions are limited to native window artwork, fixed preview illustrations,
# legacy schema defaults and color conversion. New controls use theme roles.
ARTWORK = {
    "view.rs": {"button", "glyph"},
    "preferences/appearance.rs": {"appearance_option", "paint_wallpaper", "paint_window", "paint_orb"},
    "preferences/theme_editor.rs": {"role", "swatches", "contrast"},
    "preferences/theme_editor/simple.rs": {"quick_swatches"},
    "preferences/custom_theme.rs": {"hex_color"},
}


def audit():
    registry = (ROOT / "theme/registry.rs").read_text()
    fields, shades = registry.split("const SHADES:")
    keys = set(re.findall(r'\bcolor\(\s*"([\w.]+)"', fields))
    keys.update(re.findall(r'path:\s*"([\w.]+)",[^{}]+?default:\s*DefaultValue::Color', fields))
    keys.update(re.findall(r'\(\s*"(\w+\.\w+)"', shades))
    used = set()
    problems = []
    for path in ROOT.rglob("*.rs"):
        name = path.relative_to(ROOT).as_posix()
        if name in ("preferences/schemes/presets.rs", "preferences/theme_v2.rs") or name.startswith("theme/"):
            continue
        function = ""
        for n, line in enumerate(path.read_text().splitlines(), 1):
            if line == "mod tests {":
                break
            signature = re.search(r"\bfn (\w+)", line)
            if signature:
                function = signature[1]
            if name == "theme.rs" and function != "interactive":
                continue
            if line.lstrip().startswith("//"):
                continue
            if re.search(r'\b0x[0-9a-fA-F_]{6,8}\b|"#[0-9a-fA-F]{6,8}"', line) and function not in ARTWORK.get(name, set()):
                problems.append(f"Hardcoded color in {name} line {n}")
            used.update(re.findall(r'"(\w+\.\w+)"', line))
    problems.extend(f"No component uses {key}" for key in sorted(keys - used))
    if problems:
        raise SystemExit("\n".join(problems))
    print(f"All {len(keys)} registered colors have a component reference.")


def compare(before, after):
    from PIL import Image, ImageChops
    catalog = (ROOT / "preferences/schemes/presets.rs").read_text()
    themes = re.findall(r'Preset\s*\{\s*id:\s*"[^"]+",\s*name:\s*"([^"]+)"', catalog)
    if not themes or len(set(themes)) != len(themes):
        raise SystemExit("Invalid preset catalog")
    changes = []
    for name in themes:
        for view in SURFACES:
            relative = Path(name.lower().replace(" ", "-")) / f"{view}.png"
            with Image.open(before / relative) as a, Image.open(after / relative) as b:
                if a.size != b.size or any(channel.getbbox() for channel in
                        ImageChops.difference(a.convert("RGBA"), b.convert("RGBA")).split()):
                    changes.append(str(relative))
    if changes:
        raise SystemExit("Changed renders\n" + "\n".join(changes))
    print(f"All {len(themes) * len(SURFACES)} renders are unchanged.")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--compare", nargs=2, type=Path, metavar=("BEFORE", "AFTER"))
    args = parser.parse_args()
    audit()
    if args.compare:
        compare(*args.compare)
