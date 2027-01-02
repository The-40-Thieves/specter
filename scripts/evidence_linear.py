"""Comment-only Linear sink. Caller MUST verify the report and attestation together first."""
import http.client
import hashlib
import json
import os
import re
import uuid

REPO = 'The-40-Thieves/specter'
BASE = f'https://github.com/{REPO}'
BENCHMARK = ('THE-2542', '58df78ff-dbec-4602-9c7d-d9f062fd215e')
LIVE = ('THE-2537', '532d32ad-15c1-43c1-a9a2-6eee9edbbb9c')


def _target(report):
    if not isinstance(report, dict) or not (
        report.get('repository') == REPO
        and type(report.get('repository_id')) is int and report['repository_id'] == 1518030097
        and type(report.get('pr')) is int and isinstance(report.get('reviewer'), dict)
        and all(isinstance(report.get(k), str) and re.fullmatch('[0-9a-fA-F]{40}', report[k])
                for k in ('head', 'merge', 'tree'))
    ):
        raise ValueError('Invalid evidence report')
    if (report['pr'] == 1 and report.get('mode', 'historical') in ('historical', 'benchmark')
            and report.get('work_order') == 'WO-THE-2287'
            and report['head'] == 'e8542fffca4e162018a8b8b2ed275ebe2cefe277'
            and report['merge'] == 'aae05d2c61fda4ed8285fe954b0297fcabe64d83'):
        return BENCHMARK
    if (report['pr'] > 1 and report.get('mode') == 'live'
            and report.get('work_order') == 'WO-THE-2537'):
        return LIVE
    raise ValueError('Evidence does not match an allowed target')


def preview(report: dict, attestation_url: str) -> dict:
    """Render the proposed comment without credentials or network access."""
    identifier, issue_id = _target(report)
    if not isinstance(attestation_url, str) or not re.fullmatch(
            re.escape(BASE) + '/attestations/[0-9]+', attestation_url):
        raise ValueError('Invalid attestation URL')
    workflow = report.get('workflow_url')
    if workflow is not None and (not isinstance(workflow, str) or not re.fullmatch(
            re.escape(BASE) + '/actions/runs/[0-9]+(?:/attempts/[0-9]+)?', workflow)):
        raise ValueError('Invalid workflow URL')
    run_id = report.get('ci_event_run')
    for source in (report, report.get('merge_ci'), report.get('head_ci')):
        if run_id is None and isinstance(source, dict) and isinstance(source.get('workflow'), dict):
            run_id = source['workflow'].get('run_id')
    if run_id is not None:
        if type(run_id) is not int or run_id <= 0:
            raise ValueError('Invalid workflow run ID')
        workflow = workflow or f'{BASE}/actions/runs/{run_id}'
    body = '\n\n'.join([
        f"Specter evidence: {report['work_order']} ({identifier})",
        f"[PR #{report['pr']}]({BASE}/pull/{report['pr']})",
        *(f'{key}: `{report[key]}`' for key in ('head', 'merge', 'tree')),
        f'[GitHub attestation]({attestation_url})',
    ])
    if workflow:
        body += f'\n\n[Workflow run]({workflow})'
    # Linear requires v4 layout. This deterministic retry key is not a secret.
    key = hashlib.sha256(attestation_url.encode()).digest()[:16]
    return dict(identifier=identifier, issueId=issue_id, body=body,
                id=str(uuid.UUID(bytes=key, version=4)))


_ISSUE_FIELDS = 'id identifier archivedAt team { id } project { id }'
_COMMENT_FIELDS = 'id body archivedAt issue { ' + _ISSUE_FIELDS + ' }'
_LOOKUP = '''
query EvidenceLookup($issue: String!, $comment: ID!) {
  issue(id: $issue) { %s }
  comments(first: 2, includeArchived: true, filter: {id: {eq: $comment}}) {
    nodes { %s }
    pageInfo { hasNextPage }
  }
}''' % (_ISSUE_FIELDS, _COMMENT_FIELDS)
_CREATE = '''
mutation EvidenceComment($input: CommentCreateInput!) {
  commentCreate(input: $input) { success comment { %s } }
}''' % _COMMENT_FIELDS


def _graphql(key, query, variables):
    # Direct TLS, no proxy, redirects, cookies, or retries. Never echo server errors.
    connection = http.client.HTTPSConnection('api.linear.app', timeout=20)
    try:
        payload = json.dumps(dict(query=query, variables=variables)).encode()
        connection.request('POST', '/graphql', payload,
                           {'Authorization': key, 'Content-Type': 'application/json'})
        response = connection.getresponse()
        if response.status != 200:
            raise RuntimeError('Unexpected Linear HTTP status; reconcile before retrying')
        result = json.loads(response.read(1024 * 1024))
        if not isinstance(result, dict) or 'errors' in result or not isinstance(result.get('data'), dict):
            raise RuntimeError('Linear GraphQL failure; reconcile before retrying')
        return result['data']
    except (OSError, http.client.HTTPException, ValueError, RecursionError):
        raise RuntimeError('Linear outcome unknown; reconcile before retrying') from None
    finally:
        connection.close()


def sync(report: dict, attestation_url: str) -> dict:
    """After trusted verification only. Return status, identifier and comment UUID.

    One client-assigned UUID per attestation, even across concurrent calls. Never
    overwrite a conflict or try a new ID after an ambiguous mutation outcome.
    """
    plan = preview(report, attestation_url)
    key = os.environ.get('LINEAR_API_KEY', '')
    if not re.fullmatch('[!-~]+', key):
        raise RuntimeError('Missing or invalid LINEAR_API_KEY')
    issue = dict(id=plan['issueId'], identifier=plan['identifier'], archivedAt=None,
                 team=dict(id='e6849981-3b25-452d-881c-3d8397e65626'),
                 project=dict(id='bb2e5106-e3c9-4288-a378-aac7fc33f616'))
    expected = dict(id=plan['id'], issue=issue, archivedAt=None, body=plan['body'])
    data = _graphql(key, _LOOKUP, dict(issue=issue['id'], comment=plan['id']))
    page = data.get('comments')
    if (data.get('issue') != issue or not isinstance(page, dict)
            or not isinstance(page.get('pageInfo'), dict)
            or page['pageInfo'].get('hasNextPage') is not False):
        raise RuntimeError('Could not confirm Linear target and comment lookup')
    nodes = page.get('nodes')
    if nodes == [expected]:
        status = 'existing'
    elif nodes == []:
        fields = dict(id=plan['id'], issueId=issue['id'], body=plan['body'],
                      doNotSubscribeToIssue=True)
        receipt = _graphql(key, _CREATE, {'input': fields}).get('commentCreate')
        if (not isinstance(receipt, dict) or receipt.get('success') is not True
                or receipt.get('comment') != expected):
            raise RuntimeError('Unconfirmed Linear comment; reconcile before retrying')
        status = 'created'
    else:
        raise RuntimeError('Conflicting or uncertain Linear comment lookup')
    return dict(status=status, identifier=issue['identifier'], comment_id=plan['id'])
