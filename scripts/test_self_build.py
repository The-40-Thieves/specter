import unittest
from pathlib import Path
import subprocess
import sys
import dispatch_parity


class Benchmark(unittest.TestCase):
    def test_disposable_postgres_only(self):
        local = 'postgres://app@127.0.0.1:5432/test'
        self.assertTrue(dispatch_parity.local_database(local))
        for url in [local + '?host=example.org', local + '?hostaddr=192.0.2.1',
                    local.replace('postgres:', 'https:'), local.replace('127.0.0.1', 'example.org')]:
            self.assertFalse(dispatch_parity.local_database(url))

    def test_nonexistent_revision_never_yields_evidence(self):
        result = subprocess.run([sys.executable, str(Path(__file__).with_name('self_build.py')),
                                 '--base', '0' * 40], capture_output=True, text=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('baseline commit unavailable', result.stderr)
        self.assertNotIn('verified', result.stdout)


if __name__ == '__main__':
    unittest.main()
