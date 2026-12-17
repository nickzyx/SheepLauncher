# SPDX-License-Identifier: GPL-3.0-only
"""Exercise installed Sheep packs without changing any saved user theme."""
from contextlib import contextmanager
import time
from . import open_page
from .playtime import guest as run_guest
import uuid
from .sorting import preferences
from ..instance_management.copy import fixture


# Use independent disposable directories even if a previous VM shutdown
# left another run's packs behind. Only the tagged owner cleans them up.
SUFFIX = uuid.uuid4().hex[:10]


def guest(ui, command):
    for key in ("WoolPack", "WoolForeign", "WoolBroken"):
        command = command.replace(key, key + SUFFIX)
    return run_guest(ui, command)


@contextmanager
def packs(ui, app, extra_icons=False):
    with fixture(ui, app, "appearance") as root, preferences(ui, app, root) as base:
        base += r"""
            cd "$prefs"
            for dir in themes iconthemes; do
                test ! -L "$dir"
                mkdir -p "$dir"
                test ! -L "$dir/WoolPack" && test ! -L "$dir/WoolForeign" && test ! -L "$dir/WoolBroken"
            done
        """
        try:
            guest(ui, base + r"""
                for dir in themes iconthemes; do
                    for name in WoolPack WoolForeign WoolBroken; do
                        mkdir "$dir/$name" && touch "$dir/$name/$tag" || exit 71
                    done
                done
                printf '%s\n' '{"format":"sheep-theme-v1","name":"Wool Night","colors":{"Window":"#102030","Base":"#102030"}}' > themes/WoolPack/theme.json
                printf '%s\n' '{"name":"Wool Foreign","widgets":"Fusion","colors":{"Window":"#102030"}}' > themes/WoolForeign/theme.json
                printf '%s\n' '{"format":"sheep-theme-v99","name":"Wool Invalid","colors":{"Window":"#102030"}}' > themes/WoolBroken/theme.json
                mkdir iconthemes/WoolPack/scalable
                printf '%s\n' '{"name":"Wool Icons","directories":["scalable"],"inherits":["workspace"]}' > iconthemes/WoolPack/sheep-icons.json
                printf '%s\n' '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16" fill="#00ff55"/></svg>' > iconthemes/WoolPack/scalable/java.svg
                printf '[Icon Theme]\nName=Wool Foreign\nDirectories=scalable\n' > iconthemes/WoolForeign/index.theme
                printf '%s\n' '{"name":"Wool Invalid","directories":["../WoolPack"]}' > iconthemes/WoolBroken/sheep-icons.json
                sed -Ei '' '/^(ColorScheme|DarkTheme|Theme|IconTheme)=/d' "$localcfg"
                printf '\nColorScheme=dark\nDarkTheme=dark\nTheme=dark\nIconTheme=workspace\n' >> "$localcfg"
            """)
            if extra_icons:
                guest(ui, base + r"""
                    for index in $(seq 1 16); do
                        dir="iconthemes/WoolPackScroll$index"
                        mkdir "$dir" && touch "$dir/$tag" || exit 71
                        mkdir "$dir/scalable"
                        printf '{"name":"Scroll Sample %s","directories":["scalable"]}\n' "$index" > "$dir/sheep-icons.json"
                        cp iconthemes/WoolPack/scalable/java.svg "$dir/scalable/java.svg"
                    done
                """)
            yield base
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            guest(ui, base + r"""
                for dir in themes iconthemes; do
                    for name in WoolPack WoolForeign WoolBroken; do
                        if test -f "$dir/$name/$tag"; then rm -rf -- "$dir/$name"; fi
                    done
                done
                for dir in iconthemes/WoolPackScroll*; do
                    if test -f "$dir/$tag"; then rm -rf -- "$dir"; fi
                done
                sync
            """)


def field(ax, identifier, label):
    control = ax.get_by_id(identifier, name=label).wait_until_visible()
    if control.inspect()[:2] != ["AXTextField", "id"]:
        raise AssertionError("Missing identified theme text field: " + identifier)
    return control


def select_icon_themes(ax):
    entry = ax.get_by_id("preferences-navigation/Icon Themes", name="Icon Themes")
    if not {"AXButton", "id", "AXPress"}.issubset(entry.wait_until_actionable().inspect()):
        raise AssertionError("Icon Themes must be an accessible Settings navigation button")
    entry.click()
    ax.get_by_id("launcher-settings-page", name="Icon Themes").wait_until_visible()
    ax.get_by_id("preferences-navigation/Icon Themes", name="Current page").wait_until_visible()


def gallery(ui, app, icons):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/Seed").wait_until_visible(45)
    open_page(ui, app, "Appearance")
    settings_search = field(ax, "launcher-settings-search", "Search launcher settings")
    if icons:
        ax.get_by_id("icon-theme-options").expect_absent()
        settings_search.fill("Icon Themes")
        ax.get_by_id("preferences-navigation/Appearance").expect_absent()
        select_icon_themes(ax)
        field(ax, "icon-theme-search", "Search icon themes").fill("Wool")
    else:
        settings_search.fill("Dark Mode")
        ui.click("Appearance", leftmost=True, exact=True)
    prefix = "icon-theme/" if icons else "theme-card/"
    scope = "icon-theme-options" if icons else "dark-theme-options"
    if ax.get_by_id(scope, name="Icon Themes" if icons else "Dark Mode").wait_until_visible().inspect()[:2] != ["AXList", "id"]:
        raise AssertionError("Theme options must form a named accessibility list")
    card = ax.within(scope).get_by_id(prefix + "WoolPack" + SUFFIX, name="Wool Icons" if icons else "Wool Night")
    card.wait_until_actionable()
    traits = card.inspect()
    if not {"AXStaticText", "id", "AXPress"}.issubset(traits):
        raise AssertionError("Custom pack lacks accessible name, role or press: " + str(traits))
    for name in ("WoolForeign", "WoolBroken"):
        ax.get_by_id(prefix + name + SUFFIX).expect_absent()
    print("Sheep pack offered and foreign and malformed packs excluded", flush=True)
    return ax, card


def exercise(ui, app, *, icons):
    with packs(ui, app) as base:
        ax, card = gallery(ui, app, icons)
        card.click()
        card.expect_selected()
        if icons:
            preview = ax.within("icon-theme-preview-grid")
            preview.get_by_id("icon-preview/manage").expect_absent()
            for icon_id, label in (("java", "Java"), ("add-account", "Add account")):
                icon = preview.get_by_id(f"icon-preview/{icon_id}", name=label)
                icon.run("visible", role="AXImage")
            apply = ax.get_by_id("apply-icon-theme", name="Apply Theme")
            cancel = ax.get_by_id("cancel-icon-theme", name="Cancel")
            for button in (apply, cancel):
                if not {"AXButton", "id", "AXPress"}.issubset(button.wait_until_actionable().inspect()):
                    raise AssertionError("Expected actionable icon selection button")
            cancel.click()
            cancel.expect_disabled()
            ax.get_by_id("apply-icon-theme", name="Apply Theme").expect_disabled()
            guest(ui, base + 'if grep -qx IconTheme=WoolPack "$localcfg"; then exit 73; fi')
            card.click()
            apply.wait_until_actionable().click()
            ax.get_by_id("apply-icon-theme", name="Apply Theme").expect_disabled()
        time.sleep(1)
        ui.stop(app, menu=False)
        key = "IconTheme" if icons else "DarkTheme"
        guest(ui, base + f'grep -qx {key}=WoolPack "$localcfg" || exit 74')
        ax, card = gallery(ui, app, icons)
        card.expect_selected()
        if icons:
            ax.get_by_id("apply-icon-theme", name="Apply Theme").expect_disabled()
            for pack_id, label in (
                ("kubai-two-tone", "Kubai Two-tone"),
                ("kubai-line-solid", "Kubai Line Solid"),
            ):
                field(ax, "icon-theme-search", "Search icon themes").fill(label)
                builtin = ax.within("icon-theme-options").get_by_id(f"icon-theme/{pack_id}", name=label)
                builtin.click()
                builtin.expect_selected()
                ax.within("icon-theme-preview-grid").get_by_id(
                    "icon-preview/screenshots", name="Screenshots"
                ).run("visible", role="AXImage")
                ax.get_by_id("apply-icon-theme", name="Apply Theme").click()
                ax.get_by_id("apply-icon-theme", name="Apply Theme").expect_disabled()
                ui.stop(app, menu=False)
                guest(ui, base + f'grep -qx IconTheme={pack_id} "$localcfg" || exit 78')
                ax, _ = gallery(ui, app, icons=True)
                field(ax, "icon-theme-search", "Search icon themes").fill(label)
                ax.get_by_id(f"icon-theme/{pack_id}", name=label).expect_selected()
        else:
            field(ax, "launcher-settings-search", "Search launcher settings").fill("Import Theme")
            ui.click("Appearance", leftmost=True, exact=True)
            ax.get_by_id("edit-theme").click()
            name = field(ax, "theme-name", "Theme name")
            name.fill(" ")
            ax.get_by_id("save-theme").expect_disabled()
            name.fill("Wool Midnight")
            ax.get_by_id("save-theme").click()
            ax.get_by_id("edit-theme").wait_until_actionable()
            guest(ui, base + r"""
                file=themes/WoolPack/theme.json
                test "$(plutil -extract format raw "$file")" = sheep-theme-v1
                test "$(plutil -extract name raw "$file")" = 'Wool Midnight'
            """)
            ax.get_by_id("edit-theme").click()
            ax.get_by_id("theme-name").run("value", value="Wool Midnight")
            ax.get_by_id("cancel-theme").click()
            ax.get_by_id("edit-theme").wait_until_actionable()
        ui.stop(app, menu=False)
        print("Pack selection persisted and restored after restart", flush=True)
