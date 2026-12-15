# SPDX-License-Identifier: GPL-3.0-only
"""Local, isolated runner tests. Never invoke Tart or touch a real VM."""
from contextlib import redirect_stdout
import fcntl
import io
import json
import os
from pathlib import Path
from types import SimpleNamespace
import tempfile
import unittest
from unittest.mock import patch, Mock

import run
import checklist
import ax
import package


class PoolTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.home = Path(temporary.name)
        self.primary = self.home / "vms" / run.PRIMARY
        self.secondary = self.home / "vms" / run.SECONDARY
        for directory in (self.primary, self.secondary):
            directory.mkdir(mode=0o700, parents=True)
            (directory / ".sheep-account-qa").touch(mode=0o600)
        self.enrolled = self.secondary / ".sheep-qa-enrolled"
        self.enrolled.touch(mode=0o600)
        self.log = io.StringIO()
        self.enterContext(redirect_stdout(self.log))
        self.enterContext(patch.dict(os.environ, TART_HOME=str(self.home)))
        self.tart = self.enterContext(patch.object(run.sp, "run", side_effect=AssertionError("unexpected command")))
        self.popen = self.enterContext(patch.object(run.sp, "Popen", side_effect=AssertionError("unexpected process")))
        self.status = self.enterContext(patch.object(run.sp, "check_output"))
        self.states()
        self.sleep = self.enterContext(patch.object(run.time, "sleep", side_effect=AssertionError("unexpected wait")))

    def test_secondary_slot_configuration(self):
        path = self.home / ".secondary-vm"
        self.assertEqual(run.secondary_slot(path), "sheep-qa-secondary")
        path.write_text("sheep-qa-alternate\n")
        self.assertEqual(run.secondary_slot(path), "sheep-qa-alternate")
        self.assertEqual(run.SLOTS[run.SECONDARY], f".{run.SECONDARY}.lock")
        for invalid in ("", run.PRIMARY, run.BASE, "sheep-qa-../other"):
            path.write_text(invalid)
            with self.assertRaises(ValueError):
                run.secondary_slot(path)

    def states(self, running=None):
        self.status.return_value = json.dumps([
            {"Name": name, "State": "running" if name == running else "stopped", "Running": name == running}
            for name in run.SLOTS
        ])

    def hold(self, filename):
        lock = self.enterContext((self.home / filename).open("a"))
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return lock

    def test_contention_and_release(self):
        primary = self.hold(".sheep-qa.lock")
        with run.machine(True) as name:
            self.assertEqual(name, run.SECONDARY)
            self.sleep.side_effect = lambda _: primary.close()
            with run.machine(True) as other:
                self.assertEqual(other, run.PRIMARY)
        self.assertIn("Waiting for a free QA slot", self.log.getvalue())
        self.sleep.assert_called_once()
        self.hold(".sheep-qa.lock")
        self.hold(run.SLOTS[run.SECONDARY])

    def test_requested_slot_waits_and_releases_on_error(self):
        secondary = self.hold(run.SLOTS[run.SECONDARY])
        self.sleep.side_effect = lambda _: secondary.close()
        with self.assertRaisesRegex(RuntimeError, "cancelled"):
            with run.machine(True, vm_name=run.SECONDARY) as name:
                self.assertEqual(name, run.SECONDARY)
                raise RuntimeError("cancelled")
        self.sleep.assert_called_once()
        self.hold(run.SLOTS[run.SECONDARY])

    def test_unlocked_running_guest_is_never_taken(self):
        self.states(run.PRIMARY)
        with run.machine(True) as name:
            self.assertEqual(name, run.SECONDARY)
        self.tart.assert_not_called()

    def test_unconfirmed_slot_is_skipped_and_bootstrap_requires_success(self):
        self.enrolled.unlink()
        with self.assertRaisesRegex(RuntimeError, "No eligible"):
            with run.machine(True, vm_name=run.SECONDARY):
                self.fail("used unenrolled slot")
        with self.assertRaisesRegex(RuntimeError, "failed"):
            with run.machine(True, vm_name=run.SECONDARY, confirm=True):
                raise RuntimeError("failed")
        self.assertFalse(self.enrolled.exists())
        with run.machine(True, vm_name=run.SECONDARY, confirm=True):
            self.assertFalse(self.enrolled.exists())
        self.assertEqual(self.enrolled.read_bytes(), b"")
        self.assertEqual(self.enrolled.stat().st_mode & 0o777, 0o600)

    def test_no_automatic_provisioning_and_only_clean_base_for_setup(self):
        self.primary.rename(self.home / "removed")
        self.enrolled.unlink()
        with self.assertRaisesRegex(RuntimeError, "No eligible"):
            with run.machine(True):
                self.fail("no enrolled slots")
        self.tart.side_effect = lambda command, check: self.primary.mkdir()
        with run.machine(True, vm_name=run.PRIMARY, setup=True):
            pass
        self.tart.assert_called_once_with(["tart", "clone", run.BASE, run.PRIMARY], check=True)
        with self.assertRaisesRegex(RuntimeError, "No eligible"):
            with run.machine(True, vm_name=run.PRIMARY):
                self.fail("authorization alone must not enroll")
        with run.machine(True, vm_name=run.PRIMARY, setup=True, confirm=True):
            pass
        with run.machine(True) as name:
            self.assertEqual(name, run.PRIMARY)

    def test_reject_unsafe_slots(self):
        for path in (self.primary, self.primary / ".sheep-account-qa", self.enrolled):
            original = path.stat().st_mode
            path.chmod(0o755)
            with self.assertRaisesRegex(RuntimeError, "private"):
                with run.machine(True, vm_name=run.SECONDARY if path == self.enrolled else run.PRIMARY):
                    self.fail("unsafe permissions")
            path.chmod(original)
        self.enrolled.write_bytes(b"unexpected")
        with self.assertRaisesRegex(RuntimeError, "private"):
            with run.machine(True, vm_name=run.SECONDARY):
                self.fail("nonempty enrollment marker")
        self.enrolled.unlink()
        self.enrolled.symlink_to(self.primary / ".sheep-account-qa")
        with self.assertRaisesRegex(RuntimeError, "private"):
            with run.machine(True, vm_name=run.SECONDARY):
                self.fail("symlink marker")
        with patch.object(run.os, "getuid", return_value=os.getuid() + 1):
            with self.assertRaisesRegex(RuntimeError, "private"):
                run.private(self.primary, directory=True)

    def test_stop_failure_keeps_lock_until_process_exits(self):
        def stop(command, **kwargs):
            if command[1] == "stop":
                raise run.sp.TimeoutExpired("stop", 40)
            self.assertEqual(command[1], "set")

        def wait(timeout=None):
            with self.assertRaises(BlockingIOError):
                self.hold(".sheep-qa.lock")
            if timeout:
                raise run.sp.TimeoutExpired("wait", timeout)

        self.tart.side_effect = stop
        self.popen.side_effect = None
        self.popen.return_value = Mock(poll=Mock(return_value=None), wait=Mock(side_effect=wait))
        with patch.object(run.Desktop, "prepare", return_value="test"), self.assertRaises(run.sp.TimeoutExpired):
            with run.guest(self.home, None, accounts=True, vm_name=run.PRIMARY, enroll=True):
                pass
        self.assertEqual(self.popen.return_value.wait.call_count, 2)
        self.hold(".sheep-qa.lock")

    def test_targeting(self):
        args = SimpleNamespace(vm=None, enroll=None, authorize_ax=False)
        for case in ("accounts.move_account_up", "accounts.instance_profile", "instance_management.shortcut_secondary"):
            self.assertEqual(run.target_vm(args, run.select([case])), run.PRIMARY)
        cases = run.select(["java.settings"])
        self.assertIsNone(run.target_vm(args, cases))
        args.authorize_ax = True
        self.assertEqual(run.target_vm(args, cases), run.PRIMARY)
        args.vm = run.SECONDARY
        self.assertEqual(run.target_vm(args, cases), run.SECONDARY)

    def test_account_changes_require_the_original_slot(self):
        args = SimpleNamespace(vm=run.SECONDARY, enroll=None, authorize_ax=False)
        for case in (*run.CHOOSER, *run.MOVES):
            with self.assertRaisesRegex(ValueError, "two-account"):
                run.target_vm(args, run.select([case.id]))

    def test_ax_lock_covers_build_and_copy(self):
        def build(build, destination):
            with self.assertRaises(BlockingIOError):
                self.hold(".ax-build.lock")
            raise RuntimeError("stop after helper")

        with patch.object(package, "BUILD", self.home), patch.object(ax, "build_ax", build):
            with self.assertRaisesRegex(RuntimeError, "stop after helper"):
                package.package(self.home / "payload", accounts=True)
        self.hold(".ax-build.lock")

    def test_checklist_lock_covers_replacement(self):
        table = self.home / "java.md"
        table.write_text("| java.one | a | Not run |\n| java.two | b | Not run |\n")
        replace = Path.replace

        def observed_replace(source, target):
            with self.assertRaises(BlockingIOError):
                self.hold(".checklist.lock")
            return replace(source, target)

        with patch.object(checklist, "FEATURES", self.home), patch.object(Path, "replace", observed_replace):
            checklist.update("java.one", "Passed")
            checklist.update("java.two", "Blocked")
        self.assertIn("Passed", table.read_text())
        self.assertIn("Blocked", table.read_text())
        self.hold(".checklist.lock")


if __name__ == "__main__":
    unittest.main()
