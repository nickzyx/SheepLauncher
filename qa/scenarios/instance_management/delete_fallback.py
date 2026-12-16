# SPDX-License-Identifier: GPL-3.0-only
"""Check explicit deletion after a failed Trash operation on a tagged fixture."""

from .creation_root import configured_root
from .undo_trash import unavailable


def request_trash(ax, target, palette=None):
    ax.get_by_id("instance/" + target, name=target).click(45)
    ax.get_by_id("instance-sidebar", name="Selected instance: " + target).wait_until_visible()
    if palette:
        ax.get_by_id("open-command-palette").click()
        ax.get_by_id("command-palette").wait_until_visible()
        palette.type("delete instance")
        ax.get_by_id("delete_instance").click()
        palette.type("wooltrash")
        ax.get_by_id("palette-instance/" + target).click()
        title = "Delete Instance: "
    else:
        ax.get_by_id("sidebar-delete").click()
        title = "Remove Instance: "
    ax.get_by_id("delete-instance-dialog", name=title + target).wait_until_visible()
    print("Verified Trash confirmation dialog", flush=True)
    ax.within("delete-instance-dialog").get_by_id("delete-instance-confirm", name="Move to Trash").click()
    ax.get_by_id("delete-fallback-dialog", name="Permanently Delete Instance: " + target).wait_until_visible()
    fallback = ax.within("delete-fallback-dialog")
    notice = fallback.get_by_id("delete-fallback-status", name=f"The system Trash could not accept “{target}”. Permanently deleting the instance and its worlds, mods, and settings cannot be undone.")
    notice.wait_until_visible()
    confirm = fallback.get_by_id("delete-fallback-confirm", name="Permanently Delete")
    if not {"AXButton", "id", "AXPress"}.issubset(confirm.inspect()):
        raise AssertionError("Expected an explicit accessible permanent deletion action.")
    return fallback, confirm


def exercise(ui, app):
    with configured_root(ui, app, "wooltrash") as (base, prefix):
        target = prefix + "-target"
        base += r'''
            target="$extra/$prefix-target"
            witness="$extra/witness"
            test -d "$extra" && test ! -L "$extra" && test -f "$extra/$prefix"
        '''
        ui.shell(base + r'''
            mkdir "$target" "$target/.minecraft"
            printf 'InstanceType=OneSix\nname=%s\niconKey=grass\n' "$prefix-target" > "$target/instance.cfg"
            cp instances/Seed/mmc-pack.json "$target/"
            printf '%s\n' "$prefix" > "$target/$prefix"
            printf '%s\n' "$prefix" > "$witness"
            ln -s "../../witness" "$target/.minecraft/outside"
            chmod 500 "$extra"
        ''')
        present = r'''
            test -d "$target" && test ! -L "$target" && test ! -L "$target/instance.cfg" || exit 79
            grep -Fxq "name=$prefix-target" "$target/instance.cfg"
            grep -Fxq "$prefix" "$target/$prefix"
            test ! -e "instances/$prefix-target"
            test -L "$target/.minecraft/outside" && grep -Fxq "$prefix" "$witness"
        '''
        ui.launch(app)
        ax = ui.ax(app)
        ui.shell(base + present)
        dialog, action = request_trash(ax, target)
        action.focus()
        ui.shell(base + present)
        ui.key("enter")
        ui.shell(base + present)
        ax.get_by_id("delete-fallback-error").expect_absent()
        dialog.get_by_id("delete-fallback-cancel", name="Cancel").click()
        ax.get_by_id("delete-fallback-dialog").expect_absent()
        ui.shell(base + present)

        print("Trash QA cancellation preserved target", flush=True)
        _, stale = request_trash(ax, target)
        ui.shell(base + present + r'''
            chmod 700 "$extra"
            mv "$target" "$guard/original"
            cp -RP "$guard/original" "$target"
            touch "$target/replacement"
            test "$(stat -f %i "$guard/original")" != "$(stat -f %i "$target")"
        ''' + present)
        stale.click()
        ax.get_by_id("delete-fallback-error", name="The instance changed or this confirmation expired. Try moving it to the Trash again.").wait_until_visible()
        ui.shell(base + present + r'''
            test -f "$target/replacement" && grep -Fxq "$prefix" "$guard/original/$prefix" || exit 82
            mv "$target" "$guard/replacement"
            mv "$guard/original" "$target"
            chmod 500 "$extra"
        ''' + present)
        ui.key("esc")
        ax.get_by_id("delete-fallback-dialog").expect_absent()
        ui.shell(base + present)
        print("Trash QA replacement refused", flush=True)
        _, stale = request_trash(ax, target)
        ui.shell(base + present + r'''
            chmod 700 "$extra"
            cp "$target/instance.cfg" "$guard/before"
            printf '\nnotes=Changed\n' >> "$target/instance.cfg"
            cp "$target/instance.cfg" "$guard/changed"
        ''' + present)
        stale.click()
        ax.get_by_id("delete-fallback-error", name="The instance changed or this confirmation expired. Try moving it to the Trash again.").wait_until_visible()
        ui.shell(base + present + r'''
            cmp -s "$target/instance.cfg" "$guard/changed"
            cp "$guard/before" "$target/instance.cfg"
            chmod 500 "$extra"
        ''' + present)
        ui.key("esc")
        ax.get_by_id("delete-fallback-dialog").expect_absent()
        ui.shell(base + present)
        print("Trash QA config change refused", flush=True)
        _, action = request_trash(ax, target, palette=ui)
        ui.key("enter")
        action.wait_until_actionable()
        ax.get_by_id("delete-fallback-error").expect_absent()
        ui.key("esc")
        ax.get_by_id("delete-fallback-dialog").expect_absent()
        ui.shell(base + present)
        ui.stop(app, menu=False)
        print("Trash QA palette preserved target", flush=True)
        ui.launch(app)
        ui.shell(base + present)
        _, confirm = request_trash(ax, target)
        ui.shell(base + present)
        confirm.focus()
        ui.key("space")
        ax.get_by_id(
            "delete-fallback-error",
            name="The instance folder cannot be removed because its parent folder is not writable.",
        ).wait_until_visible()
        ui.shell(base + present)
        ui.shell(base + 'chmod 700 "$extra"')
        ui.shell(base + present)
        confirm.click()
        ax.get_by_id("delete-fallback-dialog").expect_absent()
        ax.get_by_id("instance/" + target).expect_absent()
        unavailable(ax)
        ui.stop(app, menu=False)

        ui.launch(app)
        ax.get_by_id("instance/Seed").wait_until_visible(45)
        ax.get_by_id("instance/" + target).expect_absent()
        ui.stop(app, menu=False)
        ui.shell(base + r'''
            test ! -e "$target" && test ! -L "$target"
            grep -Fxq "$prefix" "$witness" && test -f instances/Seed/instance.cfg
        ''')
        print("Permanent deletion required separate confirmation and preserved unrelated files.", flush=True)
