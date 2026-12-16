# SPDX-License-Identifier: GPL-3.0-only
"""Reject formerly valid local tab cards without touching ordinary image icons."""
import base64
from contextlib import contextmanager
from io import BytesIO
import subprocess
import uuid


def artwork():
    from PIL import Image
    for scale in range(1, 4):
        image = BytesIO()
        Image.new("RGBA", (18*scale, 18*scale), (255, 0, 255, 255)).save(image, "PNG")
        yield base64.b64encode(image.getvalue()).decode("ascii")


@contextmanager
def local_cards(ui):
    tag = "aaawool" + uuid.uuid4().hex[:16]
    base = f"tag={tag}\n" + r'''
        set -eu
        umask 077
        cd "$HOME/SheepQA"
        test -f .guest-only && test -f sheep/instances/Seed/instance.cfg || exit 71
        root="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace"
        settings="$root/launcher-settings.json"
        localroot="$root/tab-icons"
        guard="$PWD/runtime/$tag"
        external="$guard/external"
        test ! -L "$settings" && test ! -L "$localroot" && test ! -L "$guard" || exit 72
    '''
    ui.shell(base + r'''
        for file in "$guard" "$localroot/brick" "$localroot/$tag"; do
            [[ ! -e "$file" && ! -L "$file" ]] || exit 73
        done
        mkdir "$guard"
        if [[ -e "$settings" ]]; then test -f "$settings"; cp -p "$settings" "$guard/settings"; fi
        if [[ ! -e "$localroot" ]]; then mkdir "$localroot"; touch "$guard/created-root"; fi
        mkdir "$external"
    ''')
    try:
        variants = ""
        for suffix, png in zip(("", "@2x", "@3x"), artwork()):
            variants += f'printf %s {png} | base64 -D > "$dir/light{suffix}.png"\n'
            variants += f'cp "$dir/light{suffix}.png" "$dir/dark{suffix}.png"\n'
        ui.shell(base + r'''
            for parent in "$localroot" "$external"; do
                for id in "$tag" brick; do
                    dir="$parent/$id"
                    mkdir "$dir"
                    touch "$dir/$tag"
                    label="Wool Extra"
                    if [[ "$id" = brick ]]; then label="Wool Replacement"; fi
                    printf '{"schemaVersion":1,"id":"%s","name":"%s","matches":{"instanceIcons":["grass"]}}\n' "$id" "$label" > "$dir/icon.json"
        ''' + variants + r'''
                    shasum -a 256 "$dir"/icon.json "$dir"/*.png >> "$guard/manifest"
                done
            done
        ''')
        yield base, tag
    finally:
        if ui.process and ui.process.poll() is None:
            ui.key("esc")
            ui.stop("sheep", menu=False)
        ui.shell(base + r'''
            if test -f "$guard/settings"; then
                cp -p "$guard/settings" "$settings"
                cmp -s "$guard/settings" "$settings"
            else
                rm -f -- "$settings"
            fi
            test -f "$guard/manifest" && shasum -a 256 -c "$guard/manifest" >/dev/null || exit 74
            for parent in "$localroot" "$external"; do
                for id in "$tag" brick; do
                    dir="$parent/$id"
                    test ! -L "$dir" && test -f "$dir/$tag" || exit 75
                    rm -- "$dir/$tag" "$dir/icon.json" "$dir"/{light,dark}{,@2x,@3x}.png
                    rmdir "$dir"
                done
            done
            if test -f "$guard/created-root"; then rmdir "$localroot"; fi
            rm -rf -- "$guard"
            sync
        ''')
        print("Icon local fixture hashes unchanged and settings restored", flush=True)


def picker(ui, tag, external):
    if external:
        ui.app = "sheep"
        command = f'export SHEEP_TAB_ICONS="$HOME/SheepQA/runtime/{tag}/external"; exec /bin/bash "$HOME/SheepQA/runtime/guest.sh" sheep'
        ui.process = subprocess.Popen([*ui.remote, command], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    else:
        ui.launch("sheep")
    ax = ui.ax("sheep")
    ax.get_by_id("instance/Seed", name="WoolTest").click(45)
    ax.get_by_id("instance-sidebar", name="Selected instance: WoolTest").wait_until_visible()
    ax.get_by_id("sidebar-change-icon").click()
    ax.get_by_id("instance-icon-dialog").wait_until_visible()
    dialog = ax.within("instance-icon-dialog")
    def tile(name):
        return dialog.get_by_role("AXButton", name="Tab icon " + name)
    for label in ("Wool Extra", "Wool Replacement", "Brick", "Forge", "Noir"):
        tile(label).expect_absent()
        tile(label + ", selected").expect_absent()
    return tile


def exercise(ui, app):
    from ..instance_management.creation_icon import creation_fixture
    with local_cards(ui) as (base, tag), creation_fixture(ui) as (_, _, key):
        for external in (False, True):
            ui.shell(base + r'''printf '{"tab_icons":{"Seed":"%s"}}\n' "$tag" > "$settings"''')
            tile = picker(ui, tag, external)
            tile("Automatic, selected").wait_until_visible()
            tile("Grass block").click()
            tile("Grass block, selected").wait_until_visible()
            ui.stop(app, menu=False)
            ui.shell(base + 'test "$(plutil -extract tab_icons.Seed raw "$settings")" = grass')
            tile = picker(ui, tag, external)
            tile("Grass block, selected").wait_until_visible()
            tile(key).click()
            tile(key + ", selected").wait_until_visible()
            ui.stop(app, menu=False)
            ui.shell(base + f'test "$(plutil -extract tab_icons.Seed raw "$settings")" = "custom/{key}"')
            tile = picker(ui, tag, external)
            tile(key + ", selected").wait_until_visible()
            tile("Automatic").click()
            tile("Automatic, selected").wait_until_visible()
            ui.stop(app, menu=False)
            ui.shell(base + r'''if plutil -extract tab_icons.Seed raw "$settings" >/dev/null 2>&1; then exit 76; fi''')
            print("Icon bundled choice, stale fallback and ignored local cards verified",
                  "override path" if external else "workspace path", flush=True)
