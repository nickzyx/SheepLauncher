# SPDX-License-Identifier: GPL-3.0-only

"""Compare Java catalog recommendations and refresh with guest metadata."""

import time

from .instance_detect import guest_check
from ..launcher_settings import open_page


def majors(ui, provider):
    return {
        int(major) for major in guest_check(ui, rf'''
            set -eo pipefail
            cd "$HOME/SheepQA"
            test -f .guest-only
            plutil -extract versions json -o - "sheep/meta/{provider}/index.json" |
                grep -oE '"version"[[:space:]]*:[[:space:]]*"java[0-9]+"' |
                sed -E 's/.*"java([0-9]+)"$/\1/'
        ''').splitlines()
    }


def cache_times(ui, major):
    return tuple(int(value) for value in guest_check(ui, f'''
        set -eu
        cd "$HOME/SheepQA"
        test -f .guest-only
        stat -f '%m' sheep/meta/net.adoptium.java/index.json sheep/meta/net.adoptium.java/java{major}.json
    ''').splitlines())


def exercise(ui, app, filter_only=False):
    if app != "sheep":
        raise ValueError("Only Sheep is supported")
    open_page(ui, app, "Java")
    print("Opened Java Preferences through the existing in-memory visual navigation.", flush=True)
    ax = ui.ax(app)
    panel = ax.within("java-download-catalog")
    refresh = panel.get_by_id("java-catalog-refresh")
    recommended = panel.get_by_id("java-catalog-recommended")
    ax.get_by_id("manage-java-download").click(45)
    refresh.wait_until_actionable(60)
    recommended.expect_checked()
    if not {"AXButton","AXPress","id"}.issubset(refresh.inspect()):
        raise AssertionError("The refresh action is inaccessible.")
    if not {"AXCheckBox","AXPress","id"}.issubset(recommended.inspect()):
        raise AssertionError("The recommendation checkbox is inaccessible.")
    print("Catalog initial provider ready.", flush=True)
    panel.get_by_id("java-catalog-provider/mojang", name="Mojang, selected").expect_disabled()
    mojang = majors(ui, "net.minecraft.java")

    if filter_only:
        for key, label, provider in (("azul", "Azul Zulu", "com.azul.java"), ("ibm", "IBM Semeru Open", "com.ibm.java")):
            panel.get_by_id("java-catalog-provider/" + key, name=label).click()
            refresh.wait_until_actionable(60)
            panel.get_by_id("java-catalog-provider/" + key, name=label + ", selected").expect_disabled()
            panel.get_by_id("java-catalog-error").expect_absent()
            recommended.expect_checked()
            for version in majors(ui, provider) & mojang:
                panel.get_by_id(f"java-catalog-major/{version}").wait_until_visible()
            print("Catalog additional provider verified.", flush=True)
    panel.get_by_id("java-catalog-provider/adoptium").click()
    panel.get_by_id("java-catalog-provider/adoptium", name="Adoptium, selected").expect_disabled()
    refresh.wait_until_actionable(60)
    panel.get_by_id("java-catalog-error").expect_absent()
    adoptium = majors(ui, "net.adoptium.java")
    filtered = sorted(adoptium - mojang)
    common = sorted(adoptium & mojang)
    if not common or not filtered:
        raise AssertionError("Provider metadata cannot demonstrate the recommendation filter.")
    print("Catalog metadata read.", flush=True)
    for major in common:
        panel.get_by_id(f"java-catalog-major/{major}").wait_until_visible()
    for major in filtered:
        panel.get_by_id(f"java-catalog-major/{major}").expect_absent()
    recommended.click()
    for major in filtered:
        panel.get_by_id(f"java-catalog-major/{major}").wait_until_visible()
    other = panel.get_by_id(f"java-catalog-major/{filtered[0]}")
    other.click()
    panel.get_by_id(f"java-catalog-major/{filtered[0]}", name=f"Java {filtered[0]}, selected").expect_disabled()
    refresh.wait_until_actionable(60)
    recommended.click()
    recommended.expect_checked()
    other.expect_absent()
    panel.get_by_id("java-catalog-release/0").expect_absent()

    print("Catalog filtered selection cleared.", flush=True)
    if filter_only:
        ax.get_by_id("history-back", name="Back").click()
        ax.get_by_id("java-download-catalog").expect_absent()
        ax.get_by_id("history-forward", name="Forward").click()
        refresh.wait_until_actionable(60)
        recommended.expect_checked()
        panel.get_by_id("java-catalog-provider/adoptium", name="Adoptium, selected").expect_disabled()
        ax.get_by_id("history-back", name="Back").click()
        ax.get_by_id("java-download-catalog").expect_absent()
        return
    major = 17 if 17 in common else common[-1]
    selected = panel.get_by_id(f"java-catalog-major/{major}")
    first_build = panel.get_by_id("java-catalog-release/0")
    selected.click()
    first_build.wait_until_actionable(60)
    print("Catalog build available.", flush=True)
    before = cache_times(ui, major)
    if len(before) != 2:
        raise AssertionError("Expected provider and selected major metadata files.")
    guest_check(ui, "sleep 1")
    refresh.click()
    deadline = time.monotonic() + 60
    while True:
        after = cache_times(ui, major)
        if len(after) == 2 and all(new > old for old, new in zip(before, after)):
            break
        if time.monotonic() >= deadline:
            raise AssertionError("Refresh did not update both the provider and selected major metadata files.")
        time.sleep(.25)
    first_build.wait_until_actionable(60)
    panel.get_by_id("java-catalog-error").expect_absent()
    panel.get_by_id(f"java-catalog-major/{major}", name=f"Java {major}, selected").expect_disabled()
    panel.get_by_id("java-catalog-provider/adoptium", name="Adoptium, selected").expect_disabled()
    if not {"AXButton", "AXPress", "id"}.issubset(first_build.inspect()):
        raise AssertionError("Expected an actionable Java build.")
    recommended.expect_checked()
    ax.get_by_id("history-back", name="Back").click()
    ax.get_by_id("java-download-catalog").expect_absent()
    print("Java catalog recommendation filter, provider and build refresh, and back navigation verified.",
          flush=True)
