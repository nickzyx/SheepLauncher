#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Run desktop checks in Tart. Only the two private QA slots retain user state."""
import argparse
from contextlib import contextmanager, ExitStack
import fcntl
import io
import json
import os
import pty
import re
import select as polling
import signal
import shutil
import socket
import stat
import subprocess as sp
import tempfile
import time
from urllib.parse import unquote, urlsplit
import uuid

from pathlib import Path
from package import BUILD, package
from scenarios import CASES, CHOOSER, MOVES, select, run_suite
from scenarios.accounts import account_check, enroll_account

BASE = "sheep-qa-base"
PRIMARY = "sheep-qa-accounts"


def secondary_slot(path):
    try:
        name = path.read_text().strip()
    except FileNotFoundError:
        return "sheep-qa-secondary"
    if name in (PRIMARY, BASE) or not re.fullmatch(r"sheep-qa-[a-zA-Z0-9_-]+", name):
        raise ValueError("Expected a distinct sheep-qa- slot name in .secondary-vm")
    return name


SECONDARY = secondary_slot(Path(__file__).with_name(".secondary-vm"))
SLOTS = {PRIMARY: ".sheep-qa.lock", SECONDARY: f".{SECONDARY}.lock"}


def target_vm(args, cases):
    if args.vm == SECONDARY and any(case in MOVES or case in CHOOSER for case in cases):
        raise ValueError("Account order and default changes require the original two-account QA slot")
    if args.vm:
        return args.vm
    if args.enroll or args.authorize_ax or any(
        (case.id.startswith("accounts.") and case.id != "accounts.saved_session")
        or case.id == "instance_management.shortcut_secondary" for case in cases
    ):
        return PRIMARY
    return None


def private(path, *, directory=False, empty=False):
    try:
        info = path.lstat()
    except FileNotFoundError:
        return False
    valid = stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode) and info.st_nlink == 1
    if not valid or info.st_uid != os.getuid() or info.st_mode & 0o077 or (empty and info.st_size):
        raise RuntimeError("Expected a private, dedicated QA account VM and markers")
    return True


def stopped(name):
    rows = json.loads(sp.check_output(["tart", "list", "--source", "local", "--format", "json"],
                                     stderr=sp.PIPE, timeout=30))
    matches = [row for row in rows if row["Name"] == name]
    if len(matches) != 1:
        raise RuntimeError(f"Could not confirm the state of {name}")
    row = matches[0]
    if row["State"] == "running" or row["Running"]:
        return False
    if row["State"] != "stopped":
        raise RuntimeError(f"{name} must be stopped before use")
    return True


@contextmanager
def machine(accounts, *, vm_name=None, setup=False, confirm=False):
    if not accounts:
        name = "sheep-qa-" + uuid.uuid4().hex
        sp.run(["tart", "clone", BASE, name], check=True)
        try:
            yield name
        finally:
            sp.run(["tart", "delete", name], check=True)
        return

    home = Path(os.environ.get("TART_HOME", Path.home() / ".tart"))
    names = (vm_name,) if vm_name else tuple(SLOTS)
    waiting = False
    while True:
        busy = False
        for name in names:
            # Preserve both legacy locks, including runs launched from other checkouts.
            fd = os.open(home / SLOTS[name], os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
            with os.fdopen(fd, "a") as lock:
                info = os.fstat(fd)
                if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_nlink != 1:
                    raise RuntimeError("Expected a dedicated QA slot lock")
                try:
                    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                except BlockingIOError:
                    busy = True
                    continue
                directory = home / "vms" / name
                marker = directory / ".sheep-account-qa"
                pending = directory / ".sheep-qa-setup"
                enrolled = directory / ".sheep-qa-enrolled"
                if not private(directory, directory=True):
                    if not setup:
                        continue
                    sp.run(["tart", "clone", BASE, name], check=True)
                    directory.chmod(0o700)
                    pending.touch(mode=0o600, exist_ok=False)
                ready = private(marker)
                if not ready and not private(pending):
                    raise RuntimeError(f"{name} is not a dedicated QA account VM")
                if name == SECONDARY:
                    ready = private(enrolled, empty=True) and ready
                if not (ready or setup or confirm):
                    continue
                if not stopped(name):
                    busy = True
                    continue
                print(f"Using QA slot {name}", flush=True)
                yield name
                # The guest has shut down cleanly and the requested check completed.
                if confirm:
                    if not private(marker):
                        pending.replace(marker)
                    if name == SECONDARY and not private(enrolled, empty=True):
                        enrolled.touch(mode=0o600, exist_ok=False)
                return
        if not busy:
            raise RuntimeError("No eligible enrolled QA slot. Use --enroll sheep with the intended --vm.")
        if not waiting:
            print(f"Waiting for a free QA slot ({', '.join(names)})", flush=True)
            waiting = True
        time.sleep(2)


def display(master, process):
    from vncdotool import api
    # Tart prints a temporary password. Never copy this stream into evidence.
    data = b""
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        if polling.select([master], [], [], 1)[0]:
            chunk = os.read(master, 4096)
            if not chunk:
                break
            data += chunk
            match = re.search(rb"vnc://[^\s]+(?=\s)", data)
            if match:
                url = urlsplit(match[0].decode())
                if url.hostname not in {"127.0.0.1", "localhost", "::1"} or not url.password:
                    raise RuntimeError("Tart did not provide a protected local display")
                return lambda: api.connect(f"127.0.0.1::{url.port}", password=unquote(url.password), timeout=5)
        if process.poll() is not None:
            break
    raise RuntimeError("Could not start Tart display: " +
                       re.sub(r"vnc://\S+", "<private>", data.decode(errors="replace"))[-600:])


@contextmanager
def guest(payload, folder, *, accounts=False, enroll=False, vm_name=None, confirm=False):
    with machine(accounts, vm_name=vm_name, setup=enroll, confirm=confirm) as name, ExitStack() as resources:
        sp.run(["tart", "set", name, "--cpu", "4", "--memory", "8192",
                "--display", "1440x900pt", "--no-display-refit"], check=True)
        args = ["tart", "run", name, "--no-clipboard", "--no-audio",
                "--no-usb-accessories", f"--dir=payload:{payload}:ro"]
        fds = ()
        if not accounts:
            # No routing or uplink for ordinary tests.
            nic, sink = socket.socketpair(type=socket.SOCK_DGRAM)
            resources.callback(nic.close)
            resources.callback(sink.close)
            args.append(f"--net-fd={nic.fileno()}")
            fds = (nic.fileno(),)
        if not enroll:
            args.extend(["--no-graphics", "--vnc-experimental"])
        master, slave = pty.openpty()
        resources.callback(os.close, master)
        resources.callback(os.close, slave)
        vm = sp.Popen(args, pass_fds=fds, stdout=slave, stderr=slave,
                      env=dict(os.environ, CI="1"), stdin=sp.DEVNULL)
        try:
            connect = None if enroll else display(master, vm)
            ui = Desktop(name, folder)
            version = ui.prepare()
            print(f"Guest ready (macOS {version})", flush=True)
            if connect:
                ui.connect = connect
                ui.screen = connect()
            try:
                yield ui
            finally:
                if ui.screen:
                    ui.screen.disconnect()
        finally:
            try:
                if vm.poll() is None:
                    sp.run(["tart", "stop", name, "--timeout", "15"], timeout=40, check=True)
            finally:
                # A failed stop must not release a running VM to another worker.
                try:
                    vm.wait(timeout=30)
                except sp.TimeoutExpired:
                    print(f"Waiting for {name} to shut down before releasing its lock", flush=True)
                    vm.wait()


class Desktop:
    def __init__(self, name, folder):
        self.name = name
        self.remote = ["tart", "exec", name, "/bin/bash", "-c"]
        self.screen = None
        self.folder = folder
        self.frame = None
        self.process = None

    def shell(self, cmd, timeout=15):
        return sp.check_output([*self.remote, cmd], text=True, stderr=sp.PIPE, timeout=timeout).strip()

    def prepare(self):
        deadline = time.monotonic() + 150
        while time.monotonic() < deadline:
            try:
                self.shell('test "$(stat -f %Su /dev/console)" = "$(id -un)" && '
                           'test -d "/Volumes/My Shared Files/payload"', timeout=5)
                break
            except (sp.CalledProcessError, sp.TimeoutExpired):
                time.sleep(2)
        else:
            raise TimeoutError("Guest desktop or payload share unavailable")
        try:
            self.shell(Path(__file__).with_name("install-guest.sh").read_text(), timeout=90)
        except sp.CalledProcessError as error:
            raise RuntimeError(error.stderr[-600:]) from error
        return self.shell("sw_vers -productVersion")

    def ax(self, app):
        from ax import AX
        return AX(self, app)

    def launch(self, app):
        if app != "sheep":
            raise ValueError("Only Sheep is supported")
        self.app = app
        print(f"Launching {app} in guest", flush=True)
        self.process = sp.Popen([*self.remote, f'exec /bin/bash "$HOME/SheepQA/runtime/guest.sh" {app}'],
                                stdout=sp.DEVNULL, stderr=sp.DEVNULL)

    def stop(self, app, *, menu=True):
        if app != "sheep":
            raise ValueError("Only Sheep is supported")
        if not menu and self.process.poll() is None:
            # Request an ordinary quit on the exact guest app without relying on
            # the focused window's menu bar after a modal settings interaction.
            executable = "SheepLauncher.app/Contents/MacOS/SheepLauncher"
            self.shell("""osascript -l JavaScript -e '
                ObjC.import("AppKit");
                const apps = $.NSWorkspace.sharedWorkspace.runningApplications;
                for (let i = 0; i < apps.count; i++) {
                    const app = apps.objectAtIndex(i);
                    if (ObjC.unwrap(app.executableURL.path).endsWith("/SheepQA/runtime/""" + executable + """")) {
                        app.terminate;
                    }
                }'""")
        if menu and self.process.poll() is None:
            # The app menu follows the Apple menu on this fixed 1x guest display.
            self.screen.mouseMove(78, 14)
            self.screen.mousePress(1)
            time.sleep(.5)
            self.click("Quit ")
        if self.process.poll() is None:
            try:
                self.process.wait(timeout=12)
            except sp.TimeoutExpired:
                self.capture(f"{app}-quit-failure")
                raise RuntimeError(f"{app} did not quit")
        if self.process.returncode:
            raise RuntimeError(f"{app} exited with {self.process.returncode}")
        self.process = None

    def instance_name(self, app):
        return self.shell(f"""sed -n 's/^name=//p' "$HOME/SheepQA/{app}/instances/Seed/instance.cfg" """)

    def capture(self, label):
        if self.folder and self.frame:
            (self.folder / f"{label}.png").write_bytes(self.frame)

    def words(self):
        # A named in-memory buffer tells Pillow to encode PNG without creating a file.
        for attempt in range(3):
            buffer = io.BytesIO()
            buffer.name = "frame.png"
            try:
                self.screen.captureScreen(buffer)
                if buffer.tell():
                    break
            except TimeoutError:
                pass
            # A timed-out proxy can queue a stale response on the next request.
            # Open a fresh local connection instead of using that response.
            self.screen.disconnect()
            self.screen = self.connect()
        else:
            raise TimeoutError("No fresh frame from the virtual display")
        self.frame = buffer.getvalue()
        self.labels = json.loads(sp.check_output([BUILD / "vision"], input=self.frame, timeout=15))
        return self.labels

    def wait_gone(self, text):
        # Flush queued frames from the previous process before testing persistence.
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            words = self.words()
            if words and all(text.casefold() not in word.casefold() for word, _, _ in words):
                return
            time.sleep(.35)
        raise TimeoutError("The previous launcher window is still visible")

    def enlarged_words(self, region=None):
        from PIL import Image, ImageOps
        # Reread small labels from the same frame without capturing or saving another.
        frame = Image.open(io.BytesIO(self.frame)).convert("L")
        x0 = y0 = 0
        scale = 2
        if region:
            x0, y0, _, _ = region
            frame = ImageOps.autocontrast(frame.crop(region), cutoff=1)
            scale = 4
        buffer = io.BytesIO()
        frame.resize((frame.width * scale, frame.height * scale), Image.Resampling.LANCZOS).save(buffer, "PNG")
        labels = sp.check_output([BUILD / "vision"], input=buffer.getvalue(), timeout=15)
        return [(label, x0 + x // scale, y0 + y // scale) for label, x, y in json.loads(labels)]

    def wait(self, text, timeout=25, *, exact=False, leftmost=False, sidebar=False):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self.process and self.process.poll() is not None:
                raise RuntimeError("Launcher exited early")
            words = self.words()
            if not any(text.casefold() in word.casefold() for word, _, _ in words) or exact or sidebar:
                words = words + self.enlarged_words()
            if leftmost:
                words.sort(key=lambda row: row[1])
            for word, x, y in words:
                if sidebar and (x < 850 or y < 150):
                    continue
                label = word.strip().casefold()
                target = text.casefold()
                if target == "signed in" and "signed ln" in label:
                    label = label.replace("signed ln", "signed in")
                if (re.sub(r"^\W+|\W+$", "", label) == target if exact else target in label):
                    return x, y
            time.sleep(.35)
        raise TimeoutError(f"Could not find {text!r} on the guest display")

    def click(self, text, button=1, timeout=18, **options):
        # wait() may replace a stalled VNC connection.
        position = self.wait(text, timeout, **options)
        self.screen.mouseMove(*position)
        time.sleep(.12)
        self.screen.mousePress(button)
        time.sleep(.45)

    def key(self, key):
        self.screen.keyPress(key)
        time.sleep(.25)

    def type(self, text):
        for char in text:
            self.screen.keyPress(char)
            time.sleep(.06)


def terminate(signum, frame):
    # Unwind the VM and temporary staging contexts on worker cancellation.
    signal.signal(signum, signal.SIG_IGN)
    raise SystemExit(128 + signum)


def main():
    signal.signal(signal.SIGTERM, terminate)
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--authorize-ax", action="store_true", help="open Tart for the one-time SheepAX Accessibility grant")
    mode.add_argument("--enroll", choices=("sheep",), help="open Sheep for sign-in")
    mode.add_argument("--offline", action="store_true", help="explicitly run a synthetic rename check without accounts")
    mode.add_argument("--accounts", action="store_true", help="check the saved profile in the networked account VM")
    mode.add_argument("--account-ui", action="store_true", help="check the empty account manager in a disposable offline VM")
    mode.add_argument("--list", action="store_true", help="list scenarios without booting a VM")
    mode.add_argument("--scenario", action="append", metavar="AREA[.NAME]", help="run selected areas, cases or the shortcuts group, repeatable")
    parser.add_argument("--vm", choices=tuple(SLOTS), help="use only this private QA slot, waiting if busy")
    parser.add_argument("--record", action="store_true", help="update the persistent checklist from signed-in results")
    parser.add_argument("--sheep-only", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--review-screenshots", action="store_true", help="retain offline checkpoints for a reviewer")
    parser.add_argument("--outline", action="store_true", help="show expected behavior and exit before staging")
    args = parser.parse_args()
    if args.outline and (args.record or not (args.scenario or args.accounts)):
        parser.error("--outline requires --scenario or --accounts without --record")
    if args.list:
        for case in CASES:
            print(f"{case.id:36} {case.description}")
        return
    accounts = not (args.offline or args.account_ui)
    if args.vm and not accounts:
        parser.error("--vm is only available for signed-in checks and setup")
    if args.record and (args.enroll or args.authorize_ax or not accounts):
        parser.error("Only signed-in scenarios can update the checklist")
    try:
        cases = select(args.scenario, accounts_only=args.accounts or args.enroll or args.authorize_ax, offline=not accounts)
        vm_name = target_vm(args, cases)
    except ValueError as error:
        parser.error(str(error))
    if not (args.enroll or args.authorize_ax or args.account_ui):
        from checklist import PRISM, rows
        by_id = {fields[0]: fields for _, _, fields in rows()}
        print(f"Behavior outline from checklist at Prism {PRISM[:9]}", flush=True)
        for case in cases:
            _, behavior, source, _, state, _ = by_id[case.id]
            print(f"{case.id} [{state}] {behavior}\n  Source: {source}\n  Sheep check: {case.description}", flush=True)
        if args.outline:
            return
    if accounts and args.review_screenshots:
        parser.error("Screenshots cannot be saved in account sessions")
    if args.record:
        from checklist import validate
        validate()
    from vncdotool import api
    folder = None
    if args.review_screenshots:
        folder = Path(tempfile.mkdtemp(prefix="review-", dir=BUILD))
        print(f"Reviewer screenshots in {folder}", flush=True)
    try:
        with tempfile.TemporaryDirectory(dir=BUILD) as temp:
            payload = Path(temp) / "payload"
            game = accounts and not args.enroll and not args.authorize_ax and any(case.game for case in cases)
            sdl_probe = game and any(case.id == "instance_settings.native_sdl_load" for case in cases)
            package(payload, accounts=accounts, game=game, sdl_probe=sdl_probe)
            if any(case.id == "accounts.skin_reset" for case in cases):
                textures = Path(__file__).resolve().parents[1] / "launcher/minecraft-workspace/resources/skins/textures"
                shutil.copytree(textures, payload / "default-skins")
            if any(case.id == "launcher_settings.glass_controls" for case in cases):
                sp.run(["clang", "-fobjc-arc", "-framework", "AppKit",
                        Path(__file__).with_name("glass-backdrop.m"), "-o", payload / "glass-backdrop"], check=True)
            library_bounds = {
                "launcher_settings.glass_controls", "launcher_settings.nested_scroll", "launcher_settings.mods_and_modpacks_toggles", "workspace.library_background_menu", "workspace.new_tab", "workspace.library_icon",
                "workspace.quit", "launching.console_auto_close", "launching.console_in_game_crash",
                "instance_management.restore_selection", "instance_management.total_playtime",
                "launcher_settings.minecraft_use_system_glfw",
                "instance_management.playtime", "launcher_settings.minecraft_show_total_playtime",
                "launcher_settings.minecraft_playtime_hours", "launcher_settings.rex_presets",
                "java.auto_dependencies", "java.global_compatibility_skip", "java.startup_skip_wizard",
            }
            if args.account_ui or any(case.id in library_bounds or case.id.startswith(("instance_settings.window_", "instance_settings.maximized")) or case.id in ("instance_management.details", "instance_settings.hide_launcher", "launching.close_after_launch", "launcher_settings.minecraft_hide_launcher", "java.downloader_abort", "java.instance_download_select", "instance_content.notes_edit", "instance_settings.open_global_minecraft", "instance_settings.open_global_java") for case in cases):
                sp.run(["clang", "-fobjc-arc", "-framework", "AppKit", "-framework", "CoreGraphics",
                        Path(__file__).with_name("window-bounds.m"), "-o", payload / "window-bounds"], check=True)
            if any(case.id == "workspace.quit" for case in cases):
                native = Path(__file__).resolve().parents[1] / "launcher/minecraft-workspace/src/macos.m"
                sp.run(["clang", "-fobjc-arc", "-framework", "AppKit", "-framework", "Carbon", "-framework", "QuartzCore",
                        Path(__file__).with_name("window-kvo.m"), native, "-o", payload / "window-kvo"], check=True)
            if any(case.id in ("modpacks.archive_drag_drop", "modpacks.archive_drop_batch", "modpacks.remote_modrinth_project") for case in cases):
                sp.run(["clang", "-fobjc-arc", "-framework", "AppKit",
                        Path(__file__).with_name("pack-drag.m"), "-o", payload / "pack-drag"], check=True)
            if any(case.id == "workspace.application_icon" for case in cases):
                sp.run(["clang", "-fobjc-arc", "-framework", "AppKit",
                        Path(__file__).with_name("application-icon.m"), "-o", payload / "application-icon"], check=True)
            share = Path(temp) / "share"
            share.mkdir()
            if any(case.id == "modpacks.real_archive_import" or case.id.startswith("modpacks.launch_import_") for case in cases):
                samples = BUILD / "archive-samples"
                if samples.is_symlink():
                    raise RuntimeError("Archive samples must be a local directory.")
                archives = share / "archives"
                archives.mkdir()
                for name in ("curseforge.zip", "modrinth.zip", "modrinth.mrpack", "modrinth-server.zip",
                             "prism.zip", "multimc.zip", "polymc.zip", "technic.zip"):
                    source = samples / name
                    if source.is_file() and not source.is_symlink():
                        shutil.copyfile(source, archives / name)
            sp.run(["tar", "--no-mac-metadata", "-cf", share / "apps.tar", "-C", payload, "."], check=True)
            confirm = bool(args.enroll or (args.vm and (args.accounts or args.record)))
            with guest(share, folder, accounts=accounts, enroll=bool(args.enroll or args.authorize_ax),
                       vm_name=vm_name, confirm=confirm) as ui:
                try:
                    if args.authorize_ax:
                        from ax import invoke
                        if invoke(ui, "authorize") != "trusted":
                            print("Enable SheepAX in the guest under System Settings > Privacy & Security > Accessibility.", flush=True)
                            ui.shell("open 'x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility'")
                            for _ in range(180):
                                time.sleep(3)
                                if invoke(ui, "trust") == "trusted":
                                    break
                            else:
                                raise RuntimeError("Guest Accessibility authorization timed out")
                        print("SheepAX trusted", flush=True)
                        return
                    if args.enroll:
                        enroll_account(ui, args.enroll)
                        return
                    if args.account_ui:
                        account_check(ui, signed_in=False)
                        return
                    if accounts:
                        from ax import invoke
                        if invoke(ui, "trust") != "trusted":
                            raise RuntimeError(f"Enable SheepAX with qa/run.py --vm {ui.name} --authorize-ax first.")
                    run_suite(ui, cases, authenticated=accounts, record=args.record)
                except Exception:
                    ui.capture("failure")
                    raise
    finally:
        api.shutdown()


if __name__ == "__main__":
    main()
