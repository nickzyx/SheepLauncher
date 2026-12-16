# SPDX-License-Identifier: GPL-3.0-only
"""Create only unique synthetic instances through the Sheep UI."""
from contextlib import contextmanager
import subprocess
import uuid

from ..workspace import open_creation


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
        open_creation(ax)
    ax.get_by_id("creation-icon-open").wait_until_actionable(35)
    ax.get_by_id("creation-instance-name").fill(name)
    submit = ax.get_by_id("palette-form-submit" if palette else "confirm-dialog")
    submit.wait_until_actionable(60)
    return submit


def preview(ax, label):
    return ax.get_by_id("creation-icon-open", name="Instance icon: " + label).wait_until_actionable()


def open_choices(ax):
    ax.get_by_id("creation-icon-open").click()
    ax.get_by_id("creation-icon-choices").wait_until_visible()
    ax.get_by_id("creation-icon-built-in/grass").expect_absent()
    ax.get_by_id("creation-icon-built-in/stone").expect_absent()
    return ax.get_by_id("creation-icon-default", name="Grass · Default")


def choose_custom(ax, key):
    open_choices(ax)
    choice = ax.get_by_role("AXRadioButton", name=key)
    choice.click()
    choice.expect_checked()


def saved(ui, base, name, key):
    try:
        ui.shell(base + f"item={name}\nexpected={key}\n" + r'''
            test -d "$item" && test ! -L "$item" && test -f "$item/mmc-pack.json" || exit 70
            cfg="$item/instance.cfg"
            test -f "$cfg" && test ! -L "$cfg" && grep -Fxq "name=$item" "$cfg" || exit 71
            actual=$(sed -n 's/^iconKey=//p' "$cfg")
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
        open_choices(ax).expect_checked()
        control("confirm-dialog").expect_disabled()
        custom = ax.get_by_role("AXRadioButton", name=key)
        custom.click()
        custom.expect_checked()
        control("creation-icon-cancel").click()
        preview(ax, original)
        choose_custom(ax, key)
        control("creation-icon-use").click()
        preview(ax, key)
        control("close-dialog").click()
        control("creation-icon-open").expect_absent()
        ui.shell(base + 'test ! -e "$prefix-cancel"')
        print("Icon draft and creation cancellation verified", flush=True)

        name = prefix+"-default"
        submit = open_form(ui, ax, name)
        preview(ax, original)
        choose_custom(ax, key)
        control("creation-icon-use").click()
        preview(ax, key)
        default = open_choices(ax)
        custom.expect_checked()
        default.click()
        default.expect_checked()
        control("creation-icon-use").click()
        preview(ax, original)
        submit.click()
        control("instance/"+name).wait_until_visible(60)
        saved(ui, base, name, "grass")
        print("Reset to the grass icon persisted", flush=True)

        name = prefix+"-missing"
        submit = open_form(ui, ax, name, palette=True)
        choose_custom(ax, key)
        control("creation-icon-use").click()
        preview(ax, key)
        open_choices(ax).click()
        ui.key("esc")
        control("creation-icon-choices").expect_absent()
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
        for suffix, expected in [("default", "grass"), ("custom", key)]:
            name = prefix+"-"+suffix
            control("instance/"+name, name=name).wait_until_visible(45)
            saved(ui, base, name, expected)
            if suffix == "custom":
                control("instance/"+name).click()
                control("instance-sidebar", name="Selected instance: "+name).wait_until_visible()
                control("sidebar-change-icon").click()
                control("instance-icon-dialog").wait_until_visible()
                ax.get_by_role("AXRadioButton", name=key).expect_checked()
                control("instance-icon-done").click()
        ui.shell(base + 'test ! -e "$prefix-missing" && test ! -e "$prefix-cancel" && cmp -s "$guard/image" "$icon"')
        ui.stop(app, menu=False)
        print("Grass default and custom icon verified after restart", flush=True)
