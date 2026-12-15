# SPDX-License-Identifier: GPL-3.0-only
from ..instance_management.copy import fixture
from .command_variables import guest_check

def exercise(ui, app):
    with fixture(ui, app, "environment_clear") as root:
        base = root + '''
            cfg=WoolSource/instance.cfg
            test -f "WoolSource/$tag" && test -f "$cfg" && test ! -L "$cfg"
        '''
        # QSettings needs the current format marker and a quoted JSON string.
        # Legacy instance migration treats an unversioned Env string as an empty map.
        guest_check(ui, base + r'''
            sed -i '' '/^OverrideEnv=/d; /^Env=/d; /^ConfigVersion=/d' "$cfg"
            printf '%s\n' 'ConfigVersion=1.3' 'OverrideEnv=true' 'Env="{\"QA_ONE\":\"alpha\",\"QA_TWO\":\"beta\"}"' >> "$cfg"
        ''', "Could not prepare synthetic instance variables")

        def open_settings(enabled=True):
            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").click(45)
            ax.get_by_id("instance-sidebar", name="Selected instance: WoolSource").wait_until_visible()
            ax.get_by_id("sidebar-overview").click()
            print("Environment editor opened.", flush=True)
            ax.get_by_id("editor-settings-search").fill("environment variables")
            ax.get_by_id("editor-nav-Minecraft").click()
            print("Environment navigation selected.", flush=True)
            if enabled:
                ax.get_by_id("instance-environment-clear").wait_until_visible()
            else:
                ax.get_by_id("save-settings").expect_disabled()
                ax.get_by_id("instance-environment-clear").expect_absent()
                ax.get_by_role("AXButton", name="Add Variable").expect_absent()
            return ax

        ax = open_settings()
        clear = ax.get_by_id("instance-environment-clear", name="Clear All")
        save = ax.get_by_id("save-settings")
        save.expect_disabled()
        clear.wait_until_actionable()
        print("Environment clear available.", flush=True)
        for text in ("QA_ONE", "alpha", "QA_TWO", "beta"):
            print("Environment synthetic field index", ("QA_ONE", "alpha", "QA_TWO", "beta").index(text), flush=True)
            ax.get_by_role("AXTextField", name=text).wait_until_visible()
        if not {"AXButton", "id", "AXPress"}.issubset(clear.inspect()):
            raise AssertionError("Expected an identified Clear All button with AXPress.")
        print("Environment rows and clear action verified.", flush=True)
        clear.click()
        clear.expect_disabled()
        for text in ("QA_ONE", "alpha", "QA_TWO", "beta"):
            ax.get_by_role("AXTextField", name=text).expect_absent()
        ax.get_by_role("AXButton", name="Remove").expect_absent()
        save.wait_until_actionable()
        guest_check(ui, base + '''
            grep -q '^Env=.*QA_ONE.*QA_TWO' "$cfg"
        ''', "Draft clearing persisted prematurely")
        ax.get_by_id("revert-settings", name="Revert").click()
        clear.wait_until_actionable()
        save.expect_disabled()
        clear.wait_until_actionable()
        print("Environment clear available.", flush=True)
        for text in ("QA_ONE", "alpha", "QA_TWO", "beta"):
            print("Environment synthetic field index", ("QA_ONE", "alpha", "QA_TWO", "beta").index(text), flush=True)
            ax.get_by_role("AXTextField", name=text).wait_until_visible()
        if not {"AXButton", "id", "AXPress"}.issubset(clear.inspect()):
            raise AssertionError("Expected an identified Clear All button with AXPress.")
        print("Environment rows and clear action verified.", flush=True)
        clear.click()
        save.click()
        ax.get_by_id("settings-feedback", name="Instance settings saved.").wait_until_visible()
        ui.stop(app, menu=False)
        guest_check(ui, base + '''
            grep -iqx 'OverrideEnv=true' "$cfg"
            grep -Fqx 'Env={}' "$cfg"
        ''', "Expected an empty instance override")
        ax = open_settings()
        ax.get_by_id("instance-environment-clear").expect_disabled()
        ax.get_by_id("save-settings").expect_disabled()
        ax.get_by_role("AXButton", name="Remove").expect_absent()
        print("Environment empty override survived restart.", flush=True)
        ui.stop(app, menu=False)

        guest_check(ui, base + """
            sed -i '' '/^OverrideEnv=/d; /^Env=/d' "$cfg"
            printf '%s\n' 'OverrideEnv=false' >> "$cfg"
        """, "Could not prepare inherited environment")
        open_settings(enabled=False)
        ui.stop(app, menu=False)
        print("Environment inherited controls absent.", flush=True)
