---
name: specter-delivery
description: Execute Specter's spec-first software delivery pipeline from assessment and PRD through architecture approval, Ed25519 DSSE gate signing, and [WO-XXX] commit provenance.
---

# Specter Governed Delivery Workflow

Use this skill when creating, advancing, or implementing work inside a Specter-managed project.

## Mandatory Sequence
1. **Load Approved Context:** Read `specter://projects/{project_id}/context` or call `specter_get_app_context` before modifying code.
2. **Progress Pipeline Stages:** Generate artifacts via `specter_generate_stage` in order (see `references/pipeline-stages.md`).
3. **Review Board & Policy Check:** Run `specter_review_board` and `specter_policy_evaluate` before requesting gate sign-off.
4. **Sign Gate Approval:** Approve via `specter_approve_gate` or inspect interactively with `specter_open_gate_pane`.
5. **Deliver Work Orders:** Prepare branch and commit tags with `specter_work_order` (`action: "prepare_commit"`), run agents via `specter_run_coding_agent`, and record delivery provenance with `specter_record_commit_provenance`.
6. **Verify Before Done:** Run `specter_scan_repo` and confirm zero critical/high findings.
