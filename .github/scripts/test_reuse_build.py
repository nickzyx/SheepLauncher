import json
import os
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from textwrap import dedent
import unittest
from unittest.mock import patch

from build_risk import LINUX, MACOS
import reuse_build


BUILD = "macOS build (base tree)"
CLIPPY = f"Clippy ({MACOS}, base tree)"
TIDY = f"clang-tidy ({MACOS}, base tree)"


def run(**fields):
    return {
        "id": 42,
        "run_attempt": 2,
        "event": "pull_request",
        "status": "completed",
        "conclusion": "success",
        "head_sha": "head",
        "head_repository": {"full_name": "org/repo"},
        **fields,
    }


def job(name, **fields):
    return {
        "name": name,
        "run_id": 42,
        "status": "completed",
        "conclusion": "success",
        "labels": [MACOS],
        **fields,
    }


@patch.dict("os.environ", GITHUB_REPOSITORY="org/repo")
class ReuseTest(unittest.TestCase):
    @patch.object(reuse_build, "api")
    def test_require_single_merge(self, api):
        for parents in ([], ["other"], ["other", "head"], ["base", "head", "other"]):
            self.assertEqual(reuse_build.verified_checks(parents, "base", "tree", ["build"]), {})
        api.assert_not_called()

    commit = "a" * 40
    head = "b" * 40

    def pull(self, **overrides):
        repo = {"full_name": "org/repo"}
        return {
            "state": "closed", "merged_at": "2026-12-16T02:29:01Z",
            "merge_commit_sha": self.commit, "base": {"repo": repo, "ref": "main"},
            "head": {"repo": repo, "sha": self.head}, **overrides,
        }

    @patch.dict(os.environ, GITHUB_SHA=commit)
    @patch.object(reuse_build, "api")
    def test_squash_uses_associated_head_and_exact_job_identity(self, api):
        api.side_effect = [
            [self.pull()],
            {"workflow_runs": [run(head_sha=self.head)]},
            {"jobs": [job(BUILD), job(CLIPPY), job(f"clang-tidy ({MACOS}, old tree)")]},
        ]
        self.assertEqual(reuse_build.verified_checks(["base"], "base", "tree", ["build", "clippy", "tidy"]),
                         {"build": 42, "clippy": 42})
        self.assertEqual(api.call_args_list[0].args[0], f"commits/{self.commit}/pulls")
        self.assertIn(f"head_sha={self.head}&", api.call_args_list[1].args[0])

    @patch.dict(os.environ, GITHUB_SHA=commit)
    @patch.object(reuse_build, "api")
    def test_direct_ambiguous_unmerged_and_foreign_commits_run_fresh(self, api):
        for pulls in ([], [self.pull(), self.pull()], [self.pull(merged_at=None)],
                      [self.pull(state="open")], [self.pull(merge_commit_sha="c" * 40)],
                      [self.pull(base={"ref": "other"})],
                      [self.pull(base={"ref": "main", "repo": {"full_name": "other/repo"}})],
                      [self.pull(head={"repo": None})],
                      [self.pull(head={"repo": {"full_name": "org/fork"}})],
                      [self.pull(head={"repo": {"full_name": "org/repo"}, "sha": "invalid"})]):
            with self.subTest(pulls=pulls):
                api.reset_mock()
                api.return_value = pulls
                self.assertEqual(reuse_build.verified_checks(["base"], "base", "tree", ["build"]), {})
                api.assert_called_once_with(f"commits/{self.commit}/pulls")

    @patch.object(reuse_build, "api")
    def test_only_same_repository_successful_pull_request_runs(self, api):
        api.return_value = {"workflow_runs": [
            run(head_repository={"full_name": "some-fork/repo"}),
            run(head_repository=None),
            run(event="push"),
            run(status="in_progress"),
            run(conclusion="failure"),
            run(head_sha="other"),
        ]}
        self.assertEqual(reuse_build.verified_checks(["base", "head"], "base", "tree", ["build"]), {})
        api.assert_called_once_with(
            "actions/workflows/ci.yml/runs?event=pull_request&status=success&head_sha=head&per_page=3"
        )

    @patch.object(reuse_build, "api")
    def test_find_each_check_independently_in_successful_run_attempts(self, api):
        api.side_effect = [
            {"workflow_runs": [run(), run(id=43, run_attempt=1)]},
            {"jobs": [job(BUILD), job(CLIPPY, conclusion="skipped"), job(TIDY, run_id=99)]},
            {"jobs": [job(CLIPPY, run_id=43), job(TIDY, run_id=43, labels=[LINUX])]},
        ]
        self.assertEqual(
            reuse_build.verified_checks(["base", "head"], "base", "tree", ["build", "clippy", "tidy"]),
            {"build": 42, "clippy": 43},
        )
        self.assertEqual(
            [call.args[0] for call in api.call_args_list[1:]],
            ["actions/runs/42/attempts/2/jobs?per_page=100", "actions/runs/43/attempts/1/jobs?per_page=100"],
        )

    @patch.object(reuse_build, "api")
    def test_require_exact_base_tree_runner_and_completion(self, api):
        api.side_effect = [
            {"workflow_runs": [run()]},
            {"jobs": [
                job("macOS build (other tree)"),
                job("macOS build (base other)"),
                job(BUILD, conclusion="failure"),
                job(CLIPPY, status="in_progress"),
                job(f"Clippy ({LINUX}, base tree)"),
                job(f"Clippy ({MACOS}, other tree)"),
                job(f"clang-tidy ({MACOS}, base other)"),
                job(TIDY, labels=[MACOS, "self-hosted"]),
            ]},
        ]
        self.assertEqual(
            reuse_build.verified_checks(["base", "head"], "base", "tree", ["build", "clippy", "tidy"]), {}
        )

    @patch.object(reuse_build, "api")
    def test_ignore_verified_jobs_outside_the_selected_checks(self, api):
        api.side_effect = [
            {"workflow_runs": [run(), run(id=43, run_attempt=1)]},
            {"jobs": [job(BUILD), job(CLIPPY), job(TIDY)]},
        ]
        self.assertEqual(
            reuse_build.verified_checks(["base", "head"], "base", "tree", ["tidy"]), {"tidy": 42}
        )
        self.assertEqual(api.call_count, 2)

    def run_cli(self, *, build="true", clippy=(MACOS, LINUX), tidy=(MACOS,), evidence=None, error=None):
        stdout, stderr = StringIO(), StringIO()
        args = {"BUILD": build, "CLIPPY": json.dumps(clippy), "TIDY": json.dumps(tidy),
                "BASE_SHA": "base", "TREE": "tree"}
        with (
            patch.dict(os.environ, args),
            patch.object(reuse_build.subprocess, "check_output", return_value="base head"),
            patch.object(reuse_build, "verified_checks", return_value=evidence, side_effect=error) as verify,
            redirect_stdout(stdout),
            redirect_stderr(stderr),
        ):
            reuse_build.main()
        outputs = dict(line.split("=", 1) for line in stdout.getvalue().splitlines())
        return outputs, stderr.getvalue(), verify

    def test_reuse_only_selected_macos_checks(self):
        outputs, _, verify = self.run_cli(build="false", evidence={"clippy": 42})
        self.assertEqual(outputs, {"clippy": f'["{LINUX}"]', "tidy": f'["{MACOS}"]', "clippy_reused": "42"})
        verify.assert_called_once_with(["base", "head"], "base", "tree", ["clippy", "tidy"])

    def test_reuse_all_selected_checks(self):
        outputs, _, _ = self.run_cli(
            clippy=(MACOS,), evidence={"build": 42, "clippy": 42, "tidy": 43},
        )
        self.assertEqual(outputs, {"clippy": "[]", "tidy": "[]",
                                   "build_reused": "42", "clippy_reused": "42", "tidy_reused": "43"})

    def test_skip_lookup_when_no_macos_checks_are_selected(self):
        outputs, _, verify = self.run_cli(build="false", clippy=(LINUX,), tidy=())
        self.assertEqual(outputs, {"clippy": f'["{LINUX}"]', "tidy": "[]"})
        verify.assert_not_called()

    def test_lookup_errors_leave_checks_selected(self):
        for error in (subprocess.TimeoutExpired("gh", 10), FileNotFoundError(), ValueError(), KeyError()):
            with self.subTest(error=error):
                outputs, stderr, _ = self.run_cli(error=error)
                self.assertEqual(outputs, {"clippy": f'["{MACOS}","{LINUX}"]', "tidy": f'["{MACOS}"]'})
                self.assertIn("Running the selected checks", stderr)


class VerdictTest(unittest.TestCase):
    def run_verdict(self, outputs, *, source="success", build="skipped", clippy="skipped", tidy="skipped"):
        workflow = Path(__file__).resolve().parents[1] / "workflows" / "ci.yml"
        verdict = workflow.read_text().split("  verdict:\n", 1)[1]
        script = dedent(verdict.split("python3 - <<'PY'\n", 1)[1].rsplit("\n          PY", 1)[0])
        jobs = {
            "source": {"result": source, "outputs": outputs},
            "build": {"result": build},
            "clippy": {"result": clippy},
            "clang-tidy": {"result": tidy},
        }
        with TemporaryDirectory() as temp:
            summary = Path(temp) / "summary.md"
            with patch.dict(os.environ, JOBS=json.dumps(jobs), GITHUB_STEP_SUMMARY=str(summary)):
                with redirect_stdout(StringIO()), self.assertRaises(SystemExit) as result:
                    exec(script, {})
            return result.exception.code, summary.read_text()

    def test_reports_independent_evidence_and_remaining_checks(self):
        failed, summary = self.run_verdict(
            {"build": "true", "build_reused": "42", "clippy": f'["{LINUX}"]',
             "clippy_reused": "43", "tidy": "[]", "tidy_reused": "44"},
            clippy="success",
        )
        self.assertFalse(failed)
        self.assertIn("**build** — macOS verified in PR run 42", summary)
        self.assertIn("**clippy** — success, macOS verified in PR run 43", summary)
        self.assertIn("**clang-tidy** — macOS verified in PR run 44", summary)

    def test_reused_macos_cannot_mask_missing_or_failed_linux_check(self):
        outputs = {"build": "false", "clippy": f'["{LINUX}"]', "clippy_reused": "43", "tidy": "[]"}
        for result in ("skipped", "failure", "cancelled"):
            with self.subTest(result=result):
                failed, summary = self.run_verdict(outputs, clippy=result)
                self.assertTrue(failed)
                self.assertIn(f"**clippy** — {result}", summary)

    def test_missing_or_failed_source_blocks_verdict(self):
        failed, _ = self.run_verdict({}, source="failure")
        self.assertTrue(failed)

    def test_unselected_draft_jobs_can_skip(self):
        failed, _ = self.run_verdict({"build": "false", "clippy": "[]", "tidy": "[]"})
        self.assertFalse(failed)

    def test_selected_checks_without_evidence_must_succeed(self):
        outputs = {"build": "true", "clippy": f'["{MACOS}"]', "tidy": f'["{MACOS}"]'}
        failed, _ = self.run_verdict(outputs, build="success", clippy="success", tidy="success")
        self.assertFalse(failed)
        failed, _ = self.run_verdict(outputs, build="success", clippy="success")
        self.assertTrue(failed)
