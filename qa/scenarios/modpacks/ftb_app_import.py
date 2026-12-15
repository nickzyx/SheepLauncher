# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the local FTB App import with synthetic sources in the signed-in guest."""

from contextlib import contextmanager
import json
import shlex
import subprocess
import time
import traceback
import uuid

from ax import AXError

from ..instance_management.creation_flow import identified
from .archives import held_fixture_backend, native


NAME_FIRST = "Amber Pack 2"
VERSION_FIRST = "Amber Pack 10"
CUSTOM = "Wool Pack"
INVALID = "Broken Pack"
PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="


def guest(ui, base, command, step, *, cleanup=False):
    try:
        return ui.shell(base + command, timeout=30)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        cause = f"guest status {error.returncode}" if isinstance(error, subprocess.CalledProcessError) else "guest timeout"
        failure = RuntimeError if cleanup else AssertionError
        raise failure(f"{step} ({cause}).") from None


def metadata(name, game, *, loader="", jvm_args=""):
    return shlex.quote(json.dumps(dict(
        uuid="e25b7646-5470-4f7d-bf45-6cdd56ae473a",
        id=1234, versionId=12, name=name, version="1.0.0", mcVersion=game,
        modLoader=loader, totalPlayTime=42567, jvmArgs=jvm_args,
    )))


@contextmanager
def fixture(ui, app):
    tag = "woolftb" + uuid.uuid4().hex[:12]
    base = f"tag={tag}\n" + r'''
        set -euo pipefail
        umask 077
        cd "$HOME/SheepQA/sheep"
        [[ -f ../.guest-only && -f instances/Seed/instance.cfg ]]
        [[ ! -L instances && ! -L icons ]]
        cfg=sheeplauncher.cfg
        groups=instgroups.json
        prefs="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
        app_root="$HOME/Library/Application Support/.ftba"
        dir="/tmp/$tag"
        group="${tag}group"
        for path in "$cfg" "$groups" "$prefs"; do
            [[ ! -L "$path" && ( ! -e "$path" || -f "$path" ) ]]
        done
        test -f "$cfg"
        restore() {
            test ! -L "$2"
            if [[ -f "$1" ]]; then
                cp -p "$1" "$2"
                cmp -s "$1" "$2"
            else
                rm -f -- "$2"
            fi
        }
    '''
    guest(ui, base + r'''
        for path in "$app_root" "$app_root/storage" "$app_root/bin"; do
            [[ ! -L "$path" && ( ! -e "$path" || -d "$path" ) ]]
        done
        for path in "$app_root/storage/settings.json" "$app_root/bin/settings.json" "$dir" instances/"$tag"*; do
            [[ ! -e "$path" && ! -L "$path" ]]
        done
        mkdir "$dir"
        cp -p "$cfg" "$dir/config"
        if [[ -f "$prefs" ]]; then cp -p "$prefs" "$dir/workspace-settings"; fi
        if [[ -f "$groups" ]]; then cp -p "$groups" "$dir/groups"; fi
        if [[ -d icons ]]; then ls -A icons > "$dir/icons-before"; else touch "$dir/icons-before"; fi
    ''', "", "Could not reserve the synthetic FTB App fixture paths", cleanup=True)
    try:
        guest(ui, base, f'''
            for part in . storage bin; do
                if [[ ! -d "$app_root/$part" ]]; then
                    if [[ "$part" == . ]]; then mkdir "$app_root"; else mkdir "$app_root/$part"; fi
                    touch "$dir/created-${{part}}"
                fi
            done
            sed -Ei '' '/^(FTBAppInstancesPath|AdditionalInstanceDirs|LastUsedInstDirForNewInstance)=/d' "$cfg"
            mkdir -p "$dir"/auto/{{first,last,bad}} "$dir/custom/pack/.ftbapp" "$dir/empty"
            printf '%s\\n' {metadata(NAME_FIRST, "1.9.4")} > "$dir/auto/first/instance.json"
            printf '%s\\n' {metadata(VERSION_FIRST, "1.10.2", loader="forge-12.18.3.2511", jvm_args="-Dftb.qa=true -Xmx2G")} > "$dir/auto/last/instance.json"
            printf '%s\\n' '{{"name":"{INVALID}"}}' > "$dir/auto/bad/instance.json"
            printf '%s\\n' {metadata(CUSTOM, "1.20.1", jvm_args="-Dftb.qa=true")} > "$dir/custom/pack/instance.json"
            printf '%s\\n' '{{"targets":[{{"name":"minecraft","version":"1.20.1"}},{{"name":"fabric","version":"0.16.10"}}]}}' > "$dir/custom/pack/.ftbapp/version.json"
            printf '%s' '{PNG}' | base64 -D > "$dir/source-icon.png"
            {{ printf '\\000'; cat "$dir/source-icon.png"; }} > "$dir/custom/pack/.ftbapp/logo"
            mkdir -p "$dir/custom/pack"/{{mods,config,saves/Test}}
            for file in mods/fixture.jar config/fixture.cfg saves/Test/level.dat options.txt; do
                printf '%s\\n' "$tag $file" > "$dir/custom/pack/$file"
            done
            printf '{{"instanceLocation":"%s/auto"}}\\n' "$dir" > "$dir/ftb-settings"
            cp "$dir/ftb-settings" "$app_root/storage/settings.json"
            cp -R "$dir/auto" "$dir/expected-auto"
            cp -R "$dir/custom" "$dir/expected-custom"
        ''', "Could not prepare FTB App metadata, settings and local game files")
        yield base, tag
    finally:
        if ui.process and ui.process.poll() is None:
            ui.key("esc")
            ui.stop(app, menu=False)
        guest(ui, base, r'''
            [[ -d "$dir" && ! -L "$dir" && -f "$dir/config" ]]
            for suffix in cancelled stale unsafe saved direct; do
                item="${tag}$suffix"
                path="instances/$item"
                [[ -e "$path" || -L "$path" ]] || continue
                [[ -d "$path" && ! -L "$path" && -f "$path/instance.cfg" && ! -L "$path/instance.cfg" ]]
                grep -Fxq "name=$item" "$path/instance.cfg"
                icon=$(sed -n 's/^iconKey=//p' "$path/instance.cfg")
                if [[ "$icon" =~ ^ftb-app-[A-Za-z0-9_-]+$ ]] && ! grep -Fxq "$icon.png" "$dir/icons-before"; then
                    [[ -f "icons/$icon.png" && ! -L "icons/$icon.png" ]]
                    rm -- "icons/$icon.png"
                fi
                rm -rf -- "$path"
            done
            restore "$dir/config" "$cfg"
            restore "$dir/groups" "$groups"
            restore "$dir/workspace-settings" "$prefs"
            for part in storage bin; do
                settings="$app_root/$part/settings.json"
                if [[ -e "$settings" || -L "$settings" ]]; then
                    [[ -f "$settings" && ! -L "$settings" ]]
                    cmp -s "$settings" "$dir/ftb-settings"
                    rm -- "$settings"
                fi
                if [[ -f "$dir/created-$part" ]]; then rmdir "$app_root/$part"; fi
            done
            if [[ -f "$dir/created-." ]]; then rmdir "$app_root"; fi
            rm -rf -- "$dir"
        ''', "Could not confirm FTB App fixture cleanup or restore preferences", cleanup=True)


def button(ax, key, name=None):
    target = ax.get_by_id(key, name=name)
    target.wait_until_actionable(45)
    try:
        return identified(target, "AXButton", press=True)
    except AssertionError as error:
        missing = sorted({"AXButton", "id", "AXPress"} - set(target.inspect()))
        raise AssertionError(f"FTB control {key} lacks {missing}.") from error


def disabled_button(form, key):
    identified(form.get_by_id(key), "AXButton").expect_disabled()


def row(ax, name):
    return ax.within("ftb-app-instances").get_by_role("AXStaticText", name=name)


def start_form(ax):
    ax.get_by_id("instance/Seed").wait_until_visible(45)
    button(ax, "add-instance").click()
    identified(ax.get_by_id("creation-dialog"), "AXGroup")
    form = ax.within("creation-dialog")
    form.get_by_id("creation-source/custom", name="Custom, selected").wait_until_visible()
    return form


def enter_ftb(form):
    button(form, "creation-source/ftb-app", "FTB App").click()
    form.get_by_id("creation-source/ftb-app", name="FTB App, selected").wait_until_visible()


def press_row(ax, name):
    result = identified(row(ax, name), "AXStaticText", press=True)
    result.click()
    result.expect_selected()
    ax.within("creation-dialog").get_by_id("creation-instance-name").run("value", value=name)
    return result


def browse(ui, form, path=None):
    button(form, "ftb-app-browse", "Browse…").click()
    native(ui, path)


def cancel(ax, form):
    button(form, "ftb-app-cancel", "Cancel").click()
    ax.get_by_id("creation-dialog").expect_absent()


def sorted_rows(ui, first, second):
    # The guest AX driver resolves actions and state but does not report layout.
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        words = ui.words()
        positions = {
            name: min((y for label, _, y in words if name.casefold() in label.casefold()), default=None)
            for name in (first, second)
        }
        if all(position is not None for position in positions.values()) and positions[first] < positions[second]:
            return
        time.sleep(.3)
    raise AssertionError("Synthetic FTB rows did not appear in the selected sort order.")


def unchanged(ui, base):
    guest(ui, base, r'''
        for suffix in cancelled stale unsafe; do
            path="instances/${tag}$suffix"
            [[ ! -e "$path" && ! -L "$path" ]]
        done
        if [[ -f "$groups" ]] && plutil -extract "groups.${tag}discarded" json -o - "$groups" >/dev/null 2>&1; then exit 64; fi
        diff -qr "$dir/expected-auto" "$dir/auto" >/dev/null
        diff -qr "$dir/expected-custom" "$dir/custom" >/dev/null
    ''', "Cancellation or a failed import created an instance or altered the source")


def check_preference(ui, base, expected):
    commands = {
        "unset": r'''if grep -Eq '^FTBAppInstancesPath=.+' "$cfg"; then exit 63; fi''',
        "custom": r'''
            actual=$(sed -n 's/^FTBAppInstancesPath=//p' "$cfg")
            [[ -n "$actual" && "$actual" -ef "$dir/custom" ]]
        ''',
    }
    guest(ui, base, commands[expected], "The persisted FTB App browse path did not match the chosen folder")


def persisted(ui, base):
    guest(ui, base, r'''
        saved="instances/${tag}saved"
        direct="instances/${tag}direct"
        for item in "$saved" "$direct"; do
            [[ -d "$item" && ! -L "$item" && -f "$item/instance.cfg" && -f "$item/mmc-pack.json" ]] || exit 73
            grep -Fxq "name=${item##*/}" "$item/instance.cfg" || exit 74
            grep -Fxq totalTimePlayed=42 "$item/instance.cfg" || exit 75
            grep -Eq '^uuid=[A-Fa-f0-9]{32}$' "$item/instance.cfg" || exit 76
            if grep -Eiq '^uuid=e25b764654704f7dbf456cdd56ae473a$' "$item/instance.cfg"; then exit 64; fi
        done
        if cmp -s <(grep '^uuid=' "$saved/instance.cfg") <(grep '^uuid=' "$direct/instance.cfg"); then exit 64; fi
        grep -Fxq OverrideJavaArgs=true "$saved/instance.cfg" || exit 80
        grep -Fxq -e 'JvmArgs="-Dftb.qa=true"' -e 'JvmArgs=-Dftb.qa=true' "$saved/instance.cfg" || exit 81
        grep -Fxq iconKey=ftb_logo "$direct/instance.cfg" || exit 82
        if grep -Eq '^(JvmArgs=.+|OverrideJavaArgs=true)' "$direct/instance.cfg"; then exit 65; fi
        for spec in "$saved net.minecraft 1.20.1" "$saved net.fabricmc.fabric-loader 0.16.10" \
                    "$direct net.minecraft 1.10.2" "$direct net.minecraftforge 12.18.3.2511"; do
            read -r instance uid version <<< "$spec"
            matched=0
            for index in 0 1; do
                actual=$(plutil -extract "components.$index.uid" raw "$instance/mmc-pack.json") || exit 89
                if [[ "$uid" == "$actual" ]]; then
                    test "$(plutil -extract "components.$index.version" raw "$instance/mmc-pack.json")" = "$version" || exit 91
                    matched=1
                fi
            done
            test "$matched" = 1 || exit 95
        done
        test "$(plutil -extract "groups.$group.instances.0" raw "$groups")" = "${tag}saved" || exit 97
        icon=$(sed -n 's/^iconKey=//p' "$saved/instance.cfg")
        [[ "$icon" =~ ^ftb-app-[A-Za-z0-9_-]+$ && -f "icons/$icon.png" && ! -L "icons/$icon.png" ]] || exit 99
        sips -g pixelWidth -g pixelHeight "icons/$icon.png" | grep -Eq 'pixelWidth: [1-9]' || exit 100
        diff -qr "$dir/custom/pack" "$saved/minecraft" >/dev/null || exit 101
        diff -qr "$dir/auto/last" "$direct/minecraft" >/dev/null || exit 102
        if [[ "$dir/custom/pack/saves/Test/level.dat" -ef "$saved/minecraft/saves/Test/level.dat" ]]; then exit 66; fi
    ''', "Imported FTB App files, loader, playtime, JVM arguments, group or artwork differed on disk")
    unchanged(ui, base)


def status(form, name):
    return identified(form.get_by_id("ftb-app-status", name=name), "AXGroup")


def submit(form):
    return button(form, "ftb-app-import", "Import Instance")


def check_catalog(ui, form, ax):
    identified(form.get_by_id("ftb-app-instances", name="FTB App instances"), "AXList")
    identified(form.get_by_id("ftb-app-trust",
                              name="Import only from sources you trust. Mods can run code, and imported Java arguments can affect Minecraft at launch."),
               "AXStaticText")
    identified(form.get_by_id("ftb-app-directory", name="FTB App instances directory"), "AXStaticText")
    for index in (0, 1):
        identified(form.get_by_id(f"ftb-app-instance/{index}"), "AXStaticText", press=True)
    row(ax, NAME_FIRST).wait_until_visible()
    row(ax, VERSION_FIRST).wait_until_visible()
    row(ax, INVALID).expect_absent()
    disabled_button(form, "ftb-app-import")
    print("Checking FTB sort menu.", flush=True)
    button(form, "ftb-app-sort", "Sort by").click()
    by_version = identified(ax.within("ftb-app-sort-options").get_by_id("ftb-app-sort/version", name="Game version"),
                            "AXRadioButton", press=True)
    by_version.expect_checked()
    by_version.click()
    sorted_rows(ui, VERSION_FIRST, NAME_FIRST)
    button(form, "ftb-app-sort", "Sort by").click()
    identified(ax.within("ftb-app-sort-options").get_by_id("ftb-app-sort/name", name="Name"), "AXRadioButton", press=True).click()
    button(form, "ftb-app-sort", "Sort by").click()
    ax.within("ftb-app-sort-options").get_by_id("ftb-app-sort/name").expect_checked()
    button(form, "ftb-app-sort", "Sort by").click()
    sorted_rows(ui, NAME_FIRST, VERSION_FIRST)
    print("Checking FTB search and selection.", flush=True)
    search = identified(form.get_by_id("ftb-app-search", name="Search FTB App instances"), "AXTextField")
    search.fill("  aMbEr PaCk 2  ")
    row(ax, VERSION_FIRST).expect_absent()
    press_row(ax, NAME_FIRST)
    submit(form).wait_until_actionable()
    search.fill("no synthetic match")
    status(form, "No FTB App instances match your search.")
    row(ax, NAME_FIRST).expect_absent()
    disabled_button(form, "ftb-app-import")
    search.fill("")
    row(ax, VERSION_FIRST).wait_until_visible()
    print("FTB discovery, invalid metadata exclusion, search and sort checked. Row order used in-memory OCR.", flush=True)


def edit_identity(ax, form, name, *, group=None):
    field = identified(form.get_by_id("creation-instance-name", name="Instance name"), "AXTextField")
    field.fill(name)
    if group is not None:
        form.get_by_id("add-instance-group").click()
        identified(ax.within("creation-group-choices").get_by_id("creation-group/new", name="New Group…"), "AXRadioButton", press=True).click()
        identified(form.get_by_id("creation-new-group-name"), "AXTextField").fill(group)


def import_error(ui, base, form, *, before, after, message):
    guest(ui, base, before, "Could not stage the synthetic source failure")
    try:
        submit(form).click()
        identified(form.get_by_id("creation-error", name=message), "AXGroup")
    finally:
        guest(ui, base, after, "Could not restore the synthetic source after failure", cleanup=True)
    unchanged(ui, base)


def success(ui, form, ax, name, *, see_working=False, notice="Instance imported."):
    if see_working:
        with held_fixture_backend(ui):
            submit(form).click()
            identified(form.get_by_id("creation-working", name="Importing instance…"), "AXGroup")
            form.get_by_id("ftb-app-import").expect_disabled()
            form.get_by_id("ftb-app-cancel").expect_disabled()
    else:
        submit(form).click()
    ax.get_by_id("creation-dialog").expect_absent(30)
    identified(ax.get_by_id("library-status", name=notice), "AXGroup")
    ax.get_by_id("instance/" + name).wait_until_visible(30)


def exercise(ui, app):
    try:
        run_import(ui, app)
    except AXError as error:
        lines = [line for frame, line in traceback.walk_tb(error.__traceback__)
                 if frame.f_code.co_filename == __file__]
        print(f"FTB accessibility check failed at scenario lines {lines}.", flush=True)
        raise


def run_import(ui, app):
    with fixture(ui, app) as (base, tag):
        ui.launch(app)
        ax = ui.ax(app)
        form = start_form(ax)
        with held_fixture_backend(ui):
            enter_ftb(form)
            status(form, "Looking for FTB App instances…")
            disabled_button(form, "ftb-app-browse")
            disabled_button(form, "ftb-app-import")
        print("FTB loading states checked.", flush=True)
        check_catalog(ui, form, ax)
        selected = press_row(ax, VERSION_FIRST)
        browse(ui, form)
        selected.expect_selected()
        submit(form).wait_until_actionable()
        check_preference(ui, base, "unset")
        browse(ui, form, f"/tmp/{tag}/custom")
        press_row(ax, CUSTOM)
        row(ax, VERSION_FIRST).wait_until_visible()
        form.get_by_id("ftb-app-directory").wait_until_visible()
        edit_identity(ax, form, tag + "cancelled", group=tag + "discarded")
        cancel(ax, form)
        unchanged(ui, base)
        ui.stop(app, menu=False)
        check_preference(ui, base, "custom")
        guest(ui, base, r'''
            cmp -s "$app_root/storage/settings.json" "$dir/ftb-settings"
            [[ ! -e "$app_root/bin/settings.json" && ! -L "$app_root/bin/settings.json" ]]
            mv "$app_root/storage/settings.json" "$app_root/bin/settings.json"
        ''', "Could not switch the synthetic discovery settings to the fallback location")

        ui.launch(app)
        form = start_form(ax)
        enter_ftb(form)
        row(ax, NAME_FIRST).wait_until_visible()
        press_row(ax, CUSTOM)
        edit_identity(ax, form, tag + "stale")
        import_error(ui, base, form,
                     before='mv "$dir/custom/pack" "$dir/held-pack"',
                     after='mv "$dir/held-pack" "$dir/custom/pack"',
                     message="The selected FTB App instance folder is no longer available.")
        cancel(ax, form)

        form = start_form(ax)
        enter_ftb(form)
        press_row(ax, CUSTOM)
        edit_identity(ax, form, tag + "unsafe")
        import_error(ui, base, form,
                     before='ln -s "$dir/source-icon.png" "$dir/custom/pack/mods/linked.jar"',
                     after='test -L "$dir/custom/pack/mods/linked.jar" && unlink "$dir/custom/pack/mods/linked.jar"',
                     message="FTB App instances containing links or special files cannot be imported.")
        cancel(ax, form)
        print("FTB picker and form cancellation, remembered folder, fallback discovery, stale source and unsafe link checked.", flush=True)

        form = start_form(ax)
        enter_ftb(form)
        press_row(ax, CUSTOM)
        edit_identity(ax, form, tag + "saved", group=tag + "group")
        success(ui, form, ax, tag + "saved", see_working=True)
        form = start_form(ax)
        enter_ftb(form)
        press_row(ax, VERSION_FIRST)
        edit_identity(ax, form, tag + "direct")
        success(ui, form, ax, tag + "direct",
                notice="The imported JVM arguments were invalid or unsupported and were skipped.")
        ui.stop(app, menu=False)
        check_preference(ui, base, "custom")
        persisted(ui, base)

        ui.launch(app)
        ax.get_by_id("instance/" + tag + "saved").click(45)
        ax.get_by_id("instance-sidebar", name="Selected instance: " + tag + "saved").wait_until_visible()
        ax.get_by_id("instance/" + tag + "direct").wait_until_visible()
        form = start_form(ax)
        enter_ftb(form)
        row(ax, CUSTOM).wait_until_visible()
        guest(ui, base, 'mv "$dir/auto" "$dir/held-auto" && mkdir "$dir/auto"',
              "Could not isolate the empty FTB catalog")
        try:
            browse(ui, form, f"/tmp/{tag}/empty")
            status(form, "No FTB App instances found.")
            disabled_button(form, "ftb-app-import")
            row(ax, CUSTOM).expect_absent()
            cancel(ax, form)
        finally:
            guest(ui, base, 'rmdir "$dir/auto" && mv "$dir/held-auto" "$dir/auto"',
                  "Could not restore the synthetic automatic source", cleanup=True)
        ui.stop(app, menu=False)
        persisted(ui, base)
        print("FTB copies, files, both loader formats, safe JVM arguments, artwork, restart and empty catalog checked. Folder picker used native keyboard navigation.", flush=True)
