# SPDX-License-Identifier: GPL-3.0-only
"""Verify template availability, draft cancellation, and independent instance files in Sheep."""

from contextlib import contextmanager
import uuid

from ax import AXError

from .creation_icon import open_form


@contextmanager
def template_fixture(ui, app):
    prefix = "wooltemplate" + uuid.uuid4().hex[:14]
    base = f"prefix={prefix}\n" + r'''
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only && test ! -L instances
        prefs=sheeplauncher.cfg
        guard="instances/.$prefix"
        template="$guard/template"
        test -f "$prefs" && test ! -L "$prefs" && test ! -L "$guard"
    '''
    ui.shell(base + r'''
        mkdir "$guard"
        touch "$guard/$prefix"
        sed -n '/^TemplateDir=/p; /^LastUsedInstDirForNewInstance=/p' "$prefs" > "$guard/original"
    ''')
    try:
        ui.shell(base + r'''
            test "$(head -1 "$prefs")" = '[General]'
            sed -i '' '/^TemplateDir=/d; /^LastUsedInstDirForNewInstance=/d' "$prefs"
            printf 'TemplateDir=%s\n' "$template" > "$guard/configured-template"
            sed -i '' "1r $guard/configured-template" "$prefs"
        ''')
        yield base, prefix
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        ui.shell(base + r'''
            test -f "$guard/$prefix" && test ! -L "$guard/original"
            sed -i '' '/^TemplateDir=/d; /^LastUsedInstDirForNewInstance=/d' "$prefs"
            sed -i '' "1r $guard/original" "$prefs"
            sed -n '/^TemplateDir=/p; /^LastUsedInstDirForNewInstance=/p' "$prefs" | cmp -s "$guard/original" - || exit 88
            for suffix in cancel copied blank stale swapped linked; do
                item="instances/$prefix-$suffix"
                if [[ -e "$item" || -L "$item" ]]; then
                    test -d "$item" && test ! -L "$item" && test ! -L "$item/instance.cfg"
                    grep -Fxq "name=$prefix-$suffix" "$item/instance.cfg"
                    rm -rf -- "$item"
                fi
            done
            rm -rf -- "$guard"
        ''')


def unchecked(control):
    try:
        control.run("checked", timeout=0)
    except AXError as error:
        if error.reason == "unchecked":
            return
        raise
    raise AssertionError("Expected the instance template checkbox to be off.")


def exercise(ui, app):
    with template_fixture(ui, app) as (base, prefix):
        ui.launch(app)
        ax = ui.ax(app)
        template = ax.get_by_id("creation-use-template", name="Use instance template")
        open_form(ui, ax, prefix + "-cancel")
        template.expect_disabled()
        print("Template unavailable state verified.", flush=True)
        unchecked(template)
        ax.get_by_id("close-dialog").click()
        template.expect_absent()
        ui.shell(base + r'''
            test ! -e "instances/$prefix-cancel"
            mkdir -p "$template/config"
            printf 'wool template content' > "$template/config/qa.txt"
            printf 'hidden template content' > "$template/.wool-hidden"
        ''')

        open_form(ui, ax, prefix + "-cancel")
        if not {"AXCheckBox", "id", "AXPress"}.issubset(template.inspect()):
            raise AssertionError("Expected an actionable template checkbox.")
        template.expect_checked()
        template.click()
        unchecked(template)
        ax.get_by_id("close-dialog").click()
        template.expect_absent()

        print("Template default and cancellation verified.", flush=True)
        name = prefix + "-copied"
        submit = open_form(ui, ax, name)
        template.expect_checked()
        submit.click()
        ax.get_by_id("instance/" + name).wait_until_visible(60)

        print("Template enabled creation verified.", flush=True)
        name = prefix + "-blank"
        submit = open_form(ui, ax, name, palette=True)
        template.expect_checked()
        template.click()
        unchecked(template)
        submit.click()
        ax.get_by_id("instance/" + name).wait_until_visible(60)

        print("Template opt-out creation verified.", flush=True)
        submit = open_form(ui, ax, prefix + "-stale")
        template.expect_checked()
        ui.shell(base + 'mv "$template" "$guard/held"')
        submit.click()
        ax.get_by_id("creation-error", name="The configured instance template is unavailable.").wait_until_visible()
        ax.get_by_id("close-dialog").click()
        ui.shell(base + 'mv "$guard/held" "$template"')
        print("Template missing on submit refused.", flush=True)
        submit = open_form(ui, ax, prefix + "-swapped")
        template.expect_checked()
        ui.shell(base + """
            mv "$template" "$guard/held"
            mkdir "$template"
            printf 'other' > "$template/replacement"
        """)
        submit.click()
        ax.get_by_id("creation-error", name="The configured instance template is unavailable.").wait_until_visible()
        ax.get_by_id("close-dialog").click()
        ui.shell(base + """
            test ! -e "instances/$prefix-swapped"
            test "$(cat "$template/replacement")" = other
            mv "$template" "$guard/replacement"
            mv "$guard/held" "$template"
            printf 'tagged target' > "$guard/target"
            ln -s "$PWD/$guard/target" "$template/config/unsafe"
            (cd instances/.tmp && ls -A | LC_ALL=C sort) > "$guard/staging-before"
        """)
        print("Template same-path replacement refused.", flush=True)
        submit = open_form(ui, ax, prefix + "-linked")
        template.expect_checked()
        submit.click()
        ax.get_by_id("creation-error", name="The configured instance template is unavailable or unsafe to copy.").wait_until_visible(30)
        ax.get_by_id("close-dialog").click()
        ui.shell(base + """
            test ! -e "instances/$prefix-linked"
            test -L "$template/config/unsafe"
            test "$(cat "$guard/target")" = "tagged target"
            (cd instances/.tmp && ls -A | LC_ALL=C sort) > "$guard/staging-after"
            cmp -s "$guard/staging-before" "$guard/staging-after"
        """)
        print("Template symlink refused and staging unchanged.", flush=True)
        ui.stop(app, menu=False)

        ui.launch(app)
        ax.get_by_id("instance/" + prefix + "-copied").wait_until_visible(45)
        ax.get_by_id("instance/" + prefix + "-blank").wait_until_visible()
        ui.stop(app, menu=False)
        ui.shell(base + r'''
            copied="instances/$prefix-copied/minecraft"
            blank="instances/$prefix-blank/minecraft"
            test -f "instances/$prefix-copied/mmc-pack.json"
            test -f "instances/$prefix-blank/mmc-pack.json"
            test ! -e "instances/$prefix-cancel" && test ! -e "instances/$prefix-stale"
            test ! -L "$copied/config/qa.txt" && test ! -L "$copied/.wool-hidden"
            cmp -s "$template/config/qa.txt" "$copied/config/qa.txt"
            cmp -s "$template/.wool-hidden" "$copied/.wool-hidden"
            test ! "$template/config/qa.txt" -ef "$copied/config/qa.txt"
            test ! -e "$blank/config/qa.txt" && test ! -e "$blank/.wool-hidden"
        ''')
        print("Template defaults, opt-out, cancellation, and independent files verified.", flush=True)
