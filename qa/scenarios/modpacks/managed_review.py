# SPDX-License-Identifier: GPL-3.0-only
"""Review bundled files before replacing a tagged local managed pack."""
from .archives import action, check, import_file, native, persisted, sample
from .pack_prompts import TRUST_TITLE, approve, prompt, review_rows


def exercise(ui, app, *, skip_confirmation=False):
    with sample(ui, app) as (ax, base, key):
        check(ui, base + r"""
            mkdir -p "$dir/overrides/config"
            cp "$src/config/$key" "$dir/overrides/config/$key"
            cd "$dir"
            printf '%s' '{"formatVersion":1,"game":"minecraft","versionId":"wool1","name":"Wool Local","files":[],"dependencies":{"minecraft":"1.21.1"}}' > modrinth.index.json
            zip -qr "$key.mrpack" modrinth.index.json overrides
            sed -i '' 's/wool1/wool2/' modrinth.index.json
            mkdir -p overrides/mods
            printf %s "$tag" > overrides/mods/updated.jar
            zip -qr update.mrpack modrinth.index.json overrides
        """, "Could not prepare synthetic managed packs")
        import_file(ui, ax, f"/tmp/{key}/{key}.mrpack", wait_for_picker=True)
        persisted(ui, app, ax, base, key, mrpack=True)
        installed = base + r"""
            cd "$key"
            game=minecraft
            if test -d .minecraft; then game=.minecraft; fi
        """
        check(ui, installed + r"""
            mkdir -p "$game/saves/Fixture"
            printf %s "$tag" > "$game/saves/Fixture/marker"
        """, "Could not tag the disposable world")
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Version", name="Version").click()
        choose = ax.get_by_id("managed-pack-import", name="Use Local File…")
        native_choose = ax.get_by_role("AXButton", name="Open")
        for accept in (False, True):
            choose.wait_until_actionable(30).click()
            native(ui, f"/tmp/{key}/update.mrpack", chooser=native_choose)
            ax.get_by_role("AXButton", name="Update This Instance").click()
            if not skip_confirmation:
                ax.get_by_role("AXButton", name="Update Modpack").click()
            dialog = prompt(ax, TRUST_TITLE)
            review_rows(dialog, "mods/updated.jar")
            if accept:
                approve(dialog)
            else:
                action(dialog, "pack-prompt-cancel", "Cancel").click()
                choose.wait_until_actionable(30)
                check(ui, installed + r"""
                    grep -q '"versionId":"wool1"' mrpack/modrinth.index.json
                    test ! -e "$game/mods/updated.jar"
                    test "$(cat "$game/saves/Fixture/marker")" = "$tag"
                """, "Declined managed update modified the original")
        ax.get_by_id("managed-pack-name", name="Wool Local · Modrinth · wool2").wait_until_visible(60)
        ui.stop(app, menu=False)
        ui.launch(app)
        ax.get_by_id("instance/" + key).wait_until_visible(45)
        check(ui, installed + r"""
            grep -q '"versionId":"wool2"' mrpack/modrinth.index.json
            test "$(cat "$game/mods/updated.jar")" = "$tag"
            test "$(cat "$game/saves/Fixture/marker")" = "$tag"
        """, "Approved managed pack or preserved world did not survive restart")
