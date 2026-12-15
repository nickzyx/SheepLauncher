# SPDX-License-Identifier: GPL-3.0-only
"""Read catalog descriptions as plain text and check only the official project homepage."""

import re
import time
from .online_resource_common import content_fixture, expect_absent, latest, open_section, public_json, select_project
from .world_refresh import guest_check


def inspect_project(ui, ax, project):
    metadata = public_json(ui, "project/" + project)
    body = metadata.get("body", "").replace("<br>", "") or metadata["description"]
    body = body.encode("utf-16-le")[:65536].decode("utf-16-le", errors="ignore")
    expected = body.replace("&", "").strip()  # Guest AX matcher strips mnemonics.
    if not expected:
        raise AssertionError("Public fixture has no description")
    toggle = ax.get_by_id("download-description-toggle", name="Read Description")
    toggle.wait_until_actionable()
    if not {"AXButton", "id", "AXPress"}.issubset(toggle.inspect()):
        raise AssertionError("Missing accessible description action")
    ax.get_by_id("download-project-description").expect_absent()
    toggle.click()
    label = ax.get_by_id("download-project-description", name=expected)
    label.wait_until_visible()
    if not {"id", "AXStaticText"}.issubset(label.inspect()):
        raise AssertionError("Missing identified description text")
    print("Project QA exact body", flush=True)
    for key, title in (("homepage", "Modrinth Homepage"), ("issues", "Issues"),
                       ("source", "Source"), ("wiki", "Wiki"), ("discord", "Discord")):
        link = ax.get_by_id("download-project-link/" + key, name=title)
        if key == "homepage" or (metadata.get(key + "_url") or "").startswith("https://"):
            link.wait_until_actionable()
            if not {"id", "AXPress"}.issubset(link.inspect()):
                raise AssertionError("Missing identified link action")
            ax.get_by_role("AXLink", name=title).wait_until_actionable()
        else:
            ax.get_by_id("download-project-link/" + key).expect_absent()
    print("Project QA links", flush=True)
    if metadata["status"] == "archived":
        ax.get_by_id("download-project-archived", name="This project is archived.").wait_until_visible()
    else:
        ax.get_by_id("download-project-archived").expect_absent()
    ax.get_by_id("download-description-toggle", name="Hide Description").click()
    label.expect_absent()
    return label


def browser(ui, project):
    if not re.fullmatch("[A-Za-z0-9_-]{1,64}", project):
        raise AssertionError("Invalid public project ID")
    for attempt in range(15):
        if ui.shell("""osascript -l JavaScript -e '
            ObjC.import("AppKit");
            const workspace = $.NSWorkspace.sharedWorkspace;
            const handler = workspace.URLForApplicationToOpenURL($.NSURL.URLWithString("https://modrinth.com"));
            const bundle = ObjC.unwrap($.NSBundle.bundleWithURL(handler).bundleIdentifier);
            const active = ObjC.unwrap(workspace.frontmostApplication.bundleIdentifier);
            active && active === bundle ? "browser" : "other"' """) == "browser":
            break
        time.sleep(.5)
    else:
        raise AssertionError("The default browser was not activated")
    metadata = public_json(ui, "project/" + project)
    description = re.sub("[^a-z0-9]", "", metadata["description"].casefold())
    for attempt in range(8):
        key = ("meta", "super")[attempt % 2]
        if attempt % 2 == 0:
            ui.shell("""osascript -l JavaScript -e '
                ObjC.import("CoreGraphics");
                for (const key of [37, 0, 8]) {
                    for (const down of [true,false]) {
                        let event=$.CGEventCreateKeyboardEvent(null,key,down);
                        $.CGEventSetFlags(event,1048576); $.CGEventPost(0,event);
                    }
                    delay(0.25);
                }' >/dev/null""")
        else:
            ui.key(key + "-l")
            ui.key(key + "-a")
            ui.key(key + "-c")
        time.sleep(.25)
        print("Project QA fixed address flags", ui.shell(f"""
            link=$(/usr/bin/pbpaste)
            case "$link" in
                https://modrinth.com/mod/{project}*|https://modrinth.com/mod/modmenu*) echo expected-prefix ;;
                https://modrinth.com/*) echo host-only ;;
                *modrinth.com*) echo maybe-host ;;
                *) echo no-host ;;
            esac
        """), flush=True)
        if ui.shell(f"""
            link=$(/usr/bin/pbpaste)
            case "${{link%/}}" in
                https://modrinth.com/mod/{project}|https://modrinth.com/mod/modmenu) echo yes ;;
                *) echo no ;;
            esac
        """) == "yes":
            print("Project QA exact browser URL", flush=True)
            break
        frame = ui.words() + ui.enlarged_words()
        normalized = [re.sub("[^a-z0-9]", "", word.casefold()) for word, _, _ in frame]
        exact = any(("modrinthcommod" + suffix) in word for word in normalized
                    for suffix in ("modmenu", project.lower()))
        official = any("modrinth.com" in word.casefold() and y < 170 for word, _, y in frame)
        project_title = any("modmenu" in word and ("modrinth" in word or "minecraftmod" in word) for word in normalized)
        print("Project QA synthetic title and route", any("modmenu" in word for word in normalized), any("modrinthcommod" in word for word in normalized), flush=True)
        print("Project QA expected URL title and host", exact, project_title, official, flush=True)
        heading = any(re.sub("[^a-z0-9]", "", word.casefold()) == "modmenu" and y > 120
                      for word, _, y in frame)
        caption = len(description) > 30 and description in "".join(normalized)
        if exact or (official and (project_title or (heading and caption))):
            print("Project QA verified official browser landing in memory", flush=True)
            break
        time.sleep(.5)
    else:
        raise AssertionError("Could not confirm the official project URL")
    ui.key("esc")
    ui.key(key + "-w")


def exercise(ui, app):
    with content_fixture(ui, app, "resource_project_details", fabric=True) as base:
        version = latest(ui, "modmenu", loader="fabric")
        other = latest(ui, "sodium", loader="fabric")
        ax = open_section(ui, app, "Mods")
        select_project(ui, ax, "Sodium", other)
        print("Project QA first", flush=True)
        previous = inspect_project(ui, ax, other["project"])
        ax.get_by_id("download-projects", name="Search Results").click()
        ax.get_by_id("download-project-link/homepage").expect_absent()
        ax.get_by_id("download-description-toggle").expect_absent()
        select_project(ui, ax, "Mod Menu", version, "Sodium")
        print("Project QA second", flush=True)
        inspect_project(ui, ax, version["project"])
        previous.expect_absent()
        ax.get_by_id("download-project-link/homepage", name="Modrinth Homepage").click()
        browser(ui, version["project"])
        expect_absent(ui, base, "mods", version)
        expect_absent(ui, base, "mods", other)
        guest_check(ui, base + "cmp -s ../original-profile.json ../mmc-pack.json && test \"$(cat mods/check)\" = original",
                    "Project browsing altered installed files")
