# SPDX-License-Identifier: GPL-3.0-only
"""Verify creation into a configured instance folder and the remembered choice."""

from contextlib import contextmanager
import uuid

from .creation_icon import open_form


@contextmanager
def configured_root(ui, app, prefix_type):
    prefix = prefix_type + uuid.uuid4().hex[:12]
    base = f"prefix={prefix}\n" + r'''
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only && test -f instances/Seed/instance.cfg
        prefs=sheeplauncher.cfg
        guard=".$prefix"
        extra="$prefix-root"
        test -f "$prefs" && test ! -L "$prefs" && test ! -L instances
        test ! -L "$guard" && test ! -L "$extra"
    '''
    ui.shell(base + r'''
        mkdir "$guard"
        sed -n '/^AdditionalInstanceDirs=/p; /^LastUsedInstDirForNewInstance=/p' "$prefs" > "$guard/roots"
        mkdir "$extra"
        touch "$extra/$prefix"
    ''')
    try:
        ui.shell(base + r'''
            test "$(head -1 "$prefs")" = '[General]'
            sed -i '' '/^AdditionalInstanceDirs=/d; /^LastUsedInstDirForNewInstance=/d' "$prefs"
            printf 'AdditionalInstanceDirs=[\\"%s\\"]\n' "$extra" > "$guard/configured-roots"
            sed -i '' "1r $guard/configured-roots" "$prefs"
        ''')
        yield base, prefix
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        ui.shell(base + r'''
            test -f "$guard/roots" && test ! -L "$guard/roots"
            sed -i '' '/^AdditionalInstanceDirs=/d; /^LastUsedInstDirForNewInstance=/d' "$prefs"
            sed -i '' "1r $guard/roots" "$prefs"
            sed -n '/^AdditionalInstanceDirs=/p; /^LastUsedInstDirForNewInstance=/p' "$prefs" | cmp -s "$guard/roots" - || exit 88
            for root in "$extra" "$guard/held"; do
                if [[ -e "$root" ]]; then
                    test ! -L "$root" && test -f "$root/$prefix"
                    chmod u+rwx "$root"
                    rm -rf -- "$root"
                fi
            done
            rm -rf -- "$guard"
        ''')


def root_menu(ax):
    ax.get_by_id("creation-root").click()


def choose_extra(ax):
    extra = ax.get_by_id("creation-root/1")
    extra.wait_until_actionable()
    if not {"AXRadioButton", "id", "AXPress"}.issubset(extra.inspect()):
        raise AssertionError("Expected an identified instance folder radio button.")
    extra.click()
    root_menu(ax)
    extra.expect_checked()
    root_menu(ax)


def exercise(ui, app):
    with configured_root(ui, app, "woolroot") as (base, prefix):
        ui.launch(app)
        ax = ui.ax(app)
        primary = ax.get_by_id("creation-root/0")
        extra = ax.get_by_id("creation-root/1")

        open_form(ui, ax, prefix + "-cancel")
        root_menu(ax)
        primary.expect_checked()
        print("Folder QA primary checked.", flush=True)
        choose_extra(ax)
        ax.get_by_id("close-dialog").click()
        extra.expect_absent()
        ui.shell(base + 'test ! -e "$extra/$prefix-cancel" && test ! -e "instances/$prefix-cancel"')

        print("Folder QA canceled selection.", flush=True)
        submit = open_form(ui, ax, prefix + "-stale")
        root_menu(ax)
        primary.expect_checked()
        print("Folder QA primary checked.", flush=True)
        choose_extra(ax)
        ui.shell(base + 'mv "$extra" "$guard/held"')
        submit.click()
        ax.get_by_id("creation-error", name="The selected instance folder is no longer available.").wait_until_visible()
        ax.get_by_id("close-dialog").click()
        ui.shell(base + 'mv "$guard/held" "$extra"')

        print("Folder QA stale rejection verified.", flush=True)
        name = prefix + "-saved"
        submit = open_form(ui, ax, name, palette=True)
        root_menu(ax)
        primary.expect_checked()
        print("Folder QA primary checked.", flush=True)
        choose_extra(ax)
        submit.click()
        ax.get_by_id("instance/" + name).wait_until_visible(60)
        ui.stop(app, menu=False)
        ui.shell(base + r'''
            grep -Fxq "name=$prefix-saved" "$extra/$prefix-saved/instance.cfg"
            test -f "$extra/$prefix-saved/mmc-pack.json"
            test ! -e "instances/$prefix-saved"
            test ! -e "instances/$prefix-cancel" && test ! -e "$extra/$prefix-cancel"
            test ! -e "instances/$prefix-stale" && test ! -e "$extra/$prefix-stale"
        ''')

        print("Folder QA extra root persisted files.", flush=True)
        ui.launch(app)
        ax.get_by_id("instance/" + name).wait_until_visible(45)
        open_form(ui, ax, prefix + "-cancel")
        root_menu(ax)
        extra.expect_checked()
        root_menu(ax)
        ax.get_by_id("close-dialog").click()
        ui.stop(app, menu=False)

        ui.shell(base + """
            mkdir -p "$extra/.tmp"
            test -d "$extra/.tmp" && test ! -L "$extra/.tmp" || exit 91
            mv "$extra/.tmp" "$guard/real-staging"
            mkdir "$guard/linked-staging"
            ln -s "$PWD/$guard/linked-staging" "$extra/.tmp"
        """)
        ui.launch(app)
        open_form(ui, ax, prefix + "-cancel")
        root_menu(ax)
        primary.expect_checked()
        print("Folder QA primary checked.", flush=True)
        extra.expect_absent()
        root_menu(ax)
        ax.get_by_id("close-dialog").click()
        ui.stop(app, menu=False)
        ui.shell(base + """
            test -L "$extra/.tmp" && test -z "$(ls -A "$guard/linked-staging")" || exit 92
            unlink "$extra/.tmp"
            mv "$guard/real-staging" "$extra/.tmp"
        """)
        print("Folder QA linked staging excluded.", flush=True)

        ui.shell(base + '''sed -i '' '/^AdditionalInstanceDirs=/d' "$prefs"''')
        ui.launch(app)
        open_form(ui, ax, prefix + "-cancel")
        root_menu(ax)
        primary.expect_checked()
        print("Folder QA primary checked.", flush=True)
        extra.expect_absent()
        root_menu(ax)
        ax.get_by_id("close-dialog").click()
        ui.stop(app, menu=False)
        print("Selected root, restart default, stale destination, and cancellation verified.", flush=True)
