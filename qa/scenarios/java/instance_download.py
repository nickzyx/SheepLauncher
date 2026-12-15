# SPDX-License-Identifier: GPL-3.0-only

"""Install a compatible Java runtime and apply it to a tagged instance draft."""

from .instance_detect import guest_check
from .instance_memory_notice import open_java, save
from ..instance_management.copy import fixture


INDEX = r'''
    list_runtimes() {
        for path in "$java"/* "$java"/.[!.]*; do
            [[ -e "$path" || -L "$path" ]] || continue
            printf '%s\n' "${path##*/}"
        done | LC_ALL=C sort
    }
'''


def editor_close_position(ui, preferences=False):
    from io import BytesIO
    from PIL import Image
    import time
    mode = "prefs-close" if preferences else "editor-close"
    x,y = map(int, ui.shell('"$HOME/SheepQA/runtime/window-bounds" ' + mode).split())
    ui.words()
    image = Image.open(BytesIO(ui.frame)).convert("RGB")
    candidates = []
    for i in range(x-9,x+18):
        for j in range(y-7,y+19):
            r,g,b = image.getpixel((i,j))
            if r > 175 and r > g+60 and r > b+60:
                candidates.append((i,j))
    if len(candidates) < 12:
        raise AssertionError("Missing native editor close control")
    return tuple(round(sum(a)/len(a)) for a in zip(*candidates))


def exercise(ui, app, cancel_only=False):
    with fixture(ui, app, "java_download") as root:
        base = root + r'''
            cfg=WoolSource/instance.cfg
            original="WoolSource/managed-before"
            current="WoolSource/managed-after"
            java="$HOME/SheepQA/sheep/java"
            global="$HOME/SheepQA/sheep/sheeplauncher.cfg"
            jar="$HOME/SheepQA/runtime/SheepLauncher.app/Contents/MacOS/jars/JavaCheck.jar"
            test -f "WoolSource/$tag" && test -f "$cfg" && test ! -L "$cfg"
            test -f "$global" && test ! -L "$global" && test ! -L "$java" && test -f "$jar"
            if grep -q '^JavaDir=' "$global" && ! grep -qx 'JavaDir=java' "$global"; then exit 61; fi
        ''' + INDEX
        guest_check(ui, base + r'''
            list_runtimes > "$original"
            (grep '^JavaPath=' "$global" || true) > WoolSource/global-java-before
            printf 'OverrideJavaLocation=true\nJavaPath=\nAutomaticJava=true\n' >> "$cfg"
            printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1","important":true}]}' > WoolSource/mmc-pack.json
        ''')
        try:
            ax = open_java(ui, app)
            panel = ax.within("java-download-catalog")
            opener = ax.get_by_id("instance-java-open-download")
            refresh = panel.get_by_id("java-catalog-refresh")
            compatible = panel.get_by_id("java-catalog-major/21")

            if not {"AXButton","AXPress","id"}.issubset(opener.inspect()):
                raise AssertionError("Expected an accessible instance downloader")
            print("Java download opener ready.", flush=True)
            opener.click()
            compatible.wait_until_actionable(90)
            panel.get_by_id("java-catalog-recommended").expect_checked()
            panel.get_by_id("java-catalog-major/17").expect_absent()
            panel.get_by_id("java-catalog-close").click()
            ax.get_by_id("java-download-catalog").expect_absent()
            ax.get_by_id("instance-java-executable").run("value", value="")
            ax.get_by_id("save-settings").expect_disabled()
            guest_check(ui, base + r'''
                list_runtimes > "$current"
                cmp -s "$original" "$current" || exit 62
            ''')

            print("Java download compatible and cancel verified.", flush=True)
            if cancel_only:
                ui.stop(app, menu=False)
                return
            opener.click()
            refresh.wait_until_actionable(90)
            compatible.click()
            install = panel.get_by_id("java-catalog-install/0")
            install.wait_until_actionable(90)
            position = editor_close_position(ui)
            install.click()
            print("Java download install requested.", flush=True)
            busy = ax.get_by_id("java-catalog-transfer-status")
            busy.wait_until_visible(10)
            ui.screen.mouseMove(*position)
            ui.screen.mousePress(1)
            busy.wait_until_visible(2)
            refresh.expect_disabled()
            install.expect_disabled()
            ax.get_by_id("test-java", name="Test Java").expect_disabled()
            print("Java download native close blocked, controls disabled.", flush=True)
            ax.get_by_id(
                "settings-feedback",
                name="Java installation completed. Save Changes to use it for this instance.",
            ).wait_until_visible(90)
            ax.get_by_id("java-download-catalog").expect_absent()
            print("Java download install reported.", flush=True)
            installed = guest_check(ui, base + r'''
                list_runtimes > "$current"
                name=$(LC_ALL=C comm -13 "$original" "$current")
                case "$name" in ""|.*|*/*|*$'\n'*) exit 63 ;; esac
                test -d "$java/$name" && test ! -L "$java/$name" &&
                    test -f "$java/$name/.sheep-installed" && test -x "$java/$name/bin/java" || exit 64
                "$java/$name/bin/java" -jar "$jar" | grep -Eq '^java.version=21([.+-]|$)' || exit 65
                ! grep -q '^JavaPath=.' "$cfg" || exit 66
                grep -iqx AutomaticJava=true "$cfg" || exit 67
                printf '%s' "$java/$name/bin/java"
            ''')
            ax.get_by_id("instance-java-executable").run("value", value=installed)
            print("Java download executable verified.", flush=True)
            save(ax)
            ui.stop(app, menu=False)
            guest_check(ui, base + r'''
                list_runtimes > "$current"
                name=$(LC_ALL=C comm -13 "$original" "$current")
                grep -Fxq "JavaPath=$java/$name/bin/java" "$cfg" || exit 68
                grep -iqx AutomaticJava=false "$cfg" || exit 69
                (grep '^JavaPath=' "$global" || true) > WoolSource/global-java-after
                cmp -s WoolSource/global-java-before WoolSource/global-java-after || exit 70
            ''')
            ax = open_java(ui, app)
            ax.get_by_id("instance-java-executable").run("value", value=installed)
            guest_check(ui, base + 'cp "$cfg" WoolSource/cfg-before-duplicate')
            ax.get_by_id("instance-java-open-download").click()
            panel = ax.within("java-download-catalog")
            panel.get_by_id("java-catalog-major/21").click(90)
            panel.get_by_id("java-catalog-install/0").click(90)
            ax.get_by_id("settings-feedback", name="A Java installation with this name already exists.").wait_until_visible(20)
            panel.get_by_id("java-catalog-close").click()
            ax.get_by_id("instance-java-executable").run("value", value=installed)
            ax.get_by_id("save-settings").expect_disabled()
            ui.stop(app, menu=False)
            guest_check(ui, base + r"""
                cmp -s "$cfg" WoolSource/cfg-before-duplicate || exit 75
                list_runtimes > WoolSource/duplicate
                cmp -s "$current" WoolSource/duplicate || exit 76
            """)
            print("Java download duplicate refused and configuration unchanged.", flush=True)
            print("Compatible instance Java catalog, actual runtime, draft assignment and restart verified.",
                  flush=True)
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            guest_check(ui, base + r'''
                list_runtimes > "$current"
                LC_ALL=C comm -13 "$original" "$current" > WoolSource/managed-new
                while IFS= read -r name; do
                    case "$name" in
                        .sheep-java-??????) ;;
                        ""|.*|*/*) exit 71 ;;
                        *) test -f "$java/$name/.sheep-installed" || exit 71 ;;
                    esac
                    test -d "$java/$name" && test ! -L "$java/$name" || exit 71
                    if /usr/sbin/lsof -t +D "$java/$name" >/dev/null 2>&1; then exit 72; fi
                    rm -rf -- "$java/$name"
                done < WoolSource/managed-new
                list_runtimes > "$current"
                cmp -s "$original" "$current" || exit 73
            ''')
