# SPDX-License-Identifier: GPL-3.0-only
import shlex
from ax import AXError

from .online_resource_common import (
    GAME, LEGACY, catalog, content_fixture, exact_file, open_section, public_json,
)
from .resource_count import press
from .world_refresh import guest_check, set_filter


TYPES = {
    "mods": ("Mods", "mods", "sodium", GAME, "fabric"),
    "resource_packs": ("Resource Packs", "resourcepacks", "faithful-32x", GAME, None),
    "shader_packs": ("Shader Packs", "shaderpacks", "complementary-reimagined", GAME, None),
    "data_packs": ("Data Packs", "datapacks", "afk-display", "1.21.1", "datapack"),
    "texture_packs": ("Texture Packs", "texturepacks", "prominence-of-minecraft", LEGACY, None),
}


def two_versions(ui, project, game, loader):
    versions = catalog(ui, project, game, loader)
    choices = [row for row in versions if row["sha512"] != versions[0]["sha512"]] if versions else []
    if not choices:
        raise AssertionError("The selected public fixture needs two compatible releases.")
    return versions[0], choices[0]


def seed(ui, base, folder, version, filename):
    path = shlex.quote(f"{folder}/{filename}")
    url = shlex.quote(version["url"])
    config = "printf '\nGlobalDataPacksEnabled=true\n' >> ../instance.cfg\n" if folder == "datapacks" else ""
    guest_check(ui, base + config + f"mkdir -p {shlex.quote(folder)}\n"
                + f"/usr/bin/curl -fSs --max-time 25 {url} -o {path}",
                "Could not seed the older public resource")
    exact_file(ui, base, folder, version, filename=filename)


def start(ax, *, selected=False, channel="release"):
    label = "Check Selected Updates…" if selected else "Check All Updates…"
    button = ax.get_by_id("resource-update-open", name=label)
    button.wait_until_actionable(35)
    traits(button, "AXButton")
    button.click()
    group = ax.get_by_id("resource-update-panel", name="Resource updates")
    group.wait_until_visible()
    if not {"id", "AXGroup"}.issubset(group.inspect()):
        raise AssertionError("Update panel role")
    for key, name in (("configured", "Use Settings"), ("release", "Release Only"), ("beta", "Release and Beta"), ("alpha", "Release, Beta and Alpha")):
        radio = ax.get_by_id("resource-update-channel-" + key, name=name)
        traits(radio, "AXRadioButton")
        if key == "configured":
            radio.expect_checked()
        else:
            radio.click()
            radio.expect_checked()
    option = ax.get_by_id(f"resource-update-channel-{channel}")
    option.click()
    option.expect_checked()
    provider = ax.get_by_id("resource-update-provider-modrinth", name="Check on Modrinth")
    traits(provider, "AXButton")
    provider.click()
    print("Update QA checking", flush=True)


def traits(control, role):
    if not {"id", role, "AXPress"}.issubset(control.inspect()):
        raise AssertionError("Missing update AX role")


def review(ax, *, row=0, checked=True):
    ax.get_by_id("resource-update-status", name="Review resource updates").wait_until_visible(80)
    control = ax.get_by_id(f"resource-update-row-{row}").wait_until_actionable()
    traits(control, "AXCheckBox")
    print("Update QA review", row, flush=True)
    if checked:
        control.expect_checked()
    return control


def apply(ax, count, ui=None):
    button = ax.get_by_id("resource-update-apply", name="Update Checked Files")
    traits(button, "AXButton")
    button.click()
    if ui is not None:
        busy = ax.get_by_id("resource-update-status", name="Applying resource updates…")
        busy.wait_until_visible(3)
        ax.get_by_id("editor-nav-Version").expect_disabled()
        ui.key("meta-w")
        ax.get_by_id("resource-update-panel").wait_until_visible()
        print("Update QA close guard", flush=True)
    ax.get_by_id("resource-update-status", name="No resources were updated." if count == 0 else "Updated 1 resource." if count == 1 else f"Updated {count} resources.").wait_until_visible(120)


def expect_backup(ui, base, old):
    original = shlex.quote(old["sha512"])
    guest_check(ui, base + f'''
        set -- ../.sheep-resource-backups/*
        test "$#" -eq 1 && test -f "$1"
        test "$(/usr/bin/shasum -a 512 -- "$1" | cut -d " " -f1)" = {original}
    ''', "The resource update did not preserve a backup of the original bytes")


def type_update(ui, app, kind):
    print("Update QA seed", kind, flush=True)
    section, folder, project, game, loader = TYPES[kind]
    with content_fixture(ui, app, f"update_{kind}", game=game, fabric=loader == "fabric") as base:
        new, old = two_versions(ui, project, game, loader)
        filename = old["file"] + (".disabled" if kind == "texture_packs" else "")
        seed(ui, base, folder, old, filename)
        tracked = kind in {"shader_packs", "texture_packs"}
        if tracked:
            seed_index(ui, base, folder, old, filename)
        ax = open_section(ui, app, section, browse=False)
        print("Update QA open", flush=True)
        start(ax)
        control = review(ax, checked=kind != "texture_packs")
        title = public_json(ui, "project/" + new["project"])["title"]
        state = "Disabled" if kind == "texture_packs" else "Enabled"
        for file in (filename, f"{title} · {filename}", f"Wool Tracked · {filename}", f"{old['file']} · {filename}"):
            label = f"Update {file}, from {old['title']} to {new['title']}, Release, Modrinth"
            try:
                ax.get_by_id("resource-update-row-0", name=label.replace("&", "")).run("visible", 0)
                break
            except AXError as error:
                if error.reason != "missing":
                    raise
        else:
            raise AssertionError("Missing release row label")
        ax.get_by_id("resource-update-file-0", name=f"{file} · {state}".replace("&", "")).wait_until_visible()
        print("Update QA named", flush=True)
        if kind == "texture_packs":
            ax.get_by_id("resource-update-apply").expect_disabled()
            control.click()
            control.expect_checked()
        apply(ax, 1, ui if kind == "resource_packs" else None)
        ax.get_by_id("resource-update-failures").expect_absent()
        ui.stop(app, menu=False)
        exact_file(ui, base, folder, new, filename=filename)
        expect_index(ui, base, folder, new, filename, tracked)
        expect_backup(ui, base, old)
        if kind == "mods":
            ax = open_section(ui, app, section, browse=False)
            start(ax)
            ax.get_by_id("resource-update-status", name="The checked resources are up to date.").wait_until_visible(60)
            ax.get_by_id("resource-update-close", name="Done").click()
            print("Update QA current", flush=True)
    if kind == "data_packs":
        world_update(ui, app)


def selection_and_review(ui, app):
    if not hasattr(ui, "resource_update_result"):
        try:
            selection(ui, app)
        except Exception as error:
            ui.resource_update_result = error
            raise
        ui.resource_update_result = True
    if ui.resource_update_result is not True:
        raise ui.resource_update_result


def selection(ui, app):
    with content_fixture(ui, app, "resource_updates_all", fabric=True) as base:
        first_new, first_old = two_versions(ui, "sodium", GAME, "fabric")
        _, second_old = two_versions(ui, "modmenu", GAME, "fabric")
        seed(ui, base, "mods", first_old, "A-Canopy.jar")
        seed(ui, base, "mods", second_old, "B-Meadow.jar")
        ax = open_section(ui, app, "Mods", browse=False)
        press(ui, ax.get_by_id("mod-row/0").wait_until_actionable(35), "A-Canopy.jar")
        start(ax, selected=True, channel="beta")
        review(ax)
        ax.get_by_id("resource-update-row-1").expect_absent()
        ax.get_by_id("resource-update-close", name="Cancel").click()
        exact_file(ui, base, "mods", first_old, filename="A-Canopy.jar")
        exact_file(ui, base, "mods", second_old, filename="B-Meadow.jar")
        import time
        ax.get_by_id("mod-row/0").click()
        for text in ("Mod Menu", "B-Meadow.jar"):
            try:
                ax.get_by_id("mod-row/1", name=text).run("visible", 0)
                break
            except AXError as error:
                if error.reason != "missing":
                    raise
        else:
            raise AssertionError("Unrecognized second row")
        print("Update QA second named", text == "Mod Menu", flush=True)
        ax.get_by_id("mod-row/0").expect_selected()
        position = ui.wait(text, exact=True)
        print("Update QA target in list", position[0] > 200, position[1] > 140, flush=True)
        ui.screen.mouseMove(*position)
        time.sleep(.25)
        ui.screen.keyDown("shift")
        try:
            time.sleep(.25)
            ui.screen.mouseDown(1)
            time.sleep(.15)
            ui.screen.mouseUp(1)
            time.sleep(.25)
        finally:
            ui.screen.keyUp("shift")
        print("Update QA visual Shift-click", flush=True)
        for index in range(2):
            ax.get_by_id(f"mod-row/{index}").expect_selected()
            print("Update QA selected", index, flush=True)
        start(ax, selected=True, channel="configured")
        review(ax, row=1)
        ax.get_by_id("resource-update-close", name="Cancel").click()
        set_filter(ui, ax.get_by_id("instance-content-filter"), "", "Canopy")
        start(ax)
        review(ax)
        another = review(ax, row=1)
        ax.get_by_id("resource-update-selection", name="2 of 2 selected").wait_until_visible()
        another.click()
        ax.get_by_id("resource-update-selection", name="1 of 2 selected").wait_until_visible()
        apply(ax, 1)
        ui.stop(app, menu=False)
        exact_file(ui, base, "mods", first_new, filename="A-Canopy.jar")
        exact_file(ui, base, "mods", second_old, filename="B-Meadow.jar")
        expect_backup(ui, base, first_old)


def failure_recovery(ui, app):
    with content_fixture(ui, app, "continue_update_errors", fabric=True) as base:
        new, old = two_versions(ui, "sodium", GAME, "fabric")
        seed(ui, base, "mods", old, "Canopy.jar")
        guest_check(ui, base + "printf 'synthetic unknown\n' > mods/Unknown.jar",
                    "Could not seed the unrecognized resource fixture")
        ax = open_section(ui, app, "Mods", browse=False)
        start(ax, channel="alpha")
        ax.get_by_id("resource-update-failures").wait_until_visible(80)
        ax.get_by_id("resource-update-close", name="Cancel").click()
        exact_file(ui, base, "mods", old, filename="Canopy.jar")
        start(ax)
        proceed = ax.get_by_id("resource-update-continue", name="Continue Without These Files")
        proceed.wait_until_actionable(80)
        traits(proceed, "AXButton")
        proceed.click()
        review(ax)
        apply(ax, 1)
        ui.stop(app, menu=False)
        exact_file(ui, base, "mods", new, filename="Canopy.jar")
        guest_check(ui, base + "test \"$(cat mods/Unknown.jar)\" = 'synthetic unknown'",
                    "The unresolved resource changed after continuing")
        expect_backup(ui, base, old)
    protected(ui, app)


def world_update(ui, app):
    with content_fixture(ui, app, "update_data_packs", game="1.21.1", world=True) as base:
        new, old = two_versions(ui, "afk-display", "1.21.1", "datapack")
        folder = "saves/Canopy/datapacks"
        seed(ui, base, folder, old, "Canopy.zip")
        ax = open_section(ui, app, "Data Packs", world=True, browse=False)
        start(ax)
        review(ax)
        apply(ax, 1)
        ui.stop(app, menu=False)
        exact_file(ui, base, folder, new, filename="Canopy.zip")
        expect_index(ui, base, folder, new, "Canopy.zip")
        expect_backup(ui, base, old)
        guest_check(ui, base + """
            test "$(cat datapacks/probe)" = synthetic-global
            test ! -e datapacks/Canopy.zip
            diff -qr saves/Reserve ../original-saves/Reserve >/dev/null
        """, "World update leaked to a sibling or global packs")
        print("Update QA world", flush=True)


def protected(ui, app):
    with content_fixture(ui, app, "continue_update_errors", fabric=True) as base:
        _, old = two_versions(ui, "sodium", GAME, "fabric")
        seed(ui, base, "mods", old, "Canopy.jar")
        guest_check(ui, base + """
            mkdir -p mods/.index
            cat > mods/.index/sodium.pw.toml <<'EOF'
name = "Canopy"
filename = "Canopy.jar"
x-prismlauncher-lock-update = true
[download]
mode = "url"
url = "https://example.invalid/Canopy.jar"
hash-format = "sha512"
hash = "synthetic"
[update.modrinth]
mod-id = "AANobbMI"
version = "synthetic"
EOF
            cp mods/.index/sodium.pw.toml ../original-index
        """, "Could not seed locked update")
        ax = open_section(ui, app, "Mods", browse=False)
        start(ax)
        ax.get_by_id("resource-update-status", name="No updates found. Skipped 1 locked resource.").wait_until_visible(45)
        print("Update QA locked", flush=True)
        ax.get_by_id("resource-update-close", name="Done").click()
        guest_check(ui, base + """
            mv mods/.index protected-index
            ln -s ../protected-index mods/.index
        """, "Could not seed synthetic linked index")
        start(ax)
        ax.get_by_id("resource-update-failures").wait_until_visible(45)
        ax.get_by_id("resource-update-close", name="Cancel").click()
        guest_check(ui, base + """
            test -L mods/.index
            cmp -s protected-index/sodium.pw.toml ../original-index
            unlink mods/.index
        """, "Linked index changed")
        print("Update QA linked", flush=True)
        start(ax)
        review(ax)
        guest_check(ui, base + "mv mods/Canopy.jar ../held.jar && printf stale > mods/Canopy.jar", "Could not stage stale update")
        apply(ax, 0)
        ax.get_by_id("resource-update-retry").wait_until_visible()
        ax.get_by_id("resource-update-failures").wait_until_visible()
        ui.stop(app, menu=False)
        guest_check(ui, base + """
            test "$(cat mods/Canopy.jar)" = stale
            test ! -e ../.sheep-resource-backups
            cmp -s protected-index/sodium.pw.toml ../original-index
        """, "Stale update was published")
        exact_file(ui, base, "..", old, filename="held.jar")
        print("Update QA stale", flush=True)


def seed_index(ui, base, folder, version, filename):
    import json
    prefix = folder if folder == "shaderpacks" else folder + "/.index"
    data = f"""name = "Wool Tracked"
filename = {json.dumps(filename)}
x-prismlauncher-lock-update = false
[download]
mode = "url"
url = "https://example.invalid/Wool.zip"
hash-format = "sha512"
hash = "{version['sha512']}"
[update.modrinth]
mod-id = {json.dumps(version["project"])}
version = {json.dumps(version["id"])}
"""
    guest_check(ui, base + f"mkdir -p {prefix}\nprintf '%s' {shlex.quote(data)} > {prefix}/wool.pw.toml",
                "Could not seed existing index")


def expect_index(ui, base, folder, version, filename, tracked=False):
    prefix = folder if folder == "shaderpacks" else folder + "/.index"
    pattern = "wool.pw.toml" if tracked else "*.pw.toml"
    guest_check(ui, base + f"""
        set -- {prefix}/{pattern}
        test "$#" -eq 1 && test -f "$1" && test ! -L "$1"
        grep -F -- {shlex.quote(version["project"])} "$1" >/dev/null
        grep -F -- {shlex.quote(version["id"])} "$1" >/dev/null
        grep -F -- {shlex.quote(filename.removesuffix(".disabled"))} "$1" >/dev/null
        grep -F -- 'x-prismlauncher-lock-update = false' "$1" >/dev/null
    """, "Updated resource index did not point at the new public release")
    print("Update QA index", flush=True)
