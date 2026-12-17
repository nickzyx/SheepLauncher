# SPDX-License-Identifier: GPL-3.0-only

"""Exercise Java detection with a trusted JDK and a 32-bit probe fixture."""

from contextlib import nullcontext
import subprocess
import uuid

from .instance_memory_notice import open_java, save
from ..instance_management.copy import fixture


def guest_check(ui, command):
    try:
        return ui.shell(command)
    except subprocess.CalledProcessError as error:
        raise AssertionError(f"Guest Java fixture check failed ({error.returncode}).") from None


def exercise(ui, app, mode="select"):
    global_or_pin = mode in ("global", "global_select", "pin")
    if global_or_pin:
        root = nullcontext(f"""
            set -eu
            cd "$HOME/SheepQA/sheep"
            test -f ../.guest-only
            tag=java-detect-{uuid.uuid4().hex}
        """)
    else:
        root = fixture(ui, app, "java_detect")
    with root as commands:
        base = commands + r'''
            sdk="$HOME/.sdkman/candidates/java"
            real="$sdk/WoolJdk-$tag"
            fake="$sdk/Wool32-$tag"
            runtime="$HOME/SheepQA/runtime/java17/bin/java"
            jar="$HOME/SheepQA/runtime/SheepLauncher.app/Contents/MacOS/jars/JavaCheck.jar"
        '''
        if not global_or_pin:
            base += r'''
                cfg=WoolSource/instance.cfg
                test -f "WoolSource/$tag" && test -f "$cfg" && test ! -L "$cfg"
            '''
        try:
            guest_check(ui, base + r'''
                test -x "$runtime" && test -f "$jar" || exit 61
                case "${SDKMAN_DIR:-$HOME/.sdkman}" in "$HOME/.sdkman") ;; *) exit 62 ;; esac
                for path in "$HOME/.sdkman" "$HOME/.sdkman/candidates" "$sdk"; do
                    test ! -L "$path" || exit 62
                    mkdir -p "$path"
                done
                for path in "$real" "$fake"; do
                    mkdir "$path"
                    touch "$path/$tag"
                    mkdir "$path/bin"
                done
                ln -s "$runtime" "$real/bin/java"
                cat > "$fake/bin/java" <<'EOF'
#!/bin/bash
[[ "$#" = 2 && "$1" = -jar && "$2" = */JavaCheck.jar ]] || exit 1
/bin/sleep 4
printf 'os.arch=x86\njava.version=1.8.0_432\njava.vendor=Sheep QA probe\n'
EOF
                chmod 700 "$fake/bin/java"
            ''')
            if not global_or_pin:
                guest_check(ui, base + r'''
                    printf 'OverrideJavaLocation=true\nJavaPath=\nAutomaticJava=true\n' >> "$cfg"
                    printf 'OverrideMemory=true\nMinMemAlloc=512\nMaxMemAlloc=4096\n' >> "$cfg"
                ''')
            real_details, real_path, fake_path = guest_check(ui, base + r'''
                probe=$("$runtime" -jar "$jar")
                version=$(printf '%s\n' "$probe" | sed -n 's/^java.version=//p')
                arch=$(printf '%s\n' "$probe" | sed -n 's/^os.arch=//p')
                test -n "$version" && test -n "$arch" || exit 63
                printf 'Java %s · %s\n%s\n%s\n' "$version" "$arch" "$real/bin/java" "$fake/bin/java"
            ''').splitlines()
            if not real_path.endswith("/bin/java") or not fake_path.endswith("/bin/java"):
                raise AssertionError("Invalid disposable Java fixture paths.")

            print("Java QA trusted probe ready.", flush=True)
            if mode in ("global", "global_select"):
                from .global_installation import isolated_installation

                with isolated_installation(ui, app, MaxMemAlloc="4096") as (config, _):
                    check_global(ui, app, mode, config, real_details, real_path, fake_path)
                return
            if mode == "pin":
                from .pins import edit, isolated_pins, preferences

                with isolated_pins(ui, app):
                    ax = preferences(ui, app, first=True)
                    ax.get_by_id("java-pin/17/detect").click()
                    picker = ax.within("java-detection")
                    picker.get_by_id("java-detect-refresh").wait_until_actionable(30)
                    picker.get_by_name(f"Java 1.8.0_432 · x86 · {fake_path}").expect_absent()
                    picker.get_by_name(f"{real_details} · {real_path}").click()
                    picker.get_by_id("java-detect-select").click()
                    ax.get_by_id("java-detection").expect_absent()
                    ax.get_by_id("java-pin/17/reset").wait_until_actionable(20)
                    ax.get_by_id("preferences-status-dialog").expect_absent()
                    ui.stop(app, menu=False)
                    ax = preferences(ui, app)
                    edit(ax, real_path)
                    ui.key("esc")
                    ui.stop(app, menu=False)
                print("Java QA matched and saved the pin without an extra save action.", flush=True)
                return
            ax = open_java(ui, app)
            ax.get_by_id("instance-java-override").expect_checked()
            path = ax.get_by_id("instance-java-executable")
            detect = ax.get_by_id("instance-java-detect")
            panel = ax.within("instance-java-detection")
            real_choice = panel.get_by_role("AXButton", name=f"{real_details} · {real_path}")
            fake_choice = panel.get_by_role("AXButton", name=f"Java 1.8.0_432 · x86 · {fake_path}")
            warning = ax.get_by_id("instance-java-32-bit-warning")

            if not {"AXButton", "AXPress", "id"}.issubset(detect.inspect()):
                raise AssertionError("Detect must be an identified AX button")
            detect.click()
            panel.get_by_id("instance-java-detect-loading").wait_until_visible()
            detect.expect_disabled()
            panel.get_by_id("instance-java-detect-cancel").click()
            ax.get_by_id("instance-java-detection").expect_absent()
            path.run("value", value="")
            ax.get_by_id("save-settings").expect_disabled()

            detect.click()
            real_choice.wait_until_actionable(30)
            fake_choice.wait_until_actionable()
            print("Java QA both detected choices verified.", flush=True)
            if mode == "detect":
                panel.get_by_id("instance-java-detect-cancel").click()
                ax.get_by_id("instance-java-override").click()
                detect.expect_absent()
                ui.stop(app, menu=False)
                return
            fake_choice.click()
            path.run("value", value=fake_path)
            warning.wait_until_visible()
            guest_check(ui, base + r'''
                ! grep -q '^JavaPath=.' "$cfg" || exit 64
                grep -iqx 'AutomaticJava=true' "$cfg" || exit 65
            ''')
            detect.click()
            real_choice.wait_until_actionable(30)
            selected = panel.get_by_role("AXButton", name=f"Java 1.8.0_432 · x86 · {fake_path}, selected")
            selected.wait_until_visible()
            if not {"AXButton", "AXPress", "id"}.issubset(selected.inspect()):
                raise AssertionError("Selected Java choice should be identified and actionable")
            print("Java QA selected marker verified.", flush=True)
            real_choice.click()
            path.run("value", value=real_path)
            warning.expect_absent()
            print("Java QA warning cleared.", flush=True)
            save(ax)
            ui.stop(app, menu=False)
            guest_check(ui, base + r'''
                grep -Fxq "JavaPath=$real/bin/java" "$cfg" || exit 66
                grep -iqx 'AutomaticJava=false' "$cfg" || exit 67
            ''')
            ax = open_java(ui, app)
            ax.get_by_id("instance-java-executable").run("value", value=real_path)
            ax.get_by_id("instance-java-override").expect_checked()
            ui.stop(app, menu=False)
            print("Instance Java probe details, cancellation, 32-bit advice and restart persistence verified.",
                  flush=True)
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            guest_check(ui, base + r'''
                for path in "$real" "$fake"; do
                    if [[ -e "$path" || -L "$path" ]]; then
                        test -d "$path" && test ! -L "$path" && test -f "$path/$tag" || exit 68
                        rm -rf -- "$path"
                    fi
                done
            ''')


def check_global(ui, app, mode, config, real_details, real_path, fake_path):
    from .global_installation import persisted, preferences

    ax = preferences(ui, app)
    detect = ax.get_by_id("java-executable/detect", name="Detect")
    detect.click()
    picker = ax.within("java-detection")
    refresh = picker.get_by_id("java-detect-refresh")
    select = picker.get_by_id("java-detect-select")
    real_choice = picker.get_by_name(f"{real_details} · {real_path}")
    fake_choice = picker.get_by_name(f"Java 1.8.0_432 · x86 · {fake_path}")
    refresh.wait_until_actionable(30)
    select.expect_disabled()
    picker.get_by_name("Automatic").expect_absent()
    real_choice.wait_until_visible()
    warning = picker.get_by_id("java-detect-32-bit-warning")
    if mode == "global":
        fake_choice.click()
        fake_choice.expect_selected()
        warning.wait_until_visible()
        select.wait_until_actionable()
        refresh.click()
        refresh.wait_until_actionable(30)
        select.expect_disabled()
        warning.expect_absent()
        real_choice.wait_until_visible()
        fake_choice.wait_until_visible()
        picker.get_by_id("java-detect-cancel").click()
        ax.get_by_id("java-detection").expect_absent()
        detect.wait_until_actionable()
        persisted(ui, config, "JavaPath", "")
        print("Global Java scan, runtime details, refresh and cancellation checked.", flush=True)
        return

    real_choice.click()
    real_choice.expect_selected()
    warning.expect_absent()
    select.click()
    ax.get_by_id("java-detection").expect_absent()
    persisted(ui, config, "JavaPath", real_path)
    ui.stop(app, menu=False)
    ax = preferences(ui, app)
    ax.get_by_id("java-executable-path", name="java").wait_until_visible()
    persisted(ui, config, "JavaPath", real_path)
    ax.get_by_id("java-executable/reset", name="Reset to Automatic").click()
    ax.get_by_id("java-executable-path", name="Automatic").wait_until_visible(25)
    persisted(ui, config, "JavaPath", "")
    ui.stop(app, menu=False)
    ax = preferences(ui, app)
    ax.get_by_id("java-executable-path", name="Automatic").wait_until_visible()
    ax.get_by_id("java-executable/reset").expect_absent()
    print("Global Java detected selection and reset survived restart.", flush=True)
