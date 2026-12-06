#!/usr/bin/env python3
"""Hermetic contract tests for the RustyCore Forever GitHub validation workflows."""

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
CODEX_REVIEW_GATE = WORKFLOWS / "codex-review-gate.yml"
EXTRACTOR_REPO = "repository: alseif0x/rustycore-extractors"
EXTRACTOR_REF = "ref: d8f4044f63f4d47fcb44d655d11cea90889ec8ea"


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
        self.assertIn('  push:\n    branches:\n      - "forever"', triggers)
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
        self.assertIn('  pull_request:\n    branches: ["forever"]', triggers)
        pull_request = triggers.split("  pull_request:\n", 1)[1].split("\n\nconcurrency:", 1)[0]
        self.assertNotIn("paths:", pull_request)
        self.assertNotIn("pull_request_target:", workflow)

        self.assertIn("permissions:\n  contents: read", workflow)
        self.assertIn("persist-credentials: false", workflow)
        self.assertNotIn("secrets.", workflow)
        first_party = "github.event.pull_request.user.login != 'alseif0x'"
        self.assertEqual(workflow.count(first_party), 2)

        # Forever sibling checkout and #1510 cache workspace alignment.
        self.assertIn("working-directory: rustycore", workflow)
        self.assertIn("path: rustycore", workflow)
        self.assertIn(EXTRACTOR_REPO, workflow)
        self.assertIn(EXTRACTOR_REF, workflow)
        self.assertIn("path: rustycore-extractors", workflow)
        self.assertIn("rust-src-dir: rustycore", workflow)
        self.assertIn("rustycore -> target", workflow)
        self.assertIn("$GITHUB_WORKSPACE/rustycore/.protoc-version", workflow)
        self.assertIn('git -C "$GITHUB_WORKSPACE/rustycore"', workflow)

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

        for block in run_blocks(workflow):
            self.assertNotIn("${{", block)

    def test_removed_determinism_workflow_is_absent(self) -> None:
        self.assertFalse((WORKFLOWS / "validation-determinism.yml").exists())

    def test_issue_state_drift_checks_out_forever(self) -> None:
        workflow = ISSUE_STATE_DRIFT.read_text(encoding="utf-8")
        self.assertIn('ref: "forever"', workflow)
        self.assertIn("persist-credentials: false", workflow)
        for block in run_blocks(workflow):
            self.assertNotIn("${{", block)

    def test_codex_review_gate_targets_forever(self) -> None:
        workflow = CODEX_REVIEW_GATE.read_text(encoding="utf-8")
        self.assertIn('      - "forever"', workflow)
        self.assertNotIn('      - "3.4.3"', workflow)
        for block in run_blocks(workflow):
            self.assertNotIn("${{", block)

    def test_wow_database_live_uses_rust_cache_and_forever_layout(self) -> None:
        workflow = WOW_DATABASE_LIVE.read_text(encoding="utf-8")
        self.assertIn('      - "forever"', workflow)
        self.assertNotIn('      - "3.4.3"', workflow)
        self.assertIn("uses: Swatinem/rust-cache@", workflow)
        self.assertIn("working-directory: rustycore", workflow)
        self.assertIn(EXTRACTOR_REPO, workflow)
        self.assertIn(EXTRACTOR_REF, workflow)
        self.assertIn("rustycore -> target", workflow)
        for block in run_blocks(workflow):
            self.assertNotIn("${{", block)

    def test_qa_artifact_uses_forever_layout_and_parallel_jobs(self) -> None:
        workflow = QA_ARTIFACT.read_text(encoding="utf-8")
        self.assertIn('      - "forever"', workflow)
        self.assertNotIn('      - "3.4.3"', workflow)
        self.assertNotIn('CARGO_BUILD_JOBS: "1"', workflow)
        self.assertIn('CARGO_BUILD_JOBS: "2"', workflow)
        self.assertIn("working-directory: rustycore", workflow)
        self.assertIn(EXTRACTOR_REPO, workflow)
        self.assertIn(EXTRACTOR_REF, workflow)
        self.assertIn("rustycore -> target", workflow)
        self.assertIn("path: rustycore/qa-artifact/", workflow)
        for block in run_blocks(workflow):
            self.assertNotIn("${{", block)


if __name__ == "__main__":
    unittest.main()
