# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the current Sheep profiler validator with synthetic, never-run tools."""

from contextlib import contextmanager
import subprocess
import time
import uuid

from . import open_page


def guest(ui, command):
    try:
        return ui.shell(command)
    except subprocess.CalledProcessError as error:
        raise AssertionError(f"Profiler fixture check failed ({error.returncode})") from None


@contextmanager
def fixture(ui, app, tool):
    token = "woolprof" + uuid.uuid4().hex[:12]
    key = "JProfilerPath" if tool == "jprofiler" else "JVisualVMPath"
    base = f"token={token}\nkey={key}\n" + r"""
        set -eu
        umask 077
        cd "$HOME/SheepQA/sheep"
        test -f ../.guest-only
        cfg=sheeplauncher.cfg
        guard="/private/tmp/$token"
        test -f "$cfg" && test ! -L "$cfg" && test ! -L "$guard"
        test "$(head -1 "$cfg")" = '[General]'
    """
    guest(ui, base + r"""
        mkdir "$guard"
        sed -n "/^$key=/p" "$cfg" > "$guard/saved"
        ln -s "$guard" "$token"
    """)
    try:
        guest(ui, base + r"""
            sed -i '' "/^$key=/d" "$cfg"
            cd "$guard"
            mkdir -p good/bin windows/bin invalid/bin nojar/bin noapp/bin special/bin/{jprofiler,agent.jar} visualvmdir
            touch good/bin/{jprofiler,agent.jar} windows/bin/{jprofiler.exe,agent.jar}
            touch nojar/bin/jprofiler noapp/bin/agent.jar
            touch jvisualvm17 visualvmwrong wrongname VisualVM
            chmod u+x jvisualvm17 wrongname VisualVM
        """)
        yield token, base
    finally:
        if ui.process and ui.process.poll() is None:
            ui.stop(app, menu=False)
        guest(ui, base + r"""
            test -f "$guard/saved" && test ! -L "$guard/saved"
            sed -i '' "/^$key=/d" "$cfg"
            sed -i '' "1r $guard/saved" "$cfg"
            sed -n "/^$key=/p" "$cfg" | cmp -s - "$guard/saved" || exit 88
            test "$(readlink "$token")" = "$guard"
            rm "$token"
            rm -rf -- "$guard"
        """)


def controls(ui, app, tool):
    ui.launch(app)
    ax = ui.ax(app)
    ax.get_by_id("instance/Seed").wait_until_visible(45)
    open_page(ui, app, "Tools")
    ax.get_by_id("launcher-settings-page", name="Tools").wait_until_visible()
    title = "JProfiler" if tool == "jprofiler" else "VisualVM"
    field = ax.get_by_id(tool + "-path", name=title).wait_until_visible()
    if field.inspect()[:2] != ["AXTextField", "id"]:
        raise AssertionError("Profiler field missing AXTextField role")
    return ax, field


def press(ax, identifier):
    label = "Browse" if identifier.endswith("-browse") else "Check"
    button = ax.get_by_id(identifier, name=label).wait_until_actionable()
    if not {"AXButton", "id", "AXPress"}.issubset(button.inspect()):
        raise AssertionError("Expected actionable profiler control")
    button.click()


def outcome(ax, tool, error=None):
    label = error or ("JProfiler" if tool == "jprofiler" else "VisualVM") + " setup is valid."
    status = ax.get_by_id(tool + ("-error" if error else "-valid"), name=label)
    status.wait_until_visible()
    if status.inspect() != ["AXGroup", "id"]:
        raise AssertionError("Expected noninteractive profiler status")
    ax.get_by_id(tool + ("-valid" if error else "-error")).expect_absent()
    ax.get_by_id(tool + "-checking").expect_absent()


def pending(ui, ax, tool):
    # Hold only the guest fixture backend so the transient disabled state is deterministic.
    selector = r"""
        set -eu
        cd "$HOME/SheepQA"
        test -f .guest-only
        exe="$PWD/runtime/SheepLauncher.app/Contents/MacOS/sheep-backend"
        pid=$(pgrep -x sheep-backend)
        [[ "$pid" =~ ^[0-9]+$ ]] || exit 80
        /usr/sbin/lsof -a -p "$pid" -d txt -t "$exe" | grep -qx "$pid" || exit 81
    """
    pid = guest(ui, selector + 'echo "$pid"')
    if not pid.isdecimal():
        raise RuntimeError("Could not identify the unique fixture backend")
    guard = selector + f'test "$pid" = {pid} || exit 82\n'
    try:
        guest(ui, guard + 'kill -STOP "$pid"')
        press(ax, tool + "-check")
        title = "JProfiler" if tool == "jprofiler" else "VisualVM"
        ax.get_by_id(tool + "-checking", name=f"Checking {title}…").wait_until_visible(3)
        ax.get_by_id(tool + "-check").expect_disabled()
        ax.get_by_id(tool + "-browse").expect_disabled()
        print("Profiler pending and disabled states verified", flush=True)
    finally:
        guest(ui, guard + 'kill -CONT "$pid"')


def browse(ui, ax, tool, path=None):
    press(ax, tool + "-browse")
    time.sleep(1)
    if not path:
        ui.key("esc")
        return
    # Native macOS sheets are outside the GPUI tree.
    ui.key("meta-shift-g")
    time.sleep(.4)
    ui.key("meta-a")
    ui.type(path)
    time.sleep(.8)
    ui.key("enter")
    time.sleep(.8)
    ui.key("enter")


def exercise(ui, app, *, tool, mode):
    profiler = tool == "jprofiler"
    invalid = "Invalid JProfiler install" if profiler else "Invalid path to VisualVM"
    with fixture(ui, app, tool) as (token, base):
        ax, field = controls(ui, app, tool)
        field.run("value", value="")
        relative = token + ("/good" if profiler else "/jvisualvm17")
        absolute = "/private/tmp/" + relative
        expected = relative
        if mode == "check":
            cases = [("", "Empty path"), (token + "/absent", "Path does not exist" if profiler else invalid)]
            if profiler:
                cases += [(token + "/nojar", invalid), (token + "/noapp", invalid),
                          (token + "/windows", None), (token + "/special", None)]
            else:
                cases += [(token + "/" + name, invalid) for name in ("wrongname", "VisualVM", "visualvmwrong")]
                cases.append((token + "/visualvmdir", None))
            for index, (value, error) in enumerate(cases + [(absolute, None), (relative, None)]):
                if value:
                    field.fill(value)
                if index == 0:
                    pending(ui, ax, tool)
                else:
                    press(ax, tool + "-check")
                outcome(ax, tool, error)
                field.run("value", value=value)
                print(f"Profiler validation {index + 1} verified", flush=True)
        elif mode == "browse":
            field.fill(relative)
            browse(ui, ax, tool)
            field.run("value", value=relative)
            print("Profiler cancel preserved draft", flush=True)
            browse(ui, ax, tool, "/private/tmp/" + token + ("/invalid" if profiler else "/wrongname"))
            outcome(ax, tool, invalid)
            field.run("value", value=relative)
            print("Profiler rejected invalid selection", flush=True)
            browse(ui, ax, tool, absolute)
            field.run("value", value=absolute)
            outcome(ax, tool)
            expected = absolute
        else:
            # Typed text is a setting, separate from explicitly checking an installation.
            expected = token + "/not-installed"
            field.fill(expected)
            press(ax, tool + "-check")
            outcome(ax, tool, "Path does not exist" if profiler else invalid)
            field.run("value", value=expected)
        time.sleep(.9)
        ui.stop(app, menu=False)
        guest(ui, base + f'grep -Fqx "$key={expected}" "$cfg" || exit 85')
        ax, field = controls(ui, app, tool)
        field.run("value", value=expected)
        ui.stop(app, menu=False)
        print("Profiler persisted after restart", flush=True)
