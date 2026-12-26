"""Exact historical reconstruction contract for the reviewed streaming backfill."""
import hashlib
import json
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1] / 'crates/sdks/cloudcover-aws-sdk-go-v2'


class StreamingHistory(unittest.TestCase):
    def test_only_reviewed_public_methods_change_historical_snapshots(self):
        fixture = json.loads((ROOT / 'tests/fixtures/streaming-source-evidence.json').read_text())
        groups = {}
        for row in fixture['releases']:
            groups.setdefault(row['module'], []).append(row)
        self.assertEqual(len(groups), 9)
        self.assertEqual(len(fixture['releases']), 829)
        for module, evidence in groups.items():
            data = json.loads((ROOT / 'data' / (module.rsplit('/', 1)[-1] + '.json')).read_text())
            self.assertEqual(data['module_path'], module)
            deltas = {row['module_version']: row for row in data['releases']}
            state = {}
            for delta in data['releases']:
                for key in delta['remove']:
                    del state[tuple(key)]
                for row in delta['upsert']:
                    state[tuple(row[:3])] = row
                proof = next((e for e in evidence if e['version'] == delta['module_version']), None)
                if proof is None:
                    continue  # Future releases require their own admission review.
                methods = {item['method'] for item in proof['methods']}
                for item in proof['methods']:
                    key = (module, 'Client', item['method'])
                    self.assertEqual(key in state, item['public_rpc'], (module, proof['version'], key))
                    if item['public_rpc']:
                        self.assertEqual(state[key][3], item['api_refs'])
                        self.assertEqual(len(item['source_sha256']), 64)
                other = [row for key, row in sorted(state.items())
                         if not (key[1] == 'Client' and key[2] in methods)]
                digest = hashlib.sha256(json.dumps(other, separators=(',', ':'), ensure_ascii=False).encode()).hexdigest()
                self.assertEqual(digest, proof['baseline_other_rows_sha256'], (module, proof['version']))
            self.assertTrue(all(e['version'] in deltas for e in evidence))


if __name__ == '__main__':
    unittest.main()
