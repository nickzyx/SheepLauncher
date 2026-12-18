# SPDX-License-Identifier: GPL-3.0-only

"""Cancel a real Java transfer and verify that no runtime is published."""

from .instance_detect import guest_check
from .instance_download import INDEX, editor_close_position
from .instance_memory_notice import open_java
from ..instance_management.copy import fixture
from ..launcher_settings import open_page


def exercise(ui, app, *, instance):
    with fixture(ui, app, "java_abort") as root:
        base = root + r'''
            cfg=WoolSource/instance.cfg
            prefs="$HOME/SheepQA/sheep/sheeplauncher.cfg"
            java="$HOME/SheepQA/sheep/java"
            before=WoolSource/java-before
            after=WoolSource/java-after
            test -f "WoolSource/$tag" && test -f "$cfg" && test ! -L "$cfg"
            test -f "$prefs" && test ! -L "$prefs" && test ! -L "$java"
            if grep -q '^JavaDir=' "$prefs" && ! grep -qx 'JavaDir=java' "$prefs"; then exit 61; fi
        ''' + INDEX
        guest_check(ui, base + r'''
            printf 'OverrideJavaLocation=true\nJavaPath=\nAutomaticJava=true\n' >> "$cfg"
            printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1","important":true}]}' > WoolSource/mmc-pack.json
            list_runtimes > "$before"
            (grep -E '^(JavaPath|AutomaticJavaSwitch)=' "$prefs" || true) > WoolSource/prefs-before
            grep -E '^(OverrideJavaLocation|JavaPath|AutomaticJava)=' "$cfg" | LC_ALL=C sort > WoolSource/instance-before
        ''')
        try:
            if instance:
                ax = open_java(ui, app)
                ax.get_by_id("instance-java-open-download").click()
            else:
                ui.launch(app)
                open_page(ui, app, "Java")
                print("Opened Java Preferences through the existing in-memory visual navigation.", flush=True)
                ax = ui.ax(app)
                ax.get_by_id("manage-java-download").click(45)

            panel = ax.within("java-download-catalog")
            refresh = panel.get_by_id("java-catalog-refresh")
            refresh.wait_until_actionable(90)
            if not instance:
                panel.get_by_id("java-catalog-provider/adoptium").click()
            panel.get_by_id("java-catalog-major/21").click(90)
            if instance:
                build = panel.get_by_id("java-catalog-install/0")
            else:
                panel.get_by_id("java-catalog-release/0").click(90)
                build = panel.get_by_id("java-catalog-download")
            build.wait_until_actionable(90)
            if not instance:
                position = editor_close_position(ui, preferences=True)
            guest_check(ui, base + r"""
                grep -iqx 'OverrideJavaLocation=true' "$cfg" || exit 74
                ! grep -q '^JavaPath=.' "$cfg" || exit 75
                grep -iqx 'AutomaticJava=true' "$cfg" || exit 76
                grep -E '^(OverrideJavaLocation|JavaPath|AutomaticJava)=' "$cfg" | LC_ALL=C sort > WoolSource/instance-normalized
                cmp -s WoolSource/instance-before WoolSource/instance-normalized || exit 77
                cp "$cfg" WoolSource/pre-transfer
            """)
            build.click(90)
            print("Java download cancel case started.", flush=True)
            abort = ax.get_by_id("java-catalog-abort")
            abort.wait_until_actionable()
            if not instance:
                ui.screen.mouseMove(*position)
                ui.screen.mousePress(1)
                abort.wait_until_actionable()
                print("Java download preferences native close blocked.", flush=True)
            if not {"AXButton", "id", "AXPress"}.issubset(abort.inspect()):
                raise AssertionError("The active Java download has no accessibility cancel action.")
            if instance:
                panel.get_by_id("java-catalog-close").expect_disabled()
            else:
                panel.get_by_id("java-catalog-download").expect_disabled()
            ax.get_by_id("java-catalog-transfer-status", name="Downloading and installing Java…").wait_until_visible()
            if instance:
                ax.get_by_id("test-java", name="Test Java").expect_disabled()
            abort.click()
            print("Java download cancel requested.", flush=True)
            panel.get_by_id("java-catalog-operation-result", name="Java download canceled.").wait_until_visible(90)
            print("Java download cancel status verified.", flush=True)
            abort.expect_absent()
            ax.get_by_id("java-catalog-transfer-status").expect_absent()
            build.wait_until_actionable()
            guest_check(ui, base + r'''
                list_runtimes > "$after"
                cmp -s "$before" "$after" || exit 62
                cmp -s "$cfg" WoolSource/pre-transfer || exit 63
            ''')
            build.click()
            abort.click()
            panel.get_by_id("java-catalog-operation-result", name="Java download canceled.").wait_until_visible(90)
            abort.expect_absent()
            build.wait_until_actionable()
            print("Java download immediate abort after retry verified.", flush=True)
            if instance:
                ax.get_by_id("instance-java-executable").run("value", value="")
                ax.get_by_id("save-settings").expect_disabled()
            if instance:
                panel.get_by_id("java-catalog-close").click()
            else:
                ax.get_by_id("history-back", name="Back").click()
            ax.get_by_id("java-download-catalog").expect_absent()
            if instance:
                test = ax.get_by_id("test-java", name="Test Java")
                test.wait_until_actionable()
                test.click()
                ax.get_by_id("settings-feedback", name="Select a Java executable before testing.").wait_until_visible()
                print("Java download Test Java validates after cancellation.", flush=True)
            ui.stop(app, menu=False)
            guest_check(ui, base + r'''
                list_runtimes > "$after"
                cmp -s "$before" "$after" || exit 62
                cmp -s "$cfg" WoolSource/pre-transfer || exit 63
                (grep -E '^(JavaPath|AutomaticJavaSwitch)=' "$prefs" || true) > WoolSource/prefs-after
                cmp -s WoolSource/prefs-before WoolSource/prefs-after || exit 64
            ''')
            print("Java download canceled with no staging, installed runtime, or settings changes.", flush=True)
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            guest_check(ui, base + r'''
                list_runtimes > "$after"
                LC_ALL=C comm -13 "$before" "$after" > WoolSource/java-new
                while IFS= read -r name; do
                    case "$name" in
                        .sheep-java-??????) ;;
                        ""|.*|*/*) exit 65 ;;
                        *) test -f "$java/$name/.sheep-installed" || exit 65 ;;
                    esac
                    test -d "$java/$name" && test ! -L "$java/$name" || exit 65
                    if /usr/sbin/lsof -t +D "$java/$name" >/dev/null 2>&1; then exit 66; fi
                    rm -rf -- "$java/$name"
                done < WoolSource/java-new
                list_runtimes > "$after"
                cmp -s "$before" "$after" || exit 67
            ''')
