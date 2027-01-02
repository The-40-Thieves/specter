"""Offline fixtures for the read-only GitHub collector."""
import json
import subprocess
import unittest
from copy import deepcopy
from unittest.mock import patch

if __package__:
    from . import evidence_github as gh
else:
    import evidence_github as gh

HEAD = 'a' * 40
BASE = 'b' * 40
TREE = 'c' * 40
MERGE = 'd' * 40
REPO = {'id': 1518030097, 'full_name': 'The-40-Thieves/specter'}
PR = {'id': 33, 'number': 2, 'state': 'open', 'draft': False, 'merged': False,
      'merged_at': None, 'merge_commit_sha': None, 'updated_at': '2027-01-01T01:00:00Z',
      'base': {'repo': REPO, 'ref': 'main', 'sha': BASE},
      'head': {'repo': REPO, 'ref': 'branch', 'sha': HEAD}}


class Evidence(unittest.TestCase):
    def setUp(self):
        self.data = {'pulls/2': deepcopy(PR)}
        self.calls = []
        runner = patch.object(subprocess, 'run', side_effect=self.respond)
        runner.start()
        self.addCleanup(runner.stop)

    def respond(self, argv, **kwargs):
        self.assertIsInstance(argv, list)
        self.assertEqual(argv[:2], ['gh', 'api'])
        self.assertFalse(kwargs.get('shell'))
        self.assertIn('github.com', argv)
        path = argv[-1].removeprefix('repos/The-40-Thieves/specter/')
        self.calls.append(path)
        data = self.data[path]
        if '--slurp' in argv and isinstance(data, dict):
            data = [data]  # gh wraps every page in one list, even a single page.
        return subprocess.CompletedProcess(argv, 0, json.dumps(data).encode(), b'')

    def add_checks(self, sha=HEAD, run_id=123):
        names = ['Gitleaks', 'Docker build (server)', 'Docker build (web)', 'Web & MCP Apps',
                 'Rust, PostgreSQL 17, Specter and browser tests']
        apps = [(name, 15368, 'github-actions') for name in names]
        if sha == HEAD:
            apps += [('CodeQL', 57789, 'github-advanced-security'),
                     ('SonarCloud Code Analysis', 12526, 'sonarqubecloud'),
                     ('semgrep-cloud-platform/scan', 4111460, 'semgrep-code-the-40-thieves'),
                     ('Greptile Review', 867647, 'greptile-apps')]
        runs = [{'id': i, 'head_sha': sha, 'name': name, 'app': {'id': app, 'slug': slug},
                 'status': 'completed', 'conclusion': 'success', 'check_suite': {'id': run_id + 1},
                 'details_url': f'https://github.com/The-40-Thieves/specter/actions/runs/{run_id}/job/{i}'}
                for i, (name, app, slug) in enumerate(apps, 11)]
        self.data[f'commits/{sha}/check-runs?filter=all&per_page=100'] = {
            'total_count': len(runs), 'check_runs': runs}
        self.data[f'actions/runs/{run_id}'] = {
            'id': run_id, 'name': 'Specter CI', 'workflow_id': 474292441,
            'path': '.github/workflows/ci.yml', 'head_sha': sha, 'status': 'completed',
            'conclusion': 'success', 'repository': REPO, 'head_repository': REPO,
            'head_branch': 'branch' if sha == HEAD else 'main', 'check_suite_id': run_id + 1,
            'event': 'pull_request' if sha == HEAD else 'push', 'pull_requests': [{'number': 2}]}
        return runs

    def test_checks_and_workflow(self):
        self.add_checks()
        def check():
            return gh._checks(HEAD, 'branch', 2)
        self.assertEqual(len(check()['checks']), 9)
        for change in [{'event': 'push'}, {'path': 'other'}, {'head_sha': BASE},
                       {'head_branch': 'other'}, {'check_suite_id': 5}, {'conclusion': 'failure'},
                       {'pull_requests': [{'number': 3}]}, {'workflow_id': 4}]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.add_checks()
                self.data['actions/runs/123'].update(change)
                check()
        for change in [{'app': {'id': 867647, 'slug': 'wrong'}}, {'head_sha': BASE},
                       {'app': {'id': 1, 'slug': 'greptile-apps'}}, {'conclusion': 'neutral'},
                       {'name': 'Greptile Review '}, {'status': 'pending'}]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.add_checks()[-1].update(change)
                check()
        for mode in ['missing', 'partial', 'duplicate', 'spoof', 'failure', 'pending']:
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                runs = self.add_checks()
                if mode in ['partial', 'missing']:
                    runs.pop()
                else:
                    extra = dict(runs[-1], id=77)
                    if mode == 'spoof':
                        extra['app'] = {'id': 3, 'slug': 'other'}
                    if mode in ['failure', 'pending']:
                        extra.update(name='extra', conclusion=mode)
                    runs.append(extra)
                if mode != 'partial':
                    self.data[f'commits/{HEAD}/check-runs?filter=all&per_page=100']['total_count'] = len(runs)
                check()

    def open_fixture(self):
        self.add_checks()
        self.data[f'commits/{HEAD}'] = {'sha': HEAD, 'commit': {'tree': {'sha': TREE}}}
        self.data[f'commits/{HEAD}/status?per_page=100'] = {
            'sha': HEAD, 'state': 'success', 'total_count': 1, 'statuses': [{'id': 8, 'state': 'success'}]}
        self.data['pulls/2/reviews?per_page=100'] = [[]]
        self.data['pulls/2']['body'] = 'private body'

    def test_open_and_last_read(self):
        self.open_fixture()
        evidence = gh.collect(2, HEAD, None)
        self.assertEqual(evidence['tree'], TREE)
        self.assertEqual(evidence['reviewer']['verdict'], 'CHECK_PASS')
        self.assertIsNone(evidence['reviewer']['exception'])
        self.assertNotIn('private body', json.dumps(evidence))
        self.assertEqual(self.calls[-1], 'pulls/2')
        self.assertEqual(self.calls.count('pulls/2'), 2)
        self.calls.clear()
        def race(argv, **kwargs):
            if self.calls:
                self.data['pulls/2']['head']['sha'] = BASE
            return self.respond(argv, **kwargs)
        with patch.object(subprocess, 'run', side_effect=race), self.assertRaisesRegex(ValueError, 'stale'):
            gh.collect(2, HEAD, None)

    def test_dismissal_changes_receipt_without_changing_count(self):
        self.open_fixture()
        review = dict(id=77, user={'id': 9}, state='APPROVED', commit_id=HEAD)
        self.data['pulls/2/reviews?per_page=100'] = [[review]]
        before = gh.collect(2, HEAD, None)
        review['state'] = 'DISMISSED'
        self.assertNotEqual(before, gh.collect(2, HEAD, None))

    def test_reviews_and_status(self):
        self.open_fixture()
        reviews = self.data['pulls/2/reviews?per_page=100'][0]
        def review(user, state):
            reviews.append({'id': len(reviews) + 1, 'user': {'id': user}, 'state': state, 'commit_id': HEAD})
        review(1, 'CHANGES_REQUESTED')
        review(1, 'COMMENTED')
        review(2, 'APPROVED')
        with self.assertRaisesRegex(ValueError, 'changes'):
            gh.collect(2, HEAD, None)
        review(1, 'APPROVED')
        gh.collect(2, HEAD, None)
        status = self.data[f'commits/{HEAD}/status?per_page=100']
        status['state'] = 'pending'
        with self.assertRaises(ValueError):
            gh.collect(2, HEAD, None)
        status.update(total_count=0, statuses=[])
        gh.collect(2, HEAD, None)
        self.data['pulls/2/reviews?per_page=100'] = []
        with self.assertRaises(ValueError):
            gh.collect(2, HEAD, None)


    def test_reads_every_result_page(self):
        self.open_fixture()
        checks = f'commits/{HEAD}/check-runs?filter=all&per_page=100'
        statuses = f'commits/{HEAD}/status?per_page=100'
        required = self.data[checks]['check_runs']
        extra = [dict(required[0], id=1000 + i, name=f'extra {i}') for i in range(100)]
        rows = [{'id': i, 'state': 'success'} for i in range(1, 102)]
        def pages(first=extra, last=required, totals=None):
            totals = totals or [len(first) + len(last)] * 2
            return [{'total_count': total, 'check_runs': part}
                    for total, part in zip(totals, (first, last), strict=True)]
        def status_pages(**change):
            return [{'sha': HEAD, 'state': 'success', 'total_count': 101, 'statuses': rows[:100]},
                    {'sha': HEAD, 'state': 'success', 'total_count': 101, 'statuses': rows[100:]} | change]
        self.data[checks] = pages()
        self.data[statuses] = status_pages()
        evidence = gh.collect(2, HEAD, None)
        self.assertEqual(len(evidence['checks']), 9)
        self.assertEqual(len(evidence['status_ids']), 101)
        # Each case has one fault and keeps every other required check, so the reason is exact.
        late = dict(required[0], id=5000, name='late', conclusion='failure')
        failed = dict(required[0], conclusion='failure')
        for label, bad, reason in [
                ('failed extra check', pages(last=[*required, late]), 'failed or pending head check'),
                ('failed required check', pages(last=[failed, *required[1:]]), 'unsuccessful check: Gitleaks'),
                ('gap', pages(first=extra[1:], totals=[109, 109]), 'incomplete GitHub result'),
                ('overlap', pages(last=[extra[0], *required]), 'duplicate result ID'),
                ('changed total', pages(totals=[109, 110]), 'incomplete GitHub result'),
                ('no pages', [], 'missing result pages')]:
            with self.subTest(label), self.assertRaisesRegex(ValueError, reason):
                self.data[checks] = bad
                gh.collect(2, HEAD, None)
        self.data[checks] = pages()
        for change in [{'sha': BASE}, {'state': 'failure'}]:
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, 'unsuccessful commit status'):
                self.data[statuses] = status_pages(**change)
                gh.collect(2, HEAD, None)

    def merged_fixture(self):
        self.open_fixture()
        self.data['pulls/2'].update(state='closed', merged=True, merged_at='2027-01-01T02:00:00Z',
                                    merge_commit_sha=MERGE)
        self.add_checks(MERGE, 456)
        commit = {'sha': MERGE, 'parents': [{'sha': BASE}, {'sha': HEAD}],
                  'committer': {'login': 'web-flow', 'id': 19864447},
                  'commit': {'tree': {'sha': TREE}, 'verification': {'verified': True, 'reason': 'valid'}}}
        self.data[f'commits/{MERGE}'] = commit
        return commit

    def test_verified_merge(self):
        self.merged_fixture()
        evidence = gh.collect(2, HEAD, MERGE)
        self.assertEqual(evidence['merge_ci']['workflow']['event'], 'push')
        self.assertIsNone(evidence['reviewer']['exception'])
        self.assertEqual(self.calls[-1], 'pulls/2')
        for path, value in [('sha', HEAD), ('commit.tree.sha', BASE),
                            ('parents', [{'sha': HEAD}, {'sha': BASE}]), ('parents', [{'sha': HEAD}]),
                            ('committer.id', 5), ('commit.verification.verified', False)]:
            with self.subTest(path=path), self.assertRaises(ValueError):
                obj = self.merged_fixture()
                *keys, key = path.split('.')
                for part in keys:
                    obj = obj[part]
                obj[key] = value
                gh.collect(2, HEAD, MERGE)
        self.merged_fixture()
        self.data['actions/runs/456']['event'] = 'pull_request'
        with self.assertRaises(ValueError):
            gh.collect(2, HEAD, MERGE)

    def test_exception_bound_to_exact_historical_pr(self):
        h = 'e8542fffca4e162018a8b8b2ed275ebe2cefe277'
        m = 'aae05d2c61fda4ed8285fe954b0297fcabe64d83'
        self.assertEqual(gh._exception(1, h, m)['head'], h)
        for args in [(2, h, m), (1, HEAD, m), (1, h, None), (1, h, MERGE)]:
            self.assertIsNone(gh._exception(*args))


    def test_open_requires_link_to_this_pr(self):
        self.open_fixture()
        self.data['actions/runs/123']['pull_requests'] = []
        with self.assertRaisesRegex(ValueError, 'PR link'):
            gh.collect(2, HEAD, None)

    def test_disclose_outside_merge_ci(self):
        self.merged_fixture()
        runs = self.data[f'commits/{MERGE}/check-runs?filter=all&per_page=100']
        runs['check_runs'].append({'id': 100, 'head_sha': MERGE, 'name': 'SonarCloud Code Analysis',
                                   'status': 'completed', 'app': {'id': 12526}, 'conclusion': 'failure'})
        runs['total_count'] += 1
        merge_ci = gh.collect(2, HEAD, MERGE)['merge_ci']
        self.assertEqual(merge_ci['other_nonpassing_checks'][0]['result'], 'failure')


    def test_reject_before_other_reads(self):
        for args in [(True, HEAD, None), (2, '../bad', None), (2, HEAD, 'short')]:
            with self.assertRaises(ValueError):
                gh.collect(*args)
        self.assertFalse(self.calls)
        for path, value in [('head.sha', BASE), ('head.repo.id', 99), ('base.ref', 'dev'),
                            ('base.repo.full_name', 'other'), ('draft', True), ('number', 1),
                            ('state', 'closed'), ('merged', True)]:
            with self.subTest(path=path), self.assertRaises(ValueError):
                obj = self.data['pulls/2'] = deepcopy(PR)
                *keys, key = path.split('.')
                for part in keys:
                    obj = obj[part]
                obj[key] = value
                gh.collect(2, HEAD, None)
        self.data['pulls/2'] = PR
        with self.assertRaises(ValueError):
            gh.collect(2, HEAD, MERGE)
