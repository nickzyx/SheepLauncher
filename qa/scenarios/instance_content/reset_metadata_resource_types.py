# SPDX-License-Identifier: GPL-3.0-only
"""Verify update metadata reset across the remaining installed resource types."""

from shlex import quote
import time

from ax import AXError
from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture
from .world_refresh import guest_check, world_file


SCOPES = {
    "mods": ("Mods", "mod", "mods", "jar"),
    "core_mods": ("Core Mods", "core-mod", "coremods", "jar"),
    "nil_mods": ("Nil Mods", "nil-mod", "nilmods", "nilmod"),
    "shader_packs": ("Shader Packs", "shader-pack", "shaderpacks", "zip"),
    "texture_packs": ("Texture Packs", "texture-pack", "texturepacks", "zip"),
    "data_packs": ("Data Packs", "data-pack", "datapacks", "zip"),
    "world_data_packs": ("Data Packs", "data-pack", "saves/CanopyWorld/datapacks", "zip"),
}

PREPARE = r'''
    mkdir -p "$target/.index" "$baseline"
    for pack in Aster Birch Reserve; do
        file="$pack.$extension"
        suffix=
        if [[ "$pack" == Birch ]]; then suffix=.disabled; fi
        printf '{"pack":{"pack_format":15,"description":"%s synthetic pack"}}\n' "$pack" > "$baseline/pack.mcmeta"
        (cd "$baseline" && /usr/bin/zip -q "$pack.zip" pack.mcmeta)
        cp "$baseline/$pack.zip" "$target/$file$suffix"
        tracked="$file"
        if [[ "$target" == texturepacks && "$pack" == Birch ]]; then tracked="$file$suffix"; fi
        cat > "$baseline/$pack.pw.toml" <<EOF
name = "$pack Tracked"
filename = "$tracked"
x-prismlauncher-lock-update = true

[download]
mode = "url"
url = "https://example.invalid/$pack.zip"
hash-format = "sha512"
hash = "synthetic"

[update.modrinth]
mod-id = "test-$pack"
version = "test-version-$pack"
EOF
        if [[ "$target" == shaderpacks && "$pack" != Birch ]]; then
            cp "$baseline/$pack.pw.toml" "$target/$pack.pw.toml"
        else
            cp "$baseline/$pack.pw.toml" "$target/.index/$pack.pw.toml"
        fi
    done
    if [[ "$target" == shaderpacks ]]; then
        cp "$baseline/Aster.pw.toml" "$target/.index/Aster.pw.toml"
    fi
'''

VERIFY = r'''
    verify_metadata() {
        local path="$1" pack="$2"
        if [[ " $missing " == *" $pack "* ]]; then
            test ! -e "$path" && test ! -L "$path"
        else
            test -f "$path" && test ! -L "$path" && cmp -s "$baseline/$pack.pw.toml" "$path"
        fi
    }
    for pack in Aster Birch Reserve; do
        file="$pack.$extension"
        suffix=
        opposite=.disabled
        if [[ "$pack" == Birch ]]; then suffix=.disabled; opposite=; fi
        test -f "$target/$file$suffix" && test ! -L "$target/$file$suffix" || exit 54
        cmp -s "$baseline/$pack.zip" "$target/$file$suffix"
        test ! -e "$target/$file$opposite" && test ! -L "$target/$file$opposite" || exit 55
        if [[ "$target" == shaderpacks && "$pack" != Birch ]]; then
            verify_metadata "$target/$pack.pw.toml" "$pack"
        else
            verify_metadata "$target/.index/$pack.pw.toml" "$pack"
        fi
    done
    if [[ "$target" == shaderpacks ]]; then
        verify_metadata "$target/.index/Aster.pw.toml" Aster
    fi
'''


def paths(base, kind):
    _, _, target, extension = SCOPES[kind]
    return (
        base + f"\ntarget={quote(target)}\nextension={quote(extension)}\n"
        f"baseline=reset-{quote(kind)}\n"
    )


def verify(ui, base, kind, missing="", phase="reset"):
    script = paths(base, kind) + f"missing={quote(missing)}\n" + VERIFY
    guest_check(ui, script, f"Resource archives or sidecars differed after {phase} for {kind}")


def open_scope(ui, app, kind):
    title, prefix, _, _ = SCOPES[kind]
    ax = select_instance(ui, app)
    ax.get_by_id("sidebar-overview").click()
    nav = "Worlds" if kind == "world_data_packs" else "Mods" if kind in ("core_mods", "nil_mods") else title
    ax.get_by_id(f"editor-nav-{nav}").click()
    ax.get_by_id(f"editor-nav-{nav}", name=f"{nav}, selected").wait_until_visible()
    if kind == "world_data_packs":
        world = ax.get_by_role("AXButton", name="Canopy World").wait_until_visible()
        try:
            world.click(timeout=0)
        except AXError as error:
            if error.reason != "unsupported":
                raise
            ui.click("Canopy World", exact=True)
            print("Used a visual click to select the synthetic world because AXPress is unavailable.", flush=True)
        ax.get_by_id("world-data-packs").click()
    elif kind in ("core_mods", "nil_mods"):
        ax.get_by_id(f"{prefix}-tab", name=title).click()
        ax.get_by_id(f"{prefix}-tab", name=f"{title}, selected").wait_until_visible()
    return ax


def row(ax, prefix, index, label):
    return ax.get_by_id(f"{prefix}-row/{index}", name=label)


def select(ui, ax, prefix, *, pair=False):
    first = row(ax, prefix, 0, "Aster Tracked")
    first.click()
    first.expect_selected()
    if pair:
        second = row(ax, prefix, 1, "Birch Tracked")
        second.wait_until_visible()
        position = ui.wait("Birch Tracked", exact=True)
        ui.screen.mouseMove(*position)
        ui.screen.keyDown("shift")
        try:
            time.sleep(.25)
            ui.screen.mouseDown(1)
            time.sleep(.15)
            ui.screen.mouseUp(1)
            time.sleep(.25)
        finally:
            ui.screen.keyUp("shift")
        first.expect_selected()
        second.expect_selected()
        print("Used Shift-click for the selection range because AX cannot send a modified press.", flush=True)


def confirm(ax, reset):
    confirmation = ax.get_by_role("AXButton", name="Reset Update Metadata")
    reset.click()
    ax.get_by_role("AXButton", name="Cancel").wait_until_actionable()
    return confirmation


def exercise(ui, app, kind):
    _, prefix, _, extension = SCOPES[kind]
    with fixture(ui, app, "reset_metadata_" + kind, unique=True) as root:
        base = root + r'''
            test -d WoolSource && test ! -L WoolSource && test -f "WoolSource/$tag"
            cd WoolSource/.minecraft
        '''
        guest_check(ui, paths(base, kind) + PREPARE, f"Could not prepare the tagged fixture for {kind}")
        shadow = {"data_packs": "world_data_packs", "world_data_packs": "data_packs"}.get(kind)
        if shadow:
            guest_check(ui, base + world_file("CanopyWorld", "Canopy World"), "Could not seed a tagged world")
            guest_check(ui, paths(base, shadow) + PREPARE, "Could not prepare the sibling data pack scope")
        if kind == "mods":
            guest_check(ui, paths(base, kind) + """
                test ! -e mods/Aster.jar.disabled && test ! -L mods/Aster.jar.disabled || exit 41
                cp mods/Aster.jar mods/Aster.jar.disabled
            """, "Could not add a tagged shared copy")
            ax = open_scope(ui, app, kind)
            first = ax.get_by_id("mod-row/0")
            first.click()
            first.expect_selected()
            ax.get_by_id("mod-reset-metadata", name="Reset Update Metadata").click()
            ax.get_by_id("mod-error", name="Select both the enabled and disabled copies to reset their shared update metadata.").wait_until_visible()
            ui.stop(app, menu=False)
            guest_check(ui, paths(base, kind) + """
                cmp -s mods/Aster.jar.disabled "$baseline/Aster.zip"
                cmp -s mods/Aster.jar "$baseline/Aster.zip"
                cmp -s mods/.index/Aster.pw.toml "$baseline/Aster.pw.toml"
                rm -- mods/Aster.jar.disabled
            """, "Shared copies or metadata changed after refusal")
            verify(ui, base, kind, phase="shared copy refusal")
            print("Verified shared metadata refusal for an incomplete selection.", flush=True)
        ax = open_scope(ui, app, kind)
        reset = ax.get_by_id(f"{prefix}-reset-metadata", name="Reset Update Metadata")
        status = ax.get_by_id(f"{prefix}-reset-status", name="Update metadata reset.")
        row(ax, prefix, 0, "Aster Tracked").wait_until_visible()
        reset.expect_absent()
        verify(ui, base, kind, phase="fixture setup")

        if kind == "shader_packs":
            select(ui, ax, prefix, pair=True)
            confirmation = confirm(ax, reset)
            guest_check(ui, paths(base, kind) + r'''
                cp "$baseline/Birch.pw.toml" "$target/.index/replaced.tmp"
                mv "$target/.index/replaced.tmp" "$target/.index/Birch.pw.toml"
            ''', "Could not replace the pending shader metadata in the guest")
            confirmation.click()
            ax.get_by_id(f"{prefix}-error", name="The selected content or update metadata changed. Select the items again.").wait_until_visible()
            verify(ui, base, kind, phase="rejecting the stale shader reset")
            print("Rejected stale bulk confirmation after a sidecar was replaced with identical bytes.", flush=True)

        if kind == "texture_packs":
            lock = paths(base, kind) + 'file="$target/.index/Birch.pw.toml"\n'
            guest_check(ui, lock + '/usr/bin/chflags uchg "$file"\n', "Could not protect the disposable texture sidecar")
            try:
                select(ui, ax, prefix, pair=True)
                confirm(ax, reset).click()
                ax.get_by_id(f"{prefix}-error", name="Reset 1 of 2 update metadata files. The remaining files could not be removed.").wait_until_visible()
                verify(ui, base, kind, "Aster", phase="the partial texture reset")
                row(ax, prefix, 0, "Aster.zip").wait_until_visible()
                row(ax, prefix, 1, "Birch Tracked").wait_until_visible()
            finally:
                guest_check(ui, lock + 'if [[ -f "$file" ]]; then /usr/bin/chflags nouchg "$file"; fi\n',
                            "Could not clear the immutable flag on the disposable sidecar")
            row(ax, prefix, 1, "Birch Tracked").click()
            print("Verified partial removal and cleared the tagged fixture’s immutable flag before retry.", flush=True)
        else:
            select(ui, ax, prefix)
        if kind == "mods":
            ax.get_by_id("installed-resource-open-homepages").wait_until_actionable()
        if not {"AXButton", "AXPress", "id"}.issubset(reset.inspect()):
            raise AssertionError("Reset should be an identified AX button with AXPress.")
        reset.click()
        status.wait_until_visible()
        missing = "Aster Birch" if kind == "texture_packs" else "Aster"
        verify(ui, base, kind, missing, phase="the single reset")
        if shadow:
            verify(ui, base, shadow, phase="resetting the other data pack scope")
        ui.stop(app, menu=False)

        ax = open_scope(ui, app, kind)
        row(ax, prefix, 0, f"Aster.{extension}").wait_until_visible()
        birch = f"Birch.{extension}" if kind == "texture_packs" else "Birch Tracked"
        row(ax, prefix, 1, birch).wait_until_visible()
        row(ax, prefix, 2, "Reserve Tracked").wait_until_visible()
        if kind == "mods":
            row(ax, prefix, 0, "Aster.jar").click()
            row(ax, prefix, 0, "Aster.jar").expect_selected()
            ax.get_by_id("installed-resource-open-homepages").expect_disabled()
        verify(ui, base, kind, missing, phase="restart")
        if shadow:
            verify(ui, base, shadow, phase="restarting after a reset in the other scope")
        ui.stop(app, menu=False)
        print(f"Verified metadata reset and restart persistence for {kind}.", flush=True)
