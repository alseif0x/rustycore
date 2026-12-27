#!/usr/bin/env python3
"""Hermetic contract tests for the RustyCore GitHub validation workflows."""

from __future__ import annotations

from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[1]
WORKFLOWS = ROOT / ".github" / "workflows"
RUST_CI = WORKFLOWS / "rust-ci.yml"
FULL_VALIDATION = WORKFLOWS / "validate-full.yml"
ISSUE_STATE_DRIFT = WORKFLOWS / "issue-state-drift.yml"
WOW_DATABASE_LIVE = WORKFLOWS / "wow-database-live.yml"
QA_ARTIFACT = WORKFLOWS / "qa-world-server-artifact.yml"


def run_blocks(workflow: str) -> list[str]:
    """Extract shell bodies from run keys for interpolation checks."""
    lines = workflow.splitlines()
    blocks: list[str] = []
    for index, line in enumerate(lines):
        stripped = line.lstrip()
        if not stripped.startswith("run:"):
            continue
        value = stripped[len("run:"):].strip()
        indent = len(line) - len(stripped)
        if value == "|":
            body: list[str] = []
            for candidate in lines[index + 1:]:
                if candidate.strip() and len(candidate) - len(candidate.lstrip()) <= indent:
                    break
                body.append(candidate[indent + 2:] if candidate else "")
            blocks.append("\n".join(body) + "\n")
        else:
            blocks.append(value + "\n")
    return blocks


class ValidationWorkflowContractTests(unittest.TestCase):
    def test_rust_ci_contract(self) -> None:
        workflow = RUST_CI.read_text(encoding="utf-8")
        triggers = workflow.split("permissions:", 1)[0]
        self.assertNotIn("pull_request:", triggers)
        self.assertNotIn("pull_request_target:", triggers)
        self.assertNotIn("github.event.pull_request", workflow)
        self.assertIn('  push:\n    branches:\n      - "3.4.3"', triggers)
        self.assertIn('  schedule:\n    - cron: "0 6 * * 1"', triggers)
        self.assertIn("  workflow_dispatch:\n", triggers)

        # Legacy validation-v2 job must be removed; rust-ci delegates solely to validate-full.yml.
        self.assertNotIn("validation-v2", workflow)
        self.assertNotIn("  validation:\n", workflow)
        audit_job = workflow.split("  audit:\n", 1)[1]
        self.assertIn("uses: ./.github/workflows/validate-full.yml", audit_job)
        self.assertIn("whole_workspace: true", audit_job)
        self.assertIn("base: ${{ github.event.before || github.sha }}", audit_job)
        self.assertNotIn("concurrency:", audit_job)

        for block in run_blocks(workflow):
            self.assertNotIn("${{", block)

    def test_full_validation_contract(self) -> None:
        workflow = FULL_VALIDATION.read_text(encoding="utf-8")
        triggers = workflow.split("permissions:", 1)[0]
        self.assertIn("  workflow_call:\n", triggers)
        self.assertIn('  pull_request:\n    branches: ["3.4.3"]', triggers)
        pull_request = triggers.split("  pull_request:\n", 1)[1].split("\n\nconcurrency:", 1)[0]
        self.assertNotIn("paths:", pull_request)
        self.assertNotIn("pull_request_target:", workflow)

        self.assertIn("permissions:\n  contents: read", workflow)
        self.assertIn("persist-credentials: false", workflow)
        self.assertNotIn("secrets.", workflow)
        first_party = "github.event.pull_request.user.login != 'alseif0x'"
        self.assertEqual(workflow.count(first_party), 2)

        concurrency = triggers.split("\nconcurrency:\n", 1)[1]
        direct_pr = "github.event_name == 'pull_request' &&" in concurrency
        workflow_file_guard = "contains(github.workflow_ref, '/.github/workflows/validate-full.yml@')" in concurrency
        self.assertTrue(direct_pr and workflow_file_guard)
        self.assertIn("format('full-validation-pr-{0}', github.event.pull_request.number)", concurrency)
        self.assertIn("format('full-validation-run-{0}', github.run_id)", concurrency)
        cancel = concurrency.split("cancel-in-progress:", 1)[1]
        self.assertTrue(direct_pr and workflow_file_guard and "github.run_id" not in cancel)

        self.assertIn("  verdict:\n    name: Full validation\n", workflow)
        self.assertIn("    needs: validate\n", workflow)
        self.assertIn(
            "if: ${{ always() && (github.event_name != 'pull_request' || github.event.pull_request.user.login != 'alseif0x') }}",
            workflow,
        )
        self.assertIn("OUTCOME: ${{ needs.validate.result }}", workflow)
        self.assertIn('run: test "$OUTCOME" = success', workflow)
        self.assertIn('["tests","production","compositor","policy","inventory"]', workflow)
        self.assertIn('if [[ "$WHOLE_WORKSPACE" == true ]]; then scope+=(--workspace); fi', workflow)
        self.assertIn("if: inputs.whole_workspace", workflow)
        self.assertIn("if-no-files-found: error", workflow)
        self.assertIn("rustup target add wasm32-unknown-unknown", workflow)

        for block in run_blocks(workflow):
            self.assertNotIn("${{", block)

    def test_removed_determinism_workflow_is_absent(self) -> None:
        self.assertFalse((WORKFLOWS / "validation-determinism.yml").exists())

    def test_issue_state_drift_checks_out_343(self) -> None:
        workflow = ISSUE_STATE_DRIFT.read_text(encoding="utf-8")
        self.assertIn('ref: "3.4.3"', workflow)
        self.assertIn("persist-credentials: false", workflow)
        for block in run_blocks(workflow):
            self.assertNotIn("${{", block)

    def test_wow_database_live_uses_rust_cache(self) -> None:
        workflow = WOW_DATABASE_LIVE.read_text(encoding="utf-8")
        self.assertIn("uses: Swatinem/rust-cache@", workflow)

    def test_qa_artifact_does_not_throttle_to_single_job(self) -> None:
        workflow = QA_ARTIFACT.read_text(encoding="utf-8")
        self.assertNotIn('CARGO_BUILD_JOBS: "1"', workflow)


if __name__ == "__main__":
    unittest.main()
