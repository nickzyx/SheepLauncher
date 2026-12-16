# SPDX-License-Identifier: GPL-3.0-only
"""Isolate the original cache before exercising the library action."""
import subprocess
import uuid

from . import library_menu


def retry_backend(ui, app):
    # Point only this process at a non-executable fixture, then link the staged binary.
    guard = r"""
        set -eu
        cd "$HOME/SheepQA/runtime"
        test -f ../.guest-only && test -x SheepLauncher.app/Contents/MacOS/sheep-backend
    """ + "fixture=.qa-retry-" + uuid.uuid4().hex + "\n"
    ui.shell(guard + 'umask 077; mkdir "$fixture"; touch "$fixture/sheep-backend"')
    try:
        command = guard + r"""
            export SHEEP_BACKEND="$PWD/$fixture/sheep-backend"
            exec /bin/bash guest.sh sheep
        """
        ui.process = subprocess.Popen([*ui.remote, command], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        ax = ui.ax(app)
        dialog = ax.within("launcher-error-dialog")
        dialog.get_by_id("launcher-error").wait_until_visible(45)
        retry = dialog.get_by_id("refresh-library", name="Retry")
        if not {"AXButton", "id", "AXPress"}.issubset(retry.wait_until_actionable().inspect()):
            raise AssertionError("Retry must expose an accessible button")
        ui.shell(guard + r"""
            test -f "$fixture/sheep-backend" && test ! -s "$fixture/sheep-backend"
            ln -s "$PWD/SheepLauncher.app/Contents/MacOS/sheep-backend" "$fixture/ready"
            mv -f "$fixture/ready" "$fixture/sheep-backend"
        """)
        retry.click()
        ax.get_by_id("launcher-error-dialog").expect_absent()
        ax.get_by_id("instance/Seed").wait_until_visible(45)
        ax.get_by_id("pane/0/library").wait_until_actionable()
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        ui.shell(guard + r"""
            test -d "$fixture" && test ! -L "$fixture"
            if test -L "$fixture/ready"; then unlink "$fixture/ready"; fi
            if test -L "$fixture/sheep-backend" || test ! -s "$fixture/sheep-backend"; then
                unlink "$fixture/sheep-backend"
            fi
            rmdir "$fixture"
        """)


def exercise(ui, app):
    retry_backend(ui, app)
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
        ax.get_by_id("pane/0/library").wait_until_actionable()
        ax.get_by_id("library-status").expect_absent()
        ax.get_by_id("launcher-error-dialog").expect_absent()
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
        close = ax.within("launcher-error-dialog").get_by_id("launcher-error-close", name="Done")
        if not {"AXButton", "id", "AXPress"}.issubset(close.wait_until_actionable().inspect()):
            raise AssertionError("The launcher error must be dismissible by accessibility")
        close.click()
        ax.get_by_id("launcher-error-dialog").expect_absent()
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
