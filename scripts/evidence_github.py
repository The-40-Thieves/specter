"""Point-in-time GitHub evidence only. No approval, signing or merge authority."""
import json
import re
import subprocess

REPOSITORY = 'The-40-Thieves/specter'
REPOSITORY_ID = 1518030097


def _require(condition, reason):
    if not condition:
        raise ValueError(reason)


def _id(value):
    _require(type(value) is int and value > 0, 'invalid numeric identity')
    return value


def _sha(value):
    _require(isinstance(value, str) and re.fullmatch('[0-9a-f]{40}', value), 'invalid SHA')
    return value


def _get(path, *, pages=False):
    argv = ['gh', 'api', '--hostname', 'github.com', '--method', 'GET']
    if pages:
        argv.extend(['--paginate', '--slurp'])
    try:
        result = subprocess.run([*argv, f'repos/{REPOSITORY}/{path}'], capture_output=True,
                                stdin=subprocess.DEVNULL, timeout=60, check=True)
        return json.loads(result.stdout)
    except (OSError, subprocess.SubprocessError, ValueError):
        raise ValueError('GitHub read failed') from None


def _repo(repo):
    _require(repo['id'] == REPOSITORY_ID and repo['full_name'] == REPOSITORY,
             'unexpected repository')


def _pull(number, head, merge):
    pr = _get(f'pulls/{number}')
    _repo(pr['base']['repo'])
    _repo(pr['head']['repo'])
    _require(_id(pr['number']) == number and pr['base']['ref'] == 'main'
             and pr['draft'] is False, 'unexpected PR or draft')
    _require(pr['head']['sha'] == head, 'stale PR head')
    if merge is None:
        _require(pr['state'] == 'open' and pr['merged'] is False and pr['merged_at'] is None,
                 'expected open PR')
    else:
        _require(pr['state'] == 'closed' and pr['merged'] is True and pr['merged_at']
                 and pr['merge_commit_sha'] == merge, 'expected pinned merged PR')
    return (_id(pr['id']), _sha(pr['base']['sha']), pr['head']['ref'], pr['updated_at'])


CI = dict.fromkeys((
    'Rust, PostgreSQL 17, Specter and browser tests', 'Gitleaks', 'Web & MCP Apps',
    'Docker build (server)', 'Docker build (web)',
), (15368, 'github-actions'))
REQUIRED = {
    **CI,
    'CodeQL': (57789, 'github-advanced-security'),
    'SonarCloud Code Analysis': (12526, 'sonarqubecloud'),
    'semgrep-cloud-platform/scan': (4111460, 'semgrep-code-the-40-thieves'),
    'Greptile Review': (867647, 'greptile-apps'),
}
WORKFLOW = '.github/workflows/ci.yml'
WORKFLOW_ID = 474292441


def _complete(pages, field):
    _require(isinstance(pages, list) and pages, 'missing result pages')
    rows = []
    for page in pages:
        _require(isinstance(page[field], list), 'incomplete GitHub result')
        rows.extend(page[field])
    # Every page repeats the total. A different total means the result changed mid-read.
    total = len(rows)
    _require(all(type(page['total_count']) is int and page['total_count'] == total
                 for page in pages), 'incomplete GitHub result')
    _require(len({_id(row['id']) for row in rows}) == total, 'duplicate result ID')
    return rows


def _workflow(jobs, sha, branch, number, merged):
    prefix = re.escape(f'https://github.com/{REPOSITORY}/actions/runs/')
    sources = set()
    for job in jobs:
        match = re.fullmatch(prefix + r'([1-9][0-9]*)/job/' + str(job['id']), job['details_url'])
        _require(match, 'unexpected Actions job URL')
        sources.add((int(match[1]), _id(job['check_suite']['id'])))
    _require(len(sources) == 1, 'mixed Specter CI runs')
    run_id, suite = sources.pop()
    run = _get(f'actions/runs/{run_id}')
    _repo(run['repository'])
    _repo(run['head_repository'])
    event = 'pull_request' if number else 'push'
    _require(run['id'] == run_id and run['check_suite_id'] == suite
             and run['name'] == 'Specter CI' and run['workflow_id'] == WORKFLOW_ID
             and run['path'] == WORKFLOW and run['event'] == event
             and run['head_branch'] == branch and run['head_sha'] == sha
             and run['status'] == 'completed' and run['conclusion'] == 'success',
             'unexpected or unsuccessful Specter CI run')
    # GitHub may drop PR links after branch deletion. Never ignore a conflicting link.
    if number:
        links = run['pull_requests']
        _require(isinstance(links, list) and ((merged and not links)
                 or [_id(p['number']) for p in links] == [number]), 'missing or conflicting PR link')
    return {'run_id': run_id, 'check_suite_id': suite, 'event': event, 'path': WORKFLOW,
            'workflow_id': WORKFLOW_ID, 'head': sha, 'conclusion': 'success'}


def _checks(sha, branch, number, *, merged=False):
    required = REQUIRED if number else CI
    runs = _complete(_get(f'commits/{sha}/check-runs?filter=all&per_page=100', pages=True),
                     'check_runs')
    matched = {}
    outside_ci = []
    for row in runs:
        _require(row['head_sha'] == sha, 'wrong check SHA')
        name = row['name']
        completed = row['status'] == 'completed'
        if name not in required:
            if not completed or row['conclusion'] not in ('success', 'neutral', 'skipped'):
                _require(not number, 'failed or pending head check')
                # On main only Specter CI is required. Disclose other nonpassing results.
                outside_ci.append({'id': row['id'], 'app_id': _id(row['app']['id']),
                                   'name': name if name in REQUIRED else 'other',
                                   'result': 'failure' if row['conclusion'] == 'failure' else 'not_passing'})
            continue
        _require(name not in matched and completed and row['conclusion'] == 'success'
                 and (row['app']['id'], row['app']['slug']) == required[name],
                 f'ambiguous, untrusted or unsuccessful check: {name}')
        matched[name] = row
    _require(matched.keys() == required.keys(), 'required checks missing')
    workflow = _workflow([matched[name] for name in CI], sha, branch, number, merged)
    checks = [{'name': name, 'id': matched[name]['id'], 'app_id': app_id,
               'app_slug': slug, 'conclusion': 'success', 'head': sha}
              for name, (app_id, slug) in sorted(required.items())]
    return {'checks': checks, 'workflow': workflow,
            'other_nonpassing_checks': sorted(outside_ci, key=lambda c: c['id'])}


def _reviews(number):
    # The REST endpoint returns reviews chronologically. Comments are not decisions.
    pages = _get(f'pulls/{number}/reviews?per_page=100', pages=True)
    _require(isinstance(pages, list) and pages, 'missing review pages')
    decisions = {}
    snapshot = []
    seen = set()
    for index, page in enumerate(pages):
        _require(isinstance(page, list) and len(page) <= 100
                 and (index == len(pages) - 1 or len(page) == 100), 'incomplete reviews')
        for review in page:
            key = _id(review['id'])
            _require(key not in seen, 'overlapping review pages')
            seen.add(key)
            state = review['state']
            snapshot.append(dict(id=key, state=state, user_id=_id(review['user']['id']),
                                 commit=_sha(review['commit_id'])))
            if state in ('COMMENTED', 'DISMISSED'):
                continue
            _require(state in ('APPROVED', 'CHANGES_REQUESTED'), 'pending or unknown review')
            decisions[_id(review['user']['id'])] = state
    _require('CHANGES_REQUESTED' not in decisions.values(), 'outstanding changes requested')
    return snapshot


def _statuses(head):
    pages = _get(f'commits/{head}/status?per_page=100', pages=True)
    rows = _complete(pages, 'statuses')
    # GitHub reports pending for a SHA without any legacy status contexts.
    _require(all(page['sha'] == head and (page['state'] == 'success' or
                 (not rows and page['state'] == 'pending')) for page in pages)
             and all(row['state'] == 'success' for row in rows), 'unsuccessful commit status')
    return sorted(row['id'] for row in rows)


def _commit(sha):
    data = _get(f'commits/{sha}')
    _require(data['sha'] == sha, 'incorrect commit')
    return data, _sha(data['commit']['tree']['sha'])


def _exception(number, head, merge):
    # Historical context only; never relax any check based on this annotation.
    if (number, head, merge) == (1, 'e8542fffca4e162018a8b8b2ed275ebe2cefe277',
                                 'aae05d2c61fda4ed8285fe954b0297fcabe64d83'):
        return {'pr': 1, 'head': head, 'merge': merge,
                'reason': 'Maintainer accepted agent review for this SHA only; not GitHub approval.'}
    return None


def _merged(merge, base, head, tree):
    data, merged_tree = _commit(merge)
    verification = data['commit']['verification']
    _require(verification['verified'] is True and verification['reason'] == 'valid'
             and data['committer']['id'] == 19864447 and data['committer']['login'] == 'web-flow',
             'expected GitHub-verified web merge')
    _require(tree == merged_tree and [p['sha'] for p in data['parents']] == [base, head],
             'merge parents or tree mismatch')
    return _checks(merge, 'main', None)


def collect(number: int, expected_head: str, merge: str | None) -> dict:
    """Read pinned evidence or raise ValueError without exposing response bodies."""
    _id(number)
    _sha(expected_head)
    if merge is not None:
        _sha(merge)
    try:
        snapshot = _pull(number, expected_head, merge)
        pr_id, base, branch, _ = snapshot
        _, tree = _commit(expected_head)
        evidence = _checks(expected_head, branch, number, merged=merge is not None)
        review = next(c for c in evidence['checks'] if c['name'] == 'Greptile Review')
        evidence.update(repository=REPOSITORY, repository_id=REPOSITORY_ID, pr=number,
                        pr_id=pr_id, base=base, head=expected_head, merge=merge, tree=tree,
                        reviewer=dict(review, verdict='CHECK_PASS', kind='independent_unattended_app',
                                      github_approval=False,
                                      exception=_exception(number, expected_head, merge)),
                        status_ids=_statuses(expected_head), reviews=_reviews(number))
        if merge is not None:
            evidence['merge_ci'] = _merged(merge, base, expected_head, tree)
            evidence['merge_verified'] = True
            evidence['parents'] = [base, expected_head]
        _require(snapshot == _pull(number, expected_head, merge), 'PR changed during collection')
        return evidence
    except (KeyError, TypeError, AttributeError, IndexError):
        raise ValueError('malformed GitHub metadata') from None
