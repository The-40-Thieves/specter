"""Exercise five real dispatch paths with a synthetic, local-only runner and test identities."""
import base64
import contextlib
import hashlib
import hmac
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from urllib.parse import urlparse
import uuid

ROOT = Path(__file__).resolve().parents[1]
EXT = '.exe' if os.name == 'nt' else ''
BIN = ROOT / 'target/debug' / ('specter' + EXT)


def token(key, actor):
    def encode(data):
        return base64.urlsafe_b64encode(data).rstrip(b'=')
    header = encode(json.dumps({'alg': 'HS256', 'typ': 'JWT'}).encode())
    payload = encode(json.dumps({'sub': actor, 'role': 'engineer', 'exp': int(time.time()) + 600}).encode())
    data = header + b'.' + payload
    return (data + b'.' + encode(hmac.digest(key.encode(), data, hashlib.sha256))).decode()


@contextlib.contextmanager
def server(env, repo):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    url = f'http://127.0.0.1:{port}'
    proc = subprocess.Popen([BIN, 'serve', '--host', '127.0.0.1', '--port', str(port)],
                            env=env, cwd=repo, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            if proc.poll() is not None:
                raise RuntimeError('server exited; use a migrated disposable database')
            try:
                with urllib.request.urlopen(url + '/api/v1/health', timeout=1):
                    break
            except OSError:
                time.sleep(0.1)
        else:
            raise RuntimeError('local server not ready')
        yield url
    finally:
        proc.terminate()
        proc.wait(timeout=15)


def post(url, path, data, actor='author'):
    headers = {'Content-Type': 'application/json', 'Authorization': 'Bearer ' + token(KEY, actor)}
    if path == '/mcp':
        headers.update({'Accept': 'application/json, text/event-stream', 'Mcp-Protocol-Version': '2026-07-28',
                        'Mcp-Method': 'tools/call', 'Mcp-Name': 'specter_run_coding_agent'})
        data = {'jsonrpc': '2.0', 'id': 1, 'method': 'tools/call', 'params': {
            'name': 'specter_run_coding_agent', 'arguments': data,
            '_meta': {'io.modelcontextprotocol/protocolVersion': '2026-07-28',
                      'io.modelcontextprotocol/clientCapabilities': {}}}}
    req = urllib.request.Request(url + path, json.dumps(data).encode(), headers)
    try:
        with urllib.request.urlopen(req, timeout=60) as response:
            raw = response.read().decode()
    except urllib.error.HTTPError as error:
        if error.code == 403:
            return {'denied': True}
        raise
    if raw.lstrip().startswith('{'):
        return json.loads(raw)
    return json.loads(next(line[5:] for line in raw.splitlines() if line.startswith('data:')))


def exercise(directory):
    repo = directory / 'repo'
    subprocess.run(['git', 'clone', '--quiet', '--no-hardlinks', str(ROOT), str(repo)], check=True)
    fixture = directory / 'fixture.rs'
    fixture.write_text('''fn main() {
        let prompt = std::env::args().last().unwrap();
        assert!(std::path::Path::new(".git").is_file());
        assert!(prompt.contains("approved-scope") && !prompt.contains("unsafe-input"));
        std::fs::write("dispatch.txt", "proof").unwrap();
    }''', encoding='utf-8')
    subprocess.run(['rustc', fixture, '-o', directory / ('codex' + EXT)], check=True)
    env = {k: v for k, v in os.environ.items() if k.upper() in {
        'PATH', 'SYSTEMROOT', 'HOME', 'USERPROFILE', 'TMPDIR', 'TEMP', 'TMP', 'PATHEXT', 'WINDIR', 'COMSPEC'}}
    env.update(DATABASE_URL=database, SPECTER_JWT_SECRET=KEY, SPECTER_ALLOW_REMOTE_EXEC='true',
               SPECTER_AGENT_RUNNER='codex', SPECTER_AGENT_REPO=str(repo), SPECTER_LLM_PROVIDER='mock',
               SPECTER_AGENT_VERIFY_JSON=json.dumps(['git', 'hash-object', 'dispatch.txt']),
               PATH=str(directory) + os.pathsep + env['PATH'])
    with server(env, repo) as url:
        reference = post(url, '/api/v1/projects', {'slug': 'reference-' + uuid.uuid4().hex, 'name': 'Reference replay'}, 'owner')['id']
        endpoint = '/api/v1/projects/' + reference + '/work-orders'
        snapshot = json.loads((ROOT / 'scripts/the-2287.json').read_bytes())
        receipt = post(url, endpoint, snapshot)['work_order']
        assert receipt['status'] == 'in_review' and receipt['approved_by'] is None
        assert post(url, endpoint, snapshot)['work_order'] == receipt
        print('THE-2287 imported twice, one unapproved revision:', receipt['revision'])
        project = post(url, '/api/v1/projects', {'slug': 'parity-' + uuid.uuid4().hex, 'name': 'Parity test'}, 'owner')['id']
    env['SPECTER_AGENT_PROJECT_ID'] = project
    with server(env, repo) as url:
        base = '/api/v1/projects/' + project
        draft = {'code': 'WO-TEST-1', 'linear_issue': {'id': str(uuid.uuid4()), 'identifier': 'TEST-1',
                 'title': 'unsafe-input', 'acceptance_criteria': ['unsafe-input']}, 'scope': 'approved-scope',
                 'acceptance_checks': ['write dispatch.txt'], 'blockers': [], 'required_reviewer': 'reviewer'}
        order = post(url, base + '/work-orders', draft)['work_order']
        args = {'runner': 'codex', 'prompt': 'unsafe-input', 'story_code': draft['code']}
        for approved in [False, True]:
            if approved:
                post(url, '/api/v1/work-orders/' + order['id'] + '/approve', {'revision': order['revision']}, 'reviewer')
            cli = subprocess.run([BIN, 'agent', 'run', '--runner', 'codex', '--story', draft['code'],
                                  '--prompt', 'unsafe-input', '--execute'], cwd=repo, env=env, capture_output=True, timeout=60)
            assert (cli.returncode == 0) == approved, cli.stderr[-200:]
            mcp = post(url, '/mcp', dict(args, execute=True))
            single = post(url, base + '/coding-agent/run', dict(args, dry_run=False))
            auto = post(url, base + '/automation/run', dict(args, dry_run=False))
            batch = post(url, base + '/coding-agent/batch', {'runner': 'codex', 'execute': True})
            if not approved:
                assert 'error' in mcp and all(r.get('denied') for r in (single, auto, batch))
                assert not (repo / '.git/specter-recovery').exists()
                print('unapproved: all five denied')
                continue
            runs = [json.loads(cli.stdout), json.loads(mcp['result']['content'][0]['text']),
                    single['run'], auto['run'], batch['runs'][0]]
            for result in runs:
                assert result['status'] == 'succeeded' and result['verification_passed'] is True, result['status']
                receipt = Path(result['recovery_path']).resolve()
                assert receipt.is_relative_to(repo / '.git/specter-recovery')
                assert json.loads(receipt.read_text())['changed_files'] == ['dispatch.txt']
            assert len({r['recovery_path'] for r in runs}) == 5
            assert not (repo / 'dispatch.txt').exists()
            print('approved fixture: CLI, MCP, REST, automation and batch verified; five distinct recovery receipts')
        other = dict(draft, code='WO-TEST-2', linear_issue=dict(draft['linear_issue'],
                                                               id=str(uuid.uuid4()), identifier='TEST-2'))
        post(url, base + '/work-orders', other)
        recovery = repo / '.git/specter-recovery'
        before = set(recovery.iterdir())
        mixed = post(url, base + '/coding-agent/batch', {'runner': 'codex', 'execute': True})
        assert mixed.get('denied') and set(recovery.iterdir()) == before, 'partial batch dispatch'
        print('mixed approvals: batch rejected before first worker')


def local_database(value):
    parsed = urlparse(value)
    return (parsed.scheme in ('postgres', 'postgresql') and parsed.hostname == '127.0.0.1'
            and not parsed.query and not parsed.fragment and not parsed.params
            and parsed.path.startswith('/') and len(parsed.path) > 1)


if __name__ == '__main__':
    database = os.environ['SPECTER_E2E_DATABASE_URL']
    if not local_database(database) or not __debug__:
        raise SystemExit('use normal Python and a migrated, disposable loopback database')
    KEY = secrets.token_hex(32)
    with tempfile.TemporaryDirectory(prefix='specter-parity-') as tmp:
        exercise(Path(tmp).resolve())
