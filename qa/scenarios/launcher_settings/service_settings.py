# SPDX-License-Identifier: GPL-3.0-only
"""Check Services URL defaults and disposable overrides in Sheep."""

from contextlib import contextmanager
import shlex
import time
import uuid

from ..java.instance_detect import guest_check
from . import open_page


PASTE_KEYS = ("PastebinType", "PastebinURL", "PastebinCustomAPIBase")
DEFAULT_URL = "https://api.mclo.gs"
CUSTOM_URL = "https://paste-fixture.invalid/api"


@contextmanager
def isolated_settings(ui, app, keys=PASTE_KEYS):
    token = "WoolServices" + uuid.uuid4().hex
    key_pattern = "|".join(keys)
    commands = f"token={token}\nkeys='^({key_pattern})='\n" + r"""
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only
        cfg=sheeplauncher.cfg
        backup=".$token"
        test -f "$cfg" && test ! -L "$cfg"
        test "$(head -1 "$cfg")" = '[General]'
    """
    guest_check(ui, commands + r"""
        mkdir "$backup"
        sed -En "/$keys/p" "$cfg" > "$backup/saved"
    """)
    try:
        yield commands
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        guest_check(ui, commands + r"""
            test -f "$backup/saved" && test ! -L "$backup/saved"
            sed -Ei '' "/$keys/d" "$cfg"
            sed -i '' "1r $backup/saved" "$cfg"
            sed -En "/$keys/p" "$cfg" | cmp -s - "$backup/saved"
            rm "$backup/saved"
            rm -f "$backup/fixture"
            rmdir "$backup"
        """)


def seed(ui, commands, lines):
    guest_check(ui, commands + f"""
        printf '%s' {shlex.quote(lines)} > "$backup/fixture"
        sed -Ei '' "/$keys/d" "$cfg"
        sed -i '' "1r $backup/fixture" "$cfg"
    """)


def open_services(ui, app):
    ui.launch(app)
    open_page(ui, app, "Services")
    return ui.ax(app)


def open_pastebin(ui, app):
    ax = open_services(ui, app)
    field = ax.get_by_id("PastebinCustomAPIBase", name="Base URL").wait_until_visible()
    return ax, field


def expect_saved_value(ui, commands, expected, *, key="PastebinCustomAPIBase"):
    deadline = time.monotonic() + 12
    while True:
        saved = guest_check(ui, commands + f"""
            sed -n 's/^{key}=//p' "$cfg"
        """)
        if saved == expected:
            return
        if time.monotonic() >= deadline:
            raise AssertionError("The saved Services value did not match the fixture.")
        time.sleep(.2)


def base_url(ui, app):
    with isolated_settings(ui, app) as commands:
        seed(ui, commands, "")
        ax, field = open_pastebin(ui, app)
        field.fill("file:///unusable")
        error = ax.within("preferences-status-dialog").get_by_name("Base URL must be an HTTP or HTTPS URL.")
        error.wait_until_visible()
        expect_saved_value(ui, commands, "")
        field.fill(CUSTOM_URL)
        expect_saved_value(ui, commands, CUSTOM_URL)
        ax.get_by_id("preferences-status-dialog").expect_absent()
        ui.stop(app, menu=False)
        _, field = open_pastebin(ui, app)
        field.run("value", value=CUSTOM_URL)


def base_default(ui, app):
    with isolated_settings(ui, app) as commands:
        seed(ui, commands, f"PastebinType=3\nPastebinCustomAPIBase={CUSTOM_URL}\n")
        ax, field = open_pastebin(ui, app)
        field.run("value", value=CUSTOM_URL)
        ax.get_by_id("paste-base-use-default", name="Use Default").click()
        expect_saved_value(ui, commands, "")
        ui.stop(app, menu=False)
        ax, field = open_pastebin(ui, app)
        field.run("value", value="")
        ax.get_by_id("paste-base-use-default").expect_disabled()
        # The default is presentation-only. Use in-memory OCR to verify it is visible.
        ui.wait(DEFAULT_URL)


def provider(ui, app):
    with isolated_settings(ui, app) as commands:
        old_settings = [
            f"PastebinType={provider}\nPastebinCustomAPIBase={CUSTOM_URL}\n"
            for provider in (0, 1, 2)
        ]
        for values in (*old_settings, f"PastebinURL={CUSTOM_URL}\n"):
            seed(ui, commands, values)
            ax, field = open_pastebin(ui, app)
            field.run("value", value="")
            ax.get_by_name("Paste service type").expect_absent()
            expect_saved_value(ui, commands, "")
            ui.stop(app, menu=False)



def server_default(ui, app, key, label, default):
    override = "http://127.0.0.1:1/placeholder/"
    with isolated_settings(ui, app, (key,)) as commands:
        seed(ui, commands, f"{key}={override}\n")
        ax = open_services(ui, app)
        ax.get_by_id(key, name=label).run("value", value=override)
        ax.get_by_id(f"{key}/use-default", name="Use Default").click()
        expect_saved_value(ui, commands, "", key=key)
        ui.stop(app, menu=False)
        ax = open_services(ui, app)
        ax.get_by_id(key, name=label).run("value", value="")
        ax.get_by_id(f"{key}/use-default").expect_disabled()
        ui.wait(default)


def open_section(ui, app, section):
    ax = open_services(ui, app)
    ax.get_by_id("launcher-settings-search").fill(section)
    ax.get_by_id("preferences-navigation/Services", name="Services").click()
    return ax


def user_agent_default(ui, app):
    key = "UserAgentOverride"
    override = "WoolFixture/$LAUNCHER_VER"
    with isolated_settings(ui, app, (key,)) as commands:
        seed(ui, commands, "")
        ax = open_section(ui, app, "User Agent")
        field = ax.get_by_id(key, name="Custom user agent")
        field.run("value", value="")
        ui.wait("SheepLauncher/")
        field.fill(override)
        expect_saved_value(ui, commands, override, key=key)
        ui.stop(app, menu=False)
        ax = open_section(ui, app, "User Agent")
        field = ax.get_by_id(key, name="Custom user agent")
        field.run("value", value=override)
        field.fill("")
        expect_saved_value(ui, commands, "", key=key)
        ui.wait("SheepLauncher/")


def services_open(ui, app):
    ax = open_section(ui, app, "API Keys")
    for key, label in (
        ("MSAClientIDOverride", "Microsoft Authentication client ID"),
        ("ModrinthToken", "Modrinth token"),
        ("TechnicClientID", "Technic client ID"),
    ):
        ax.get_by_id(key, name=label).wait_until_visible()
    ui.wait("Optional", exact=True)
    if sum(text.strip() == "Optional" for text, _, _ in ui.words()) != 3:
        if sum(text.strip() == "Optional" for text, _, _ in ui.enlarged_words()) != 3:
            raise AssertionError("Expected three Optional API placeholders.")
    disabled = ax.get_by_id("FlameKeyOverride", name="CurseForge API key")
    disabled.wait_until_visible()
    disabled.expect_disabled()
    ui.wait("Not supported yet")
    ax.get_by_name("Modrinth authentication documentation").expect_absent()
    ui.stop(app, menu=False)
