# SPDX-License-Identifier: GPL-3.0-only
"""Check runtime preferences on the signed-in guest using synthetic values."""
from contextlib import contextmanager
import shlex
import time

from ax import AXError

from . import open_page
from .network_settings import saved, stop
from ..instance_content.world_refresh import guest_check
from ..launching.stop import preserve_workspace
from ..modpacks.archives import checked

LEGACY = "Enable online fixes (experimental)"
NATIVES = ("GLFW", "OpenAL", "SDL")


@contextmanager
def global_fixture(ui, app, seeds, *, mirrored=False):
    with preserve_workspace(ui, app, playable=False) as root:
        keys = "^(" + "|".join(seeds) + ")="
        base = root + f"""
            cfg=../sheeplauncher.cfg
            keys={shlex.quote(keys)}
            test -f "WoolSource/$tag" && test ! -L WoolSource
            test -f "$cfg" && test ! -L "$cfg"
            test "$(head -1 "$cfg")" = '[General]'
        """
        guest_check(ui, base + """
            set -C
            sed -En "/$keys/p" "$cfg" > WoolSource/runtime-original
        """, "Could not preserve the global preferences")
        if mirrored:
            local = base + f"""
                local_cfg="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/library/launcher.cfg"
                local_keys={shlex.quote("^(" + "|".join((*seeds, "PrismSettingsMigrated")) + ")=")}
                test -f "$local_cfg" && test ! -L "$local_cfg"
            """
            guest_check(ui, local + """
                set -C
                sed -En "/$local_keys/p" "$local_cfg" > WoolSource/runtime-local-original
            """, "Could not preserve the mirrored preferences")
        try:
            guest_check(ui, base + f"""
            printf '%s\\n' {" ".join(shlex.quote(f"{key}={value}") for key, value in seeds.items())} > WoolSource/runtime-seeds
            sed -E -i '' "/$keys/d" "$cfg"
            sed -i '' '1r WoolSource/runtime-seeds' "$cfg"
            """, "Could not prepare the synthetic global preferences")
            if mirrored:
                guest_check(ui, local + r"""
                    sed -E -i '' "/$local_keys/d" "$local_cfg"
                    cat WoolSource/runtime-seeds >> "$local_cfg"
                    printf '%s\n' PrismSettingsMigrated=true >> "$local_cfg"
                """, "Could not prepare the mirrored console preferences")
            yield base
        finally:
            stop(ui, app)
            guest_check(ui, base + r"""
                test -f WoolSource/runtime-original && test ! -L WoolSource/runtime-original
                sed -E -i '' "/$keys/d" "$cfg"
                sed -i '' '1r WoolSource/runtime-original' "$cfg"
                sed -En "/$keys/p" "$cfg" | cmp -s - WoolSource/runtime-original
            """, "Could not restore the original global preferences")

            if mirrored:
                guest_check(ui, local + r"""
                    test -f WoolSource/runtime-local-original && test ! -L WoolSource/runtime-local-original
                    sed -E -i '' "/$local_keys/d" "$local_cfg"
                    cat WoolSource/runtime-local-original >> "$local_cfg"
                    sed -En "/$local_keys/p" "$local_cfg" | cmp -s - WoolSource/runtime-local-original
                """, "Could not restore the mirrored console preferences")


def select_section(ui, ax, query):
    ax.get_by_id("launcher-settings-search").fill(query)
    ax.get_by_id("preferences-navigation/Minecraft", name="Minecraft").click()


def open_runtime(ui, app, query):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/WoolSource").wait_until_visible(45)
    open_page(ui, app, "Minecraft")
    select_section(ui, ax, query)
    return ax


def set_switch(ui, ax, label, current):
    toggle = ax.get_by_role("AXCheckBox", label).wait_until_visible()
    checked(toggle, current)
    try:
        toggle.click(timeout=2)
    except AXError as error:
        if error.reason != "unsupported":
            raise
        # The control has an AX role and state but this build does not expose AXPress.
        x, y = ui.wait(label, exact=True)
        panel_x, _ = ui.wait("Minecraft", exact=True, leftmost=True)
        if x <= panel_x:
            raise AssertionError("The runtime switch label was not in the settings content")
        ui.screen.mouseMove(1102, y)
        ui.screen.mousePress(1)
        print("Runtime switch required a visual input fallback.", flush=True)
    checked(toggle, not current)


def legacy(ui, app):
    with global_fixture(ui, app, {"OnlineFixes": "false"}) as base:
        ax = open_runtime(ui, app, "Legacy Versions")
        set_switch(ui, ax, LEGACY, False)
        saved(ui, base, "OnlineFixes", "true")
        stop(ui, app)
        ax = open_runtime(ui, app, "Legacy Versions")
        set_switch(ui, ax, LEGACY, True)
        saved(ui, base, "OnlineFixes", "false")
        print("Legacy online fixes persisted on restart and could be switched off again.", flush=True)


def native(ui, app):
    seeds = {key: value for library in NATIVES for key, value in (
        (f"UseNative{library}", "false"), (f"Custom{library}Path", ""),
    )}
    with global_fixture(ui, app, seeds) as base:
        ax = open_runtime(ui, app, "Native Libraries")
        for library in NATIVES:
            label = f"Use the system installation of {library}"
            path = f"/tmp/qa-{library.lower()}.dylib"
            field = ax.get_by_role("AXTextField", f"{library} library path")
            field.expect_absent()
            set_switch(ui, ax, label, False)
            field.wait_until_visible()
            if "id" in field.inspect():
                field.fill(path)
            else:
                # Unidentified GPUI text inputs ignore AX SetValue. Target the
                # empty field in the right 60% of this 900-point settings window.
                field.run("value", value="")
                _, y = ui.wait(f"{library} library path", exact=True)
                close_x, _ = map(int, ui.shell('"$HOME/SheepQA/runtime/window-bounds" prefs-close').split())
                ui.screen.mouseMove(close_x + 700, y)
                time.sleep(.2)
                ui.screen.mousePress(1)
                time.sleep(.3)
                ui.type(path)
                print("Native path required a visual input fallback.", flush=True)
                field.run("value", value=path)
            saved(ui, base, f"UseNative{library}", "true")
            saved(ui, base, f"Custom{library}Path", path)
        stop(ui, app)
        ax = open_runtime(ui, app, "Native Libraries")
        for library in NATIVES:
            field = ax.get_by_role("AXTextField", f"{library} library path")
            path = f"/tmp/qa-{library.lower()}.dylib"
            try:
                field.run("value", timeout=2, value=path)
            except AXError as error:
                if error.reason != "missing":
                    raise
                ui.wait(path)
                print("Native path reload required a visual fallback.", flush=True)
            set_switch(ui, ax, f"Use the system installation of {library}", True)
            field.expect_absent()
            saved(ui, base, f"UseNative{library}", "false")
            saved(ui, base, f"Custom{library}Path", path)
        print("All three native library switches gated their path fields and saved across restart.", flush=True)


def env_disk(ui, base, *required, absent=()):
    predicates = [f'grep -Fq -- {shlex.quote(item)} "$snapshot"' for item in required]
    predicates.extend(f'! grep -Fq -- {shlex.quote(item)} "$snapshot"' for item in absent)
    expression = " && ".join(predicates)
    guest_check(ui, base + f"""
        snapshot=WoolSource/runtime-env
        for attempt in {{1..40}}; do
            sed -n '/^Env=/p' "$cfg" > "$snapshot"
            if {expression}; then exit 0; fi
            sleep .2
        done
        exit 83
    """, "The environment settings did not persist as expected")


def environment(ui, app):
    with global_fixture(ui, app, {"Env": "{}"}) as base:
        ax = open_runtime(ui, app, "Environment Variables")
        def add(name, value):
            ax.get_by_id("launcher-env-add").click()
            ax.get_by_id("launcher-env-name").fill(name)
            # The value is intentionally unavailable through AXValue.
            ax.get_by_id("launcher-env-value").run("fill", value=value)
            ax.get_by_id("launcher-env-save-new", name="Save Variable").click()

        empty = ax.get_by_id("launcher-env-edit-empty", name="Edit")
        empty.click()
        empty.expect_absent()
        ax.get_by_id("launcher-env-name").fill("QA_DISCARDED")
        ax.get_by_id("launcher-env-remove-new", name="Remove").click()
        env_disk(ui, base, "Env={}", absent=("QA_DISCARDED",))
        empty.wait_until_actionable()

        add("QA_ALPHA", "qa-original")
        env_disk(ui, base, "QA_ALPHA", "qa-original")
        empty.expect_absent()
        add("QA_BETA", "qa-other")
        env_disk(ui, base, "QA_BETA", "qa-other")
        ax.get_by_id("launcher-env-edit-0", name="Edit").click()
        active_save = ax.get_by_id("launcher-env-save-0", name="Save Variable")
        active_save.wait_until_actionable()
        ax.get_by_id("launcher-env-remove-0", name="Remove").wait_until_actionable()
        ax.get_by_id("launcher-env-edit-hint").expect_absent()
        ax.get_by_id("launcher-env-edit-0").expect_absent()
        for action in ("add", "clear", "edit-1", "remove-1"):
            ax.get_by_id(f"launcher-env-{action}").expect_disabled()
        ax.get_by_id("launcher-env-name").fill("QA_BETA")
        ui.key("enter")
        duplicate = ax.get_by_id("preferences-status", name="An environment variable named QA_BETA already exists.")
        duplicate.wait_until_visible()
        env_disk(ui, base, "QA_ALPHA", "qa-original", "QA_BETA", "qa-other")
        ax.get_by_id("launcher-env-name").fill("QA_RENAMED")
        ax.get_by_id("launcher-env-value").run("fill", value="qa-updated")
        active_save.click()
        env_disk(ui, base, "QA_RENAMED", "qa-updated", absent=("QA_ALPHA", "qa-original"))
        active_save.expect_absent()
        duplicate.expect_absent()
        stop(ui, app)
        ax = open_runtime(ui, app, "Environment Variables")
        ax.get_by_id("launcher-env-edit-1", name="Edit").click()
        ax.get_by_id("launcher-env-name").run("value", value="QA_RENAMED")
        ax.get_by_id("launcher-env-name").fill("QA_CANCELED")
        ui.key("esc")
        env_disk(ui, base, "QA_RENAMED", "qa-updated", absent=("QA_CANCELED",))
        ax.get_by_id("launcher-env-remove-0", name="Remove").click()
        env_disk(ui, base, "QA_RENAMED", "qa-updated", absent=("QA_BETA", "qa-other"))
        ax.get_by_id("launcher-env-add").click()
        ax.get_by_id("launcher-env-name").fill("QA_TRASH")
        ax.get_by_id("launcher-env-value").run("fill", value="qa-discard")
        ui.key("enter")
        env_disk(ui, base, "QA_TRASH", "qa-discard")
        ax.get_by_id("launcher-env-edit-1", name="Edit").click()
        ax.get_by_id("launcher-env-name").fill("QA_UNSAVED")
        ax.get_by_id("launcher-env-remove-1", name="Remove").click()
        ax.get_by_id("launcher-env-save-1").expect_absent()
        env_disk(ui, base, "QA_RENAMED", "qa-updated", absent=("QA_TRASH", "QA_UNSAVED", "qa-discard"))
        ax.get_by_id("launcher-env-clear").click()
        ax.get_by_id("launcher-env-clear-cancel").click()
        env_disk(ui, base, "QA_RENAMED", "qa-updated")
        ax.get_by_id("launcher-env-clear").click()
        ax.get_by_id("launcher-env-clear-confirm").click()
        env_disk(ui, base, "Env={}", absent=("QA_RENAMED", "qa-updated"))
        ax.get_by_id("launcher-env-clear").expect_disabled()
        print("Global environment add, rename, value edit, remove, clear cancel and confirmed clear persisted.", flush=True)


def instance_environment(ui, app):
    with preserve_workspace(ui, app, playable=False) as root:
        base = root + r'''
            cfg=WoolSource/instance.cfg
            test -f "WoolSource/$tag" && test -f "$cfg" && test ! -L "$cfg"
        '''
        guest_check(ui, base + r'''
            sed -i '' '/^OverrideEnv=/d; /^Env=/d; /^ConfigVersion=/d' "$cfg"
            printf '%s\n' 'ConfigVersion=1.3' 'OverrideEnv=true' 'Env={}' >> "$cfg"
        ''', "Could not prepare a synthetic empty instance environment")

        def open_editor():
            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").click(45)
            ax.get_by_id("sidebar-overview").click()
            ax.get_by_id("editor-settings-search").fill("environment variables")
            ax.get_by_id("editor-nav-Minecraft").click()
            ax.get_by_id("instance-environment-add").wait_until_actionable()
            return ax

        ax = open_editor()
        ax.get_by_id("instance-env-edit-empty", name="Edit").wait_until_actionable()
        ax.get_by_id("instance-environment-add").click()
        ax.get_by_id("instance-env-edit-empty").expect_absent()
        ax.get_by_id("instance-env-name").fill("QA_INSTANCE")
        ax.get_by_id("instance-env-value").run("fill", value="qa-instance-value")
        ui.key("enter")
        env_disk(ui, base, "Env={}", absent=("QA_INSTANCE",))
        ax.get_by_id("instance-env-edit/0", name="Edit").click()
        ax.get_by_id("instance-env-name").fill("QA_RENAMED")
        ax.get_by_id("instance-env-value").run("fill", value="qa-updated-value")
        ax.get_by_id("instance-env-remove/0", name="Remove").wait_until_actionable()
        ax.get_by_id("instance-env-save/0", name="Save Variable").click()
        ax.get_by_id("save-settings").click()
        ax.get_by_id("settings-feedback", name="Instance settings saved.").wait_until_visible()
        env_disk(ui, base, "QA_RENAMED", "qa-updated-value", absent=("QA_INSTANCE", "qa-instance-value"))
        stop(ui, app)
        ax = open_editor()
        ax.get_by_id("instance-env-edit/0", name="Edit").click()
        ax.get_by_id("instance-env-name").run("value", value="QA_RENAMED")
        ui.key("enter")
        ax.get_by_id("instance-environment-add").click()
        ax.get_by_id("instance-env-name").fill("QA_TRASH")
        ax.get_by_id("instance-env-value").run("fill", value="qa-discard")
        ax.get_by_id("instance-env-remove/1", name="Remove").click()
        ax.get_by_id("instance-env-save/1").expect_absent()
        ax.get_by_id("save-settings").expect_disabled()
        ax.get_by_id("instance-env-remove/0", name="Remove").click()
        env_disk(ui, base, "QA_RENAMED", "qa-updated-value")
        ax.get_by_id("save-settings").click()
        ax.get_by_id("settings-feedback", name="Instance settings saved.").wait_until_visible()
        env_disk(ui, base, "Env={}", absent=("QA_RENAMED",))
        ax.get_by_id("instance-env-edit-empty", name="Edit").wait_until_actionable()
        print("Instance environment edits remained drafts until Save and survived restart.", flush=True)


def console_switches(ui, app):
    switches = (
        ("ShowConsole", "Show the console when the game launches", False),
        ("ShowConsoleOnError", "Show the console when the game crashes", True),
        ("AutoCloseConsole", "Hide the console when the game quits", False),
    )
    with global_fixture(ui, app, {key: str(default).lower() for key, _, default in switches}, mirrored=True) as base:
        ax = open_runtime(ui, app, "Console Window")
        for key, label, default in switches:
            set_switch(ui, ax, label, default)
            saved(ui, base, key, str(not default).lower())
        stop(ui, app)
        ax = open_runtime(ui, app, "Console Window")
        for key, label, default in switches:
            set_switch(ui, ax, label, not default)
            saved(ui, base, key, str(default).lower())
        print("All three global console switches persisted and reloaded.", flush=True)
