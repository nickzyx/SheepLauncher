import unittest
from unittest.mock import patch

import reuse_build


@patch.dict("os.environ", GITHUB_REPOSITORY="org/repo")
class ReuseTest(unittest.TestCase):
    @patch.object(reuse_build, "api")
    def test_require_single_merge(self, api):
        for parents in (["base"], ["other", "head"], ["base", "head", "other"]):
            self.assertIsNone(reuse_build.verified_run(parents, "base", "tree"))
        api.assert_not_called()

    @patch.object(reuse_build, "api")
    def test_require_exact_successful_job(self, api):
        for name, conclusion, expected in (
            ("macOS build (base tree)", "success", 42),
            ("macOS build (base tree)", "skipped", None),
            ("macOS build (base tree)", "failure", None),
            ("macOS build (other tree)", "success", None),
            ("macOS build (base other)", "success", None),
        ):
            with self.subTest(name=name, conclusion=conclusion):
                api.side_effect = [
                    {"workflow_runs": [{"id": 42, "head_repository": {"full_name": "org/repo"}}]},
                    {"jobs": [{"name": name, "conclusion": conclusion}]},
                ]
                self.assertEqual(reuse_build.verified_run(["base", "head"], "base", "tree"), expected)
                self.assertIn("head_sha=head", api.call_args_list[-2].args[0])
