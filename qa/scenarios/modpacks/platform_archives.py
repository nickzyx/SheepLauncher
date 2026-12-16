# SPDX-License-Identifier: GPL-3.0-only
"""Direct downloads and offline archive formats. No game processes or account changes."""
import json
import shlex

from .archives import (action, check, checked, held_fixture_backend, import_file, open_import,
                       persisted, sample, unchanged)
from .live_archives import guest, sample as catalog_sample, wait_done
from .pack_prompts import MR_TITLE, TRUST_LABEL, TRUST_TITLE, approve, prompt, review_rows, row

URL = "https://cdn.modrinth.com/data/BYfVnHa7/versions/12lXTVh0/Simply%20Optimized-1.21.1-6.0.mrpack"
FERRITECORE = (
    "https://cdn.modrinth.com/data/uXXizFIs/versions/bwKMSBhn/ferritecore-7.0.2-hotfix-fabric.jar",
    "ca975bd3708cd96d30cf1447ac8883572113562eb2dd697e60c1cf382d6b70d0b1a511fcbfd042c51b2cf5d5ffc718b847f845e4c8a3e421e8c9ee741119a421",
    120709,
)
THREADTWEAK = (
    "https://cdn.modrinth.com/data/vSEH1ERy/versions/F4sjmsi3/threadtweak-fabric-0.1.5%2Bmc1.21.1.jar",
    "b0221075239b9998d08e9a42d7bb3205c22482dc39f4b62a1c57c1f7444c9ec9cdee4a245b6b9c6b23f61f3cec82056c40cfc09e6c1bc0690cd936dfed6393a1",
    144270,
)
FALLBACK = "https://raw.githubusercontent.com/github/gitignore/e111f1c746c268ced3d202c2a0192cf0c9d39b01/Java.gitignore"
FALLBACK_HASH = "f34afdf1ab31fa26bd04c104baefab0a2e77403b960db5624f29b6a3de5496b518336761e10f17b8c467d9c8ecf4f4d6ca1d23940e3017c404c9d9afe38223e4"


def field(scope, key, label):
    item = scope.get_by_id(key, name=label).wait_until_visible()
    if item.inspect()[:2] != ["AXTextField", "id"]:
        raise AssertionError("Missing text-field semantics for " + key)
    return item


def local_cf(ui, app, ax, base, key, invalid=False):
    check(ui, base + r"""
        mkdir -p "$dir/payload/config"
        cp "$src/config/$key" "$dir/payload/config/$key"
        printf 'other' > "$dir/payload/config/alternate"
        printf 'excluded' > "$dir/payload/config/.env"
        cd "$dir"
        printf '%s' '{"manifestType":"minecraftModpack","manifestVersion":1,"files":[{"projectID":42,"fileID":123,"required":true}],"overrides":"payload","name":"Sample","version":"1","author":"QA","minecraft":{"version":"1.21.1","modLoaders":[{"id":"fabric-0.16.0","primary":true}]}}' > manifest.json
        zip -qr "$file" manifest.json payload
        sed -i '' 's/"projectID":42/"projectID":-1/' manifest.json
        zip -qr invalid.zip manifest.json payload
    """, "Failed to prepare offline manifest")
    if invalid:
        backend_denials(ui,base)
        dialog = import_file(ui, ax, f"/tmp/{key}/invalid.zip", wait_for_picker=True)
        dialog.get_by_id("creation-error", name="Invalid CurseForge file reference.").wait_until_visible()
        action(dialog, "close-dialog", "Cancel").click()
        ax.get_by_id("creation-dialog").expect_absent()
        unchanged(ui, base)
    print("QA importing valid offline manifest",flush=True)
    import_file(ui, ax, f"/tmp/{key}/{key}.zip", wait_for_picker=invalid)
    warning = ("Imported overrides only. 1 CurseForge files were not downloaded. "
               "Check curseforge-files.json in the instance folder and install required files before playing.")
    ax.get_by_id("library-status", name=warning).wait_until_visible(35)
    print("QA offline warning present",flush=True)
    ax.get_by_id("instance/" + key).wait_until_visible()
    ui.stop(app, menu=False)
    ui.launch(app)
    ax.get_by_id("instance/" + key, name=key).click(45)
    ax.get_by_id("instance-sidebar", name="Selected instance: " + key).wait_until_visible()
    check(ui, base + r"""
        cd "$key"
        grep -Fxq "name=$key" instance.cfg
        grep -q net.fabricmc.fabric-loader mmc-pack.json
        grep -q 0.16.0 mmc-pack.json
        grep -q 1.21.1 mmc-pack.json
        game=minecraft
        if [[ -d .minecraft ]]; then game=.minecraft; fi
        test "$(cat "$game/config/$key")" = "$tag"
        test "$(cat "$game/config/alternate")" = other
        test ! -e "$game/config/.env"
        test -z "$(find "$game" -iname '*.jar' -print -quit)"
        test "$(plutil -extract 0.projectID raw curseforge-files.json)" = 42
        test "$(plutil -extract 0.fileID raw curseforge-files.json)" = 123
        test "$(plutil -extract 0.required raw curseforge-files.json)" = true
    """, "Overrides, stored references or component versions missing after restart")


def offline(ui, app):
    with sample(ui, app) as (ax, base, key):
        local_cf(ui, app, ax, base, key, invalid=True)


def select_files(ui, ax, dialog):
    preview = action(dialog, "export-preview", "Choose individual files…")
    with held_fixture_backend(ui):
        preview.click()
        dialog.get_by_id("export-instance-status", name="Reading selected folders…").wait_until_visible()
        for name in ("export-preview", "export-instance-confirm", "format-curseforge"):
            dialog.get_by_id(name).expect_disabled()
    print("QA file preview busy state verified",flush=True)
    tree = dialog.get_by_id("export-file-tree", name="Individual files").wait_until_visible()
    if tree.inspect()[:2] != ["AXGroup", "id"]:
        raise AssertionError("Missing file tree group")
    def count(n):
        dialog.get_by_id("export-file-selection-count", name=f"{n} of 2 files selected").wait_until_visible()
    count(2)
    folder = action(dialog, "export-file-0", "config", "AXCheckBox")
    checked(folder, True)
    folder.click()
    count(0)
    checked(folder, False)
    folder.click()
    count(2)
    action(dialog, "export-folder-0", "Expand config").click()
    leaf = action(dialog, "export-file-1", "alternate", "AXCheckBox")
    checked(leaf, True)
    leaf.click()
    checked(leaf, False)
    count(1)
    # Mixed maps to a truthy AXValue on macOS. Verify the actual child states.
    dialog.get_by_id("export-file-2").expect_checked()
    action(dialog, "export-folder-0", "Collapse config").click()
    leaf.expect_absent()
    action(dialog, "export-folder-0", "Expand config").click()
    checked(leaf, False)
    count(1)


def platform(ui, app, *, mode):
    with sample(ui, app) as (ax, base, key):
        local_cf(ui, app, ax, base, key)
        cf = mode in ("curseforge", "metadata")
        fmt = "curseforge" if cf else "instance" if mode == "instance" else "modrinth"
        ext = "mrpack" if fmt == "modrinth" else "zip"
        base += f'out="$HOME/$key.{ext}"\n'
        check(ui, base + '[[ ! -e "$out" && ! -L "$out" ]]', "Destination occupied")
        action(ax, "sidebar-export-instance", "Export Instance…").click()
        ax.get_by_id("export-instance-dialog", name="Export Instance: " + key).wait_until_visible()
        dialog = ax.within("export-instance-dialog")
        dialog.get_by_id("export-format",name="Export format").wait_until_visible()
        print("QA checking format radio controls",flush=True)
        radios = {f:action(dialog, "format-"+f, title, "AXRadioButton")
                  for f,title in (("instance","Instance ZIP"), ("modrinth","Modrinth"), ("curseforge","CurseForge"))}
        checked(radios["instance"], True)
        radios[fmt].click()
        for name, radio in radios.items():
            checked(radio, name == fmt)
        if fmt != "instance":
            version = field(dialog, "export-version", "Pack version")
            version.run("value", value="1.0.0")
            version.fill("1.2.3")
        if cf:
            field(dialog,"export-author","Pack author").fill("Wool QA")
            refs = action(dialog,"export-references","Include original IDs from curseforge-files.json","AXCheckBox")
            checked(refs, False)
            if mode == "curseforge":
                refs.click()
                checked(refs, True)
        else:
            dialog.get_by_id("export-references").expect_absent()
            dialog.get_by_id("export-author").expect_absent()
        print("QA pack fields verified",flush=True)
        save = action(dialog,"export-instance-confirm","Save .mrpack…" if fmt == "modrinth" else "Save ZIP…")
        if mode in ("instance", "overrides"):
            select_files(ui, ax, dialog)
            action(dialog,"export-preview","Reset file selection").click()
            dialog.get_by_id("export-file-tree").expect_absent()
            dialog.get_by_id("export-instance-config").expect_checked()
            select_files(ui, ax, dialog)
        save.click()
        ax.get_by_role("AXButton",name="Cancel").click()
        save.wait_until_actionable()
        check(ui,base+'test ! -e "$out"', "Canceled archive save wrote a file")
        if mode == "instance":
            move = base + """
                game="$key/minecraft"
                if [[ -d "$key/.minecraft" ]]; then game="$key/.minecraft"; fi
            """
            check(ui, move + 'mv "$game/config/$key" "$dir/held"','Could not pause selected file')
            try:
                save.click()
                ax.get_by_role("AXButton",name="Save").click()
                dialog.get_by_id("export-instance-error",name="Some selected files are no longer available. Refresh the file list and try again.").wait_until_visible()
                check(ui,base+'test ! -e "$out"', "Stale selection created an archive")
            finally:
                check(ui,move+'mv "$dir/held" "$game/config/$key"', "Could not restore selected synthetic file")
        save.click()
        print("QA saving archive",flush=True)
        with held_fixture_backend(ui):
            ax.get_by_role("AXButton",name="Save").click()
            dialog.get_by_id("export-instance-status",name="Exporting instance…").wait_until_visible()
            save.expect_disabled()
            for item in radios.values():
                item.expect_disabled()
            if fmt != "instance":
                dialog.get_by_id("export-version").expect_disabled()
            if cf:
                dialog.get_by_id("export-author").expect_disabled()
                refs.expect_disabled()
            if mode in ("overrides", "instance"):
                dialog.get_by_id("export-file-1").expect_disabled()
        ax.get_by_id("library-status",name="Instance exported.").wait_until_visible(40)
        ax.get_by_id("export-instance-dialog").expect_absent()
        prefix = "minecraft" if fmt == "instance" else "overrides"
        check(ui,base+f'prefix={prefix}\n'+r"""
            [[ -s "$out" && ! -L "$out" ]]
            test "$(unzip -p "$out" "$prefix/config/$key")" = "$tag"
            mv -n "$out" "$dir/exported"
            test ! -e "$out"
            cd "$dir"
            unzip -tq exported >/dev/null
            unzip -Z1 exported > listing
            if grep -Eq '(^|/)(\.env|curseforge-files.json)$' listing; then exit 71; fi
        """ + ('! grep -Fxq "$prefix/config/alternate" listing || exit 72\n' if mode in ("instance","overrides")
               else 'test "$(unzip -p exported "$prefix/config/alternate")" = other\n')
            + (r"""
            unzip -p exported manifest.json > info.json
            test "$(plutil -extract version raw info.json)" = 1.2.3
            test "$(plutil -extract author raw info.json)" = 'Wool QA'
            test "$(plutil -extract name raw info.json)" = "$key"
            test "$(plutil -extract minecraft.modLoaders.0.id raw info.json)" = fabric-0.16.0
            """ + (r"""
            test "$(plutil -extract files.0.projectID raw info.json)" = 42
            test "$(plutil -extract files.0.fileID raw info.json)" = 123
            test "$(plutil -extract files.0.required raw info.json)" = true
            """ if mode == "curseforge" else 'test "$(plutil -extract files raw info.json)" = 0\n') if cf else r"""
            unzip -p exported modrinth.index.json > info.json
            test "$(plutil -extract versionId raw info.json)" = 1.2.3
            test "$(plutil -extract name raw info.json)" = "$key"
            test "$(plutil -extract dependencies.minecraft raw info.json)" = 1.21.1
            test "$(plutil -extract dependencies.fabric-loader raw info.json)" = 0.16.0
            test "$(plutil -extract files raw info.json)" = 0
            """ if fmt == "modrinth" else 'unzip -p exported mmc-pack.json | grep -q net.fabricmc.fabric-loader\n'),
            "Exported archive metadata, references or selection mismatch")


def synthetic_mrpack(ui, base, files, *, bundled=False):
    manifest = {
        "formatVersion": 1, "game": "minecraft", "versionId": "wool1",
        "name": "Wool Local", "files": files, "dependencies": {"minecraft": "1.21.1"},
    }
    index = shlex.quote(json.dumps(manifest, separators=(",", ":")))
    check(ui, base + f"index={index}\n" + r"""
        mkdir -p "$dir/overrides/config"
        cp "$src/config/$key" "$dir/overrides/config/$key"
        cd "$dir"
        printf '%s' "$index" > modrinth.index.json
    """ + (r"""
        mkdir -p overrides/mods
        printf '%s' 'synthetic bundled mod' > overrides/mods/fixture.jar
    """ if bundled else "") + 'zip -qr "$key.mrpack" modrinth.index.json overrides\n',
          "Could not create synthetic Modrinth archive")


def bundled(ui, app):
    with sample(ui, app) as (ax, base, key):
        synthetic_mrpack(ui, base, [{
            "path": "mods/fallback.jar", "fileSize": 290, "hashes": {"sha512": FALLBACK_HASH},
            "downloads": [
                "https://cdn.modrinth.com/data/BYfVnHa7/versions/12lXTVh0/missing-qa-file.jar",
                FALLBACK,
            ],
        }], bundled=True)
        for accept in (False, True):
            print(f"QA selecting synthetic trust archive, approval={accept}", flush=True)
            dialog = import_file(ui, ax, f"/tmp/{key}/{key}.mrpack", wait_for_picker=True)
            print("QA archive submitted, waiting for review", flush=True)
            ax.get_by_id("pack-prompt", name=TRUST_TITLE).wait_until_visible(40)
            print("QA trust dialog is accessible", flush=True)
            if not accept:
                ax.get_by_id("pack-prompt-trust", name=TRUST_LABEL).expect_disabled()
                print("QA trust checkbox starts disabled", flush=True)
            review = prompt(ax, TRUST_TITLE)
            review_rows(review, "mods/fixture.jar", "mods/fallback.jar")
            print("QA both reviewed file rows are accessible", flush=True)
            unchanged(ui, base)
            if accept:
                check(ui, base + r"""
                    cd "$dir"
                    mv "$key.mrpack" confirmed.mrpack
                    printf 'replacement bytes' > overrides/mods/fixture.jar
                    zip -qr "$key.mrpack" modrinth.index.json overrides
                """, "Could not change the synthetic archive during consent")
                approve(review)
            else:
                action(review, "pack-prompt-cancel", "Cancel").click()
                ax.get_by_id("pack-prompt").expect_absent()
                dialog.get_by_id("import-instance", name="Choose File…").wait_until_actionable()
                action(dialog, "close-dialog", "Cancel").click()
                ax.get_by_id("creation-dialog").expect_absent()
                unchanged(ui, base)
        persisted(ui, app, ax, base, key, mrpack=True)
        check(ui, base + f'hash={FALLBACK_HASH}\n' + r"""
            cd "$key"
            game=minecraft
            if test -d .minecraft; then game=.minecraft; fi
            test "$(cat "$game/mods/fixture.jar")" = 'synthetic bundled mod'
            test "$(shasum -a 512 "$game/mods/fallback.jar" | cut -d' ' -f1)" = "$hash"
        """, "Reviewed bundled bytes or approved external fallback differed after restart")


def recover_optional_fixture(ui):
    count = guest(ui, "", r"""
        set -eu
        cd "$HOME/SheepQA/sheep/instances"
        test -f ../../.guest-only
        removed=0
        for dir in /tmp/wool*; do
            key=${dir##*/}
            [[ "$key" =~ ^wool[0-9a-f]{12}$ && -d "$dir" && ! -L "$dir" ]] || continue
            manifest="$dir/modrinth.index.json"
            [[ -f "$manifest" && ! -L "$manifest" ]] || continue
            [[ "$(plutil -extract files.0.path raw "$manifest" 2>/dev/null)" == mods/enable.jar &&
               "$(plutil -extract files.1.path raw "$manifest" 2>/dev/null)" == mods/disable.jar ]] || continue
            tags=("$dir"/copy-check-*)
            [[ "${#tags[@]}" == 1 && -f "${tags[0]}" && ! -L "${tags[0]}" ]] || exit 81
            tag=${tags[0]##*/}
            [[ "$tag" =~ ^copy-check-[0-9a-f]{32}$ && -d "$dir/overrides" && ! -L "$dir/overrides" &&
               -d "$dir/overrides/config" && ! -L "$dir/overrides/config" ]] || exit 82
            source="$dir/overrides/config/$key"
            [[ -f "$source" && ! -L "$source" && "$(cat "$source")" == "$tag" ]] || exit 83
            if pgrep -x SheepLauncher >/dev/null || pgrep -x sheep-backend >/dev/null; then exit 84; fi
            if [[ -e "$key" || -L "$key" ]]; then
                [[ -d "$key" && ! -L "$key" && -f "$key/instance.cfg" && ! -L "$key/instance.cfg" ]] || exit 85
                grep -Fxq "name=$key" "$key/instance.cfg" || exit 86
                game="$key/minecraft"
                if [[ ! -d "$game" ]]; then game="$key/.minecraft"; fi
                [[ -d "$game" && ! -L "$game" && -d "$game/config" && ! -L "$game/config" &&
                   -f "$game/config/$key" && ! -L "$game/config/$key" ]] || exit 87
                cmp -s "$source" "$game/config/$key" || exit 88
                if /usr/sbin/lsof -t +D "$key" >/dev/null 2>&1; then exit 89; fi
                rm -rf -- "$key"
            fi
            rm -rf -- "$dir"
            removed=$((removed + 1))
        done
        printf '%s' "$removed"
    """, "Could not verify and clean a prior optional Modrinth QA fixture")
    print(f"QA prior optional fixture cleanup count {count}", flush=True)


def optional(ui, app):
    recover_optional_fixture(ui)
    files = [{
        "path": f"mods/{name}.jar",
        "hashes": {"sha512": digest},
        "env": {"client": client, "server": "required"},
        "downloads": [url],
        "fileSize": size,
    } for (name, client, (url, digest, size)) in (
        ("enable", "optional", FERRITECORE),
        ("disable", "optional", THREADTWEAK),
        ("unsupported", "unsupported", FERRITECORE),
    )]
    with sample(ui, app) as (ax, base, key):
        synthetic_mrpack(ui, base, files, bundled=True)

        for decision in ("cancel-selection", "cancel-review", "approve"):
            print(f"QA Modrinth optional fixture decision {decision}", flush=True)
            creation = import_file(ui, ax, f"/tmp/{key}/{key}.mrpack", wait_for_picker=True)
            selection = prompt(ax, MR_TITLE)
            enabled = row(selection, 0, "mods/enable.jar")
            disabled = row(selection, 1, "mods/disable.jar")
            selection.get_by_id("pack-prompt-item-2").expect_absent()
            for item in (enabled, disabled):
                checked(item, False)
            action(selection, "pack-prompt-all", "Select All").click()
            for item in (enabled, disabled):
                checked(item, True)
            action(selection, "pack-prompt-none", "Deselect All").click()
            for item in (enabled, disabled):
                item.wait_until_actionable()
                checked(item, False)
            enabled.click()
            checked(enabled, True)
            checked(disabled, False)
            if decision != "cancel-selection":
                action(selection, "pack-prompt-accept", "OK").click()
                review = prompt(ax, TRUST_TITLE)
                review_rows(review, "mods/fixture.jar")
                unchanged(ui, base)
                if decision == "approve":
                    approve(review)
                    break
                selection = review
            action(selection, "pack-prompt-cancel", "Cancel").click()
            ax.get_by_id("pack-prompt").expect_absent()
            creation.get_by_id("import-instance", name="Choose File…").wait_until_actionable()
            action(creation, "close-dialog", "Cancel").click()
            ax.get_by_id("creation-dialog").expect_absent()
            unchanged(ui, base)
        persisted(ui, app, ax, base, key, mrpack=True)
        check(ui, base + r"""
            cd "$key"
            game=minecraft
            if test -d .minecraft; then game=.minecraft; fi
            test "$(cat "$game/mods/fixture.jar")" = 'synthetic bundled mod'
            for case in enable disable; do
                i=0
                suffix=
                if test "$case" = disable; then i=1; suffix=.disabled; fi
                hash=$(plutil -extract "files.$i.hashes.sha512" raw mrpack/modrinth.index.json)
                test "$(shasum -a 512 "$game/mods/$case.jar$suffix" | cut -d' ' -f1)" = "$hash"
            done
            for file in enable.jar.disabled disable.jar unsupported.jar unsupported.jar.disabled; do
                test ! -e "$game/mods/$file"
            done
        """, "Selected, disabled or client-unsupported files differed after restart")


def enter_url(ax, key):
    dialog = open_import(ax)
    address = field(dialog, "import-url-address", "Archive URL")
    submit = dialog.get_by_id("confirm-dialog", name="Import Instance").wait_until_visible()
    submit.expect_disabled()
    field(dialog, "import-url-name", "Instance name").fill(key)
    submit.expect_disabled()
    cancel = action(dialog, "close-dialog", "Cancel")
    return dialog,address,submit,cancel


def set_url(address, value):
    # AXValue is intentionally empty for URLs. Do not use Locator.fill's plaintext echo.
    address.run("fill",value=value)
    address.run("value",value="")


def direct(ui, app):
    import subprocess
    with catalog_sample(ui,app,"modrinth") as (ax,base,key):
        base += 'find . -mindepth 1 -maxdepth 1 -type d ! -name .tmp | sort > "$dir/current"\n'
        check(ui,base+'cp "$dir/current" "$dir/before"', "Failed to record synthetic library state")
        def unchanged_after():
            check(ui,base+'cmp -s "$dir/before" "$dir/current" && test ! -e "$key"',
                  "Canceled or rejected remote archive modified the library")
        dialog,address,submit,cancel = enter_url(ax,key)
        cancel.click()
        ax.get_by_id("creation-dialog").expect_absent()
        unchanged_after()
        for url, error in [
            ("http://example.invalid/pack.zip", "Use a direct HTTPS download link without credentials. Import CurseForge files from disk."),
            ("https://cdn.modrinth.com/data/BYfVnHa7/versions/12lXTVh0/missing-qa-file.zip",
             "Download failed. Use a direct HTTPS link without redirects (up to 2 GiB).")
        ]:
            dialog,address,submit,cancel = enter_url(ax,key)
            set_url(address,url)
            action(dialog, "confirm-dialog", "Import Instance").click()
            dialog.get_by_id("creation-error", name=error).wait_until_visible(40)
            submit.wait_until_actionable()
            cancel.click()
            ax.get_by_id("creation-dialog").expect_absent()
            unchanged_after()
        # Hold only a new guest loopback socket open. No TLS handshake or data.
        print("QA checking active URL cancellation",flush=True)
        server = subprocess.Popen([*ui.remote,base+r"""
            cd "$dir"
            exec /usr/bin/perl -MIO::Socket::INET -e '
                $|=1; alarm 45;
                my $s=IO::Socket::INET->new(LocalAddr=>"127.0.0.1",LocalPort=>0,Listen=>1) or die;
                open my $p,">","port" or die; print $p $s->sockport,"\n"; close $p;
                my $c=$s->accept or die;
                my $buf; while(sysread($c,$buf,4096)) {}
                print "closed\n";
            '
        """],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True)
        try:
            port=ui.shell('set -eu; cd /tmp/'+key+'; for i in {1..30}; do if test -s port; then cat port; exit 0; fi; sleep .1; done')
            if not port.isdecimal():
                raise RuntimeError("Synthetic loopback listener unavailable")
            dialog,address,submit,cancel = enter_url(ax,key)
            set_url(address,f"https://127.0.0.1:{port}/held.zip")
            submit.click()
            dialog.get_by_id("creation-working", name="Downloading archive…").wait_until_visible()
            submit.expect_disabled()
            address.expect_absent()
            cancel.click()
            ax.get_by_id("creation-dialog").expect_absent()
            if server.wait(timeout=12) or server.stdout.readline().strip() != "closed":
                raise AssertionError("Canceled request did not close the pending socket")
            unchanged_after()
        finally:
            if server.poll() is None:
                server.terminate()
                server.wait(timeout=5)
        dialog,address,submit,cancel = enter_url(ax,key)
        print("QA checking public pack download",flush=True)
        set_url(address,URL)
        verify_download(ui, app, ax, base, key, dialog, submit, cancel)


def verify_download(ui, app, ax, base, key, dialog, submit, cancel):
    with held_fixture_backend(ui):
        submit.click()
        dialog.get_by_id("creation-working", name="Importing instance…").wait_until_visible(60)
        submit.expect_disabled()
        cancel.expect_disabled()
    wait_done(ui, ax, "instance/"+key, "creation-error", "QA direct import", 450, optional_provider="modrinth")
    ax.get_by_id("library-status",name="Instance imported.").wait_until_visible(10)
    ax.get_by_id("creation-dialog").expect_absent()
    ax.get_by_id("instance/"+key,name=key).wait_until_visible(30)
    ui.stop(app,menu=False)
    ui.launch(app)
    ax.get_by_id("instance/"+key,name=key).click(45)
    ax.get_by_id("instance-sidebar",name="Selected instance: "+key).wait_until_visible()
    check(ui,base+r"""
        cd "$key"
        grep -Fxq "name=$key" instance.cfg
        grep -q 1.21.1 mmc-pack.json
        grep -q 0.17.3 mmc-pack.json
        test -s mrpack/modrinth.index.json
        game=minecraft
        if [[ -d .minecraft ]]; then game=.minecraft; fi
        test "$(shasum "$game/mods/AsyncParticles-3.3.11+1.21.1.jar" | cut -d' ' -f1)" = 52d8dbe80cf49400d8bf4571e7f70dfe21f91273
    """, "Downloaded pack, exact loader, mod digest or name missing after restart")


def backend_denials(ui,base):
    """Probe the same installed backend using only a new fixture folder and socket."""
    check(ui,base+r"""
        cd "$dir"
        umask 077
        mkdir -p restricted/overrides/mods
        cd restricted
        printf 'synthetic' > overrides/mods/fixture.jar
        printf '%s' '{"formatVersion":1,"game":"minecraft","versionId":"wool1","name":"Wool Local","files":[],"dependencies":{"minecraft":"1.21.1"}}' > modrinth.index.json
        zip -qr local.mrpack modrinth.index.json overrides
        sed -i '' 's@"files":\[\]@"files":[{"path":"mods/example.jar","hashes":{"sha512":"'$(printf '%0128d' 0)'"},"downloads":["https://example.invalid/fixture.jar"]}]@' modrinth.index.json
        zip -qr outside.mrpack modrinth.index.json overrides
        sed -i '' 's@"downloads":\[@"downloads":["https://cdn.modrinth.com/fixture.jar",@' modrinth.index.json
        zip -qr fallback.mrpack modrinth.index.json overrides
        runtime="$HOME/SheepQA/runtime"
        exe="$runtime/SheepLauncher.app/Contents/MacOS/sheep-backend"
        export SHEEP_DATA_DIR="$PWD/data"
        export DYLD_FRAMEWORK_PATH="$runtime/lib" DYLD_LIBRARY_PATH="$runtime/lib" QT_PLUGIN_PATH="$runtime/plugins" QT_QPA_PLATFORM_PLUGIN_PATH="$runtime/plugins/platforms"
        "$exe" --socket "$PWD/rpc" --data "$PWD/data" >/dev/null 2>&1 &
        pid=$!
        trap 'kill "$pid" 2>/dev/null || :; wait "$pid" 2>/dev/null || :' EXIT
        /usr/bin/perl -MIO::Socket::UNIX -MJSON::PP - "$file" "$PWD" <<'PERL'
use strict;
alarm 12;
my ($file,$root)=@ARGV;
for(1..100) {last if -S "$root/rpc"; select undef,undef,undef,.05}
my $client=IO::Socket::UNIX->new(Peer=>"$root/rpc") or exit 41;
$client->autoflush(1);
my $step = 41;
sub rpc {
    $step++;
    my ($method,$params,$denial)=@_;
    print $client encode_json({jsonrpc=>"2.0",id=>1,method=>$method,params=>$params}),"\n";
    while(my $line=<$client>) {
        my $reply=decode_json($line);
        next unless ($reply->{id} // 0)==1;
        if(defined $denial) {
            exit $step unless index($reply->{error}->{message},$denial)>=0;
            return;
        }
        exit $step unless exists $reply->{result};
        return $reply->{result};
    }
    die;
}
rpc("hello",{version=>1});
my $local="$root/local.mrpack";
rpc("instances.import",{name=>"Synthetic",path=>$file,remote=>JSON::PP::true},"only be imported from local archive files");
rpc("instances.import",{name=>"Synthetic",path=>$local,remote=>JSON::PP::true},"bundled mods or downloads");
rpc("instances.import",{name=>"Synthetic",path=>$local,remote=>JSON::PP::true,allowBundledMods=>JSON::PP::true},"locally selected archive");
rpc("instances.import",{name=>"Synthetic",path=>"$root/outside.mrpack"},"downloads outside Modrinth");
rpc("instances.import",{name=>"Synthetic",path=>"$root/outside.mrpack",allowBundledMods=>JSON::PP::true},"downloads outside Modrinth");
rpc("instances.import",{name=>"Synthetic",path=>"$root/fallback.mrpack",allowBundledMods=>JSON::PP::true},"downloads outside Modrinth");
die if keys %{rpc("packs.prompt",{})};
die if scalar @{rpc("instances.list",{})->{instances}};
PERL
    ""","Guest backend remote restrictions or dependency review failed")
    print("Verified guest backend denials and empty isolated library",flush=True)
