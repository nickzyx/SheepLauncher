# SPDX-License-Identifier: GPL-3.0-only
"""Check the effects of Mods and Modpacks preferences with disposable fixtures."""

from contextlib import contextmanager
import shlex
import uuid

from ax import AXError
from .playtime import guest
from ..instance_content import online_resource_common as online
from ..instance_content import resource_dependencies as dependencies
from ..instance_content.world_refresh import set_filter
from ..instance_management import creation_flow
from ..modpacks import archives, managed_review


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
        managed_review.exercise(ui, app, skip_confirmation=skip)


def duplicate_pack_prompt(ui, app, *, skip):
    with preferences(ui, app, SkipModpackUpdatePrompt=skip):
        with archives.sample(ui, app) as (ax, base, key):
            second = key + "-second"
            archives.check(ui, base + r"""
                mkdir -p "$dir/overrides/config" "$dir/update"
                cp "$src/config/$key" "$dir/overrides/config/$key"
                cd "$dir"
                printf '%s' '{"formatVersion":1,"game":"minecraft","versionId":"wool1","name":"Wool Duplicate","files":[],"dependencies":{"minecraft":"1.21.1"}}' > modrinth.index.json
                zip -qr "$key.mrpack" modrinth.index.json overrides
                sed -i '' 's/wool1/wool2/' modrinth.index.json
                zip -qr "update/$key.mrpack" modrinth.index.json overrides
            """, "Could not prepare two matching local packs")
            archives.import_file(ui, ax, f"/tmp/{key}/{key}.mrpack", wait_for_picker=True)
            archives.persisted(ui, app, ax, base, key, mrpack=True)
            try:
                form = archives.open_import(ax)
                archives.choose_import_file(ui, form, f"/tmp/{key}/update/{key}.mrpack", wait_for_picker=True)
                archives.name_field(form).fill(second)
                archives.submit(form).click()
                update = ax.get_by_role("AXButton", name="Update existing instance")
                if not skip:
                    try:
                        update.wait_until_visible(10)
                    except AXError as error:
                        if error.reason != "missing":
                            raise
                    else:
                        ax.get_by_role("AXButton", name="Cancel").click()
                        archives.check(ui, base + 'test ! -e "$key-second"', "Canceling the duplicate prompt created an instance")
                        print("Duplicate pack update prompt offered a choice and accepted cancellation", flush=True)
                        return
                ax.get_by_id(f"instance/{second}", name=second).wait_until_visible(45)
                ax.get_by_id("creation-dialog").expect_absent()
                ui.stop(app, menu=False)
                archives.check(ui, base + r"""
                    grep -q '"versionId":"wool1"' "$key/mrpack/modrinth.index.json"
                    grep -q '"versionId":"wool2"' "$key-second/mrpack/modrinth.index.json"
                """, "Expected the original and new pack to remain distinct")
                print(f"Duplicate local pack created separately without a prompt, SkipModpackUpdatePrompt={skip}", flush=True)
                if not skip:
                    raise AssertionError("Prism offers an update with Skip disabled, but Sheep created a separate instance.")
            finally:
                if ui.process and ui.process.poll() is None:
                    ui.stop(app, menu=False)
                archives.check(ui, base + r"""
                    if test -e "$key-second"; then
                        test -d "$key-second" && test ! -L "$key-second"
                        test "$(cat "$key-second"/{.,}minecraft/config/"$key" 2>/dev/null || :)" = "$tag"
                        rm -rf -- "$key-second"
                    fi
                """, "Could not safely clean up the duplicate fixture")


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
                value = str(download).lower()
                guest(ui, base + f"""
                    sed -i '' '/^DownloadGameFilesDuringInstanceCreation=/d' sheeplauncher.cfg
                    printf 'DownloadGameFilesDuringInstanceCreation={value}\n' > "$guard/download-setting"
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
