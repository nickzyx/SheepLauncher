# SPDX-License-Identifier: GPL-3.0-only
"""Synthetic playtime fixtures. No game is launched or existing instance changed."""

from contextlib import contextmanager
import os
import re
import subprocess
import time

from . import open_page
from ..instance_management.copy import fixture
from ..java.instance_memory_notice import expect_unchecked


def guest(ui, command):
    try:
        return ui.shell(command)
    except subprocess.CalledProcessError as error:
        raise AssertionError(f"Playtime fixture check failed ({error.returncode})") from None


@contextmanager
def timed_instances(ui, app):
    with fixture(ui, app, "playtime", unique=True) as root:
        base = root + r"""
            test -f "WoolSource/$tag"
            cfg=../sheeplauncher.cfg
            test -f "$cfg" && test ! -L "$cfg" && test "$(head -1 "$cfg")" = '[General]'
            keys='^(ShowGlobalGameTime|ShowGameTimeWithoutDays|InstanceDir|AdditionalInstanceDirs)='
            settings="$HOME/Library/Application Support/Minecraft Workspace/Sheep/workspace/launcher-settings.json"
            test ! -L "$settings"
            backup=WoolSource/time-prefs
            test ! -L "$backup"
        """
        guest(ui, base + r"""
            sed -En "/$keys/p" "$cfg" > "$backup"
            if test -f "$settings"; then cp -p "$settings" WoolSource/workspace-before; fi
            mv WoolSource/instance.cfg WoolSource/host-config
            mkdir WoolSource/views
            cp WoolSource/mmc-pack.json WoolSource/pack
            cd WoolSource/views
            for x in WoolSource WoolHidden WoolExcluded; do
                mkdir "$x"
                touch "$x/$tag"
                cp ../pack "$x/mmc-pack.json"
                mkdir "$x/.minecraft"
            done
        """)
        try:
            guest(ui, base + r"""
                sed -Ei '' "/$keys/d" "$cfg"
                printf 'ShowGlobalGameTime=true\nShowGameTimeWithoutDays=false\nInstanceDir=instances/WoolSource/views\n' > WoolSource/time-initial
                sed -i '' '1r WoolSource/time-initial' "$cfg"
            """)
            yield base
        finally:
            if ui.process and ui.process.poll() is None:
                ui.stop(app, menu=False)
            guest(ui, base + r"""
                test -f "$backup"
                if test -f WoolSource/workspace-before; then
                    cp -p WoolSource/workspace-before "$settings"
                    cmp -s WoolSource/workspace-before "$settings" || exit 89
                else
                    rm -f -- "$settings"
                fi
                sed -Ei '' "/$keys/d" "$cfg"
                sed -i '' "1r $backup" "$cfg"
                sed -En "/$keys/p" "$cfg" | cmp -s - "$backup" || exit 88
            """)


def seed(ui, base, seconds, hidden=0):
    guest(ui, base + f'seconds={seconds}\nhidden={hidden}\n' + r"""
        cd WoolSource/views
        for x in WoolSource WoolHidden WoolExcluded; do
            test -f "$x/$tag" && test ! -L "$x/instance.cfg" || exit 80
            case "$x" in
                WoolSource) value=$seconds; show=true; count=true ;;
                WoolHidden) value=$hidden; show=false; count=true ;;
                WoolExcluded) value=172800; show=true; count=false ;;
            esac
            printf 'InstanceType=OneSix\nname=%s\niconKey=grass\ntotalTimePlayed=%s\nOverrideGameTime=true\nCountGameTime=%s\nShowGameTime=%s\nRecordGameTime=false\n' "$x" "$value" "$count" "$show" > "$x/instance.cfg"
        done
    """)


def status(ax, identifier, label):
    print("Playtime waiting for", identifier, label, flush=True)
    try:
        ax.get_by_id(identifier).wait_until_visible()
        control = ax.get_by_id(identifier, name=label).wait_until_visible(3)
    except RuntimeError:
        # Restrict diagnostics to an exact playtime label from the synthetic library.
        for word, _, _ in ax.ui.words() + ax.ui.enlarged_words():
            if re.fullmatch(r"Total play time [·.] [0-9dhmsin ]+", word):
                print("Playtime observed", word, flush=True)
        raise
    if control.inspect() != ["AXGroup", "id"]:
        raise AssertionError("Expected an identified, noninteractive playtime label")


def library(ui, app, duration):
    ui.launch(app)
    ax = ui.ax(app)
    print("Playtime waiting for three tagged instances", flush=True)
    for x in ("WoolSource", "WoolHidden", "WoolExcluded"):
        ax.get_by_id("instance/" + x).wait_until_visible(45)
    from ..workspace import window_controls
    ui.screen.mouseMove(3, 3)
    ax.get_by_id("library-total-playtime").expect_absent()
    x, y = window_controls(ui)
    ui.screen.mouseMove(x + 20, y + 42)
    time.sleep(1.1)
    if duration is None:
        ax.get_by_id("library-total-playtime").expect_absent()
    else:
        status(ax, "library-total-playtime", "Total play time · " + duration)
    ui.screen.mouseMove(3, 3)
    print("Playtime title tooltip checked", flush=True)
    return ax


def toggle(ui, app, ax, *, hours=False, enable=False):
    open_page(ui, app, "Minecraft")
    label = "Always show durations in hours" if hours else "Show total time played across instances"
    switch = ax.get_by_id("playtime-hours" if hours else "playtime-show-total", name=label)
    switch.wait_until_actionable()
    if not {"AXCheckBox", "id", "AXPress"}.issubset(switch.inspect()):
        raise AssertionError("Expected a playtime switch")
    if enable:
        expect_unchecked(switch)
    else:
        switch.expect_checked()
    switch.click()
    if enable:
        switch.expect_checked()
    else:
        expect_unchecked(switch)
    time.sleep(.8)
    ui.stop(app, menu=False)


def aggregate(ui, app, *, visibility=False):
    duration = "1h 2m" if os.getenv("SHEEP_QA_LEGACY_DURATION") == "1" else "1h 2min"
    with timed_instances(ui, app) as base:
        seed(ui, base, 3600, 123)
        ax = library(ui, app, duration)
        if visibility:
            toggle(ui, app, ax)
            guest(ui, base + 'grep -iqx ShowGlobalGameTime=false "$cfg" || exit 83')
            ax = library(ui, app, None)
            toggle(ui, app, ax, enable=True)
            guest(ui, base + 'if grep -iqx ShowGlobalGameTime=false "$cfg"; then exit 84; fi')
            library(ui, app, duration)
        else:
            ui.stop(app, menu=False)
            seed(ui, base, 0)
            library(ui, app, None)
        ui.stop(app, menu=False)


def details(ui, ax, duration, *, name="WoolSource", hidden=False):
    ui.screen.mouseMove(3, 3)
    x, y = ui.wait(name, exact=True, leftmost=True)
    ui.screen.mouseMove(x, y)
    time.sleep(1.1)
    visible = not hidden and duration != "0min 0s"
    if visible:
        status(ax, "tooltip-playtime", duration + " played")
    else:
        ax.get_by_id("tooltip-playtime").expect_absent()
    ui.screen.mouseMove(3, 3)
    ax.get_by_id("instance/" + name).click()
    ax.get_by_id("instance-sidebar", name="Selected instance: " + name).wait_until_visible()
    if visible:
        status(ax, "sidebar-playtime", "Time played " + duration)
    else:
        ax.get_by_id("sidebar-playtime").expect_absent()
    ax.get_by_id("sidebar-overview").click()
    # Edit opens Minecraft. The existing Overview navigation row lacks an AX action.
    ax.get_by_id("editor-nav-Minecraft").wait_until_visible()
    ui.click("Overview", exact=True, leftmost=True)
    status(ax, "overview-playtime", "Time played " + ("Hidden" if hidden else duration))
    print("Playtime hover, sidebar and overview checked", flush=True)


def formatting(ui, app, *, hours=False):
    with timed_instances(ui, app) as base:
        if hours:
            seed(ui, base, 90181)
            ax = library(ui, app, "1d 1h 3min")
            toggle(ui, app, ax, hours=True, enable=True)
            guest(ui, base + 'grep -iqx ShowGameTimeWithoutDays=true "$cfg" || exit 85')
            ax = library(ui, app, "25h 3min")
            details(ui, ax, "25h 3min")
            ui.stop(app, menu=False)
            return
        for seconds, label in [(17, "0min 17s"), (62, "1min 2s"), (3721, "1h 2min"),
                               (86400, "1d 0h 0min"), (0, "0min 0s")]:
            seed(ui, base, seconds)
            ax = library(ui, app, label if seconds else None)
            details(ui, ax, label)
            ui.stop(app, menu=False)
        seed(ui, base, 0, 17)
        ax = library(ui, app, "0min 17s")
        details(ui, ax, "0min 17s", name="WoolHidden", hidden=True)
        ui.stop(app, menu=False)
