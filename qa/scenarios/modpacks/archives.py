# SPDX-License-Identifier: GPL-3.0-only
"""Local archives in the enrolled Sheep guest, with synthetic data only."""
from contextlib import contextmanager
from pathlib import PurePosixPath
import subprocess
import time
import traceback
import uuid

from ax import AXError
from ..instance_management.copy import fixture
from ..instance_management.creation_flow import identified
from ..workspace import open_creation


def check(ui, script, failure):
    try:
        ui.shell(script)
    except subprocess.CalledProcessError as error:
        raise AssertionError(f"{failure} (guest status {error.returncode})") from None


@contextmanager
def sample(ui, app):
    with fixture(ui, app, "shortcut") as root:
        key = "wool" + uuid.uuid4().hex[:12]
        base = root + f"""
            key={key}
            dir=/tmp/$key
            file=$dir/$key.zip
            homezip="$HOME/WoolSource.zip"
            src=WoolSource/.minecraft
        """
        check(ui, base + r'''
            [[ ! -e "$key" && ! -L "$key" ]]
            mkdir -m 700 "$dir"
            touch "$dir/$tag"
            printf 'uuid=0123456789abcdef0123456789abcdef\nOverrideJavaLocation=true\nJavaPath=synthetic-only\n' >> WoolSource/instance.cfg
            printf %s "$tag" > "$src/config/$key"
            mkdir "$src/logs" "$src/saves/Logs" "$src"/{asm,datapacks,fancymenu_data,resources,bin}
            for rel in asm/hammercore.xml datapacks/check fancymenu_data/check resources/check bin/modpack.jar bin/version.json; do
                printf %s "$tag" > "$src/$rel"
            done
            printf excluded > "$src/bin/unrelated.jar"
            printf excluded > "$src/bin/modpack.jar.bak"
            printf excluded > "$src/options.txt.bak"
            printf excluded > "$src/resources/.env"
            mkdir "$src/bin/other"
            printf excluded > "$src/bin/other/version.json"
            printf %s "$tag" > "$src/saves/Logs/check"
            printf private > "$src/logs/check"
            printf placeholder > "$dir/unsupported.txt"
            printf broken > "$dir/broken.zip"
            find . -mindepth 1 -maxdepth 1 -type d ! -name .tmp | sort > "$dir/before"
        ''', "Could not create the tagged archive sample")
        try:
            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").click(50)
            ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
            yield ax, base, key
        except AXError as error:
            source = next((frame for frame in reversed(traceback.extract_tb(error.__traceback__))
                           if "scenarios/modpacks/" in frame.filename), None)
            if source is not None:
                print(f"Archive AX failure at {PurePosixPath(source.filename).name}:{source.lineno}", flush=True)
            if ui.process and ui.process.poll() is None:
                for control in ("export-instance-dialog", "export-instance-error", "export-instance-status",
                                "launcher-error", "creation-error",
                                "creation-import-status", "creation-import-browse", "creation-dialog",
                                "pack-prompt", "pack-prompt-cancel", "pack-prompt-accept",
                                "pack-prompt-trust", "pane/0/library"):
                    try:
                        state = ax.get_by_id(control).inspect()
                    except AXError as error:
                        state = error.reason
                    print(f"Archive diagnostic {control}: {state}", flush=True)
                words = {word.strip().casefold() for word, _, _ in ui.words()}
                print("Native panel keywords:", sorted(words & {"save", "cancel", "replace", "go", "use .zip", "save as:", "where:"}), flush=True)
                print("Archive destination:", ui.shell(base + r'''
                    if [[ -s "$homezip" ]]; then echo home-default
                    elif [[ -s "$file" ]]; then echo present
                    elif [[ -s "$dir/WoolSource.zip" ]]; then echo default-name
                    elif [[ -s "$HOME/$key.zip" ]]; then echo default-folder
                    else echo missing; fi
                '''), flush=True)
            raise
        finally:
            if ui.process and ui.process.poll() is None:
                ui.key("esc")
                ui.stop(app, menu=False)
            check(ui, base + r'''
                [[ -d "$dir" && ! -L "$dir" && -f "$dir/$tag" ]]
                if [[ -e "$key" || -L "$key" ]]; then
                    [[ -d "$key" && ! -L "$key" ]]
                    [[ "$(cat "$key"/{.,}minecraft/config/"$key" 2>/dev/null || :)" == "$tag" ]]
                    rm -rf -- "$key"
                fi
                rm -rf -- "$dir"
            ''', "Could not confirm ownership during archive cleanup")


@contextmanager
def held_fixture_backend(ui):
    # Follow the QA profiler pattern. Hold only this VM's precise backend while
    # observing transient disabled states. Always release it before disk checks.
    selector = r"""
        set -eu
        cd "$HOME/SheepQA"
        test -f .guest-only
        exe="$PWD/runtime/SheepLauncher.app/Contents/MacOS/sheep-backend"
        pid=$(pgrep -x sheep-backend)
        [[ "$pid" =~ ^[0-9]+$ ]] || exit 80
        /usr/sbin/lsof -a -p "$pid" -d txt -t "$exe" | grep -qx "$pid" || exit 81
    """
    pid = ui.shell(selector + 'echo "$pid"')
    if not pid.isdecimal():
        raise RuntimeError("Could not identify the unique fixture backend")
    guard = selector + f'test "$pid" = {pid} || exit 82\n'
    try:
        check(ui, guard + 'kill -STOP "$pid"', "Cannot hold synthetic fixture backend")
        yield
    finally:
        check(ui, guard + 'kill -CONT "$pid"', "Cannot resume synthetic fixture backend")


def native(ui, path=None, *, confirm=True, chooser=None):
    # Use guest keyboard navigation only for the native file chooser.
    if chooser is None:
        time.sleep(1)
    else:
        chooser.wait_until_visible(20)
    if path is None:
        ui.key("esc")
        return
    ui.key("meta-shift-g")
    time.sleep(.4)
    ui.key("meta-a")
    ui.type(path)
    time.sleep(.8)
    ui.key("enter")
    time.sleep(.8)
    if confirm:
        if chooser is None:
            ui.key("enter")
        else:
            chooser.click(20)


def action(ax, key, label, role="AXButton"):
    element = ax.get_by_id(key, name=label).wait_until_visible()
    if not {role, "id", "AXPress"}.issubset(element.inspect()):
        raise AssertionError(f"Unexpected role or actions for {key}")
    return element


def unchanged(ui, base):
    check(ui, base + r'''
        find . -mindepth 1 -maxdepth 1 -type d ! -name .tmp | sort | cmp -s - "$dir/before"
        test "$(cat "$src/config/$key")" = "$tag"
    ''', "Unexpected instance or changed source after cancellation or failure")


def open_import(ax):
    form = open_creation(ax)
    identified(ax.get_by_id("creation-dialog"), "AXGroup")
    action(form, "creation-source/import", "Import").click()
    form.get_by_id("creation-source/import", name="Import, selected").wait_until_visible()
    source_field(form)
    form.get_by_id("creation-import-submit", name="Import Instance").expect_disabled()
    return form


def source_field(form):
    return identified(form.get_by_id("creation-import-source", name="Archive path or HTTPS link"), "AXTextField")


def set_source(form, source):
    field = source_field(form)
    field.run("fill", value=source)
    field.run("value", value="")


def name_field(form):
    return identified(form.get_by_id("creation-instance-name", name="Instance name"), "AXTextField")


def submit(form):
    return action(form, "creation-import-submit", "Import Instance")


def expect_submit_disabled(form):
    identified(form.get_by_id("creation-import-submit", name="Import Instance"), "AXButton").expect_disabled()


def cancel(ax, form):
    action(form, "creation-import-cancel", "Cancel").click()
    ax.get_by_id("creation-dialog").expect_absent(30)


def expect_error(form, message, *, input_error=False):
    key = "creation-import-error" if input_error else "creation-error"
    identified(form.get_by_id(key, name=message), "AXGroup", timeout=45)


def busy(form, message, *, can_cancel=False, new_group=False):
    identified(form.get_by_id("creation-import-status", name=message), "AXGroup", timeout=60)
    form.get_by_id("creation-import-submit").expect_disabled()
    form.get_by_id("creation-import-browse").expect_disabled()
    close = form.get_by_id("creation-import-cancel")
    if can_cancel:
        close.wait_until_actionable()
    else:
        close.expect_disabled()
        form.get_by_id("add-instance-group", name="Group").expect_disabled()
        fields = [source_field(form), name_field(form)]
        if new_group:
            fields.append(identified(form.get_by_id("creation-new-group-name", name="New group name"), "AXTextField"))
        for field in fields:
            field.expect_disabled()


def open_palette_creation(ui, ax):
    ax.get_by_id("instance/Seed").wait_until_visible(60)
    ax.get_by_id("open-command-palette").click()
    ax.get_by_id("command-palette").wait_until_visible()
    ui.type("new instance")
    ax.get_by_id("create_instance").click()


def open_palette_import(ui, ax):
    open_palette_creation(ui, ax)
    action(ax, "creation-source/import", "Import").click()
    ax.get_by_id("creation-import-submit").expect_disabled()


def choose_import_file(ui, dialog, path, *, wait_for_picker=False):
    browse = action(dialog, "creation-import-browse", "Browse…")
    browse.click()
    chooser = dialog.within(None).get_by_role("AXButton", name="Choose Archive")
    if wait_for_picker:
        native(ui, path, chooser=chooser)
    else:
        chooser.wait_until_visible(20)
        native(ui, path)
    browse.wait_until_actionable()


def import_file(ui, ax, path, *, wait_for_picker=False):
    dialog = open_import(ax)
    choose_import_file(ui, dialog, path, wait_for_picker=wait_for_picker)
    name_field(dialog).run("value", value=PurePosixPath(path).stem)
    source_field(dialog).run("value", value="")
    submit(dialog).click()
    return dialog


def dismiss_launcher_error(ax, message, timeout=30):
    dialog_id = "launcher-error-dialog"
    dialog = ax.within(dialog_id)
    dialog.get_by_id("launcher-error", name=message).wait_until_visible(timeout)
    identified(dialog.get_by_id("launcher-error-close"), "AXButton", press=True).click()
    ax.get_by_id(dialog_id).expect_absent()


def persisted(ui, app, ax, base, key, mrpack=False, *, saves=False):
    ax.get_by_id("instance/" + key).wait_until_visible(45)
    ax.get_by_id("creation-dialog").expect_absent()
    ui.stop(app, menu=False)
    check(ui, base + r'''
        cd "$key"
        test -f instance.cfg && test -f mmc-pack.json
        grep -qx "name=$key" instance.cfg
        grep -q 'net.minecraft' mmc-pack.json
        grep -q '1.21.1' mmc-pack.json
        game=minecraft
        if [[ -d .minecraft ]]; then game=.minecraft; fi
        test "$(cat "$game/config/$key")" = "$tag"
    ''' + (r'''
        test -f mrpack/modrinth.index.json
        grep -q '"versionId":"wool1"' mrpack/modrinth.index.json
    ''' if mrpack else r'''
        grep -Eq '^uuid=[a-fA-F0-9]{32}$' instance.cfg
        if grep -Eq '0123456789abcdef0123456789abcdef|synthetic-only|^totalTimePlayed=[1-9]' instance.cfg; then exit 42; fi
        test "$(cat "$game/mods/check")" = original
        test ! -f "$game/logs/check"
        for rel in asm/hammercore.xml datapacks/check fancymenu_data/check resources/check bin/modpack.jar bin/version.json; do
            test "$(cat "$game/$rel")" = "$tag"
        done
        for rel in bin/unrelated.jar bin/modpack.jar.bak bin/other/version.json options.txt.bak resources/.env; do
            test ! -e "$game/$rel"
        done
        if [[ -e "$game/saves/Example/check" ]]; then
            test "$(cat "$game/saves/Logs/check")" = "$tag"
            test "$(cat "$game/options.txt")" = original
        else
            test ! -f "$game/saves/Logs/check"
            test ! -e "$game/options.txt"
        fi
    ''' + ('test "$(cat "$game/saves/Example/check")" = original' if saves else 'test ! -f "$game/saves/Example/check"')), "Imported archive metadata, identity or files differ")
    ui.launch(app)
    ax.get_by_id("instance/" + key).click(45)
    ax.get_by_id("instance-sidebar", name="Selected instance: " + key).wait_until_visible()
    print("Imported synthetic instance persisted through restart", flush=True)


def prepare_archive(ui, base, *, mrpack):
    if mrpack:
        check(ui, base + r'''
            cp "$src/config/$key" "$dir/$key"
            cd "$dir"
            mkdir -p overrides/config
            mv "$key" overrides/config/
            printf '%s' '{"formatVersion":1,"game":"minecraft","versionId":"wool1","name":"Wool Local","files":[],"dependencies":{"minecraft":"1.21.1"}}' > modrinth.index.json
            # JSON permits whitespace after the object. Exercise indexes over 1 MiB.
            dd if=/dev/zero bs=1m count=1 2>/dev/null | tr '\000' ' ' >> modrinth.index.json
            zip -qr "$key.mrpack" modrinth.index.json overrides
        ''', "Could not prepare local Modrinth sample")
    else:
        check(ui, base + r'''
            mkdir "$dir/wrapped"
            cp WoolSource/{instance.cfg,mmc-pack.json} "$dir/wrapped/"
            mkdir "$dir/wrapped/.minecraft"
            cp -R "$src"/{mods,config,saves,logs,asm,datapacks,fancymenu_data,resources,bin,options.txt,options.txt.bak} "$dir/wrapped/.minecraft/"
            cd "$dir"
            zip -qr "$file" wrapped
            mkdir -p bad/minecraft/bin/modpack.jar
            cp wrapped/{instance.cfg,mmc-pack.json} bad/
            printf excluded > bad/minecraft/bin/modpack.jar/check
            zip -qr wrongtype.zip bad
        ''', "Could not prepare wrapped instance")


def local_import(ui, app, *, mrpack):
    with sample(ui, app) as (ax, base, key):
        prepare_archive(ui, base, mrpack=mrpack)
        if not mrpack:
            open_palette_creation(ui, ax)
            action(ax, "palette-import-instance", "Import Instance…").click(45)
            ax.get_by_id("command-palette").expect_absent()
            identified(ax.get_by_id("creation-dialog", name="Create Instance"), "AXGroup")
            dialog = ax.within("creation-dialog")
            dialog.get_by_id("creation-source/import", name="Import, selected").wait_until_visible()
            browse = action(dialog, "creation-import-browse", "Browse…")
            browse.click()
            chooser = ax.get_by_role("AXButton", name="Choose Archive")
            chooser.wait_until_visible(20)
            native(ui)
            chooser.expect_absent(20)
            browse.wait_until_actionable()
            expect_submit_disabled(dialog)
            unchanged(ui, base)
            choose_import_file(ui, dialog, f"/tmp/{key}/{key}.zip")
            name_field(dialog).run("value", value=key)
            submit(dialog).wait_until_actionable()
            unchanged(ui, base)
            choose_import_file(ui, dialog, f"/tmp/{key}/unsupported.txt")
            expect_error(dialog, "Choose an existing .zip or .mrpack file.", input_error=True)
            expect_submit_disabled(dialog)
            source_field(dialog).run("value", value="")
            unchanged(ui, base)
            set_source(dialog, "https://example.invalid/different.zip")
            name_field(dialog).run("value", value="different")
            submit(dialog).wait_until_actionable()
            set_source(dialog, "")
            name_field(dialog).run("value", value="")
            expect_submit_disabled(dialog)
            cancel(ax, dialog)
            unchanged(ui, base)
            for invalid, label in (
                ("unsupported.txt", "Choose an existing .zip or .mrpack file."),
                ("broken.zip", "Could not open the selected ZIP archive."),
                ("wrongtype.zip", "A selected Minecraft content file is not a regular file."),
            ):
                print("Checking rejection of " + invalid, flush=True)
                path = f"/tmp/{key}/{invalid}"
                if invalid == "unsupported.txt":
                    dialog = open_import(ax)
                    choose_import_file(ui, dialog, path)
                    expect_error(dialog, label, input_error=True)
                    expect_submit_disabled(dialog)
                else:
                    dialog = import_file(ui, ax, path)
                    expect_error(dialog, label)
                cancel(ax, dialog)
                unchanged(ui, base)
        import_file(ui, ax, f"/tmp/{key}/{key}." + ("mrpack" if mrpack else "zip"))
        persisted(ui, app, ax, base, key, mrpack, saves=not mrpack)


def checked(element, expected):
    if expected:
        element.expect_checked()
        return
    try:
        element.expect_checked(timeout=0)
    except AXError as error:
        if error.reason == "unchecked":
            return
        raise
    raise AssertionError("Unexpected checked category")


def open_export(ax):
    action(ax, "sidebar-export-instance", "Export Instance…").click()
    ax.get_by_id("export-instance-dialog", name="Export Instance: WoolSource").wait_until_visible()
    dialog = ax.within("export-instance-dialog")
    dialog.get_by_id("export-instance-contents", name="ZIP contents").wait_until_visible()
    return dialog


def export(ui, app, *, selection):
    with sample(ui, app) as (ax, base, key):
        check(ui, base + '[[ ! -e "$homezip" && ! -L "$homezip" ]]', "Default ZIP target already occupied")
        dialog = open_export(ax)
        if not selection:
            action(dialog, "export-instance-cancel", "Cancel").click()
            ax.get_by_id("export-instance-dialog").expect_absent()
            unchanged(ui, base)
            tile = ax.get_by_id("instance/WoolSource")
            try:
                tile.focus(1)
            except AXError as error:
                if error.reason != "unsupported":
                    raise
                ui.click("WoolSource", leftmost=True)
            ui.key("shift-f10")
            item = ax.get_by_role("AXMenuItem", "Export Instance…")
            try:
                item.wait_until_actionable(2)
            except AXError as error:
                if error.reason not in ("window", "missing", "unsupported"):
                    raise
                print("Export native menu uses visual confirmation and keyboard input", flush=True)
                ui.wait("Copy Instance", exact=True)
                ui.type("export")
                ui.key("enter")
            else:
                item.click()
            ax.get_by_id("export-instance-dialog", name="Export Instance: WoolSource").wait_until_visible()
            ax.get_by_id("export-instance-cancel", name="Cancel").click()
            ax.get_by_id("export-instance-dialog").expect_absent()
            unchanged(ui, base)
            print("Export context menu cancellation verified", flush=True)
            dialog = open_export(ax)
        categories = [
            ("mods", "Mods"),
            ("config", "Mod configuration and scripts"),
            ("resource-packs", "Resource packs"),
            ("shader-packs", "Shader packs"),
            ("pack-data", "Modpack data"),
            ("game-options", "Game options"),
            ("saves", "World saves"),
        ]
        for suffix, label in categories:
            item = action(dialog, "export-instance-" + suffix, label, "AXCheckBox")
            checked(item, suffix not in ("saves", "game-options"))
            if selection:
                item.click()
                checked(item, suffix in ("saves", "game-options"))
        print("Verified category AX state and actions", flush=True)
        save = action(dialog, "export-instance-confirm", "Save ZIP…")
        if selection:
            save.click()
            native(ui)
            save.wait_until_actionable()
            dialog.get_by_id("export-instance-saves").expect_checked()
            dialog.get_by_id("export-instance-game-options").expect_checked()
            checked(dialog.get_by_id("export-instance-pack-data"), False)
            check(ui, base + 'test ! -e "$homezip"', "Cancelled save created a ZIP")
            # A linked file in a selected folder must fail without writing a partial ZIP.
            check(ui, base + 'ln -s check "$src/saves/Example/link"', "Cannot seed synthetic link")
            print("Checking rejected linked save entry", flush=True)
            save.click()
            ax.get_by_role("AXButton", name="Save").click()
            dialog.get_by_id("export-instance-error", name=(
                "A selected instance file is linked, unreadable, or exceeds the archive size limit."
            )).wait_until_visible()
            save.wait_until_actionable()
            check(ui, base + r'''
                test ! -e "$homezip"
                test -L "$src/saves/Example/link"
                unlink "$src/saves/Example/link"
            ''', "Failed export left a partial ZIP or changed source")
        else:
            check(ui, base + r'''
                mv "$src/bin/modpack.jar" "$src/bin/original"
                ln -s original "$src/bin/modpack.jar"
            ''', "Could not prepare a linked selected bin file")
            save.click()
            ax.get_by_role("AXButton", name="Save").click()
            dialog.get_by_id("export-instance-error", name=(
                "A selected Minecraft content file is linked or is not a regular file."
            )).wait_until_visible()
            save.wait_until_actionable()
            check(ui, base + r'''
                test ! -e "$homezip"
                test -L "$src/bin/modpack.jar"
                unlink "$src/bin/modpack.jar"
                mv "$src/bin/original" "$src/bin/modpack.jar"
                ln -s modpack.jar "$src/bin/unselected-link"
            ''', "Linked bin entry left a ZIP or changed source")
            print("Rejected a linked selected bin file with no partial output", flush=True)
            # Keep compression active while the guest helper inspects busy controls.
            check(ui, base + r'''
                dd if=/dev/urandom of="$src/mods/payload" bs=1m count=96 2>/dev/null
            ''',
                  "Could not prepare synthetic export payload")
        print("Saving synthetic ZIP", flush=True)
        save.click()
        if selection:
            ax.get_by_role("AXButton", name="Save").click()
        else:
            with held_fixture_backend(ui):
                ax.get_by_role("AXButton", name="Save").click()
                dialog.get_by_id("export-instance-status", name="Exporting instance…").wait_until_visible()
                save.expect_disabled()
                for suffix in ("cancel", "mods", "pack-data", "game-options"):
                    dialog.get_by_id("export-instance-" + suffix).expect_disabled()
        ax.get_by_id("export-instance-dialog").expect_absent(60)
        check(ui, base + r'''
            [[ -s "$homezip" && ! -L "$homezip" && ! -e "$file" && ! -L "$file" ]]
            if [[ "$(unzip -p "$homezip" minecraft/config/"$key" 2>/dev/null || :)" != "$tag" &&
                  "$(unzip -p "$homezip" minecraft/saves/Logs/check 2>/dev/null || :)" != "$tag" ]]; then exit 54; fi
            mv -n "$homezip" "$file"
            test -s "$file"
            unzip -tq "$file" >/dev/null
            unzip -Z1 "$file" > "$dir/entries"
            unzip -p "$file" instance.cfg > "$dir/cfg"
            grep -qx 'InstanceType=OneSix' "$dir/cfg"
            if grep -Eqi 'JavaPath|synthetic-only|0123456789abcdef0123456789abcdef|^totalTimePlayed=123' "$dir/cfg"; then exit 46; fi
            unzip -p "$file" mmc-pack.json | grep -q '1.21.1'
            if grep -Eq 'logs|screenshots|options.txt.bak|servers.dat|copy-check-|unrelated.jar|modpack.jar.bak|bin/other|unselected-link|resources/.env' "$dir/entries"; then exit 47; fi
            test "$(cat "$src/saves/Example/check")" = original
            test "$(cat "$src/config/$key")" = "$tag"
        ''' + (r'''
            if grep -Eq 'minecraft/(mods|config|resourcepacks|shaderpacks|bin|asm|datapacks|resources|fancymenu_data)/' "$dir/entries"; then exit 48; fi
            test "$(unzip -p "$file" minecraft/options.txt)" = original
            test "$(unzip -p "$file" minecraft/saves/Example/check)" = original
            test "$(unzip -p "$file" minecraft/saves/Logs/check)" = "$tag"
        ''' if selection else r'''
            for rel in asm/hammercore.xml datapacks/check fancymenu_data/check resources/check bin/modpack.jar bin/version.json; do
                test "$(unzip -p "$file" "minecraft/$rel")" = "$tag"
            done
            if grep -Eq 'minecraft/(saves/|options.txt$)' "$dir/entries"; then exit 49; fi
            for category in mods config resourcepacks shaderpacks; do
                test "$(unzip -p "$file" minecraft/$category/check)" = original
            done
            test "$(unzip -p "$file" minecraft/config/"$key")" = "$tag"
        '''), "Exported metadata or directory selection differs from the requested ZIP")
        print("ZIP structure, metadata and selected file contents verified", flush=True)
        if not selection:
            dialog = open_import(ax)
            choose_import_file(ui, dialog, f"/tmp/{key}/{key}.zip")
            name_field(dialog).run("value", value=key)
            unchanged(ui, base)
            with held_fixture_backend(ui):
                submit(dialog).click()
                busy(dialog, "Importing instance…")
            print("Synthetic import pending state verified and backend resumed", flush=True)
            persisted(ui, app, ax, base, key)
