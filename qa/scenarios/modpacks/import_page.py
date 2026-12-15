# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the Create Instance import source in the signed-in Sheep guest."""
from contextlib import contextmanager
import subprocess
import traceback
import uuid

from ax import AXError

from ..instance_management.creation_flow import identified
from .archives import action, held_fixture_backend, import_file, native
from .live_archives import wait_done
from .platform_archives import URL


MISSING_URL = URL.rsplit("/", 1)[0] + "/missing-qa-file.zip"
HTTPS_ERROR = "Use a direct HTTPS download link without credentials. Import CurseForge files from disk."
DOWNLOAD_ERROR = "Download failed. Use a direct HTTPS link without redirects (up to 2 GiB)."
COMMANDS_WARNING = "Imported without the archive's unsupported or unapproved launch commands."
IMPORTED = ("zip", "local", "remote")


def guest(ui, base, command, message, *, cleanup=False, timeout=30):
    try:
        return ui.shell(base + command, timeout=timeout)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        reason = f"guest status {error.returncode}" if isinstance(error, subprocess.CalledProcessError) else "guest timeout"
        failure = RuntimeError if cleanup else AssertionError
        raise failure(f"{message} ({reason}).") from None


@contextmanager
def fixture(ui, app):
    tag = "woolimport" + uuid.uuid4().hex[:10]
    base = f"tag={tag}\n" + r'''
        set -euo pipefail
        umask 077
        cd "$HOME/SheepQA/sheep"
        [[ -f ../.guest-only && -f instances/Seed/instance.cfg && ! -L instances ]]
        dir="/tmp/$tag"
        groups=instgroups.json
        prefs="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
        group="${tag}group"
        restore() {
            [[ ! -L "$2" ]]
            if [[ -f "$1" ]]; then
                cp -p "$1" "$2"
                cmp -s "$1" "$2"
            elif [[ -e "$2" ]]; then
                [[ -f "$2" ]]
                rm -- "$2"
            fi
        }
        snapshot_instances() {
            find instances -mindepth 1 -maxdepth 1 ! -name .tmp | sort
        }
        snapshot_staging() {
            if [[ -e instances/.tmp ]]; then
                [[ -d instances/.tmp && ! -L instances/.tmp ]] || return 1
                find instances/.tmp -mindepth 1 | sort
            fi
        }
    '''
    guest(ui, base, r'''
        for item in "$dir" instances/"$tag"*; do
            [[ ! -e "$item" && ! -L "$item" ]]
        done
        for item in "$groups" "$prefs"; do
            [[ ! -L "$item" && ( ! -e "$item" || -f "$item" ) ]]
        done
        mkdir "$dir"
        touch "$dir/$tag"
        if [[ -f "$groups" ]]; then cp -p "$groups" "$dir/groups"; fi
        if [[ -f "$prefs" ]]; then cp -p "$prefs" "$dir/prefs"; fi
        snapshot_instances > "$dir/before"
        snapshot_staging > "$dir/stages-before"
    ''', "Could not reserve the disposable Create Instance fixtures")
    try:
        guest(ui, base, r'''
            cd "$dir"
            mkdir -p wrapped/.minecraft/config overrides/config overrides/mods
            printf 'InstanceType=OneSix\nname=Archive source\nuuid=0123456789abcdef0123456789abcdef\n' > wrapped/instance.cfg
            cat >> wrapped/instance.cfg <<'INI'
OverrideCommands=true
PreLaunchCommand="$INST_JAVA" -jar packwiz-installer-bootstrap.jar https://example.invalid/pack.toml && echo wool-qa
PreLoadCommand=echo wool-preload
PostExitCommand=echo wool-postexit
WrapperCommand=echo wool-wrapper
OverrideJavaArgs=true
JvmArgs=-Dwool.qa=true
OverrideJavaLocation=true
JavaPath=synthetic-java
INI
            printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.20.1","important":true}]}' > wrapped/mmc-pack.json
            printf '%s' "$tag" > wrapped/.minecraft/config/zip-check
            printf 'synthetic untrusted bootstrap' > wrapped/.minecraft/packwiz-installer-bootstrap.jar
            zip -qr "${tag}zip.zip" wrapped

            mkdir -p technic/bin technic/mods
            printf %s "$tag" > technic/mods/synthetic.jar
            printf '%s\n' '{"inheritsFrom":"1.21","libraries":[{"name":"net.fabricmc:fabric-loader:0.15.11"}]}' > version.json
            zip -q technic/bin/modpack.jar version.json
            (cd technic && zip -qr "../${tag}technic.zip" bin mods)
            printf 'invalid nested archive' > technic/bin/modpack.jar
            (cd technic && zip -qr "../${tag}badtechnic.zip" bin mods)

            printf '%s' "$tag" > overrides/config/mrpack-check
            printf 'synthetic bundled mod' > overrides/mods/fixture.jar
            printf '%s\n' '{"formatVersion":1,"game":"minecraft","versionId":"wool1","name":"Archive Pack","files":[],"dependencies":{"minecraft":"1.21.1"}}' > modrinth.index.json
            zip -qr "${tag}pack.mrpack" modrinth.index.json overrides
            printf 'invalid archive' > "${tag}broken.zip"
            printf 'unsupported' > unsupported.txt
            shasum "${tag}zip.zip" "${tag}pack.mrpack" "${tag}broken.zip" "${tag}technic.zip" "${tag}badtechnic.zip" unsupported.txt > sources.sha
        ''', "Could not prepare the local ZIP and Modrinth inputs")
        yield base, tag
    finally:
        if ui.process and ui.process.poll() is None:
            ui.key("esc")
            ui.stop(app, menu=False)
        guest(ui, base, r'''
            [[ -d "$dir" && ! -L "$dir" && -f "$dir/$tag" ]]
            for path in instances/"$tag"*; do
                [[ -e "$path" || -L "$path" ]] || continue
                [[ -d "$path" && ! -L "$path" && -f "$path/instance.cfg" && ! -L "$path/instance.cfg" ]]
                case "$path" in
                    "instances/${tag}zip"|"instances/${tag}local"|"instances/${tag}remote"|"instances/${tag}technic"|"instances/${tag}large"|"instances/${tag}badtechnic") ;;
                    *) exit 73 ;;
                esac
                grep -Fxq "name=${path##*/}" "$path/instance.cfg"
                rm -rf -- "$path"
            done
            snapshot_instances | cmp -s - "$dir/before"
            snapshot_staging | cmp -s - "$dir/stages-before"
            restore "$dir/groups" "$groups"
            restore "$dir/prefs" "$prefs"
            rm -rf -- "$dir"
        ''', "Could not confirm archive fixture cleanup or restore guest preferences", cleanup=True)


def unchanged(ui, base, *, imported=()):
    expected = " ".join(f'"instances/${{tag}}{suffix}"' for suffix in imported)
    absent_groups = ("discarded",) if "local" in imported else ("discarded", "group")
    group_names = " ".join(f'"${{tag}}{suffix}"' for suffix in absent_groups)
    guest(ui, base, f'''
        {{ cat "$dir/before"; for item in {expected}; do printf '%s\\n' "$item"; done; }} |
            sort | cmp -s - <(snapshot_instances)
        snapshot_staging | cmp -s - "$dir/stages-before"
        for name in {group_names}; do
            if [[ -f "$groups" ]] && plutil -extract "groups.$name" json -o - "$groups" >/dev/null 2>&1; then exit 81; fi
        done
    ''' + r'''
        (cd "$dir" && shasum -c sources.sha >/dev/null)
    ''', "An abandoned import changed the library, created a group or altered an input")


def persisted(ui, base, imported=IMPORTED):
    unchanged(ui, base, imported=imported)
    suffixes = " ".join(imported)
    guest(ui, base, f'for suffix in {suffixes}; do\n' + r'''
            path="instances/$tag$suffix"
            [[ -d "$path" && ! -L "$path" && -f "$path/instance.cfg" && ! -L "$path/instance.cfg" ]]
            grep -Fxq "name=$tag$suffix" "$path/instance.cfg"
            game="$path/minecraft"
            if [[ -d "$path/.minecraft" ]]; then game="$path/.minecraft"; fi
            case "$suffix" in
                zip)
                    grep -Eq '^uuid=[A-Fa-f0-9]{32}$' "$path/instance.cfg"
                    ! grep -iq '0123456789abcdef0123456789abcdef' "$path/instance.cfg" || exit 84
                    grep -q 1.20.1 "$path/mmc-pack.json"
                    test "$(cat "$game/config/zip-check")" = "$tag"
                    [[ ! -e "$game/packwiz-installer-bootstrap.jar" && ! -L "$game/packwiz-installer-bootstrap.jar" ]]
                    if grep -Ei '^(PreLoadCommand|PreLaunchCommand|PostExitCommand|WrapperCommand|JvmArgs|JavaPath)=.+$|^(OverrideCommands|OverrideJavaArgs|OverrideJavaLocation)=(true|1)$' "$path/instance.cfg" >/dev/null; then exit 85; fi
                    ;;
                local)
                    test "$(plutil -extract versionId raw "$path/mrpack/modrinth.index.json")" = wool1
                    grep -q 1.21.1 "$path/mmc-pack.json"
                    test "$(cat "$game/config/mrpack-check")" = "$tag"
                    test "$(cat "$game/mods/fixture.jar")" = 'synthetic bundled mod'
                    ;;
                remote)
                    grep -q 1.21.1 "$path/mmc-pack.json"
                    grep -q 0.17.3 "$path/mmc-pack.json"
                    test -s "$path/mrpack/modrinth.index.json"
                    test "$(shasum "$game/mods/AsyncParticles-3.3.11+1.21.1.jar" | cut -d' ' -f1)" = 52d8dbe80cf49400d8bf4571e7f70dfe21f91273
                    ;;
                technic)
                    /usr/bin/perl -MJSON::PP -e '
                        local $/;
                        my %versions = map { $_->{uid} => $_->{version} }
                            @{decode_json(<>)->{components}};
                        die unless keys(%versions) == 2
                            && $versions{"net.minecraft"} eq "1.21"
                            && $versions{"net.fabricmc.fabric-loader"} eq "0.15.11";
                    ' "$path/mmc-pack.json"
                    unzip -p "$dir/${tag}technic.zip" bin/modpack.jar | cmp -s - "$game/bin/modpack.jar"
                    test "$(cat "$game/mods/synthetic.jar")" = "$tag"
                    ;;
            esac
        done
    ''', "An imported instance lost its identity, components or files across restart")
    if "local" in imported:
        guest(ui, base, r'''
            test "$(plutil -extract "groups.$group.instances.0" raw "$groups")" = "${tag}local"
        ''', "The selected group changed after import")


def open_import(ax):
    ax.get_by_id("instance/Seed").wait_until_visible(60)
    ax.get_by_id("add-instance").click(45)
    identified(ax.get_by_id("creation-dialog"), "AXGroup")
    form = ax.within("creation-dialog")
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


def add_group(ax, form, title):
    action(form, "add-instance-group", "Group").click()
    choices = ax.within("creation-group-choices")
    action(choices, "creation-group/new", "New Group…", "AXRadioButton").click()
    identified(form.get_by_id("creation-new-group-name"), "AXTextField").fill(title)


def submit(form):
    return action(form, "creation-import-submit", "Import Instance")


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


def success(ui, ax, name, status="Instance imported."):
    wait_done(ui, ax, "instance/" + name, "creation-error", "Create Instance archive import", 450)
    ax.get_by_id("creation-dialog").expect_absent(30)
    identified(ax.get_by_id("library-status", name=status), "AXGroup")


def prompt_choice(ui, ax, choice):
    # Match the warning before querying native buttons. The creation form
    # itself also contains a Cancel button.
    ui.wait("Import bundled mods", timeout=25)
    try:
        button = ax.get_by_role("AXButton", name=choice).wait_until_actionable(2)
    except AXError as error:
        if error.reason not in ("missing", "window", "unsupported"):
            raise
        print("Bundled trust used an in-memory visual fallback for a native action.", flush=True)
        ui.click(choice, exact=True)
    else:
        button.click()


@contextmanager
def held_connection(ui, base):
    # Use a guest-only listener that accepts the connection and withholds TLS.
    server = subprocess.Popen([*ui.remote, base + r'''
        cd "$dir"
        exec /usr/bin/perl -MIO::Socket::INET -e '
            $|=1; alarm 40;
            my $server=IO::Socket::INET->new(LocalAddr=>"127.0.0.1",LocalPort=>0,Listen=>1) or die;
            open my $port,">","port" or die; print $port $server->sockport,"\n"; close $port;
            my $client=$server->accept or die;
            open my $marker,">","connected" or die; close $marker;
            my $buffer; while(sysread($client,$buffer,4096)) {}
            print "closed\n";
        '
    '''], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    try:
        port = guest(ui, base, r'''
            for attempt in {1..30}; do
                if [[ -s "$dir/port" ]]; then cat "$dir/port"; exit 0; fi
                sleep .1
            done
            exit 83
        ''', "Synthetic archive listener did not start")
        if not port.isdecimal():
            raise RuntimeError("Synthetic archive listener did not return a port.")
        yield f"https://127.0.0.1:{port}/held.zip"
        try:
            output, _ = server.communicate(timeout=6)
        except subprocess.TimeoutExpired:
            raise AssertionError("Cancel left the archive connection open.") from None
        if server.returncode or output.strip() != "closed":
            raise AssertionError("Could not confirm closure of the canceled archive connection.")
    finally:
        if server.poll() is None:
            server.terminate()
            server.wait(timeout=5)
        server.stdout.close()


def open_palette_import(ui, ax):
    ax.get_by_id("instance/Seed").wait_until_visible(60)
    ax.get_by_id("open-command-palette").click()
    ax.get_by_id("command-palette").wait_until_visible()
    ui.type("new instance")
    ax.get_by_id("create_instance").click()
    action(ax, "creation-source/import", "Import").click()
    ax.get_by_id("creation-import-submit").expect_disabled()


def palette_import(ui, ax, base, tag):
    open_palette_import(ui, ax)
    set_source(ax, f"file:///tmp/{tag}/{tag}zip.zip")
    name_field(ax).run("value", value=tag + "zip")
    submit(ax).wait_until_actionable()
    action(ax, "creation-import-cancel", "Cancel").click()
    ax.get_by_id("creation-import-source").expect_absent()
    ui.key("esc")
    ax.get_by_id("command-palette").expect_absent()
    unchanged(ui, base)
    print("Command palette archive entry, name suggestion and cancellation checked.", flush=True)


def local_imports(ui, ax, base, tag):
    form = open_import(ax)
    zip_path = f"/tmp/{tag}/{tag}zip.zip"
    set_source(form, zip_path)
    name_field(form).run("value", value=tag + "zip")
    add_group(ax, form, tag + "discarded")
    cancel(ax, form)
    unchanged(ui, base)

    form = extraction_cancel(ui, ax, base, tag)
    for source, message in (
        ("not an archive", "Enter a direct HTTPS archive URL."),
        (f"/tmp/{tag}/unsupported.txt", "Choose an existing .zip or .mrpack file."),
        (f"/tmp/{tag}/missing.zip", "Choose an existing .zip or .mrpack file."),
        ("http://example.invalid/pack.zip", HTTPS_ERROR),
    ):
        set_source(form, source)
        expect_error(form, message, input_error=True)
        form.get_by_id("creation-import-submit").expect_disabled()
    unchanged(ui, base)

    set_source(form, f"/tmp/{tag}/{tag}broken.zip")
    submit(form).click()
    expect_error(form, "Could not open the selected ZIP archive.")
    submit(form).wait_until_actionable()
    name_field(form).run("value", value=tag + "broken")
    unchanged(ui, base)

    browse = action(form, "creation-import-browse", "Browse…")
    browse.click()
    ui.wait("Choose Archive", timeout=20)
    native(ui)
    browse.wait_until_actionable()
    name_field(form).run("value", value=tag + "broken")
    guest(ui, base, 'mv "$dir/${tag}zip.zip" "$dir/held.zip"', "Could not hold a disposable local archive")
    try:
        set_source(form, zip_path)
        expect_error(form, "Choose an existing .zip or .mrpack file.", input_error=True)
        form.get_by_id("creation-import-submit").expect_disabled()
    finally:
        guest(ui, base, 'mv "$dir/held.zip" "$dir/${tag}zip.zip"', "Could not restore the disposable local archive",
              cleanup=True)
    browse.click()
    ui.wait("Choose Archive", timeout=20)
    native(ui, zip_path)
    browse.wait_until_actionable()
    name_field(form).run("value", value=tag + "zip")
    form.get_by_id("creation-error").expect_absent()
    form.get_by_id("creation-import-error").expect_absent()
    with held_fixture_backend(ui):
        submit(form).click()
        busy(form, "Importing instance…")
    success(ui, ax, tag + "zip", COMMANDS_WARNING)
    print("Create Instance verified source validation, failed archive retry, idle cancellation, native browse and the warning for stripped commands. The native picker used keyboard navigation.", flush=True)

    form = open_import(ax)
    set_source(form, f"/tmp/{tag}/{tag}pack.mrpack")
    name_field(form).run("value", value=tag + "pack")
    name_field(form).fill(tag + "local")
    add_group(ax, form, tag + "group")
    with held_fixture_backend(ui):
        submit(form).click()
        busy(form, "Importing instance…", new_group=True)
    prompt_choice(ui, ax, "Cancel")
    submit(form).wait_until_actionable(30)
    name_field(form).run("value", value=tag + "local")
    unchanged(ui, base, imported=("zip",))
    submit(form).click()
    prompt_choice(ui, ax, "Import")
    success(ui, ax, tag + "local")
    print("Create Instance verified the typed Modrinth path, edited name, group and both bundled trust decisions.", flush=True)


def remote_imports(ui, ax, base, tag):
    form = open_import(ax)
    with held_connection(ui, base) as url:
        set_source(form, url)
        name_field(form).run("value", value="held")
        submit(form).click()
        busy(form, "Downloading archive…", can_cancel=True)
        guest(ui, base, 'test -f "$dir/connected"', "Sheep did not start the archive connection")
        cancel(ax, form)
    unchanged(ui, base, imported=("zip", "local"))

    form = open_import(ax)
    set_source(form, MISSING_URL)
    name_field(form).run("value", value="missing-qa-file")
    submit(form).click()
    expect_error(form, DOWNLOAD_ERROR)
    submit(form).wait_until_actionable()
    unchanged(ui, base, imported=("zip", "local"))
    set_source(form, URL)
    name_field(form).run("value", value="Simply Optimized-1.21.1-6.0")
    name_field(form).fill(tag + "remote")
    with held_fixture_backend(ui):
        submit(form).click()
        busy(form, "Importing instance…")
    success(ui, ax, tag + "remote")
    print("Create Instance verified HTTPS download cancellation, a failed-download retry and a successful direct archive import.", flush=True)


def extraction_cancel(ui, ax, base, tag):
    guest(ui, base, r'''
        cd "$dir"
        mkdir -p large/.minecraft/config
        cp wrapped/mmc-pack.json large/
        printf 'InstanceType=OneSix\nname=Large synthetic fixture\n' > large/instance.cfg
        # Reuse one zero-filled inode in 64 ZIP entries. At 64 MiB per
        # entry the ZIP stays small and extraction lasts long enough for AX.
        mkfile -n 64m large/.minecraft/config/entry-1
        for n in {2..64}; do ln large/.minecraft/config/entry-1 "large/.minecraft/config/entry-$n"; done
        zip -1qr "${tag}large.zip" large
        shasum "${tag}large.zip" >> sources.sha
    ''', "Could not build the disposable extraction fixture", timeout=120)
    path = f"/tmp/{tag}/{tag}large.zip"
    import_file(ui, ax, path)
    standalone = ax.within("archive-import-dialog")
    standalone.get_by_id("archive-import-progress", name="Archive extraction").run(
        "visible", timeout=45, role="AXProgressIndicator")
    action(standalone, "archive-import-cancel", "Cancel").click()
    ax.get_by_id("archive-import-dialog").expect_absent(45)
    ax.get_by_id("library-status", name="Import cancelled.").wait_until_visible()
    unchanged(ui, base)
    print("Standalone archive extraction cancelled and staging cleaned.", flush=True)

    open_palette_import(ui, ax)
    cancel_creation_extraction(ui, ax, base, tag, path)
    action(ax, "creation-import-cancel", "Cancel").click()
    ax.get_by_id("creation-import-source").expect_absent()
    ui.key("esc")
    ax.get_by_id("command-palette").expect_absent()
    print("Palette extraction cancelled with draft intact and staging cleaned.", flush=True)
    form = open_import(ax)
    cancel_creation_extraction(ui, form, base, tag, path)
    print("Create Instance exposed cancellable extraction progress and cleaned the abandoned stage.", flush=True)
    return form


def cancel_creation_extraction(ui, form, base, tag, path):
    set_source(form, path)
    name_field(form).run("value", value=tag + "large")
    submit(form).click()
    progress = form.get_by_id("creation-import-progress", name="Archive extraction")
    progress.run("visible", timeout=45, role="AXProgressIndicator")
    form.get_by_id("creation-import-submit").expect_disabled()
    close = form.get_by_id("creation-import-cancel").wait_until_actionable(10)
    close.click()
    identified(form.get_by_id("creation-import-status", name="Import cancelled."), "AXGroup", timeout=45)
    submit(form).wait_until_actionable()
    progress.expect_absent()
    name_field(form).run("value", value=tag + "large")
    unchanged(ui, base)


def exercise_technic(ui, app):
    with fixture(ui, app) as (base, tag):
        ui.launch(app)
        ax = ui.ax(app)
        form = open_import(ax)
        set_source(form, f"/tmp/{tag}/{tag}badtechnic.zip")
        submit(form).click()
        expect_error(form, "Could not read the Technic modpack JAR.")
        submit(form).wait_until_actionable()
        unchanged(ui, base)
        set_source(form, f"/tmp/{tag}/{tag}technic.zip")
        name = tag + "technic"
        name_field(form).run("value", value=name)
        submit(form).click()
        success(ui, ax, name)
        ui.stop(app, menu=False)
        persisted(ui, base, ("technic",))
        ui.launch(app)
        ax.get_by_id("instance/" + name, name=name).click(45)
        ax.get_by_id("instance-sidebar", name="Selected instance: " + name).wait_until_visible()
        ui.stop(app, menu=False)
        persisted(ui, base, ("technic",))
        print("A malformed Technic JAR left staging and library unchanged. Retrying with a valid nested version profile preserved Fabric, the archive JAR and a bundled game file across restart.", flush=True)


def exercise(ui, app):
    try:
        with fixture(ui, app) as (base, tag):
            ui.launch(app)
            ax = ui.ax(app)
            palette_import(ui, ax, base, tag)
            local_imports(ui, ax, base, tag)
            remote_imports(ui, ax, base, tag)
            ui.stop(app, menu=False)
            persisted(ui, base)
            ui.launch(app)
            for suffix in IMPORTED:
                name = tag + suffix
                ax.get_by_id("instance/" + name, name=name).click(45)
                ax.get_by_id("instance-sidebar", name="Selected instance: " + name).wait_until_visible()
            ui.stop(app, menu=False)
            persisted(ui, base)
            print("The three imported instances, archive contents and selected group survived restart.", flush=True)
    except AXError as error:
        lines = [line for frame, line in traceback.walk_tb(error.__traceback__)
                 if frame.f_code.co_filename == __file__]
        print(f"Create Instance archive accessibility check failed at scenario lines {lines}.", flush=True)
        raise
