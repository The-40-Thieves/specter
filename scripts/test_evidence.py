"""Policy tests for the Actions receiver. No network or credentials required."""
import unittest
import hashlib
import json
import os
import subprocess
from pathlib import Path
from unittest.mock import patch


class Receiver(unittest.TestCase):
    def test_only_current_main_ci_can_trigger_merge_evidence(self):
        from evidence import select, REPO_ID, REPO, CI_ID
        repo = {'id': REPO_ID, 'full_name': REPO}
        sha = '1' * 40
        run = dict(id=123, workflow_id=CI_ID, repository=repo, head_repository=repo,
                   path='.github/workflows/ci.yml', event='push', head_sha=sha,
                   status='completed', conclusion='success', head_branch='main', run_attempt=1)
        event = {'repository': repo, 'workflow_run': run, 'action': 'completed'}
        with patch('evidence.get', return_value=run):
            self.assertEqual(select('workflow_run', event, sha), ('live', sha, 123))
            for override in [dict(head_sha='2' * 40), dict(workflow_id=1), dict(head_branch='other'),
                             dict(head_repository={'id': 1}), dict(conclusion='failure'), dict(run_attempt=2)]:
                with self.subTest(override=override), self.assertRaises(ValueError):
                    select('workflow_run', dict(event, workflow_run={**run, **override}), sha)

    def test_dispatch_cannot_sign_a_caller_selected_revision(self):
        from evidence import select, REPO_ID, REPO, MERGE
        event = {'repository': {'id': REPO_ID, 'full_name': REPO}, 'ref': 'refs/heads/main'}
        self.assertEqual(select('workflow_dispatch', event, '1' * 40), ('historical', MERGE, None))
        with self.assertRaises(ValueError):
            select('workflow_dispatch', dict(event, ref='refs/heads/other'), '1' * 40)

    def test_rerun_rechecks_main_after_collection_and_before_linear(self):
        import evidence
        sha = '1' * 40
        repo = {'id': evidence.REPO_ID, 'full_name': evidence.REPO}
        run = dict(id=123, workflow_id=evidence.CI_ID, repository=repo, head_repository=repo,
                   path='.github/workflows/ci.yml', event='push', head_sha=sha,
                   status='completed', conclusion='success', head_branch='main', run_attempt=2)
        event = dict(repository=repo, workflow_run=run, action='completed')
        env = dict(GITHUB_REF='refs/heads/main', GITHUB_SHA=sha, GITHUB_RUN_ATTEMPT='2',
                   GITHUB_WORKFLOW_REF=evidence.WORKFLOW + '@refs/heads/main',
                   GITHUB_EVENT_NAME='workflow_run', GITHUB_EVENT_PATH='event.json',
                   SYNC_LINEAR='true', ATTESTATION_URL='https://example.org/attestation')
        snapshot = dict(repository_id=evidence.REPO_ID, repository=evidence.REPO, pr=2,
                        head='3' * 40, merge=sha, checks=[], reviewer={'app_id': 7},
                        merge_ci=dict(workflow={'run_id': 123}, other_nonpassing_checks=[]))
        current = {'ref': 'refs/heads/main', 'object': {'sha': sha, 'type': 'commit'}}
        stale = {'ref': 'refs/heads/main', 'object': {'sha': '2' * 40, 'type': 'commit'}}
        with patch.dict(os.environ, env, clear=True), patch('evidence.run', return_value=sha.encode()), \
                patch('evidence.Path.read_bytes', return_value=json.dumps(event).encode()), \
                patch('evidence.target', return_value=(2, snapshot['head'], sha)), \
                patch('evidence_github.collect', return_value=snapshot), patch('evidence.get') as get, \
                patch('evidence.RECEIPT') as receipt, patch('evidence_linear.sync') as publish:
            get.return_value = current
            data = json.dumps(evidence.collect_report('live', sha, 123)).encode()
            receipt.read_bytes.return_value = data
            os.environ['EXPECTED_DIGEST'] = hashlib.sha256(data).hexdigest()
            for refs in ([stale], [current, stale]):
                with self.subTest(refs=refs):
                    get.reset_mock()
                    get.side_effect = [run, *refs]
                    with self.assertRaisesRegex(ValueError, 'main'):
                        evidence.verify()
                    self.assertEqual([c.args[0] for c in get.call_args_list],
                                     ['actions/runs/123'] + ['git/ref/heads/main'] * len(refs))
                    publish.assert_not_called()

    def test_historical_benchmark_requires_current_workflow_not_current_merge(self):
        import evidence
        source = '1' * 40
        snapshot = dict(repository_id=evidence.REPO_ID, repository=evidence.REPO, pr=1,
                        head=evidence.HEAD, merge=evidence.MERGE, checks=[], reviewer={'app_id': 7},
                        merge_ci=dict(other_nonpassing_checks=[]))
        with patch.dict(os.environ, {'GITHUB_SHA': source}, clear=True), \
                patch('evidence_github.collect', return_value=snapshot), patch('evidence.get') as get:
            get.return_value = {'ref': 'refs/heads/main', 'object': {'sha': source, 'type': 'commit'}}
            report = evidence.collect_report('historical', evidence.MERGE, None, {})
            self.assertEqual(report['merge'], evidence.MERGE)
            get.return_value['object']['sha'] = evidence.MERGE
            with self.assertRaisesRegex(ValueError, 'main'):
                evidence.collect_report('historical', evidence.MERGE, None, {})

    def test_signing_job_rechecks_main_before_saving_the_bundle(self):
        workflow = Path(__file__).resolve().parents[1] / '.github/workflows/evidence.yml'
        job = workflow.read_text(encoding='utf-8').split('\n  sign:\n')[1].split('\n  verify:\n')[0]
        lines = [line.strip() for line in job.split('\n    steps:\n')[1].splitlines()
                 if line.strip() and not line.strip().startswith('#')]
        steps = []
        for line in lines:
            if line.startswith('- '):
                steps.append([])
            steps[-1].append(line)
        # Whole steps, so a comment, `|| true`, continue-on-error or custom shell fails here.
        # GitHub runs each script with bash -e: a failed test stops the copy that follows it.
        recheck = ['run: |',
                   "current=$(gh api repos/The-40-Thieves/specter/git/ref/heads/main --jq '.object.sha')",
                   'test "$current" = "$GITHUB_SHA"']
        token = 'GH_TOKEN: ${{ github.token }}'
        self.assertEqual(len(steps), 4)
        self.assertEqual(steps[0][1:], ['env:', token, *recheck])
        self.assertTrue(steps[1][1].startswith('uses: actions/attest@'))
        self.assertEqual(steps[2][1:], ['env:', token, 'BUNDLE: ${{ steps.sign.outputs.bundle-path }}',
                                        *recheck, 'cp -- "$BUNDLE" specter.sigstore.json'])
        self.assertTrue(steps[3][0].startswith('- uses: actions/upload-artifact@'))
        self.assertNotIn('defaults:', job)

    def test_tampered_receipt_cannot_reach_linear(self):
        from evidence import check_digest
        with self.assertRaises(ValueError):
            check_digest(b'changed', '1' * 64)

    def test_failed_signature_never_publishes(self):
        import evidence
        env = dict(SYNC_LINEAR='true', EXPECTED_DIGEST=hashlib.sha256(b'{}').hexdigest(),
                   GITHUB_SHA='1' * 40)
        with patch.dict(os.environ, env, clear=True), patch('evidence.context', return_value=(
                'live', '1' * 40, 123)), patch('evidence.RECEIPT') as receipt, patch(
                'evidence.run', side_effect=subprocess.CalledProcessError(1, 'gh')) as command, patch(
                'evidence_linear.sync') as publish:
            receipt.read_bytes.return_value = b'{}'
            with self.assertRaises(subprocess.CalledProcessError):
                evidence.verify()
            self.assertIn(evidence.WORKFLOW, command.call_args.args)
            self.assertIn('--deny-self-hosted-runners', command.call_args.args)
            publish.assert_not_called()


if __name__ == '__main__':
    unittest.main()
