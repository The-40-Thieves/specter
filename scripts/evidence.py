"""Receive native GitHub events. Never execute a PR checkout or a triggering run's artifacts."""
import hashlib
import json
import logging
import os
from pathlib import Path
import re
import subprocess
import sys

REPO = 'The-40-Thieves/specter'
REPO_ID = 1518030097
CI_ID = 474292441
MERGE = 'aae05d2c61fda4ed8285fe954b0297fcabe64d83'
HEAD = 'e8542fffca4e162018a8b8b2ed275ebe2cefe277'
WORKFLOW = f'{REPO}/.github/workflows/evidence.yml'
RECEIPT = Path('specter-evidence.json')


def require(condition, message):
    if not condition:
        raise ValueError(message)


def run(*args):
    env = os.environ.copy()
    env.pop('LINEAR_API_KEY', None)
    return subprocess.run(args, check=True, stdout=subprocess.PIPE, env=env, timeout=60).stdout


def get(resource):
    return json.loads(run('gh', 'api', f'repos/{REPO}/{resource}'))


def select(kind, event, source):
    repo = event['repository']
    require(repo['id'] == REPO_ID and repo['full_name'] == REPO, 'wrong repository')
    require(re.fullmatch('[0-9a-f]{40}', source), 'invalid workflow SHA')
    if kind == 'workflow_dispatch':
        require(event['ref'] == 'refs/heads/main', 'dispatch must use main')
        logging.info('Historical dispatch: pinned PR #1, no live review claim')
        return 'historical', MERGE, None
    require(kind == 'workflow_run' and event['action'] == 'completed', 'unexpected event')
    trigger = event['workflow_run']
    rid = trigger['id']
    require(type(rid) is int and rid > 0, 'invalid run id')
    live = get(f'actions/runs/{rid}')
    logging.info('Checking triggering CI run %d against GitHub', rid)
    for obj in [trigger, live]:
        require(obj['repository']['id'] == obj['head_repository']['id'] == REPO_ID and
                obj['workflow_id'] == CI_ID and obj['path'] == '.github/workflows/ci.yml' and
                obj['status'] == 'completed' and obj['conclusion'] == 'success', 'untrusted CI')
    for key in ['id', 'event', 'head_branch', 'head_sha', 'run_attempt']:
        require(trigger[key] == live[key], 'superseded CI event')
    sha = live['head_sha']
    require(re.fullmatch('[0-9a-f]{40}', sha), 'invalid event SHA')
    if live['event'] == 'pull_request':
        logging.info('PR event: unsigned candidate only at %s', sha)
        return 'candidate', sha, rid
    require(live['event'] == 'push' and live['head_branch'] == 'main' and sha == source,
            'not the current main push')
    return 'live', sha, rid


def target(mode, sha):
    if mode == 'historical':
        return 1, HEAD, MERGE
    prs = get(f'commits/{sha}/pulls?per_page=100')
    require(len(prs) < 100, 'ambiguous PR list')
    matches = [p for p in prs if p['base']['ref'] == 'main' and
               (p['head']['sha'] == sha and p['state'] == 'open' if mode == 'candidate'
                else p['merge_commit_sha'] == sha and p['merged_at'])]
    require(len(matches) == 1, 'expected a unique matching PR')
    pr = matches[0]
    logging.info('Resolved %s to PR #%d', sha, pr['number'])
    return pr['number'], pr['head']['sha'], None if mode == 'candidate' else sha


def benchmark():
    from self_build import BASE, CASES, replay
    result = replay(BASE)
    logging.info('Reference replay: %d test cases passed after patch', len(result['passed_after']))
    require(result['failed_before'] == result['passed_after'] == sorted(CASES) and
            result['delivered'] is False, 'reference test mismatch')
    hashes = {**result['source_sha256'], 'scripts/the-2287.json': result['draft_sha256']}
    for path, digest in hashes.items():
        blob = run('git', 'show', f'{HEAD}:{path}')
        current = Path(path).read_bytes()
        require(hashlib.sha256(current).hexdigest() == digest and
                current.replace(b'\r\n', b'\n') == blob.replace(b'\r\n', b'\n'),
                'benchmark source differs from PR #1')
    return result


def context():
    require(os.environ['GITHUB_REF'] == 'refs/heads/main' and
            os.environ['GITHUB_WORKFLOW_REF'] == WORKFLOW + '@refs/heads/main', 'untrusted source')
    source = os.environ['GITHUB_SHA']
    require(run('git', 'rev-parse', 'HEAD').decode().strip() == source, 'wrong checkout')
    event = json.loads(Path(os.environ['GITHUB_EVENT_PATH']).read_bytes())
    return select(os.environ['GITHUB_EVENT_NAME'], event, source)


def require_current_main(mode, sha):
    # Reruns retain GITHUB_SHA. Historical PR #1 pins the benchmark, not the workflow.
    source = os.environ['GITHUB_SHA'] if mode == 'historical' else sha
    ref = get('git/ref/heads/main')
    require(ref['ref'] == 'refs/heads/main' and ref['object']['type'] == 'commit' and
            ref['object']['sha'] == source, 'workflow revision is no longer current main')


def collect_report(mode, sha, rid, replay=None):
    from evidence_github import collect
    number, head, merge = target(mode, sha)
    evidence = collect(number, head, merge)
    require(evidence['repository_id'] == REPO_ID and evidence['repository'] == REPO and
            (evidence['pr'], evidence['head'], evidence['merge']) == (number, head, merge),
            'incorrect receipt identity')
    if mode == 'historical':
        require(replay is not None, 'missing local replay')
        evidence['benchmark'] = replay
    if merge and os.environ.get('GITHUB_RUN_ID'):
        # Our own receive/sign/verify check states change between jobs.
        run_id = int(os.environ['GITHUB_RUN_ID'])
        suite = get(f'actions/runs/{run_id}')['check_suite_id']
        own = get(f'check-suites/{int(suite)}/check-runs?per_page=100')
        require(len(own['check_runs']) == own['total_count'], 'partial evidence suite')
        ids = {row['id'] for row in own['check_runs']}
        ci = evidence['merge_ci']
        ci['other_nonpassing_checks'] = [c for c in ci['other_nonpassing_checks'] if c['id'] not in ids]
        evidence['workflow_url'] = f'https://github.com/{REPO}/actions/runs/{run_id}'
        logging.info('Bound receipt to evidence workflow run %d', run_id)
    if rid is not None:
        ci = evidence['merge_ci'] if merge else evidence
        require(ci['workflow']['run_id'] == rid, 'trigger does not own verified CI jobs')
        logging.info('Matched required jobs to CI run %d', rid)
    logging.info('PR #%d at %s: %d checks, reviewer App %d', number, head,
                 len(evidence['checks']), evidence['reviewer']['app_id'])
    if merge:
        logging.info('Verified merge %s; %d nonpassing checks outside Specter CI',
                     merge, len(evidence['merge_ci']['other_nonpassing_checks']))
        require_current_main(mode, sha)
    return dict(evidence, mode=mode, ci_event_run=rid, schema='specter.review-evidence.v1',
                work_order='WO-THE-2287' if mode == 'historical' else 'WO-THE-2537',
                scope='CI and independent App review snapshot; not a release or merge authorization')


def check_digest(data, expected):
    require(hashlib.sha256(data).hexdigest() == expected, 'receipt digest mismatch')


def prepare():
    mode, sha, rid = context()
    report = collect_report(mode, sha, rid, benchmark() if mode == 'historical' else None)
    data = (json.dumps(report, sort_keys=True, indent=2) + '\n').encode()
    RECEIPT.write_bytes(data)
    logging.info('Prepared %s receipt sha256:%s', mode, hashlib.sha256(data).hexdigest())
    with open(os.environ['GITHUB_OUTPUT'], 'a', encoding='utf-8') as output:
        print('digest=' + hashlib.sha256(data).hexdigest(), file=output)
        print('mode=' + mode, file=output)


def verify():
    linear_key = os.environ.pop('LINEAR_API_KEY', None)
    mode, sha, rid = context()
    require(mode in ('historical', 'live'), 'cannot publish a candidate')
    data = RECEIPT.read_bytes()
    check_digest(data, os.environ['EXPECTED_DIGEST'])
    logging.info('Receipt matches collection job; checking Sigstore identity')
    run('gh', 'attestation', 'verify', str(RECEIPT), '--repo', REPO,
        '--bundle', 'specter.sigstore.json', '--signer-workflow', WORKFLOW,
        '--source-ref', 'refs/heads/main', '--source-digest', os.environ['GITHUB_SHA'],
        '--deny-self-hosted-runners', '--predicate-type', 'https://slsa.dev/provenance/v1')
    report = json.loads(data)
    logging.info('Verified signer for workflow revision %s', os.environ['GITHUB_SHA'])
    fresh = collect_report(mode, sha, rid, report.get('benchmark'))
    require(report == json.loads(json.dumps(fresh)), 'evidence changed; refusing publication')
    if os.environ.get('SYNC_LINEAR') == 'true':
        from evidence_linear import sync
        require_current_main(mode, sha)
        if linear_key:
            os.environ['LINEAR_API_KEY'] = linear_key
        result = sync(report, os.environ['ATTESTATION_URL'])
        logging.info('Linear %s: %s', result['identifier'], result['status'])
    else:
        logging.info('Verified; Linear sync disabled')


if __name__ == '__main__':
    logging.basicConfig(level=logging.INFO)
    {'prepare': prepare, 'verify': verify}[sys.argv[1]]()
