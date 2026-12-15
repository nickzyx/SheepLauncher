# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the actual copy dialogs on a disposable, tagged instance."""
import subprocess
import time
import uuid
from contextlib import contextmanager

SOURCE = "WoolSource"


@contextmanager
def fixture(ui, app, mode):
    if app != "sheep":
        raise ValueError(f"Unknown launcher {app!r}")
    # A unique marker identifies the fixture and its copies, including copies
    # whose directory ID differs from the display name.
    tag = "copy-check-" + uuid.uuid4().hex
    root = f'''set -eu
        cd "$HOME/SheepQA/sheep/instances"
        test -f ../../.guest-only
        tag={tag}
        mode={mode}
        team=woolteam{tag[-6:]}
    '''
    setup = root + r'''
        # Only recover tagged test instances if an earlier runner was interrupted.
        for path in ./wooltwin ./WoolSource; do
            if [[ -d "$path" && ! -L "$path" ]]; then
                for prev in "$path"/copy-check-*; do
                    [[ -f "$prev" && "${prev##*/}" =~ ^copy-check-[a-f0-9]{32}$ ]] || continue
                    if /usr/sbin/lsof -t +D "$path" >/dev/null 2>&1; then exit 45; fi
                    rm -rf -- "$path"
                    break
                done
            fi
        done
        [[ ! -e wooltwin && ! -L wooltwin ]] || exit 41
        [[ ! -e WoolSource && ! -L WoolSource ]] || exit 42
        if [[ "$mode" == group ]] && plutil -extract groups.$team json -o - ../instgroups.json >/dev/null 2>&1; then
            exit 1
        fi
        mkdir WoolSource
        cd WoolSource
        touch "$tag"
        printf 'InstanceType=OneSix\nname=WoolSource\niconKey=grass\ntotalTimePlayed=123\n' > instance.cfg
        if [[ "$mode" == shortcut_game ]]; then
            # A clean, playable instance, without any of the copy test's fake saves.
            java="$HOME/SheepQA/runtime/java17/bin/java"
            test -x "$java" || exit 43
            printf '%s\n' '{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.20.1","important":true}]}' > mmc-pack.json
            printf 'OverrideJavaLocation=true\nJavaPath=%s\nAutomaticJava=false\n' "$java" >> instance.cfg
            printf 'OverrideMemory=true\nMinMemAlloc=512\nMaxMemAlloc=2048\n' >> instance.cfg
            glfw="$HOME/SheepQA/runtime/qa-software-glfw.dylib"
            if [[ -f "$glfw" && ! -L "$glfw" ]]; then
                printf 'OverrideNativeWorkarounds=true\nUseNativeGLFW=true\nCustomGLFWPath=%s\n' "$glfw" >> instance.cfg
            fi
            mkdir .minecraft
            printf 'onboardAccessibility:false\nlang:en_us\nfullscreen:false\nrenderDistance:4\nsimulationDistance:5\n' > .minecraft/options.txt
            exit 0
        fi
        cp ../Seed/mmc-pack.json .
        mkdir -p .minecraft/{mods,config,saves/Example,screenshots,shaderpacks,resourcepacks}
        for path in mods/check config/check saves/Example/check screenshots/check shaderpacks/check resourcepacks/check options.txt servers.dat; do
            printf 'original' > ".minecraft/$path"
        done
    '''
    if mode in ("hard", "symbolic", "shortcut", "shortcut_game", "appearance"):
        setup = setup.replace("wooltwin", "woollink" + tag[-6:])
    try:
        ui.shell(setup)
    except subprocess.CalledProcessError as error:
        raise RuntimeError(f"Copy fixture preparation failed (guest status {error.returncode})") from None
    try:
        yield root
    finally:
        if ui.process and ui.process.poll() is None:
            ui.key("esc")
            ui.stop(app, menu=False)
        # Remove linked destinations first, and never follow directory links.
        ui.shell(root + r'''
            for path in ./*; do
                [[ "$path" != ./WoolSource && -d "$path" && ! -L "$path" && -f "$path/$tag" ]] || continue
                rm -rf -- "$path"
            done
            if [[ -e WoolSource ]]; then
                test ! -L WoolSource && test -f "WoolSource/$tag" || exit 44
                if [[ "$mode" == shortcut_game ]] && /usr/sbin/lsof -t +D WoolSource >/dev/null 2>&1; then exit 45; fi
                rm -rf -- WoolSource
            fi
            if [[ "$mode" == group ]]; then sync; fi
        ''')


@contextmanager
def copy_fixture(ui, app, mode):
    with fixture(ui, app, mode) as root:
        if mode != "group":
            yield root
            return
        setup = root + r'''
            settings="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
            backup="WoolSource/settings-$tag"
            test -f "WoolSource/$tag" && test ! -L "$settings" || exit 71
        '''
        ui.shell(setup + """
            test ! -L ../instgroups.json
            if test -f "$settings"; then cp -p "$settings" "$backup"; fi
            if test -f ../instgroups.json; then cp -p ../instgroups.json "$backup.groups"; fi
        """)
        try:
            yield root
        finally:
            if ui.process and ui.process.poll() is None:
                ui.key("esc")
                ui.stop(app, menu=False)
            ui.shell(setup + """
                test ! -L ../instgroups.json
                if test -f "$backup"; then cp -p "$backup" "$settings"; cmp -s "$settings" "$backup"; else rm -f -- "$settings"; fi
                if test -f "$backup.groups"; then
                    cp -p "$backup.groups" ../instgroups.json
                    cmp -s "$backup.groups" ../instgroups.json
                elif test -f ../instgroups.json; then
                    test "$(plutil -extract groups.$team.instances.0 raw ../instgroups.json)" = wooltwin
                    rm -- ../instgroups.json
                fi
            """)


def exercise(ui, app, mode):
    with copy_fixture(ui, app, mode) as root:
        name = "wooltwin"
        if mode in ("hard", "symbolic"):
            import re
            name = "woollink" + re.search(r"tag=copy-check-([0-9a-f]{32})", root)[1][-6:]
        ui.launch(app)
        if mode == "group":
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").click(45)
            ax.get_by_id("open-command-palette").click()
            ax.get_by_id("command-palette").wait_until_visible()
            print("Icon copy palette opened", flush=True)
            ui.type("copy")
            ax.get_by_id("palette-copy-instance").click()
            ui.type("woolsource")
            ax.get_by_id("palette-instance/WoolSource").click()
            ax.get_by_id("copy-content/keepPlaytime").wait_until_visible()
            print("Icon tagged palette copy opened", flush=True)
        elif mode in ("hard", "symbolic"):
            ax = ui.ax(app)
            ax.get_by_id("instance/WoolSource").click(45)
            ax.get_by_id("sidebar-copy").click()
            field = ax.get_by_name("Instance name")
            field.wait_until_visible()
            ui.key("end")
            for _ in range(len(SOURCE + " - Copy")):
                ui.screen.keyPress("bsp")
            ui.type(name)
            field.run("value", value=name)
        else:
            ui.click(SOURCE, timeout=45, leftmost=True)
            ui.click("Copy Instance", sidebar=True)
            ui.wait("Keep play time")
        # Replace the full suggested name regardless of its selection state.
        if mode not in ("hard", "symbolic"):
            ui.key("end")
            for _ in range(len(SOURCE + " - Copy")):
                ui.screen.keyPress("bsp")
            ui.type(name)
            ui.wait(name)
        if mode == "selective":
            ui.click("Copy saves")
            ui.click("Copy mods")
            ui.click("Keep play time")
        elif mode in ("hard", "symbolic"):
            ax = ui.ax(app)
            choice = ax.get_by_id(f"copy-{mode}-links", name=f"Use {mode} links")
            choice.click()
            choice.expect_checked()
            ax.get_by_id("copy-protect-saves").expect_checked()
            ax.get_by_id("copy-recursive").expect_checked()
            ax.get_by_id("copy-content/keepPlaytime").expect_checked()
        elif mode == "clone":
            ui.click("Clone instead of copying")
        elif mode == "group":
            ax.get_by_id("copy-icon").click()
            ui.click("Stone", exact=True)
            ax.get_by_id("copy-icon").click()
            ax.get_by_id("copy-group").click()
            ax.get_by_id("copy-new-group").click()
            team = ui.shell(root + 'printf %s "$team"')
            if not (team.startswith("woolteam") and len(team) == 14 and team.isalnum()):
                raise AssertionError("Invalid synthetic group fixture")
            ui.type(team)
            ui.wait("woolteam")
        if mode in ("hard", "symbolic"):
            field.run("value", value=name)
        elif mode != "files":
            ui.click(name)
        ui.key("enter")
        deadline = time.monotonic() + 18
        while ui.shell(root + f'test -f {name}/instance.cfg && echo yes || echo no') != "yes":
            if time.monotonic() > deadline:
                raise TimeoutError("No committed instance with the requested copy name")
            time.sleep(.4)
        if mode in ("hard", "symbolic"):
            ax.get_by_id("instance/" + name).wait_until_visible()
        else:
            ui.wait(name)
        ui.stop(app, menu=False)
        if mode == "group":
            if ui.shell(root + 'plutil -extract groups.$team.instances.0 raw ../instgroups.json 2>/dev/null || true') != "wooltwin":
                raise AssertionError("Copy was not added to the chosen group")
            if ui.shell(root + 'grep -qx iconKey=stone wooltwin/instance.cfg && echo yes || echo no') != "yes":
                raise AssertionError("The new icon did not persist")
        verify(ui, root, mode, name)


def verify(ui, root, mode, name="wooltwin"):
    # Check filesystem identity and persistence independently of UI status.
    try:
        issues = ui.shell(root + r'''
            check=51
            issues=
            trap 'exit "$check"' ERR
            test -f "wooltwin/$tag"
            grep -qx name=WoolSource WoolSource/instance.cfg
            grep -qx name=wooltwin wooltwin/instance.cfg
            check=52
            src_id=$(sed -n 's/^uuid=//p' WoolSource/instance.cfg)
            dst_id=$(sed -n 's/^uuid=//p' wooltwin/instance.cfg)
            [[ -n "$dst_id" && "$src_id" != "$dst_id" ]]
            [[ ! wooltwin/instance.cfg -ef WoolSource/instance.cfg ]]
            src=WoolSource/.minecraft
            dst=wooltwin/.minecraft
            check=53
            for path in screenshots/check shaderpacks/check resourcepacks/check options.txt servers.dat; do
                cmp "$src/$path" "$dst/$path"
            done
            check=54
            if [[ "$mode" == selective ]]; then
                [[ ! -e "$dst/saves/Example/check" && ! -e "$dst/config/check" && ! -e "$dst/mods/check" ]]
                if grep -Eq '^totalTimePlayed=[1-9]' wooltwin/instance.cfg; then exit 1; fi
            else
                check=55
                grep -qx totalTimePlayed=123 wooltwin/instance.cfg || issues="$issues playtime"
                cmp -s "$src/mods/check" "$dst/mods/check" || issues="$issues mods"
                check=56
                if ! cmp -s "$src/saves/Example/check" "$dst/saves/Example/check"; then
                    issues="$issues missing-world"
                elif [[ "$src/saves/Example/check" -ef "$dst/saves/Example/check" ]]; then
                    issues="$issues shared-world"
                else
                    printf 'copy' > "$dst/saves/Example/check"
                fi
                check=57
                case "$mode" in
                    hard) [[ ! -L "$dst/mods/check" && "$dst/mods/check" -ef "$src/mods/check" ]] ;;
                    symbolic) [[ -L "$dst/mods/check" && "$dst/mods/check" -ef "$src/mods/check" ]] ;;
                    *) [[ ! "$dst/mods/check" -ef "$src/mods/check" ]] ;;
                esac
            fi
            [[ "$(cat "$src/saves/Example/check")" == original ]]
            [[ "$(cat "$src/mods/check")" == original ]]
            grep -qx totalTimePlayed=123 WoolSource/instance.cfg
            printf '%s' "$issues"
        '''.replace('wooltwin', name))
        if issues:
            known = {"playtime", "mods", "missing-world", "shared-world"}
            failures = sorted(set(issues.split()) & known)
            raise AssertionError(f"{mode} copy mismatch in {', '.join(failures) or 'fixture'}")
    except subprocess.CalledProcessError as error:
        step = {51: "names and marker", 52: "UUID and private config", 53: "included files",
                54: "exclusions", 55: "playtime and mods", 56: "save independence",
                57: "link type or source integrity"}.get(error.returncode, "copy checks")
        raise AssertionError(f"{mode} failed at {step}") from None
