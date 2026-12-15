# SPDX-License-Identifier: GPL-3.0-only
"""Create only unique synthetic instances through the Sheep UI."""
from contextlib import contextmanager
import subprocess
import uuid


@contextmanager
def creation_fixture(ui, *, key_prefix="woolart"):
    tag = uuid.uuid4().hex[:14]
    prefix = "woolcreate" + tag
    key = key_prefix + tag
    base = f"prefix={prefix}\nkey={key}\n" + r'''
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep/instances"
        test -f ../../.guest-only && test -f Seed/instance.cfg && test ! -L ../icons || exit 61
        guard="../../runtime/$prefix"
        icon="../icons/$key.png"
        settings="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
        test ! -L "$settings" && test ! -L "$guard" || exit 62
    '''
    ui.shell(base + r'''
        for path in "$prefix"-* "$icon" "$guard"; do
            [[ ! -e "$path" && ! -L "$path" ]] || exit 63
        done
        mkdir "$guard"
        test -f ../sheeplauncher.cfg && test ! -L ../sheeplauncher.cfg || exit 70
        sed -n '/^LastUsedInstDirForNewInstance=/p' ../sheeplauncher.cfg > "$guard/last-root"
        if [[ -f "$settings" ]]; then cp -p "$settings" "$guard/settings"; fi
        mkdir -p ../icons
        set -C
        printf '%s' iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII= | base64 -D > "$guard/image"
        cat "$guard/image" > "$icon"
    ''')
    try:
        yield base, prefix, key
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop("sheep", menu=False)
        ui.shell(base + r'''
            test -f "$guard/image" || exit 64
            test -f ../sheeplauncher.cfg && test ! -L ../sheeplauncher.cfg || exit 70
            sed -i '' '/^LastUsedInstDirForNewInstance=/d' ../sheeplauncher.cfg
            cat "$guard/last-root" >> ../sheeplauncher.cfg
            sed -n '/^LastUsedInstDirForNewInstance=/p' ../sheeplauncher.cfg | cmp -s "$guard/last-root" - || exit 71
            if test -f "$guard/settings"; then
                cp -p "$guard/settings" "$settings"
                cmp -s "$guard/settings" "$settings"
            else
                rm -f -- "$settings"
            fi
            if [[ -e "$icon" ]]; then
                test ! -L "$icon" && cmp -s "$guard/image" "$icon" || exit 65
                rm -- "$icon"
            fi
            for suffix in cancel default stone custom missing; do
                item="$prefix-$suffix"
                if [[ -d "$item" ]]; then
                    test ! -L "$item" && test ! -L "$item/instance.cfg" && grep -Fxq "name=$item" "$item/instance.cfg" || exit 66
                    rm -rf -- "$item"
                fi
            done
            rm -rf -- "$guard"
            sync
        ''')
        print("Icon creation fixtures cleaned and settings restored", flush=True)


def open_form(ui, ax, name, *, palette=False):
    if palette:
        ax.get_by_id("open-command-palette").click()
        ax.get_by_id("command-palette").wait_until_visible()
        ui.type("new instance")
        ax.get_by_id("create_instance").click()
    else:
        ax.get_by_id("add-instance").click(45)
        ax.get_by_id("creation-dialog").wait_until_visible()
    ax.get_by_id("creation-icon-open").wait_until_actionable(35)
    ax.get_by_id("creation-instance-name").fill(name)
    submit = ax.get_by_id("palette-form-submit" if palette else "confirm-dialog")
    submit.wait_until_actionable(60)
    return submit


def preview(ax, label):
    return ax.get_by_id("creation-icon-open", name="Instance icon: " + label).wait_until_actionable()


def choose(ax, key, *, custom=False):
    ax.get_by_id("creation-icon-open").click()
    ax.get_by_id("creation-icon-choices").wait_until_visible()
    choice = (ax.get_by_role("AXRadioButton", name=key) if custom
              else ax.get_by_id("creation-icon-built-in/" + key))
    choice.click()
    choice.expect_checked()


def saved(ui, base, name, key):
    try:
        ui.shell(base + f"item={name}\nexpected={key}\n" + r'''
            test -d "$item" && test ! -L "$item" && test -f "$item/mmc-pack.json" || exit 70
            cfg="$item/instance.cfg"
            test -f "$cfg" && test ! -L "$cfg" && grep -Fxq "name=$item" "$cfg" || exit 71
            actual=$(sed -n 's/^iconKey=//p' "$cfg")
            if [[ "$expected" = default ]] && ! grep -q '^iconKey=' "$cfg"; then actual=default; fi
            test "$actual" = "$expected" || exit 72
        ''')
    except subprocess.CalledProcessError as exc:
        raise AssertionError(f"Unexpected created instance data or icon ({exc.returncode}).") from None


def exercise(ui, app):
    with creation_fixture(ui) as (base, prefix, key):
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/Seed").wait_until_visible(45)
        control = ax.get_by_id
        original = "Grass · Default"
        open_form(ui, ax, prefix+"-cancel")
        preview(ax, original)
        control("creation-icon-open").click()
        control("creation-icon-default").expect_checked()
        control("confirm-dialog").expect_disabled()
        control("creation-icon-built-in/stone").click()
        control("creation-icon-built-in/stone").expect_checked()
        control("creation-icon-cancel").click()
        preview(ax, original)
        choose(ax, "stone")
        control("creation-icon-use").click()
        preview(ax, "Stone")
        control("close-dialog").click()
        control("creation-icon-open").expect_absent()
        ui.shell(base + 'test ! -e "$prefix-cancel"')
        print("Icon draft and creation cancellation verified", flush=True)

        name = prefix+"-default"
        submit = open_form(ui, ax, name)
        preview(ax, original)
        choose(ax, "stone")
        control("creation-icon-use").click()
        preview(ax, "Stone").click()
        control("creation-icon-built-in/stone").expect_checked()
        control("creation-icon-default").click()
        control("creation-icon-default").expect_checked()
        control("creation-icon-use").click()
        preview(ax, original)
        submit.click()
        control("instance/"+name).wait_until_visible(60)
        saved(ui, base, name, "default")
        print("Icon reset to source default persisted", flush=True)

        name = prefix+"-stone"
        submit = open_form(ui, ax, name)
        choose(ax, "stone")
        control("creation-icon-use").click()
        preview(ax, "Stone")
        choose(ax, "grass")
        ui.key("esc")
        control("creation-icon-choices").expect_absent()
        preview(ax, "Stone")
        submit.click()
        control("instance/"+name).wait_until_visible(60)
        saved(ui, base, name, "stone")
        print("Icon explicit built-in survived Escape and submission", flush=True)

        name = prefix+"-missing"
        submit = open_form(ui, ax, name, palette=True)
        choose(ax, key, custom=True)
        control("creation-icon-use").click()
        preview(ax, key)
        ui.shell(base + 'cmp -s "$guard/image" "$icon" && mv "$icon" "$guard/held"')
        submit.click()
        control("creation-error", name="Choose a built-in or installed custom instance icon.").wait_until_visible(25)
        ui.shell(base + 'test ! -e "$prefix-missing" && test ! -e "$icon" && mv "$guard/held" "$icon"')
        print("Icon missing custom rejected without creating an instance", flush=True)
        name = prefix+"-custom"
        control("creation-instance-name").fill(name)
        preview(ax, key)
        submit.click()
        control("instance/"+name).wait_until_visible(60)
        saved(ui, base, name, key)
        ui.stop(app, menu=False)

        ui.launch(app)
        for suffix, expected in [("default", "default"), ("stone", "stone"), ("custom", key)]:
            name = prefix+"-"+suffix
            control("instance/"+name, name=name).wait_until_visible(45)
            saved(ui, base, name, expected)
            if suffix != "default":
                control("instance/"+name).click()
                control("instance-sidebar", name="Selected instance: "+name).wait_until_visible()
                control("sidebar-change-icon").click()
                control("instance-icon-dialog").wait_until_visible()
                if suffix == "stone":
                    control("instance-icon-built-in/stone", name="Stone, selected").wait_until_visible()
                else:
                    ax.get_by_role("AXRadioButton", name=key).expect_checked()
                control("instance-icon-done").click()
        ui.shell(base + 'test ! -e "$prefix-missing" && test ! -e "$prefix-cancel" && cmp -s "$guard/image" "$icon"')
        ui.stop(app, menu=False)
        print("Icon default, built-in and custom verified after restart", flush=True)
