# SPDX-License-Identifier: GPL-3.0-only
"""Check the effects of Mods and Modpacks preferences with disposable fixtures."""

from contextlib import contextmanager
import shlex
import uuid

from .playtime import guest
from ..instance_content import online_resource_common as online
from ..instance_content import resource_dependencies as dependencies
from ..instance_content.world_refresh import set_filter
from ..instance_management import creation_flow
from ..modpacks import archives, live_archives, managed_review, pack_prompts


@contextmanager
def preferences(ui, app, **values):
    token = "sheep-mod-behavior-" + uuid.uuid4().hex
    keys = "|".join(values)
    lines = "\\n".join(f"{key}={str(on).lower()}" for key, on in values.items())
    base = f'token={token}\nkeys="^({keys})="\n' + r"""
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only
        cfg=sheeplauncher.cfg
        backup="/tmp/$token"
        test -f "$cfg" && test ! -L "$cfg"
        test "$(head -1 "$cfg")" = '[General]'
    """
    guest(ui, base + r"""
        mkdir -m 700 "$backup"
        sed -En "/$keys/p" "$cfg" > "$backup/saved"
    """)
    try:
        guest(ui, base + f"""
            sed -E -i '' "/$keys/d" "$cfg"
            printf '%b\n' '{lines}' > "$backup/settings"
            sed -i '' "1r $backup/settings" "$cfg"
        """)
        yield
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        guest(ui, base + r"""
            test -f "$backup/saved" && test ! -L "$backup/saved"
            sed -E -i '' "/$keys/d" "$cfg"
            sed -i '' "1r $backup/saved" "$cfg"
            sed -En "/$keys/p" "$cfg" | cmp -s - "$backup/saved"
            rm -f -- "$backup/settings" "$backup/saved"
            rmdir "$backup"
        """)


def mod_downloads(ui, app, *, metadata=True, automatic_dependencies=True):
    with preferences(ui, app, ModMetadataDisabled=not metadata, ModDependenciesDisabled=not automatic_dependencies):
        with online.content_fixture(ui, app, "mods_settings_download", fabric=True) as base:
            query, selected, candidates = dependencies.dependency_project(ui, "required")
            ax = online.open_section(ui, app, "Mods")
            online.select_project(ui, ax, query, selected)
            ax.get_by_id(f"modrinth-queue/{selected['id']}").click()
            ax.get_by_id("download-queue-review").click()
            ax.get_by_id("download-queue-review-panel").wait_until_visible(60)
            if automatic_dependencies:
                ax.get_by_id("download-plan-manual").expect_absent()
                plan = dependencies.required_plan(ui, ax, selected)
            else:
                ax.get_by_id("download-plan-manual").wait_until_visible()
                ax.get_by_id(f"download-plan-required/{candidates[0]['project']}").expect_absent()
                plan = []
            ax.get_by_id("download-queue-install").click(50)
            count = len(plan)
            noun = "dependency" if count == 1 else "dependencies"
            status = "Installed 1 queued project."
            if count:
                status += f" Installed {count} required {noun}."
            ax.get_by_id("download-status", name=status).wait_until_visible(90)
            ui.stop(app, menu=False)
            online.exact_file(ui, base, "mods", selected)
            for version in plan:
                online.exact_file(ui, base, "mods", version)
            guest(ui, base + f'test "$(find mods -maxdepth 1 -type f -name \'*.jar\' | wc -l)" -eq {count + 1}')
            if metadata:
                digest = shlex.quote(selected["sha512"])
                guest(ui, base + f"grep -Frqi -- {digest} mods/.index")
            else:
                guest(ui, base + 'test ! -d mods/.index || test -z "$(find mods/.index -name \'*.pw.toml\' -print -quit)"')
            print(f"Installed archives and metadata verified: automatic dependencies={automatic_dependencies}, metadata={metadata}", flush=True)


def incompatibilities(ui, app):
    for show, metadata in ((False, True), (True, True), (True, False)):
        with preferences(ui, app, ShowModIncompat=show, ModMetadataDisabled=not metadata):
            with online.content_fixture(ui, app, "mods_settings_issues") as base:
                guest(ui, base + r"""
                    mkdir mods/.index
                    printf '%s' 'synthetic mod payload' > mods/Canopy.jar
                    cat > mods/.index/canopy.pw.toml <<'TOML'
name = "Tracked Canopy"
filename = "Canopy.jar"
side = "both"
x-prismlauncher-mc-versions = ["1.19.4"]
[download]
mode = "url"
url = "https://example.invalid/canopy.jar"
hash-format = "sha1"
hash = "fixture"
[update.modrinth]
mod-id = "fixture"
version = "v1"
TOML
                    cp mods/.index/canopy.pw.toml canopy-original.toml
                """)
                ax = online.open_section(ui, app, "Mods", browse=False)
                row_name = "Tracked Canopy" if metadata else "Canopy.jar"
                mod = ax.get_by_id("mod-row/0", name=row_name).wait_until_visible(30)
                set_filter(ui, ax.get_by_id("instance-content-filter", name="Filter items"), "", "Not marked as compatible")
                if show and metadata:
                    mod.wait_until_visible()
                else:
                    mod.expect_absent()
                ui.stop(app, menu=False)
                guest(ui, base + 'cmp -s mods/.index/canopy.pw.toml canopy-original.toml && test "$(cat mods/Canopy.jar)" = "synthetic mod payload"')
                print(f"Compatibility warning and metadata parsing verified: show={show}, metadata={metadata}", flush=True)


def update_prompt(ui, app, *, skip):
    with preferences(ui, app, SkipModpackUpdatePrompt=skip):
        managed_review.exercise(ui, app)


def duplicate_pack_prompt(ui, app, *, skip):
    with preferences(ui, app, SkipModpackUpdatePrompt=skip):
        with archives.sample(ui, app) as (ax, base, key):
            second = key + "-second"
            archives.check(ui, base + r"""
                mkdir -p "$dir/overrides/config" "$dir/update"
                cp "$src/config/$key" "$dir/overrides/config/$key"
                cd "$dir"
                printf '{"formatVersion":1,"game":"minecraft","versionId":"wool1","name":"%s","files":[],"dependencies":{"minecraft":"1.21.1"}}' "$key" > modrinth.index.json
                zip -qr "$key.mrpack" modrinth.index.json overrides
                sed -i '' 's/wool1/wool2/' modrinth.index.json
                zip -qr "update/$key.mrpack" modrinth.index.json overrides
            """, "Could not prepare two matching local packs")
            archives.import_file(ui, ax, f"/tmp/{key}/{key}.mrpack", wait_for_picker=True)
            archives.persisted(ui, app, ax, base, key, mrpack=True)
            try:
                path = f"/tmp/{key}/update/{key}.mrpack"
                original = base + r"""
                    game="$key/minecraft"
                    if test -d "$key/.minecraft"; then game="$key/.minecraft"; fi
                """
                remove_copy = base + r"""
                    for copy in "$key-second" "$key-third"; do
                        if test -e "$copy"; then
                            test -d "$copy" && test ! -L "$copy"
                            test "$(cat "$copy"/{.,}minecraft/config/"$key" 2>/dev/null || :)" = "$tag"
                            rm -rf -- "$copy"
                        fi
                    done
                """

                def submit_duplicate(name=second):
                    form = archives.open_import(ax)
                    archives.choose_import_file(ui, form, path, wait_for_picker=True)
                    archives.name_field(form).fill(name)
                    archives.submit(form).click()
                    return form

                form = submit_duplicate()
                title = "Similar Modpack Found"
                if not skip:
                    chooser = pack_prompts.prompt(ax, title)
                    pack_prompts.action(chooser, "pack-prompt-cancel", "Cancel").click()
                    archives.submit(form).wait_until_actionable()
                    archives.check(ui, original + r"""
                        test ! -e "$key-second"
                        grep -q '"versionId":"wool1"' "$key/mrpack/modrinth.index.json"
                        mkdir -p "$game/saves/Fixture"
                        printf %s "$tag" > "$game/saves/Fixture/marker"
                    """, "Cancel changed the original pack or created a copy")
                    archives.submit(form).click()
                    chooser = pack_prompts.prompt(ax, title)
                    pack_prompts.action(chooser, "pack-prompt-create-separate", "Create Separate Instance").click()
                ax.get_by_id(f"instance/{second}", name=second).wait_until_visible(45)
                ax.get_by_id("creation-dialog").expect_absent()
                ui.stop(app, menu=False)
                archives.check(ui, base + r"""
                    grep -q '"versionId":"wool1"' "$key/mrpack/modrinth.index.json"
                    grep -q '"versionId":"wool2"' "$key-second/mrpack/modrinth.index.json"
                """, "Expected the original and new pack to remain distinct")
                if skip:
                    print("Skip enabled created a separate copy without a prompt", flush=True)
                    return

                ui.launch(app)
                ax.get_by_id("instance/" + key).wait_until_visible(45)
                form = submit_duplicate(key + "-third")
                chooser = pack_prompts.prompt(ax, title)
                update = chooser.get_by_role("AXButton", name=f"Update Existing Instance: {key}")
                chooser.get_by_role("AXButton", name=f"Update Existing Instance: {second}").wait_until_actionable()
                update.wait_until_actionable()
                if not {"AXButton", "AXPress", "id"}.issubset(update.inspect()):
                    raise AssertionError("Missing an accessible, actionable update target")
                archives.check(ui, base + r"""
                    cp "$dir/update/$key.mrpack" "$dir/approved.mrpack"
                    cp "$dir/$key.mrpack" "$dir/update/$key.mrpack"
                """, "Could not replace the pending synthetic archive")
                update.click()
                form.get_by_id("creation-error", name="The selected pack changed. Choose it again.").wait_until_visible(30)
                archives.check(ui, original + r"""
                    test ! -e "$key-third"
                    grep -q '"versionId":"wool1"' "$key/mrpack/modrinth.index.json"
                    test "$(cat "$game/saves/Fixture/marker")" = "$tag"
                    mv "$dir/approved.mrpack" "$dir/update/$key.mrpack"
                """, "A changed archive modified the original instance")
                archives.choose_import_file(ui, form, path, wait_for_picker=True)
                archives.name_field(form).fill(key + "-third")
                archives.submit(form).click()
                chooser = pack_prompts.prompt(ax, title)
                chooser.get_by_role("AXButton", name=f"Update Existing Instance: {key}").click()
                ax.get_by_id("creation-dialog").expect_absent(60)
                ui.stop(app, menu=False)
                ui.launch(app)
                ax.get_by_id("instance/" + key, name=key).wait_until_visible(45)
                archives.check(ui, original + r"""
                    test ! -e "$key-third"
                    grep -q '"versionId":"wool2"' "$key-second/mrpack/modrinth.index.json"
                    grep -qx "name=$key" "$key/instance.cfg"
                    grep -q '"versionId":"wool2"' "$key/mrpack/modrinth.index.json"
                    test "$(cat "$game/saves/Fixture/marker")" = "$tag"
                    test "$(cat "$game/config/$key")" = "$tag"
                """, "The updated original, its world or the pack override did not survive restart")
                print("Skip disabled supported cancel, separate creation and in-place update with save preservation", flush=True)

            finally:
                if ui.process and ui.process.poll() is None:
                    ui.stop(app, menu=False)
                archives.check(ui, remove_copy, "Could not safely clean up the duplicate fixtures")


def duplicate_catalog_update(ui, app):
    project = "1KVo5zza"
    title = "Fabulously Optimized"
    with preferences(ui, app, SkipModpackUpdatePrompt=False):
        with live_archives.sample(ui, app, "modrinth") as (ax, base, key):
            ui.stop(app, menu=False)
            live_archives.guest(ui, base, f"project={project}\nuuid={uuid.uuid4().hex}\n" + r"""
                [[ ! -e "$key" && ! -L "$key" ]]
                mkdir -p "$key/.minecraft/saves/Fixture" "$key/mrpack"
                printf '%s\n' 'InstanceType=OneSix' "name=$key" "uuid=$uuid" 'ManagedPack=true' \
                    'ManagedPackType=modrinth' "ManagedPackID=$project" 'ManagedPackVersionID=QAPack01' \
                    'ManagedPackVersionName=Wool fixture' > "$key/instance.cfg"
                printf '%s' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1","important":true}]}' > "$key/mmc-pack.json"
                printf '%s' '{"formatVersion":1,"game":"minecraft","versionId":"wool1","name":"Wool fixture","files":[],"dependencies":{"minecraft":"1.21.1"}}' > "$key/mrpack/modrinth.index.json"
                printf '%s' "$key" > "$key/.minecraft/saves/Fixture/marker"
            """, "Could not prepare a disposable older catalog instance")
            ui.launch(app)
            ax.get_by_id(f"instance/{key}").wait_until_visible(45)
            live_archives.submit_install(ax, key + "copy", "modrinth", "#" + project, title)
            chooser = pack_prompts.prompt(ax, "Similar Modpack Found")
            target = f"Update Existing Instance: {key}"
            pack_prompts.action(chooser, "pack-prompt-update-0", target).click()
            ax.get_by_id("pack-prompt", name="Similar Modpack Found").expect_absent(30)
            live_archives.wait_done(ui, ax, "instance-sidebar", "creation-error", "catalog duplicate update",
                                    240, optional_provider="modrinth", name=f"Selected instance: {key}")
            ui.stop(app, menu=False)
            live_archives.guest(ui, base, r"""
                test ! -e "$dst"
                grep -Fxq "name=$key" "$key/instance.cfg"
                grep -Fxq 'ManagedPackID=1KVo5zza' "$key/instance.cfg"
                grep -Eq '^ManagedPackVersionID=[A-Za-z0-9]{8}$' "$key/instance.cfg"
                ! grep -Fxq 'ManagedPackVersionID=QAPack01' "$key/instance.cfg"
                manifest_version=$(plutil -extract versionId raw "$key/mrpack/modrinth.index.json")
                test -n "$manifest_version" && test "$manifest_version" != wool1
                test -n "$(find "$key/.minecraft/mods" -maxdepth 1 -type f -name '*.jar' -print)"
                test "$(cat "$key/.minecraft/saves/Fixture/marker")" = "$key"
                cp "$key/instance.cfg" "$dir/catalog-installed.cfg"
            """, "The catalog update did not preserve the original instance and save")
            ui.launch(app)
            ax.get_by_id(f"instance/{key}").wait_until_visible(45)
            _, confirm = live_archives.submit_install(ax, key + "copy", "modrinth", "#" + project, title)
            chooser = pack_prompts.prompt(ax, "Similar Modpack Found")
            chooser.get_by_id("pack-prompt-update-0", name=target).expect_disabled()
            pack_prompts.action(chooser, "pack-prompt-cancel", "Cancel").click()
            confirm.wait_until_actionable(30)
            ui.stop(app, menu=False)
            live_archives.guest(ui, base, 'test ! -e "$dst" && cmp -s "$key/instance.cfg" "$dir/catalog-installed.cfg"',
                                "Cancel changed the updated catalog instance")
            print("Catalog duplicate selection updated the installed project and preserved its save. Cancel left it unchanged.", flush=True)


def creation_downloads(ui, app):
    version = creation_flow.OLD
    client = f"libraries/com/mojang/minecraft/{version}/minecraft-{version}-client.jar"
    with creation_flow.fixture(ui, app) as (base, prefix):
        guard = base + f"client={shlex.quote(client)}\n" + r"""
            parent="$client"
            while test "$parent" != libraries; do
                test ! -L "$parent"
                parent=${parent%/*}
            done
            test ! -L libraries
        """
        guest(ui, guard + r"""
            test ! -L "$client"
            if test -f "$client"; then mv -- "$client" "$guard/previous-client"; fi
        """)
        try:
            for download in (False, True):
                name = prefix + ("Download" if download else "NoDownload")
                guest(ui, base + """sed -i '' '/^DownloadGameFilesDuringInstanceCreation=/d' sheeplauncher.cfg""")
                if not download:
                    guest(ui, base + """
                        printf 'DownloadGameFilesDuringInstanceCreation=false\n' > "$guard/download-setting"
                        sed -i '' "1r $guard/download-setting" sheeplauncher.cfg
                    """)
                ax = creation_flow.launch(ui, app)
                form = creation_flow.open_form(ax)
                creation_flow.choose_minecraft(form, version)
                form.get_by_id("creation-instance-name").fill(name)
                creation_flow.submit(form).wait_until_actionable().click()
                ax.get_by_id(f"instance/{name}", name=name).wait_until_visible(90)
                ax.get_by_id("creation-dialog").expect_absent()
                ui.stop(app, menu=False)
                if not download:
                    creation_flow.verify_instance(ui, base, name, version)
                else:
                    guest(ui, base + f"item={name}\nversion={version}\n" + r"""
                        test -f "instances/$item/instance.cfg"
                        grep -Fxq "name=$item" "instances/$item/instance.cfg"
                        osascript -l JavaScript -e '
                            ObjC.import("Foundation");
                            function run(args) {
                                const text = ObjC.unwrap($.NSString.stringWithContentsOfFileEncodingError(
                                    args[0], $.NSUTF8StringEncoding, null));
                                const components = JSON.parse(text).components;
                                if (!components.some(c => c.uid === "net.minecraft" && c.version === args[1] && !c.disabled)) throw Error();
                            }
                        ' "instances/$item/mmc-pack.json" "$version"
                    """)
                guest(ui, guard + ('test -s "$client" && test ! -L "$client"' if download else 'test ! -e "$client"'))
                guest(ui, base + f'test ! -e instances/{name}/minecraft/logs/latest.log && test ! -e instances/{name}/.minecraft/logs/latest.log')
                print(f"Creation persisted with client download={download} and no Minecraft launch", flush=True)
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            guest(ui, guard + r"""
                test ! -L "$client"
                rm -f -- "$client"
                if test -f "$guard/previous-client"; then mv -- "$guard/previous-client" "$client"; fi
            """)
