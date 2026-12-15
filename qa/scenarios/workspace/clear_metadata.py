# SPDX-License-Identifier: GPL-3.0-only
"""Isolate the original cache before exercising the library action."""
import uuid

from . import library_menu


def exercise(ui, app):
    base = r'''
        set -eu
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only && test -f instances/Seed/instance.cfg
    ''' + "backup=.qa-meta-" + uuid.uuid4().hex + "\n"
    ui.shell(base + r'''
        test ! -L meta && test ! -L metacache
        mkdir "$backup"
        if test -e meta; then mv meta "$backup/"; fi
        if test -e metacache; then mv metacache "$backup/"; fi
    ''')
    try:
        ui.shell(base + r'''
            mkdir -p meta/example
            echo fixture > meta/example/index.json
            cat > metacache <<'INDEX'
{"version":"1","entries":[{"base":"meta","path":"example/index.json"},{"base":"libraries","path":"qa-unrelated.jar"}]}
INDEX
            mkdir "$backup/target"
            echo keep > "$backup/target/keep"
            ln -s "$PWD/$backup/target/keep" meta/link
        ''')
        ui.launch(app)
        ax = ui.ax(app)
        ax.get_by_id("instance/Seed").wait_until_visible(45)
        library_menu(ax, "clear-metadata", "Clear Metadata Cache")
        ax.get_by_id("library-status", name="Metadata cache cleared.").wait_until_visible()
        ui.stop(app, menu=False)
        ui.shell(base + r'''
            test ! -e meta/example && test ! -L meta/link
            test "$(cat "$backup/target/keep")" = keep
            test -f metacache
            grep -q qa-unrelated.jar metacache
            if grep -Eq '"base"[[:space:]]*:[[:space:]]*"meta"' metacache; then exit 75; fi
        ''')
        ui.launch(app)
        ax.get_by_id("instance/Seed").wait_until_visible(45)
        ui.shell(base + r'''
            test ! -e meta/example
            mv meta "$backup/empty"
            ln -s "$PWD/$backup/target" meta
        ''')
        library_menu(ax, "clear-metadata", "Clear Metadata Cache")
        ax.get_by_id("launcher-error", name="Could not clear metadata. Close Sheep and check the meta folder and metacache file permissions.").wait_until_visible()
        ui.shell(base + 'test -L meta && test "$(cat "$backup/target/keep")" = keep')
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        ui.shell(base + r'''
            test -d "$backup" && test ! -L "$backup"
            if test -L meta; then unlink meta; elif test -d meta; then mv meta "$backup/disposable"; fi
            if test -f metacache; then mv metacache "$backup/index"; fi
            for item in meta metacache; do
                if test -e "$backup/$item"; then mv "$backup/$item" .; fi
            done
            rm -rf -- "$backup"
        ''')
