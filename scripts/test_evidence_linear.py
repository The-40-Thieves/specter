"""Offline routing and transport tests; no proof or verifier is simulated."""
import json
import unittest
import uuid
from types import SimpleNamespace
from unittest.mock import patch

if __package__:
    from . import evidence_linear as linear
else:
    import evidence_linear as linear


URL = 'https://github.com/The-40-Thieves/specter/attestations/123'
REPORT = dict(repository='The-40-Thieves/specter', repository_id=1518030097,
              pr=1, head='e8542fffca4e162018a8b8b2ed275ebe2cefe277',
              merge='aae05d2c61fda4ed8285fe954b0297fcabe64d83',
              tree='1ff3008ab27b49aee6b92c86f538373e378496b7',
              work_order='WO-THE-2287', reviewer={'note': '@unsafe'})


class PreviewTests(unittest.TestCase):
    def test_benchmark(self):
        with patch.object(linear, 'os', None):
            plan = linear.preview(REPORT, URL)
        self.assertEqual(plan['identifier'], 'THE-2542')
        self.assertEqual(uuid.UUID(plan['id']).version, 4)
        self.assertEqual(plan['id'], linear.preview(REPORT, URL)['id'])
        self.assertEqual(plan['issueId'], '58df78ff-dbec-4602-9c7d-d9f062fd215e')
        for field in [URL, '/pull/1', REPORT['head'], REPORT['merge'], REPORT['tree']]:
            self.assertIn(field, plan['body'])
        self.assertNotIn('@unsafe', plan['body'])
        self.assertNotIn('approved', plan['body'].lower())
    def test_live(self):
        workflow = 'https://github.com/The-40-Thieves/specter/actions/runs/99'
        live = dict(REPORT, mode='live', work_order='WO-THE-2537', pr=2,
                    head='1'*40, merge='2'*40, workflow_url=workflow)
        plan = linear.preview(live, URL)
        self.assertEqual(plan['identifier'], 'THE-2537')
        self.assertEqual(plan['issueId'], '532d32ad-15c1-43c1-a9a2-6eee9edbbb9c')
        self.assertIn(workflow, plan['body'])
        for change in [dict(pr=1), dict(mode=None), dict(work_order='WO-THE-2287'),
                       dict(workflow_url=workflow+'?bad')]:
            with self.assertRaises(ValueError):
                linear.preview(live | change, URL)

    def test_invalid(self):
        for key, value in dict(pr=True, repository_id=1518030097.0, repository='fork',
                               head='0'*40, merge='1'*40, tree='z'*40, reviewer=[],
                               mode='live', work_order='WO-THE-2537').items():
            with self.assertRaises(ValueError):
                linear.preview(REPORT | {key: value}, URL)
        for url in [URL+'\n', URL+'?x', URL+'١', URL.replace('github.com','github.com.evil')]:
            with self.assertRaises(ValueError):
                linear.preview(REPORT, url)

class SyncTests(unittest.TestCase):
    def setUp(self):
        self.env = {'LINEAR_API_KEY': 'offline'}
        self.enterContext(patch.object(linear, 'os', SimpleNamespace(environ=self.env)))
        self.connect = self.enterContext(patch('http.client.HTTPSConnection'))
        self.request = self.connect.return_value.request
        self.plan = linear.preview(REPORT, URL)
        self.issue = dict(id=self.plan['issueId'], identifier='THE-2542', archivedAt=None,
                          team=dict(id='e6849981-3b25-452d-881c-3d8397e65626'),
                          project=dict(id='bb2e5106-e3c9-4288-a378-aac7fc33f616'))
        self.comment = dict(id=self.plan['id'], issue=self.issue, archivedAt=None,
                            body=self.plan['body'])
        self.page = dict(nodes=[], pageInfo=dict(hasNextPage=False))
        self.lookup = dict(data=dict(issue=self.issue, comments=self.page))
        self.created = dict(data=dict(commentCreate=dict(success=True, comment=self.comment)))

    def replies(self, *items, status=200):
        def reply(item):
            if isinstance(item, Exception):
                return item
            return SimpleNamespace(status=status, read=lambda *_: json.dumps(item).encode())
        self.connect.return_value.getresponse.side_effect = [reply(i) for i in items]

    def test_create_and_repeat(self):
        self.replies(self.lookup, self.created)
        self.assertEqual(linear.sync(REPORT, URL)['status'], 'created')
        self.page['nodes'].append(self.comment)
        self.replies(self.lookup)
        self.assertEqual(linear.sync(REPORT, URL)['status'], 'existing')
        self.assertEqual(self.request.call_count, 3)
        for call in self.connect.call_args_list:
            self.assertEqual(call.args[0], 'api.linear.app')
        for call in self.request.call_args_list:
            self.assertEqual(call.args[:2], ('POST', '/graphql'))
            self.assertEqual(call.args[3]['Authorization'], 'offline')
        lookup, create, repeat = [json.loads(c.args[2]) for c in self.request.call_args_list]
        self.assertEqual(lookup, repeat)
        self.assertIn('query', lookup['query'])
        self.assertIn('commentCreate', create['query'])
        self.assertNotIn('issueUpdate', create['query'])
        self.assertEqual(create['variables']['input'], dict(issueId=self.plan['issueId'],
                         id=self.plan['id'], body=self.plan['body'], doNotSubscribeToIssue=True))

    def test_no_key(self):
        self.env.clear()
        with self.assertRaises(RuntimeError):
            linear.sync(REPORT, URL)
        self.connect.assert_not_called()

    def test_refuse_uncertain_lookup(self):
        for field in ['id', 'identifier', 'team', 'project']:
            with patch.dict(self.issue, {field: None}):
                self.replies(self.lookup)
                with self.assertRaises(RuntimeError):
                    linear.sync(REPORT, URL)
        for page in [None, {}, dict(nodes=[], pageInfo=dict(hasNextPage=True)),
                     self.page | dict(nodes=[self.comment | dict(body='changed')])]:
            self.replies(dict(data=dict(issue=self.issue, comments=page)))
            with self.assertRaises(RuntimeError):
                linear.sync(REPORT, URL)
        self.assertEqual(self.request.call_count, 8)

    def test_redirect(self):
        self.replies(self.lookup, status=307)
        with self.assertRaises(RuntimeError):
            linear.sync(REPORT, URL)
        self.request.assert_called_once()

    def test_no_retry(self):
        for result in [TimeoutError('offline'), self.created | dict(errors=[{}]),
                       dict(data=dict(commentCreate=dict(success=False, comment=self.comment))),
                       dict(data=dict(commentCreate=dict(success=True, comment={})))]:
            self.request.reset_mock()
            self.replies(self.lookup, result)
            with self.assertRaises(RuntimeError) as err:
                linear.sync(REPORT, URL)
            self.assertNotIn('offline', str(err.exception))
            self.assertEqual(self.request.call_count, 2)
    def test_verified_ci_link(self):
        link = 'https://github.com/The-40-Thieves/specter/actions/runs/91'
        for extra in [dict(ci_event_run=91), dict(workflow=dict(run_id=91)),
                      dict(head_ci=dict(workflow=dict(run_id=91)))]:
            self.assertIn(link, linear.preview(REPORT | extra, URL)['body'])
        with self.assertRaises(ValueError):
            linear.preview(REPORT | dict(ci_event_run=True), URL)
