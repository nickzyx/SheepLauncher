# SPDX-License-Identifier: GPL-3.0-only
"""Local AX helper and Playwright-style locators. Only synthetic names/values as inputs."""
import hashlib
import json
import plistlib
import shlex
import subprocess
import shutil
from pathlib import Path


def build_ax(build, destination):
    source = Path(__file__).with_suffix(".swift")
    bundle = build / "SheepAX.app"
    binary = bundle / "Contents/MacOS/SheepAX"
    stamp = build / "ax.sha256"
    digest = hashlib.sha256(source.read_bytes() + b"SheepAX-bundle-v1").hexdigest()
    if not binary.exists() or not stamp.exists() or stamp.read_text() != digest:
        binary.parent.mkdir(parents=True, exist_ok=True)
        (bundle / "Contents/Info.plist").write_bytes(plistlib.dumps(dict(
            CFBundleExecutable="SheepAX", CFBundleIdentifier="local.sheeplauncher.qa.ax",
            CFBundleName="SheepAX", CFBundlePackageType="APPL", CFBundleVersion="1",
            LSUIElement=True, NSAccessibilityUsageDescription="Operate the Sheep QA build in Tart.")))
        subprocess.run(["swiftc", "-O", "-module-cache-path", build / "swift-cache",
                        source, "-o", binary], check=True)
        subprocess.run(["codesign", "--force", "--sign", "-", bundle], check=True)
        stamp.write_text(digest)
    subprocess.run(["codesign", "--verify", "--strict", bundle], check=True)
    shutil.copytree(bundle, destination / bundle.name)


def invoke(ui, request, timeout=10):
    # LaunchServices keeps the grant scoped to the QA app instead of the VM shell.
    command = r'''
        set -eu
        umask 077
        cd "$HOME/SheepQA"
        test -f .guest-only
        result=$(mktemp)
        trap 'rm -f "$result"' EXIT
        open -n -g -W --stdout "$result" runtime/SheepAX.app --args ''' + shlex.quote(request) + ''' || {
            if [[ ! -s "$result" ]]; then exit 81; fi
        }
        cat "$result"
    '''
    # LaunchServices can fail to start a new helper during rapid polling.
    # Retry only observation requests. A dispatched action is never repeated.
    operation = request if request in ("trust", "authorize") else json.loads(request)["operation"]
    read_only = operation in {"inspect", "tree", "checked", "selected", "visible", "value", "actionable"}
    for attempt in range(4):
        try:
            return ui.shell(command, timeout=timeout+10)
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
            kind = "timeout" if isinstance(error, subprocess.TimeoutExpired) else f"exit {error.returncode}"
            print(f"Guest AX helper {operation}: {kind}", flush=True)
            if attempt == 3 or not read_only:
                raise RuntimeError("Guest accessibility helper failed or timed out") from None
            import time
            time.sleep(1.2)


class AX:
    def __init__(self, ui, app, scope=None):
        if app != "sheep":
            raise ValueError("Only Sheep is supported")
        self.ui, self.app, self.scope = ui, app, scope

    def within(self, identifier):
        return AX(self.ui, self.app, identifier)

    def get_by_id(self, identifier, *, name=None):
        return Locator(self, id=identifier, name=name)

    def get_by_role(self, role, name=None):
        return Locator(self, role=role, name=name)

    def get_by_name(self, name):
        return Locator(self, name=name)

    def tree(self):
        return self.request("tree", timeout=0).removeprefix("tree:").split(";")

    def request(self, operation, timeout=10, **fields):
        request = dict(app=self.app, scope=self.scope, operation=operation, timeout=timeout, **fields)
        reply = invoke(self.ui, json.dumps(request), timeout)
        if reply == "denied":
            raise RuntimeError("SheepAX needs guest Accessibility permission. Run qa/run.py --authorize-ax.")
        if reply == "ok" or (operation == "tree" and reply.startswith("tree:")) or (
                operation == "inspect" and reply.startswith("info:")):
            return reply
        if reply not in {"starting","window","missing","disabled","unsupported","unchecked","unselected",
                         "different","invalid","limit","action-failed","ambiguous"}:
            reply = "invalid response"
        # Avoid repeating names, values or arbitrary IDs in diagnostics.
        target = "named control"
        if "id" in fields:
            target = "control by ID"
        elif "role" in fields:
            target = "control by role"
        raise AXError(f"{self.app} AX {operation} {target}: {reply}", reply)


class AXError(RuntimeError):
    def __init__(self, message, reason):
        super().__init__(message)
        self.reason = reason


class Locator:
    def __init__(self, ax, **selector):
        self.ax, self.selector = ax, selector

    def run(self, operation, timeout=10, **fields):
        return self.ax.request(operation, timeout, **self.selector, **fields)

    def wait_until_visible(self, timeout=10):
        self.run("visible", timeout)
        return self

    def wait_until_actionable(self, timeout=10):
        self.run("actionable", timeout)
        return self

    def expect_disabled(self):
        try:
            self.run("actionable", 0)
        except AXError as error:
            if error.reason == "disabled":
                return
            raise
        raise AssertionError("Expected a disabled accessibility control")

    def expect_absent(self, timeout=5):
        import time
        deadline = time.monotonic() + timeout
        while True:
            try:
                self.run("visible", 0)
            except AXError as error:
                if error.reason == "missing":
                    return
                raise
            if time.monotonic() >= deadline:
                raise AssertionError("Accessibility control remained present")
            time.sleep(.15)

    def expect_checked(self, timeout=5):
        self.run("checked", timeout)

    def expect_selected(self, timeout=5):
        self.run("selected", timeout)

    def inspect(self):
        return self.run("inspect", 0).removeprefix("info:").split(",")

    def click(self, timeout=10):
        self.run("press", timeout)

    def focus(self, timeout=5):
        self.run("focus", timeout)

    def fill(self, value, timeout=5):
        self.run("fill", timeout, value=value)
        self.run("value", timeout, value=value)
