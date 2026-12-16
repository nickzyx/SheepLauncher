# SPDX-License-Identifier: GPL-3.0-only
"""Library actions on a synthetic instance, including real Finder destinations."""
from contextlib import contextmanager
from functools import partial
import subprocess
import time
import uuid

from ax import AXError
from . import custom_icon, grid, group_icon, restore_selection, shortcut_game, undo_trash
from .copy import destination, fixture
from ..accounts.instance_profile import select_instance
from ..launching.stop import preserve_workspace

FOLDERS = {
    "instance": ("instance-folder", "."),
    "game": ("minecraft-folder", ".minecraft"),
    "mods": ("mods-folder", ".minecraft/mods"),
    "configs": ("config-folder", ".minecraft/config"),
    "screenshots": ("screenshots", ".minecraft/screenshots"),
    "worlds": ("worlds", ".minecraft/saves"),
}


def cases(scenario):
    for action in (grid.edit_on_activate, grid.activate_card):
        yield scenario("launching." + action.__name__, action.__doc__, action,
                       manages_app=True, game=action is grid.activate_card)
    for key, (button, directory) in FOLDERS.items():
        yield scenario("instance_management.reveal_" + key, "Verify Finder shows the tagged " + key + " folder",
                       partial(reveal, button=button, directory=directory), manages_app=True)
    for action in (select, context_menu, edit, refresh, refresh_active, rename_folder, change_icon, trash, protect_running):
        yield scenario("instance_management." + action.__name__, action.__doc__, action,
                       manages_app=True, game=action is protect_running)


def reveal(ui, app, button, directory):
    with fixture(ui, app, "finder", unique=True) as root:
        ax = select_instance(ui, app)
        target = root + f'dir="WoolSource/{directory}"\n' + r'''
            test -f "WoolSource/$tag" && test -d "$dir" && test ! -L "$dir" || exit 71
            marker="$dir/Maple Orchard"
        '''
        ui.shell(target + 'test ! -e "$marker" && test ! -L "$marker"')
        ax.get_by_id("sidebar-" + button).click()
        deadline = time.monotonic() + 15
        while ui.shell("""osascript -l JavaScript -e '
            ObjC.import("AppKit");
            ObjC.unwrap($.NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier)
                === "com.apple.finder" ? "finder" : "other"' """) != "finder":
            if time.monotonic() > deadline:
                raise AssertionError("Finder did not open")
            time.sleep(.25)
        print("Checking Finder marker with in-memory OCR", flush=True)
        try:
            ui.shell(target + 'mkdir "$marker"')
            ui.wait("Maple Orchard", timeout=18)
            ui.shell(target + 'rmdir "$marker"')
            ui.wait_gone("Maple Orchard")
        finally:
            ui.key("meta-w")
        ui.stop(app, menu=False)


def select(ui, app):
    """Switch between two cards and verify selected sidebar and actions."""
    with fixture(ui, app, "select", unique=True) as root:
        ax = select_instance(ui, app)
        for key, label in (("Seed", "WoolTest"), ("WoolSource", "WoolSource")):
            ax.get_by_id("instance/" + key, name=label).click()
            ax.get_by_id("instance-sidebar", name="Selected instance: " + label).wait_until_visible()
            for action in ("launch", "overview", "copy", "rename"):
                ax.get_by_id("sidebar-" + action).wait_until_actionable()
        ui.stop(app, menu=False)
        grid.verify_selection(ui, app, root)


def context_menu(ui, app):
    """Control-click a different card, open its rename dialog and cancel."""
    with fixture(ui, app, "context", unique=True) as root:
        ui.shell(root + """test -f "WoolSource/$tag" && sed -i '' 's/^name=WoolSource$/name=Amber Vale/' WoolSource/instance.cfg""")
        ui.launch(app)
        ax = ui.ax(app)
        seed = ax.get_by_id("instance/Seed")
        seed.click(45)
        selected = ax.get_by_id("instance-sidebar", name="Selected instance: Amber Vale")
        # Confirm the synthetic card's hit point before invoking its native menu.
        point = ui.wait("Amber Vale", exact=True, leftmost=True)
        ui.screen.mouseMove(*point)
        ui.screen.mousePress(1)
        selected.wait_until_visible()
        seed.click()
        ax.get_by_id("instance-sidebar", name="Selected instance: WoolTest").wait_until_visible()
        print("Using macOS Control-click and native menu type-ahead", flush=True)
        ui.screen.mouseMove(*point)
        ui.screen.keyDown("ctrl")
        try:
            time.sleep(.2)
            ui.screen.mousePress(1)
            time.sleep(.3)
        finally:
            ui.screen.keyUp("ctrl")
        ui.wait("Create Shortcut", exact=True)
        ui.type("rename")
        ui.key("enter")
        ax.get_by_id("confirm-dialog", name="Rename").wait_until_visible()
        ui.key("esc")
        selected.wait_until_visible()
        ui.stop(app, menu=False)
        ui.shell(root + 'test -f "WoolSource/$tag" && grep -qx "name=Amber Vale" WoolSource/instance.cfg')


def edit(ui, app):
    """Open the selected instance editor and check Minecraft and Version navigation."""
    with fixture(ui, app, "edit", unique=True):
        ax = select_instance(ui, app)
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Minecraft").wait_until_visible()
        ax.get_by_id("editor-nav-Version").wait_until_actionable()
        ui.wait("WoolSource")
        ui.stop(app, menu=False)


def add_external(ui, root):
    ui.shell(root + r"""
        test ! -e "$target" && test ! -L "$target" || exit 61
        mkdir WoolSource/staged
        touch "WoolSource/staged/$tag"
        cp Seed/mmc-pack.json WoolSource/staged/
        printf 'InstanceType=OneSix\nname=%s\n' "$target" > WoolSource/staged/instance.cfg
        mv WoolSource/staged "$target"
    """)


def remove_external(ui, root):
    ui.shell(root + r"""
        test -f "$target/$tag" && test ! -L "$target" && test ! -e WoolSource/staged || exit 62
        mv "$target" WoolSource/staged
    """)


def refresh_active(ui, app):
    """Discover grouped additions and removals in place, preserving only valid selections."""
    with group_icon.groups(ui, app) as (root, _):
        name = destination(root)
        root += f"target={name}\n"
        # The watcher observes directory entries. Supply group membership before startup.
        ui.shell(root + r"""
            plutil -insert groups.WoolPeer.instances.1 -string "$target" "$groups"
            test ! -e "$target-incomplete" && test ! -L "$target-incomplete" || exit 63
        """)
        ax = select_instance(ui, app)
        card = ax.get_by_id("instance/" + name, name=name)
        card.expect_absent()
        ui.shell(root + r"""
            mkdir "$target-incomplete"
            touch "$target-incomplete/$tag"
        """)
        add_external(ui, root)
        try:
            card.wait_until_visible(15)
        except AXError as error:
            if error.reason != "missing":
                raise
            ax.get_by_id("instance/WoolSource").wait_until_visible()
            ax.get_by_id("new-tab").click()
            card.wait_until_visible(15)
            raise AssertionError("External addition appeared only after opening another library tab") from None
        ax.get_by_id("instance/" + name + "-incomplete").expect_absent()
        restore_selection.selected(ax, "WoolSource", "WoolSource")
        restore_selection.persisted(ui, root, "WoolSource")
        print("Active library preserved selection and skipped an incomplete folder", flush=True)
        peer = ax.get_by_id("pane/0/group/WoolPeer")
        peer.click()
        card.expect_absent()
        peer.click()
        card.wait_until_actionable()

        # A live refresh must not discard an unrelated dialog or its draft.
        ax.get_by_id("sidebar-copy").click()
        field = ax.get_by_name("Instance name")
        field.run("value", value="WoolSource - Copy")
        ui.key("end")
        for _ in "WoolSource - Copy":
            ui.screen.keyPress("bsp")
        ui.type("draft")
        field.run("value", value="draft")
        card.wait_until_visible()
        remove_external(ui, root)
        card.expect_absent(15)
        field.run("value", value="draft")
        ui.shell(root + r"""
            test -f "WoolSource/staged/$tag" && test ! -e "$target" || exit 64
            mv WoolSource/staged "$target"
        """)
        card.wait_until_visible(15)
        field.run("value", value="draft")
        ui.key("esc")
        print("Active library updated behind the intact copy draft", flush=True)
        restore_selection.selected(ax, name, name, click=True)
        restore_selection.persisted(ui, root, name)
        remove_external(ui, root)
        card.expect_absent(15)
        ax.get_by_id("instance-sidebar", name="Selected instance: " + name).expect_absent()
        ax.get_by_id("instance/WoolSource").wait_until_actionable()
        restore_selection.persisted(ui, root, None)
        ui.stop(app, menu=False)
        ui.launch(app)
        ax.get_by_id("instance/WoolSource").wait_until_visible(45)
        card.expect_absent()
        restore_selection.persisted(ui, root, None)
        ui.stop(app, menu=False)
        ui.shell(root + 'test -f "WoolSource/staged/$tag" && test ! -e "$target"')


def refresh(ui, app):
    """Rediscover an external addition and removal on library tab changes."""
    with fixture(ui, app, "refresh", unique=True) as root:
        ax = select_instance(ui, app)
        name = destination(root)
        card = ax.get_by_id("instance/" + name, name=name)
        card.expect_absent()
        root += f"target={name}\n"
        add_external(ui, root)
        time.sleep(2)
        ax.get_by_id("new-tab").click()
        card.wait_until_visible(20)
        remove_external(ui, root)
        time.sleep(2)
        ax.get_by_id("previous-tab").click()
        ax.get_by_id("instance/WoolSource").wait_until_visible()
        card.expect_absent(15)
        ui.stop(app, menu=False)


@contextmanager
def rename_fixture(ui, app, *, physical):
    # Neither the backup path nor the restore checks may rely on the old ID.
    with fixture(ui, app, "rename", unique=True) as base:
        # Link metadata refers to directory IDs, which can outlive a prior fixture.
        source = "origin" + destination(base)
        base += f"source={source}\n"
        base += "rename_mode=" + ("PhysicalDir" if physical else "MetadataOnly") + "\n"
        base += r"""
            guard="../.$tag"
            groups=../instgroups.json
            settings="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
            cfg="${settings%/*}/library/launcher.cfg"
            test ! -L "$guard" && test ! -L "$groups" && test ! -L "$settings" || exit 60
            test -f "$cfg" && test ! -L "$cfg" || exit 61
        """
        ui.shell(base + r"""
            test -f "WoolSource/$tag"
            mkdir -m 700 "$guard"
            cp -p "$cfg" "$guard/local"
            if test -f "$groups"; then cp -p "$groups" "$guard/groups"; fi
            if test -f "$settings"; then cp -p "$settings" "$guard/settings"; fi
            touch "$guard/ready"
        """)
        try:
            ui.shell(base + r"""
                test ! -e "$source" && test ! -L "$source" && test -f "WoolSource/$tag" || exit 65
                mv WoolSource "$source"
                printf '{"formatVersion":"1","groups":{"WoolGroup":{"hidden":false,"instances":["%s"]}}}\n' "$source" > "$groups"
                sed -i '' '/^InstRenamingMode=/d' "$cfg"
                printf '\nInstRenamingMode=%s\n' "$rename_mode" >> "$cfg"
            """)
            yield base, source
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            ui.shell(base + r"""
                test -f "$guard/ready" && test -f "$guard/local" || exit 64
                restore() {
                    if test -f "$1"; then
                        cp -p "$1" "$2"
                        cmp -s "$1" "$2"
                    else
                        rm -f -- "$2"
                        test ! -e "$2"
                    fi
                }
                restore "$guard/local" "$cfg"
                restore "$guard/groups" "$groups"
                restore "$guard/settings" "$settings"
                rm -rf -- "$guard"
            """)


def rename_folder(ui, app, *, physical=True):
    """Cancel then physically rename, keeping group, UUID and save after restart."""
    with rename_fixture(ui, app, physical=physical) as (base, source):
        name = destination(base)
        base += f"target={name}\n"
        ui.shell(base + 'test ! -e "$target" && test ! -L "$target"')
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/" + source, name="WoolSource").click(45)
        ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
        ui.shell(base + r'''grep '^uuid=.' "$source/instance.cfg" > "$guard/uuid"''')
        for cancel in (True, False):
            ax.get_by_id("sidebar-rename").click()
            ax.get_by_id("confirm-dialog", name="Rename").wait_until_visible()
            ui.key("end")
            for _ in "WoolSource":
                ui.screen.keyPress("bsp")
            ui.type(name)
            ui.wait("woollink")
            ui.key("esc" if cancel else "enter")
            print("Rename checking dismissal after", "cancel" if cancel else "submit", flush=True)
            ax.get_by_id("confirm-dialog").expect_absent(15)
            if cancel:
                ui.shell(base + 'test -f "$source/$tag" && test ! -e "$target"')
        expected_id = name if physical else source
        old_id = source if physical else name
        restore_selection.selected(ax, expected_id, name)
        restore_selection.persisted(ui, base, expected_id)
        ui.stop(app, menu=False)
        ui.launch(app)
        restore_selection.selected(ax, expected_id, name)
        restore_selection.persisted(ui, base, expected_id)
        print("Rename checking previous ID after restart", flush=True)
        ax.get_by_id("instance/" + old_id).expect_absent()
        ui.stop(app, menu=False)
        try:
            ui.shell(base + f"expected={expected_id}\nabsent={old_id}\n" + r'''
                test ! -e "$absent" && test -f "$expected/$tag" || exit 63
                grep -qx "name=$target" "$expected/instance.cfg"
                grep '^uuid=.' "$expected/instance.cfg" | cmp -s - "$guard/uuid"
                grep -qx original "$expected/.minecraft/saves/Example/check"
                test "$(plutil -extract groups.WoolGroup.instances.0 raw "$groups")" = "$expected"
            ''')
        except subprocess.CalledProcessError:
            raise AssertionError("Rename lost the identity, group or save") from None


def change_icon(ui, app):
    """Ignore a retired icon, preserve it on cancel and reset an upload to grass."""
    from .creation_icon import creation_fixture
    with fixture(ui, app, "icon", unique=True) as root, creation_fixture(ui) as (_, _, key):
        cfg = "WoolSource/instance.cfg"
        ui.shell(root + f"sed -i '' 's/^iconKey=grass$/iconKey=stone/' {cfg}")
        control = custom_icon.picker(ui, app)
        control("instance-icon-built-in/grass", name="Grass · Default, selected").wait_until_visible()
        control("instance-icon-built-in/stone").expect_absent()
        control("instance-icon-done").click()
        ui.stop(app, menu=False)
        ui.shell(root + f"grep -qx iconKey=stone {cfg} && sed -i '' 's/^iconKey=stone$/iconKey={key}/' {cfg}")
        control = custom_icon.picker(ui, app)
        ui.ax(app).get_by_role("AXRadioButton", name=key).expect_checked()
        control("instance-icon-built-in/grass", name="Grass · Default").click()
        ui.ax(app).get_by_id("instance-icon-dialog").expect_absent()
        ui.stop(app, menu=False)
        ui.shell(root + f'grep -qx iconKey=grass {cfg}')
        control = custom_icon.picker(ui, app)
        control("instance-icon-built-in/grass", name="Grass · Default, selected").wait_until_visible()
        control("instance-icon-done").click()
        ui.stop(app, menu=False)


def trash(ui, app):
    """Cancel deletion, move to Trash and prove recoverability of the tagged save."""
    with fixture(ui, app, "trash", unique=True) as root:
        ident = uuid.uuid4().hex
        root += f'id={ident}\ncfg=WoolSource/instance.cfg\n'
        ui.shell(root + r'''test -f "WoolSource/$tag" && test ! -L "$cfg" || exit 55
            printf 'uuid=%s\n' "$id" >> "$cfg"
        ''')
        root, display = undo_trash.isolate(ui, root, ident)
        ui.launch(app)
        ax = ui.ax(app)
        item = ax.get_by_id("instance/" + display)
        item.click(45)
        ax.get_by_id("instance-sidebar", name="Selected instance: " + display).wait_until_visible()
        dialog = ax.get_by_id("delete-instance-dialog", name="Remove Instance: " + display)
        check = root + r'''
            test -f "$display/$tag" && test ! -L "$display" || exit 55
            grep -Fxq "uuid=$id" "$cfg"
            grep -qx original "$display/.minecraft/saves/Example/check"
        '''
        for cancel in (True, False):
            ui.shell(check)
            ax.get_by_id("sidebar-delete").click()
            dialog.wait_until_visible()
            ax.within("delete-instance-dialog").get_by_id(
                "delete-instance-cancel" if cancel else "delete-instance-confirm").click()
            dialog.expect_absent()
        undo = ax.get_by_id("undo-instance-trash")
        undo.wait_until_actionable(25)
        item.expect_absent()
        ui.shell(root + 'test ! -e "$display" && test -f Seed/instance.cfg')
        undo.click()
        item.wait_until_visible(25)
        ui.stop(app, menu=False)
        ui.shell(check)


def protect_running(ui, app):
    """Observe Delete before, during and after a real signed-in client session."""
    with preserve_workspace(ui, app) as root:
        base = root + 'log=WoolSource/.minecraft/logs/latest.log\n'
        ui.shell(base + r'''printf 'OverrideConsole=true\nShowConsole=false\n' >> WoolSource/instance.cfg''')
        ax = select_instance(ui, app)
        delete = ax.get_by_id("sidebar-delete")
        delete.wait_until_actionable()
        shortcut_game.mark_launch(ui, base)
        ax.get_by_id("sidebar-launch").click()
        shortcut_game.wait_for(ui, base, r'''grep -q 'Setting user: ' "$log" &&
            /usr/sbin/lsof -a -c java -t "$log" >/dev/null 2>&1''', "No signed-in client", 600, starting=True)
        ui.wait("Singleplayer", timeout=180)
        ui.wait("Quit Game")
        try:
            ax.get_by_id("toggle-instance-sidebar", name="Show Instance Sidebar").click(15)
            ax.get_by_id("sidebar-stop", name="Stop Game").wait_until_actionable(20)
            delete.expect_absent()
            ax.get_by_id("delete-instance-dialog").expect_absent()
            ui.shell(base + 'test -f "WoolSource/$tag" && /usr/sbin/lsof -a -c java -t "$log" >/dev/null')
        finally:
            ui.click("Quit Game")
            shortcut_game.wait_for(ui, base, r'''grep -q 'Stopping!' "$log" && ! /usr/sbin/lsof -t "$log" >/dev/null 2>&1''',
                                   "Client did not finish shutdown", 60)
        ax.get_by_id("instance/WoolSource").click(30)
        delete.wait_until_actionable()
        ui.stop(app, menu=False)
        ui.shell(base + 'test -f "WoolSource/$tag" && test -f WoolSource/instance.cfg')
