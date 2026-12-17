import subprocess
import unittest
from unittest.mock import patch

from ci_plan import plan


class PlanTests(unittest.TestCase):
    def test_non_scheduled_events(self):
        with patch("ci_plan.subprocess.check_output") as history:
            self.assertEqual(plan("pull_request", "head", "repo", ""), (False, "HEAD^"))
            self.assertEqual(plan("push", "head", "repo", "base"), (False, "base"))
            self.assertEqual(plan("workflow_dispatch", "head", "repo", ""), (True, "HEAD^"))
            history.assert_not_called()

    @patch("ci_plan.subprocess.check_output", return_value="head\n")
    def test_only_successful_schedules_can_skip_a_build(self, history):
        self.assertEqual(plan("schedule", "head", "repo", ""), (False, "HEAD^"))
        self.assertIn("event=schedule&status=success", history.call_args.args[0][2])

    @patch("ci_plan.subprocess.check_output", return_value="older")
    @patch("ci_plan.subprocess.run")
    def test_new_or_failed_commit_checks_every_change_since_success(self, git, history):
        git.return_value.returncode = 0
        self.assertEqual(plan("schedule", "head", "repo", ""), (True, "older"))
        git.return_value.returncode = 1
        self.assertEqual(plan("schedule", "head", "repo", ""), (True, "HEAD^"))

    @patch("ci_plan.subprocess.check_output")
    def test_missing_history_still_builds(self, history):
        history.side_effect = ["", subprocess.CalledProcessError(1, "gh")]
        for _ in range(2):
            self.assertEqual(plan("schedule", "head", "repo", ""), (True, "HEAD^"))
