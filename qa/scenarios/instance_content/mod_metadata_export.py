# SPDX-License-Identifier: GPL-3.0-only
"""Export synthetic mod metadata without changing the installed archives."""

from ..accounts.instance_profile import select_instance
from ..instance_management.copy import fixture
from .world_refresh import guest_check, set_filter


def exercise(ui, app):
    with fixture(ui, app, "mod_metadata_export") as root:
        base = root + 'test -f "WoolSource/$tag" && cd WoolSource/.minecraft\n'
        guest_check(ui, base + r'''
            mkdir -p export-fixture coremods nilmods
            printf '%s' '{"schemaVersion":1,"id":"wooljuniper","name":"Wool, Juniper","version":"1.0","authors":["Wool Tester"],"contact":{"homepage":"https://example.invalid/wool?a=1&b=2"}}' > export-fixture/fabric.mod.json
            (cd export-fixture && /usr/bin/zip -q Juniper.jar fabric.mod.json)
            cp export-fixture/Juniper.jar mods/
            cp export-fixture/Juniper.jar coremods/Juniper.jar
            cp export-fixture/Juniper.jar nilmods/Juniper.nilmod
            printf '%s' '{"schemaVersion":1,"id":"woolyarrow","name":"=Wool & <Yarrow>","version":"2.0","contact":{"homepage":"file:///synthetic"}}' > export-fixture/fabric.mod.json
            (cd export-fixture && /usr/bin/zip -q Yarrow.jar fabric.mod.json)
            cp export-fixture/Yarrow.jar mods/
        ''', "Could not seed the tagged mod archives")
        ax = select_instance(ui, app)
        ax.get_by_id("sidebar-overview").click()
        ax.get_by_id("editor-nav-Mods", name="Mods").click()

        def control(key, name=None):
            return ax.get_by_id(f"mod-metadata-export-{key}", name=name)

        def copy_as(format_key, shell_check):
            print("Export QA copy " + format_key, flush=True)
            control(f"format-{format_key}").click()
            title = {"markdown":"Markdown", "text":"Plain Text", "json":"JSON", "csv":"CSV"}[format_key]
            control(f"format-{format_key}", title + ", selected").wait_until_actionable()
            control("status", "Preview ready.").wait_until_visible()
            control("copy", "Copy").click()
            control("status", "Mod metadata copied.").wait_until_visible()
            guest_check(ui, base + shell_check, f"{format_key} clipboard output did not match")

        launch = control("open", "Export Metadata…")
        if not {"AXButton", "AXPress", "id"}.issubset(launch.inspect()):
            raise AssertionError("Expected an accessible export button")
        launch.click()
        ax.get_by_id("mod-metadata-export", name="Export mod metadata").wait_until_visible()
        control("status", "Preview ready.").wait_until_visible()
        for field in ("version", "authors", "url", "filename"):
            if not {"AXCheckBox", "AXPress", "id"}.issubset(control("field-" + field).inspect()):
                raise AssertionError("Missing export checkbox")
        control("format-html", "HTML, selected").wait_until_actionable()
        for key in ("copy", "preview", "close", "save"):
            if not {"AXButton", "AXPress", "id"}.issubset(control(key).inspect()):
                raise AssertionError("Missing export action")
        print("Export QA default", flush=True)
        control("copy", "Copy").click()
        control("status", "Mod metadata copied.").wait_until_visible()
        guest_check(ui, base + r'''
            /usr/bin/pbpaste | /usr/bin/grep -Fq '<li>Wool, Juniper</li>'
            /usr/bin/pbpaste | /usr/bin/grep -Fq '<li>=Wool &amp; &lt;Yarrow&gt;</li>'
        ''', "Default HTML export did not include all installed mods")
        print("Export QA links", flush=True)
        control("field-url").click()
        control("field-url").expect_checked()
        control("status", "Preview ready.").wait_until_visible()
        control("copy", "Copy").click()
        control("status", "Mod metadata copied.").wait_until_visible()
        guest_check(ui, base + r"""
            /usr/bin/pbpaste | grep -Fq 'https://example.invalid/wool?a=1&amp;b=2'
            if /usr/bin/pbpaste | grep -Fq 'file:'; then exit 61; fi
        """, "HTML export did not escape or restrict links")
        copy_as("csv", r"""
            /usr/bin/pbpaste | grep -Fq "'=Wool & <Yarrow>,"
            if /usr/bin/pbpaste | grep -Fq 'file:'; then exit 62; fi
        """)
        control("close", "Close").click()
        guest_check(ui, base + 'test ! -e mods/mod-list.html\n', "Closing the preview wrote a file")

        ax.get_by_id("mod-row/0", name="Wool, Juniper").click()
        launch.click()
        control("status", "Preview ready.").wait_until_visible()
        control("field-version", "Version").click()
        control("field-version", "Version").expect_checked()
        copy_as("markdown", r'''test "$(/usr/bin/pbpaste)" = '- Wool, Juniper [1\.0]' ''' + "\n")
        copy_as("text", r'''test "$(/usr/bin/pbpaste)" = 'Wool, Juniper [1.0]' ''' + "\n")
        copy_as("csv", r'''test "$(/usr/bin/pbpaste)" = '"Wool, Juniper",1.0' ''' + "\n")
        copy_as("json", r'''
            /usr/bin/pbpaste > export-fixture/clipboard.json
            test "$(/usr/bin/plutil -extract 0.name raw -o - export-fixture/clipboard.json)" = 'Wool, Juniper'
            test "$(/usr/bin/plutil -extract 0.version raw -o - export-fixture/clipboard.json)" = '1.0'
            ! /usr/bin/plutil -extract 1.name raw -o - export-fixture/clipboard.json >/dev/null 2>&1
        ''')

        for key in ("authors", "filename"):
            control("field-" + key).click()
            control("field-" + key).expect_checked()
            control("status", "Preview ready.").wait_until_visible()
        copy_as("text", r"""test "$(/usr/bin/pbpaste)" = 'Wool, Juniper [1.0] by Wool Tester (Juniper.jar)' """ + "\n")
        print("Export QA custom", flush=True)
        control("format-custom", "Custom Template").click()
        control("status", "Preview ready.").wait_until_visible()
        template = control("template", "Export template")
        control("format-custom", "Custom Template, selected").wait_until_actionable()
        template.fill("x" * 4097)
        control("preview").click()
        control("status", "The export template is too long.").wait_until_visible()
        control("copy").expect_disabled()
        control("save").expect_disabled()
        print("Export QA oversized refused", flush=True)
        template.fill("{mod_id},{version},{filename}")
        control("save", "Save…").expect_disabled()
        control("copy", "Copy").expect_disabled()
        control("preview", "Preview").click()
        control("status", "Preview ready.").wait_until_visible()
        control("save", "Save…").click()
        print("Export QA native cancel", flush=True)
        ax.get_by_role("AXButton", name="Save").wait_until_actionable()
        ui.key("esc")
        control("save", "Save…").wait_until_actionable()
        guest_check(ui, base + 'test ! -e mods/mod-list.txt\n', "Canceling Save wrote a file")
        control("save", "Save…").click()
        print("Export QA native save", flush=True)
        ax.get_by_role("AXButton", name="Save").click()
        control("status", "Mod metadata saved.").wait_until_visible()
        guest_check(ui, base + r'''
            test "$(cat mods/mod-list.txt)" = 'wooljuniper,1.0,Juniper.jar'
            cmp -s export-fixture/Juniper.jar mods/Juniper.jar
            cmp -s export-fixture/Yarrow.jar mods/Yarrow.jar
            test "$(cat mods/check)" = original
        ''', "The saved custom template or the tagged installed archives did not match")

        control("close").click()
        for prefix in ("core-mod", "nil-mod"):
            print("Export QA " + prefix, flush=True)
            ax.get_by_id(prefix + "-tab").click()
            ax.get_by_id(prefix + "-row/0").wait_until_visible()
            launch.click()
            control("status", "Preview ready.").wait_until_visible()
            control("output").wait_until_visible()
            control("close").click()
