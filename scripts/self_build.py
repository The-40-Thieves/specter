"""Replay THE-2287 on a trusted Specter checkout, never approving or publishing it."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BASE = '004c3a65de1e80f33c8c59a7e35ed48ed9bc01b9'
CORE = Path('crates/specter-core/src')
CASES = {'slack', 'stripe', 'hugging_face', 'gitlab', 'npm', 'temporary_aws',
         'url_credentials_are_secrets_not_reversible_email'}


def run(*argv, cwd=ROOT, check=True):
    return subprocess.run(argv, cwd=cwd, capture_output=True, text=True, encoding='utf-8',
                          errors='replace', timeout=300, check=check)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def replay(base):
    snapshot = (ROOT / 'scripts/the-2287.json').read_bytes()
    draft = json.loads(snapshot)
    issue = draft['linear_issue']
    if issue['identifier'] != 'THE-2287' or draft['code'] != 'WO-THE-2287':
        raise SystemExit('incorrect reference draft')
    if not re.fullmatch('[0-9a-f]{40}', base) or run(
            'git', 'cat-file', '-e', base + '^{commit}', check=False).returncode:
        raise SystemExit('baseline commit unavailable')
    if base != BASE:
        raise SystemExit('not the reviewed reference baseline')
    files = {}
    for name in ('redact.rs', 'veil.rs'):
        path = ROOT / CORE / name
        if path.resolve() != path:
            raise SystemExit('unexpected source symlink')
        files[name] = path.read_bytes()
    marker = '#[cfg(test)]'
    tests = files['redact.rs'].decode().split(marker, 1)[1]
    with tempfile.TemporaryDirectory(prefix='specter-reference-') as folder:
        tree = Path(folder) / 'replay'
        run('git', 'worktree', 'add', '--detach', str(tree), base)
        try:
            source = tree / CORE / 'redact.rs'
            before = source.read_text(encoding='utf-8').split(marker, 1)[0]
            source.write_text(before + marker + tests, encoding='utf-8', newline='\n')
            cmd = ['cargo', 'test', '--offline', '--locked', '-p', 'specter-core', '--lib']
            # Later, unrelated regression tests need not fail on the reference baseline.
            names = [f'redact::tests::{case}' for case in sorted(CASES)]
            red = run(*cmd, '--', '--exact', *names, cwd=tree, check=False)
            failed = set(re.findall(r'test redact::tests::(\w+) \.\.\. FAILED', red.stdout))
            if red.returncode != 101 or failed != CASES:
                raise SystemExit(f'expected seven failing Rust tests, saw {sorted(failed)}; '
                                 'check the pinned revision and offline Cargo cache')
            for name, data in files.items():
                (tree / CORE / name).write_bytes(data)
            green = run(*cmd, cwd=tree)
            passed = set(re.findall(r'test redact::tests::(\w+) \.\.\. ok', green.stdout))
            if not CASES <= passed:
                raise SystemExit('missing reference tests')
            if any((tree / CORE / n).read_bytes() != d for n, d in files.items()):
                raise SystemExit('source changed during verification')
        finally:
            run('git', 'worktree', 'remove', '--force', str(tree))
    return {
        'issue': issue['identifier'], 'linear_revision': issue['updated_at'],
        'reference_work_order': draft['code'], 'draft_sha256': digest(snapshot), 'baseline': base,
        'implementation': 'manual patch replay in detached worktree',
        'requirements': ['Git isolation', 'offline Rust toolchain', 'both redaction paths'],
        'available': {'git': run('git', '--version').stdout.strip(),
                      'cargo': run('cargo', '--version').stdout.strip()},
        'source_sha256': {str((CORE / n).as_posix()): digest(d) for n, d in files.items()},
        'failed_before': sorted(failed), 'passed_after': sorted(passed & CASES),
        'verification': 'local core library tests only', 'delivered': False,
        'pending': ['independent approval', 'approved PR', 'exact-head CI', 'signed delivery'],
        'plan': 'Review the bound draft, then check this patch against the approved PR head before signing delivery.'
    }


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base', default=BASE)
    print(json.dumps(replay(parser.parse_args().base), indent=2, sort_keys=True))
