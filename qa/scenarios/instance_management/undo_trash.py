# SPDX-License-Identifier: GPL-3.0-only
"""Restore a tagged Sheep instance, group, save and registered shortcut."""
import uuid
from . import shortcut, shortcut_delete
from .copy import fixture


def exercise(ui, app):
    with fixture(ui, app, "shortcut") as root:
        ident = uuid.uuid4().hex
        name = "WoolUndo" + ident[:8]
        base = root + "id=" + ident + r'''
            bundle="$HOME/Desktop/WoolUndo${id:0:8}.app"
            script="$bundle/Contents/MacOS/Run.command"
            cfg=WoolSource/instance.cfg
            groups=../instgroups.json
            settings="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
        '''
        ui.shell(base + r'''
            [[ ! -e "$bundle" && ! -L "$bundle" ]] || exit 50
            for file in "$groups" "$settings"; do
                [[ ! -L "$file" && ! -e "$file.$tag" && ! -L "$file.$tag" ]] || exit 51
                if [[ -e "$file" ]]; then test -f "$file"; cp -p "$file" "$file.$tag"; fi
            done
        ''')
        try:
            ui.shell(base + r'''
                printf 'uuid=%s\n' "$id" >> "$cfg"
                printf '%s\n' '{"formatVersion":"1","groups":{"WoolUndo":{"hidden":false,"instances":["WoolSource"]}}}' > "$groups"
            ''')
            shortcut.create(ui, base, app, "delete", name=name)
            ui.launch(app)
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").wait_until_visible(45)
            undo = ax.get_by_id("undo-instance-trash")
            undo.expect_absent()
            shortcut_delete.confirm(ui, app, base, cancel=False)
            undo.wait_until_actionable(25)
            ax.get_by_id("instance/WoolSource").expect_absent()
            ui.shell(base + '[[ ! -e WoolSource && ! -e "$bundle" ]] || exit 52')
            undo.click()
            ax.get_by_id("library-status", name="Instance restored from Trash.").wait_until_visible(25)
            ax.get_by_id("instance/WoolSource").wait_until_visible()
            undo.expect_absent()
            ui.stop(app, menu=False)
            ui.launch(app)
            ax.get_by_id("instance/WoolSource").wait_until_visible(45)
            undo.expect_absent()
            ui.stop(app, menu=False)
            shortcut.verify(ui, base, app, "delete")
            ui.shell(base + r'''
                test -f "WoolSource/$tag" && test -f Seed/instance.cfg && test -x "$script" || exit 53
                test "$(cat WoolSource/.minecraft/saves/Example/check)" = original
                test "$(plutil -extract groups.WoolUndo.instances.0 raw "$groups")" = WoolSource
            ''')
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            ui.shell(base + r'''
                for file in "$groups" "$settings"; do
                    test ! -L "$file" && test ! -L "$file.$tag" || exit 54
                    if [[ -f "$file.$tag" ]]; then mv -f "$file.$tag" "$file"; else rm -f -- "$file"; fi
                done
                if [[ -d "$bundle" && ! -L "$bundle" && -f "$script" ]] && grep -Fq "$id" "$script"; then
                    rm -rf -- "$bundle"
                fi
            ''')
