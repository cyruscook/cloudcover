"""Contract for the actual scheduled shell block, independent of Rust's tests."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


def scheduled_block():
    workflow = (ROOT / '.github/workflows/update-terraform-provider-aws-data.yml').read_text()
    step = workflow.split('      - name: Generate scheduled stable releases\n', 1)[1]
    step = step.split('\n      - name:', 1)[0]
    assert "if: github.event_name == 'schedule'" in step
    run = step.split('        run: |\n', 1)[1]
    return '\n'.join(line[10:] for line in run.splitlines() if line.startswith('          '))


def metadata_preflight():
    workflow = (ROOT / '.github/workflows/update-terraform-provider-aws-data.yml').read_text()
    before, step = workflow.split('      - name: Validate pinned metadata before scheduled discovery\n', 1)
    assert '      - name: Generate scheduled stable releases' not in before
    step = step.split('\n      - name:', 1)[0]
    assert "if: github.event_name == 'schedule'" in step
    return step.split('        run: ', 1)[1].strip()


@unittest.skipUnless(os.name == 'posix', 'the scheduled shell step runs on Linux')
class ScheduledDeferral(unittest.TestCase):
    def execute(self, status, metadata_status=0):
        with tempfile.TemporaryDirectory(prefix='cloudcover schedule contract ') as temporary:
            root = Path(temporary)
            bin_dir = root / 'bin'
            bin_dir.mkdir()
            cargo = bin_dir / 'cargo'
            cargo.write_text('''#!/bin/sh
printf '%s' "$*" > "$CARGO_ARGS"
printf '%s\\n' '{"schema_version":1,"outcome":"deferred","deferred_releases":[{"version":"6.75.0"}]}'
exit "$TEST_CARGO_STATUS"
''')
            cargo.chmod(0o755)
            python = bin_dir / 'python3'
            python.write_text('''#!/bin/sh
[ "$*" = 'tools/metadata_contracts.py' ] || exit 91
exit "$TEST_METADATA_STATUS"
''')
            python.chmod(0o755)
            summary = root / 'summary'
            arguments = root / 'arguments'
            environment = dict(os.environ, PATH=str(bin_dir) + os.pathsep + '/usr/bin:/bin',
                               RUNNER_TEMP=str(root), GITHUB_STEP_SUMMARY=str(summary),
                               CARGO_ARGS=str(arguments), TEST_CARGO_STATUS=str(status),
                               TEST_METADATA_STATUS=str(metadata_status))
            result = subprocess.run(['bash', '-eo', 'pipefail', '-c', metadata_preflight() + '\n' + scheduled_block()],
                                    env=environment, capture_output=True, text=True, check=False)
            return (result, summary.read_text() if summary.exists() else None,
                    arguments.read_text() if arguments.exists() else None)

    def test_known_deferral_is_visible_in_the_real_step_summary(self):
        result, summary, arguments = self.execute(0)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('--all --from 6.64.0 --defer-known-withheld', arguments)
        self.assertIn('"outcome":"deferred"', summary)
        self.assertIn('remain unsupported', summary)

    def test_unexpected_nonzero_cannot_become_a_success_summary(self):
        result, summary, _ = self.execute(42)
        self.assertEqual(result.returncode, 42)
        self.assertEqual(result.stdout, '')
        self.assertIsNone(summary)

    def test_bad_pinned_metadata_stops_before_generation_or_summary(self):
        result, summary, arguments = self.execute(0, metadata_status=37)
        self.assertEqual(result.returncode, 37)
        self.assertEqual(result.stdout, '')
        self.assertIsNone(summary)
        self.assertIsNone(arguments)


if __name__ == '__main__':
    unittest.main()
