# SPDX-License-Identifier: GPL-3.0-only
"""Use real AppKit drops and LaunchServices, then check Sheep AX and disk state."""
import shlex
import subprocess
import time

from ..instance_content.resource_drag_drop import drag
from .archives import check, persisted, prepare_archive, sample, unchanged
from .live_archives import sample as catalog_sample
from .platform_archives import URL, verify_download


def drop(ui, value, *, cancel=False):
    command = 'exec "$HOME/SheepQA/runtime/pack-drag" ' + shlex.quote(value)
    with subprocess.Popen([*ui.remote, command], stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, text=True) as source:
        x, y, tx, ty = map(int, source.stdout.readline().split())
        time.sleep(.4)
        drag(ui, (x, y), (tx, ty), cancel=cancel)
        if source.wait(timeout=8):
            raise AssertionError("Native drag source did not finish")


def cancel_draft(ax):
    ax.get_by_id("close-dialog", name="Cancel").click()
    ax.get_by_id("creation-dialog").expect_absent()


def archives(ui, app):
    for mrpack in (False, True):
        with sample(ui, app) as (ax, base, key):
            prepare_archive(ui, base, mrpack=mrpack)
            name = key + (".mrpack" if mrpack else ".zip")
            path = f"/tmp/{key}/{name}"
            if not mrpack:
                library = ax.get_by_id("pane/0/library", name="Installed instances")
                if not {"AXGroup", "id"}.issubset(library.inspect()):
                    raise AssertionError("Missing accessible library drop target")
                drop(ui, path, cancel=True)
                ax.get_by_id("creation-dialog").expect_absent()
                unchanged(ui, base)
                drop(ui, f"/tmp/{key}/unsupported.txt")
                ax.get_by_id("launcher-error", name="Choose a Modrinth .mrpack or a Prism, MultiMC or CurseForge ZIP.").wait_until_visible()
                ax.get_by_id("creation-dialog").expect_absent()
                unchanged(ui, base)
                drop(ui, "http://example.invalid/archive.zip")
                ax.get_by_id("launcher-error", name="Use a direct HTTPS download link without credentials. Import CurseForge files from disk.").wait_until_visible()
                ax.get_by_id("creation-dialog").expect_absent()
                unchanged(ui, base)
                drop(ui, URL)
                ax.get_by_id("import-url-address", name="Archive URL").wait_until_visible()
                ax.get_by_id("confirm-dialog", name="Import Instance").wait_until_actionable()
                cancel_draft(ax)
                unchanged(ui, base)
                drop(ui, path)
                ax.get_by_id("import-file-name", name=name).wait_until_visible()
                cancel_draft(ax)
                unchanged(ui, base)
            drop(ui, path)
            ax.get_by_id("import-file-name", name=name).wait_until_visible()
            ax.get_by_id("import-url-name", name="Instance name").run("value", value=key)
            ax.get_by_id("confirm-dialog", name="Import Instance").click()
            persisted(ui, app, ax, base, key, mrpack, saves=not mrpack)

    # URL values are private in AX. Confirm the dropped URL through its installed bytes.
    with catalog_sample(ui, app, "modrinth") as (ax, base, key):
        drop(ui, URL)
        dialog = ax.within("creation-dialog")
        dialog.get_by_id("import-url-name", name="Instance name").fill(key)
        submit = dialog.get_by_id("confirm-dialog", name="Import Instance")
        cancel = dialog.get_by_id("close-dialog", name="Cancel")
        verify_download(ui, app, ax, base, key, dialog, submit, cancel)


def review(ax, title, *, before_cancel=None):
    ax.get_by_id("creation-source/modrinth", name="Modrinth, selected").wait_until_visible(60)
    ax.get_by_id("pack-project-name", name=title).wait_until_visible(50)
    ax.get_by_id("pack-version/0").wait_until_actionable(45)
    ax.get_by_id("confirm-dialog", name="Create Instance").wait_until_actionable(45)
    if before_cancel:
        before_cancel()
        time.sleep(1)
        ax.get_by_id("pack-project-name", name=title).wait_until_visible()
        # A queued link may open the next draft before the next AX request.
        ax.get_by_id("close-dialog", name="Cancel").click()
    else:
        cancel_draft(ax)


def project(ui, app):
    with sample(ui, app) as (ax, base, _):
        drop(ui, "modrinth://modpack/BYfVnHa7")
        review(ax, "Simply Optimized")
        unchanged(ui, base)


def links(ui, app):
    with sample(ui, app) as (ax, base, _):
        ui.stop(app, menu=False)
        # Target only the QA bundle. Do not change the user's default URL handler.
        launch = r'''
            set -eu
            cd "$HOME/SheepQA/runtime"
            plutil -extract CFBundleURLTypes xml1 -o - SheepLauncher.app/Contents/Info.plist |
                grep -q '<string>modrinth</string>'
            exec /usr/bin/open -W -a "$PWD/SheepLauncher.app" \
                --env SHEEP_DATA_DIR="$HOME/SheepQA/sheep" \
                --env DYLD_FRAMEWORK_PATH="$PWD/lib" --env DYLD_LIBRARY_PATH="$PWD/lib" \
                --env QT_PLUGIN_PATH="$PWD/plugins" --env QT_QPA_PLATFORM_PLUGIN_PATH="$PWD/plugins/platforms" \
                'modrinth://modpack/fabulously-optimized'
        '''
        ui.process = subprocess.Popen([*ui.remote, launch], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        send = '/usr/bin/open -a "$HOME/SheepQA/runtime/SheepLauncher.app" '
        review(ax, "Fabulously Optimized", before_cancel=lambda:
               check(ui, send + 'modrinth://modpack/sop/', "Could not deliver warm link"))
        review(ax, "Simply Optimized")
        unchanged(ui, base)
        check(ui, send + 'modrinth://mod/sodium', "Could not deliver unsupported URL")
        ax.get_by_id("launcher-error", name="Unsupported Modrinth link. Use modrinth://modpack/<project>.").wait_until_visible()
        ax.get_by_id("creation-dialog").expect_absent()
        check(ui, send + 'modrinth://modpack/sodium', "Could not deliver non-pack project")
        ax.get_by_id("pack-status", name="Choose a Modrinth modpack project.").wait_until_visible(45)
        ax.get_by_id("pack-retry", name="Retry").wait_until_actionable()
        ax.get_by_id("confirm-dialog").expect_disabled()
        cancel_draft(ax)
        unchanged(ui, base)
