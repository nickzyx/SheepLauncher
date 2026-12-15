# SPDX-License-Identifier: GPL-3.0-only
"""Read a tagged resource pack's archive metadata without changing the file."""

from ..instance_management.copy import fixture
from .reset_metadata_resource_packs import open_resource_packs, row
from .world_refresh import guest_check, set_filter


def exercise(ui, app):
    with fixture(ui, app, "resource_details") as root:
        base = root + 'test -f "WoolSource/$tag" && cd WoolSource/.minecraft\n'
        guest_check(ui, base + r'''
            mkdir details-fixture texturepacks datapacks
            printf '%s' '{"schemaVersion":1,"id":"wooltest","name":"Wool Details","version":"2.4.1","description":"Synthetic mod","authors":["Willow","Juniper"],"license":"MIT"}' > details-fixture/fabric.mod.json
            (cd details-fixture && /usr/bin/zip -q Atlas.jar fabric.mod.json)
            cp details-fixture/Atlas.jar mods/Atlas.jar.disabled
            mkdir texturepacks/Meadow
            printf '%s' 'Synthetic legacy texture' > texturepacks/Meadow/pack.txt
            mkdir datapacks/Maple
            printf '%s' '{"pack":{"pack_format":16,"description":{"text":"Bold ","bold":true,"extra":[{"text":"Willow","italic":true,"extra":[{"text":" tree","underlined":true}]}]}}}' > datapacks/Maple/pack.mcmeta
            printf '%s' '{"pack":{"pack_format":15,"description":"Synthetic Willow description"}}' > details-fixture/pack.mcmeta
            (cd details-fixture && /usr/bin/zip -q Willow.zip pack.mcmeta)
            cp details-fixture/Willow.zip resourcepacks/
            printf 'unparsed' > resourcepacks/Yarrow.zip
            mkdir resourcepacks/ZLink
            ln -s ../../details-fixture/pack.mcmeta resourcepacks/ZLink/pack.mcmeta
            mkdir resourcepacks/.index
            cp details-fixture/Willow.zip resourcepacks/Zephyr.zip.disabled
            cat > resourcepacks/.index/Zephyr.pw.toml <<'EOF'
name = "Zephyr Tracked"
filename = "Zephyr.zip"
x-prismlauncher-version-number = "8.0"

[download]
mode = "url"
url = "https://example.invalid/Zephyr.zip"
hash-format = "sha512"
hash = "synthetic"

[update.modrinth]
mod-id = "test-zea"
version = "test-version"
EOF
            /usr/bin/perl -pi -e 's/8\.0/"v" x 300/e' resourcepacks/.index/Zephyr.pw.toml
            cp resourcepacks/.index/Zephyr.pw.toml details-fixture/sidecar
            (cd details-fixture && /usr/bin/perl -e 'print qq|{"pack":{"pack_format":18,"description":"|, "x" x 900000, qq|"}}|' > pack.mcmeta.big &&
                mkdir big && cp pack.mcmeta.big big/pack.mcmeta && cd big && /usr/bin/zip -q large.zip pack.mcmeta)
            for n in $(seq 10 29); do cp details-fixture/big/large.zip "resourcepacks/Zulu$n.zip"; done
        ''', "Could not create the tagged resource packs")
        ax = open_resource_packs(ui, app)
        print("Details QA opened", flush=True)
        details = ax.get_by_id("installed-resource-details", name="Resource details")
        willow = row(ax, 0, "Willow.zip")
        yarrow = row(ax, 1, "Yarrow.zip")
        description = ax.get_by_id("installed-resource-details-description",
                                   name="Synthetic Willow description")
        pack_format = ax.get_by_id("installed-resource-details-pack-format", name="Pack format 15")
        details.expect_absent()
        willow.click()
        willow.expect_selected()
        details.wait_until_visible()
        ax.get_by_id("installed-resource-details-name", name="Willow.zip").wait_until_visible()
        description.wait_until_visible()
        pack_format.wait_until_visible()
        if not {"AXGroup", "id"}.issubset(details.inspect()) or "AXPress" in description.inspect():
            raise AssertionError("Details must be accessible, read-only content")
        ax.get_by_id("installed-resource-details-filename", name="Willow.zip").wait_until_visible()
        print("Details QA pack", flush=True)
        yarrow.click()
        yarrow.expect_selected()
        ax.get_by_id("installed-resource-details-name", name="Yarrow.zip").wait_until_visible()
        description.expect_absent()
        pack_format.expect_absent()
        field = ax.get_by_id("instance-content-filter")
        set_filter(ui, field, "", "willow")
        details.expect_absent()
        set_filter(ui, field, "willow", "")
        print("Details QA malformed and filtering", flush=True)
        def selected(label, prefix, index=0):
            option = ax.get_by_id(f"{prefix}-row/{index}", name=label)
            print("Details QA selecting " + label, flush=True)
            option.click()
            option.expect_selected()
            details.wait_until_visible()

        def value(key, label):
            print("Details QA field " + key, flush=True)
            ax.get_by_id("installed-resource-details-" + key, name=label).wait_until_visible()
        selected("Zephyr Tracked", "resource-pack", 2)
        value("provider", "Modrinth")
        value("version", "Version " + "v" * 255 + "…")
        value("filename", "Zephyr.zip.disabled")
        print("Details QA sidecar", flush=True)
        selected("ZLink", "resource-pack", 3)
        ax.get_by_id("installed-resource-details-description").expect_absent()
        selected("Zulu10.zip", "resource-pack", 4)
        value("description", "x" * 2047 + "…")
        value("pack-format", "Pack format 18")
        print("Details QA bounded aggregate and link", flush=True)
        ax.get_by_id("editor-nav-Mods").click()
        selected("Wool Details", "mod", 0)
        value("version", "Version 2.4.1")
        value("authors", "By Willow, Juniper")
        value("license", "License MIT")
        value("description", "Synthetic mod")
        value("filename", "Atlas.jar.disabled")
        print("Details QA disabled mod", flush=True)
        ax.get_by_id("editor-nav-Texture Packs").click()
        selected("Meadow", "texture-pack", 0)
        value("description", "Synthetic legacy texture")
        ax.get_by_id("editor-nav-Data Packs").click()
        selected("Maple", "data-pack", 0)
        value("description", "Bold Willow tree")
        value("pack-format", "Pack format 16")
        print("Details QA folder texture and styled data", flush=True)
        ax.get_by_id("editor-nav-Resource Packs").click()
        willow.wait_until_visible()
        guest_check(ui, base + r'''
            cmp -s mods/Atlas.jar.disabled details-fixture/Atlas.jar
            cmp -s details-fixture/sidecar resourcepacks/.index/Zephyr.pw.toml
            test -L resourcepacks/ZLink/pack.mcmeta
            for n in $(seq 10 29); do cmp -s details-fixture/big/large.zip "resourcepacks/Zulu$n.zip"; done
            cmp -s resourcepacks/Willow.zip details-fixture/Willow.zip
            test "$(cat resourcepacks/Yarrow.zip)" = unparsed
            test "$(cat resourcepacks/check)" = original
        ''', "Reading the details changed installed resource files")
