# SPDX-License-Identifier: GPL-3.0-only
"""Signed-in skin wardrobe checks with disposable local fixtures."""
import base64
from contextlib import contextmanager
import struct
import subprocess
import time
import uuid
import zlib

from ax import AXError
from . import verify_profiles
from .launch_account import account_window, stop


def png(tag, height=64):
    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data
                + struct.pack(">I", zlib.crc32(kind + data)))

    color = bytes.fromhex(tag)
    rows = b"".join(b"\0" + (color[row % 16:] + color[:row % 16]) * 16
                    for row in range(height))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, height, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


LIBRARY = r'''
    set -euo pipefail
    umask 077
    cd "$HOME/SheepQA"
    test -f .guest-only && test -d sheep && test ! -L sheep || exit 61
    cfg=sheep/sheeplauncher.cfg
    test -f "$cfg" && test -r "$cfg" && test ! -L "$cfg" || exit 61
    # The fixture is limited to the default skins directory in QA's guest data.
    if grep '^SkinsDir=' "$cfg" | grep -qv '^SkinsDir=skins$'; then exit 61; fi
    skins=sheep/skins
    test ! -L "$skins"
    index="$skins/index.json"
    guard=".qa-skins-$tag"
    source="$guard/$original.png"
    picker_input="$HOME/$original.png"
    old="$skins/$original.png"
    new="$skins/$renamed.png"

    absent() { test ! -e "$1" && test ! -L "$1"; }
    owned() { test -f "$1" && test ! -L "$1" && cmp -s "$source" "$1"; }
    inventory() {
        find "$skins" -maxdepth 1 -type f -name '*.png' ! -name "$original.png" \
            ! -name "$renamed.png" -exec shasum -a 256 {} + | LC_ALL=C sort
    }
    metadata() {
        if absent "$index"; then
            printf '{}'
            return
        fi
        test -f "$index" && test ! -L "$index" || return 61
        /usr/bin/perl -MJSON::PP -e '
            local $/;
            my ($old, $new) = splice @ARGV, 0, 2;
            my $index = decode_json(<>);
            die unless ref($index) eq "HASH" && ref($index->{skins}) eq "ARRAY";
            $index->{skins} = [grep {
                !defined($_->{name}) || ($_->{name} ne $old && $_->{name} ne $new)
            } @{$index->{skins}}];
            delete $index->{skins} if !@{$index->{skins}};
            print JSON::PP->new->canonical->encode($index);
        ' "$original" "$renamed" "$index"
    }
'''


def guest(ui, script, message):
    try:
        return ui.shell(script)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
        raise RuntimeError(message) from None


# Public Minecraft sample texture. Its content hash also names the direct URL.
TEXTURE = "d5c4ee5ce20aed9e33e866c66caa37178606234b3721084bf01d13320fb2eb3f"


@contextmanager
def fixture(ui, *, seeded=False, use_picker=False, invalid=False, remote=None):
    tag = uuid.uuid4().hex
    original = remote or f"wool-{tag}-slim"
    renamed = f"wool-{tag}-edited"
    base = f"tag={tag}\noriginal={original}\nrenamed={renamed}\n" + LIBRARY
    if remote:
        if remote not in ("MHF_Steve", TEXTURE):
            raise ValueError("Unknown public sample")
        base += f'owned() {{ test -f "$1" && test ! -L "$1" && test "$(shasum -a 256 "$1" | cut -d" " -f1)" = {TEXTURE}; }}\n'
    guest(ui, base + r'''
        mkdir -p "$skins"
        absent "$old" && absent "$new" && absent "$picker_input" && test ! -L "$index" || exit 62
        mkdir "$guard"
        (set -C; printf '%s' "$tag" > "$guard/owner")
    ''', "Could not reserve unique guest skin fixture names.")
    safe = base + r'''
        test -d "$guard" && test ! -L "$guard" && test ! -L "$guard/owner" || exit 63
        test -d "$skins" && test -f "$guard/owner" && test "$(cat "$guard/owner")" = "$tag" || exit 63
    '''
    try:
        payload = base64.b64encode(png(tag, 16 if invalid else 64)).decode("ascii")
        guest(ui, safe + f'printf %s {payload} | base64 -D > "$source"\n' + r'''
            inventory > "$guard/inventory"
            metadata > "$guard/metadata"
            if ! absent "$index"; then cp -p "$index" "$guard/index"; fi
            touch "$guard/ready"
        ''' + ('(set -C; cat "$source" > "$old")\n' if seeded else '')
              + ('(set -C; cat "$source" > "$picker_input")\n' if use_picker else ''),
              "Could not prepare the synthetic PNG and skin library baseline.")
        yield safe, original, renamed, f"~/{original}.png"
    finally:
        stop(ui)
        guest(ui, safe + r'''
            for path in "$old" "$new" "$picker_input"; do
                if ! absent "$path"; then
                    owned "$path" || exit 64
                    rm -- "$path"
                fi
            done
            if test -f "$guard/ready"; then
                metadata | cmp -s - "$guard/metadata"
                if test -f "$guard/index"; then
                    if ! cmp -s "$index" "$guard/index"; then
                        replacement="$skins/.qa-index-$tag"
                        absent "$replacement"
                        cp -p "$guard/index" "$replacement"
                        mv -f "$replacement" "$index"
                    fi
                elif ! absent "$index"; then
                    rm -- "$index"
                fi
                inventory | cmp -s - "$guard/inventory"
            fi
            rm -f -- "$source" "$guard/inventory" "$guard/metadata" "$guard/index" \
                "$guard/appearance" "$guard/ready" "$guard/owner"
            rmdir "$guard"
        ''', "Could not safely clean up the guest skin fixture or confirm library preservation.")


def library_state(ui, base, state):
    paths = {
        "absent": 'absent "$old" && absent "$new"',
        "original": 'owned "$old" && absent "$new"',
        "renamed": 'absent "$old" && owned "$new"',
    }
    guest(ui, base + paths[state] + ' || exit 65\ninventory | cmp -s - "$guard/inventory"\n',
          f"Expected the synthetic skin library state to be {state}.")


def unchanged_index(ui, base):
    guest(ui, base + r'''
        if test -f "$guard/index"; then
            test -f "$index" && test ! -L "$index" && cmp -s "$index" "$guard/index"
        else
            absent "$index"
        fi
    ''', "Cancellation or validation changed the persisted skin index.")


def role(element, *expected):
    element.wait_until_visible()
    if not set(expected).issubset(element.inspect()):
        raise AssertionError("Skin control has an unexpected accessibility role or action.")
    return element


def button(ax, identifier, label):
    return role(ax.get_by_id(identifier, name=label), "AXButton", "id", "AXPress")


def open_skins(ui):
    ax = account_window(ui)
    ax.get_by_role("AXButton", "Signed In, Default Account").click()
    ax.get_by_id("skin-tab", name="Skins").expect_checked()
    ax.get_by_id("import-skin", name="Import Skin").wait_until_actionable(30)
    verify_profiles(ui)
    return ax


def prompt(ax, action, label, title, submit):
    button(ax, action, label).click()
    role(ax.get_by_id("skin-prompt", name=title), "AXGroup", "id")
    scoped = ax.within("skin-prompt")
    return (button(scoped, "skin-cancel", "Cancel"),
            button(scoped, "skin-confirm", submit))


def notice(ax, message):
    role(ax.get_by_id("skin-notice", name=message), "id")


def skin_item(ax, name):
    # Saved item IDs are assigned by the wardrobe. Resolve the unique synthetic
    # name, then require the row to expose an identifier and an actionable role.
    return role(ax.get_by_role("AXRadioButton", name), "AXRadioButton", "id", "AXPress")


def model_is_slim(ax):
    role(ax.get_by_id("skin-slim", name="Slim"), "AXRadioButton", "id", "AXPress").expect_checked()


def picker(ui, ax, path=None):
    button(ax, "import-skin", "Import Skin").click()
    cancel = ax.get_by_role("AXButton", "Cancel")
    try:
        cancel.wait_until_actionable(3)
    except AXError as error:
        if error.reason not in ("missing", "unsupported", "window"):
            raise
        print(f"Sheep native skin picker uses keyboard input ({error.reason})", flush=True)
        ui.wait("Cancel", exact=True)
        if path is None:
            ui.key("esc")
            return
    else:
        if path is None:
            cancel.click()
            return
        print("Sheep native skin picker uses Go to Folder keyboard navigation", flush=True)

    ui.key("meta-shift-g")
    time.sleep(.4)
    ui.key("meta-a")
    ui.key("shift-`")
    ui.type(path.removeprefix("~"))
    time.sleep(.8)
    ui.key("enter")
    time.sleep(.8)
    ui.key("enter")


def file_import(ui, ax, base, original, path, *, invalid):
    if not invalid:
        picker(ui, ax)
        library_state(ui, base, "absent")
        unchanged_index(ui, base)
    picker(ui, ax, path)
    if invalid:
        notice(ax, "Choose a 64 × 64 or 64 × 32 Minecraft PNG skin.")
        library_state(ui, base, "absent")
        unchanged_index(ui, base)
    else:
        notice(ax, "Skin saved.")
        skin_item(ax, original).expect_checked()
        model_is_slim(ax)
        preview = ax.get_by_id("skin-preview", name="Skin Preview").wait_until_visible()
        reset = ax.get_by_id("reset-view", name="Reset View")
        reset.expect_disabled()
        preview.focus()
        ui.key("right")
        reset.wait_until_actionable().click()
        reset.expect_disabled()
        library_state(ui, base, "original")
        stop(ui)
        ax = open_skins(ui)
        item = skin_item(ax, original)
        item.click()
        item.expect_checked()
        model_is_slim(ax)
        library_state(ui, base, "original")


def remote_import(ui, app, *, player):
    name = "MHF_Steve" if player else TEXTURE
    with fixture(ui, remote=name) as (base, _, _, _):
        ax = open_skins(ui)
        action, label, title = (("skin-player", "Player", "Import from player") if player
                                else ("skin-url", "URL", "Import from URL"))
        _, confirm = prompt(ax, action, label, title, "Import")
        source = name if player else f"https://textures.minecraft.net/texture/{TEXTURE}"
        ax.within("skin-prompt").get_by_id("skin-input").fill(source)
        confirm.click()
        ax.get_by_id("skin-notice", name="Skin saved.").wait_until_visible(55)
        skin_item(ax, name).expect_checked()
        library_state(ui, base, "original")
        stop(ui)
        ax = open_skins(ui)
        skin_item(ax, name).click()
        skin_item(ax, name).expect_checked()
        library_state(ui, base, "original")


def rejected_input(ui, ax, base, *, player):
    if player:
        action, label = "skin-player", "Player"
        title, field_label = "Import from player", "Minecraft player name"
        invalid = "wool player!"
        warning = "Enter a Minecraft player name of up to 16 letters, digits or underscores."
    else:
        action, label = "skin-url", "URL"
        title, field_label = "Import from URL", "HTTPS skin URL"
        invalid = "file:///sheep-qa-synthetic.png"
        warning = "Enter a direct HTTPS link to a PNG skin."
    cancel, _ = prompt(ax, action, label, title, "Import")
    cancel.click()
    ax.get_by_id("skin-prompt").expect_absent()
    library_state(ui, base, "absent")
    unchanged_index(ui, base)
    _, confirm = prompt(ax, action, label, title, "Import")
    field = role(ax.within("skin-prompt").get_by_id("skin-input", name=field_label), "AXTextField", "id")
    field.fill(invalid)
    confirm.click()
    notice(ax, warning)
    field.run("value", value=invalid)
    ui.key("esc")
    ax.get_by_id("skin-prompt").expect_absent()
    library_state(ui, base, "absent")
    unchanged_index(ui, base)


def local_edit(ui, ax, base, original, renamed, *, delete):
    action, label = ("skin-delete", "Delete") if delete else ("skin-rename", "Rename")
    control = ax.get_by_id(action, name=label)
    control.wait_until_visible().expect_disabled()
    item = skin_item(ax, original)
    item.click()
    item.expect_checked()
    model_is_slim(ax)
    title = f"{label} skin"
    cancel, _ = prompt(ax, action, label, title, label)
    cancel.click()
    ax.get_by_id("skin-prompt").expect_absent()
    library_state(ui, base, "original")
    unchanged_index(ui, base)
    _, confirm = prompt(ax, action, label, title, label)
    if not delete:
        field = role(ax.within("skin-prompt").get_by_id("skin-input", name="New skin name"),
                     "AXTextField", "id")
        field.run("value", value=original)
        field.fill(renamed)
    confirm.click()
    notice(ax, "Skin deleted." if delete else "Skin saved.")
    ax.get_by_role("AXRadioButton", original).expect_absent()
    state = "absent" if delete else "renamed"
    library_state(ui, base, state)
    stop(ui)
    ax = open_skins(ui)
    ax.get_by_role("AXRadioButton", original).expect_absent()
    if not delete:
        item = skin_item(ax, renamed)
        item.click()
        item.expect_checked()
        model_is_slim(ax)
    library_state(ui, base, state)


APPEARANCE = r'''
    account=sheep/accounts.json
    test -s "$account" && test ! -L "$account" || exit 66
    active=
    i=0
    while kind=$(plutil -extract "accounts.$i.type" raw "$account" 2>/dev/null); do
        if [[ "$kind" == MSA && $(plutil -extract "accounts.$i.active" raw "$account" 2>/dev/null || true) == true ]]; then
            test -z "$active"
            active=$i
        fi
        i=$((i+1))
    done
    test -n "$active"
    appearance_digest() {
        local skin
        skin=$(plutil -extract "accounts.$active.profile.skin" json -o - "$account" |
            /usr/bin/perl -MJSON::PP -e 'local $/; print JSON::PP->new->canonical->encode(decode_json(<>))'
        ) || return 66
        {
            printf '%s\n' "$tag"
            printf '%s\n' "$skin"
            plutil -extract "accounts.$active.profile.cape" raw "$account" 2>/dev/null || true
        } | shasum -a 256
    }
'''


def account_cancel(ui, ax, base, original, *, reset):
    item = skin_item(ax, original)
    item.click()
    item.expect_checked()
    model_is_slim(ax)
    guest(ui, base + APPEARANCE + 'appearance_digest > "$guard/appearance"\n',
          "Could not compare the saved profile appearance inside the guest.")
    action, label, title = (("skin-reset", "Reset skin", "Reset skin") if reset
                            else ("skin-apply", "Apply", "Apply skin"))
    # The signed-in account remains read-only. Only Cancel is dispatched.
    cancel, _ = prompt(ax, action, label, title, label)
    cancel.click()
    ax.get_by_id("skin-prompt").expect_absent()
    item.expect_checked()
    stop(ui)
    guest(ui, base + APPEARANCE + 'appearance_digest | cmp -s - "$guard/appearance"\n',
          "Cancel changed the saved profile skin or cape.")
    library_state(ui, base, "original")
    unchanged_index(ui, base)


def exercise(ui, app, *, case):
    if app != "sheep" or not getattr(ui, "_default_profile_guard", None):
        raise RuntimeError("Skin checks require the signed-in Sheep preflight.")
    seeded = case in {"rename", "delete", "apply_cancel", "reset_cancel"}
    use_picker = case in {"file", "file_invalid"}
    with fixture(ui, seeded=seeded, use_picker=use_picker,
                 invalid=case == "file_invalid") as (base, original, renamed, path):
        ax = open_skins(ui)
        if use_picker:
            file_import(ui, ax, base, original, path, invalid=case == "file_invalid")
        elif case in {"url_invalid", "player_invalid"}:
            rejected_input(ui, ax, base, player=case == "player_invalid")
        elif case in {"rename", "delete"}:
            local_edit(ui, ax, base, original, renamed, delete=case == "delete")
        elif case in {"apply_cancel", "reset_cancel"}:
            account_cancel(ui, ax, base, original, reset=case == "reset_cancel")
        else:
            raise ValueError("Unknown skin QA case.")
    verify_profiles(ui)
    print(f"PASS Sheep signed-in skin wardrobe {case}", flush=True)


def refresh(ui, app):
    """Require an actual persisted refresh of the signed-in default."""
    with fixture(ui) as (base, _, _, _):
        ax = open_skins(ui)
        mark = base + 'marker="$guard/refresh"\n'
        guest(ui, mark + 'touch "$marker"', "Could not mark the account refresh baseline.")
        try:
            action = button(ax, "refresh-account", "Refresh Account")
            action.click()
            action.wait_until_actionable(90)
            ax.get_by_id("accounts-status").expect_absent(30)
            ax.get_by_role("AXButton", "Signed In, Default Account").wait_until_visible()
            guest(ui, mark + APPEARANCE + 'test "$account" -nt "$marker"',
                  "The refreshed account was not persisted.")
            verify_profiles(ui)
        finally:
            guest(ui, mark + 'rm -f -- "$marker"', "Could not remove the refresh marker.")
