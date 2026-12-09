import contextlib
import io
import json
import pathlib
import random
import sys
import tempfile
import unittest
from unittest import mock
import metadata_contracts
from metadata_contracts import apply, version, digest

class Contracts(unittest.TestCase):
    def test_terraform_restore_and_withheld_version_are_rejected(self):
        for service in ('timestream-influxdb', 'TimestreamInfluxDB', 'unrecognized'):
            for name in ('RestoreFromDbBackup', 'restorefromdbbackup'):
                release = dict(remove=[], upsert=[['resource', 'aws_example', 'create', [['s3', 'GetObject'], [service, name]]]])
                with self.assertRaisesRegex(ValueError, 'withheld Terraform restore'):
                    metadata_contracts.validate_terraform_authorization('6.76.0', release)
        for release in (dict(remove=[], upsert=[]), dict(unsupported_reason='aws_sdk_go_v1', remove=[], upsert=[])):
            with self.assertRaisesRegex(ValueError, '6.75.0 snapshot is withheld'):
                metadata_contracts.validate_terraform_authorization('6.75.0', release)
        metadata_contracts.validate_terraform_authorization('6.74.0', dict(remove=[], upsert=[['resource', 'aws_s3_bucket', 'read', [['s3', 'GetObject']]]]))

    def test_exact_versions(self):
        for raw in ['1.2', '01.2.3', '1.2.3+build', 'v1.2.3', '1.2.3-beta']:
            with self.assertRaises(ValueError): version(raw)
        self.assertEqual(version('0.1.0'), (0, 1, 0))

    def test_arrays_duplicates_conflicts_and_missing_removals(self):
        for delta in [dict(remove=None, upsert=[]), dict(remove=[['p','C','M']], upsert=[]),
                      dict(remove=[], upsert=[['p','C','M', [['s','A']]], ['p','C','M', [['s','B']]]])]:
            with self.assertRaises((ValueError, TypeError)): apply(delta, {})
        state = {('p','C','M'): (('s','A'),)}
        with self.assertRaises(ValueError):
            apply(dict(remove=[['p','C','M']], upsert=[['p','C','M', [['s','B']]]]), state)
        with self.assertRaises(ValueError): apply(dict(remove=[], upsert=[['p','C','M', [['','A']]]]), {})

    def test_known_no_calls_is_sdk_specific(self):
        delta = dict(remove=[], upsert=[['resource','aws_test','read', []]])
        with self.assertRaises(ValueError): apply(delta, {})
        state = {}; apply(delta, state, allow_empty=True)
        self.assertEqual(state[('resource','aws_test','read')], ())

    def test_randomized_diff_round_trips(self):
        rng = random.Random(5938)
        for _ in range(100):
            before = {('p','C',str(i)): (('s',str(rng.randrange(3))),) for i in range(20) if rng.randrange(2)}
            after = {('p','C',str(i)): (('s',str(rng.randrange(3))),) for i in range(20) if rng.randrange(2)}
            delta = dict(remove=[list(k) for k in before if k not in after],
                         upsert=[[*k, list(map(list,v))] for k,v in after.items() if before.get(k) != v])
            actual = dict(before); apply(delta, actual)
            self.assertEqual(actual, after)
            self.assertEqual(digest(sorted(actual.items())), digest(sorted(after.items())))

class Shapes(unittest.TestCase):
    def test_go_and_terraform_tuple_shapes(self):
        rows = [
            [None, 'C', 'M', [['s','A']]],
            ['p', None, 'M', [['s','A']]],
            ['p', 'C', None, [['s','A']]],
            ['p', 'C', 'M', ['sA']],
            ['p', 'C', 'M', {'s':'A'}],
            ['p', 'C', 'M', [('s','A')]],
            ['p', 'C', 'M', [['s','A','extra']]],
            ['p', 'C', 'M', [[None,'A']]],
            ['p', 'C', 'M', [['s',1]]],
            ['p', 'C', 'M', [['s','A']], 'extra'],
            ['p', 'C', 'M'],
            'pCMx',
        ]
        for allow_empty in (False, True):
            for row in rows:
                with self.subTest(row=row, terraform=allow_empty), self.assertRaises(ValueError):
                    apply(dict(remove=[], upsert=[row]), {}, allow_empty=allow_empty)
        for removal in [['p','C'], ['p','C','M','extra'], [None,'C','M'], 'pCM']:
            with self.assertRaises(ValueError):
                apply(dict(remove=[removal], upsert=[]), {('p','C','M'): (('s','A'),)})

    def test_js_null_is_only_valid_for_receiver(self):
        valid = dict(receiver=None, method='M', api_methods=[dict(service='s', name='A')])
        state = {}; apply(dict(remove=[], upsert=[valid]), state, javascript=True)
        self.assertEqual(state, {(None,'M'): (('s','A'),)})
        invalid = [dict(valid, method=None), dict(valid, receiver=1), dict(valid, receiver=''),
                   dict(valid, api_methods=['sA']), dict(valid, api_methods=[['s','A']]),
                   dict(valid, api_methods=[dict(service=None, name='A')]),
                   dict(valid, api_methods=[dict(service='s', name='A', extra=True)]),
                   dict(receiver=None, method='M'), ['p','C','M',[]]]
        for row in invalid:
            with self.subTest(row=row), self.assertRaises(ValueError):
                apply(dict(remove=[], upsert=[row]), {}, javascript=True)
        for removal in [[None,None], [None,'M','extra'], 'MM']:
            with self.assertRaises(ValueError):
                apply(dict(remove=[removal], upsert=[]), state, javascript=True)


class ManifestPortability(unittest.TestCase):
    def test_portable_paths_deterministic_writes_and_strict_line_endings(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            go = root / 'cloudcover-aws-sdk-go-v1'
            terraform = root / 'cloudcover-terraform-provider-aws'
            for directory in [go, terraform]:
                (directory / 'data').mkdir(parents=True)
            (go / 'data/café.json').write_bytes(json.dumps({
                'module_path': 'example/sdk',
                'releases': [{'module_version': '1.0.0', 'remove': [], 'upsert': []}],
            }).encode('utf-8'))
            (terraform / 'data/1.0.0.json').write_bytes(json.dumps({
                'provider_version': '1.0.0', 'remove': [], 'upsert': [],
            }).encode('utf-8'))
            (go / 'generator').mkdir()
            (go / 'generator/extractor.go').write_bytes('// café\n'.encode('utf-8'))
            (go / 'src/bin').mkdir(parents=True)
            (go / 'src/bin/generate.rs').write_bytes(b'// extractor\n')
            (go / 'src/data.rs').write_bytes(b'// reader\n')

            def run(*arguments):
                with mock.patch.object(metadata_contracts, 'SDK_ROOT', root), \
                        mock.patch.object(sys, 'argv', ['metadata_contracts.py', *arguments]), \
                        contextlib.redirect_stdout(io.StringIO()):
                    metadata_contracts.main()

            run('--write')
            paths = [go / 'metadata-manifest.json', terraform / 'metadata-manifest.json']
            original = [path.read_bytes() for path in paths]
            for content in original:
                self.assertTrue(content.endswith(b'\n'))
                self.assertNotIn(b'\r', content)
            manifest = json.loads(original[0])
            self.assertEqual(set(manifest['sources']), {'data/café.json'})
            self.assertEqual(set(manifest['extractor_sources']), {
                'generator/extractor.go', 'src/bin/generate.rs', 'src/data.rs',
            })
            run()
            run('--write')
            self.assertEqual([path.read_bytes() for path in paths], original)
            paths[0].write_bytes(original[0].replace(b'\n', b'\r\n'))
            with self.assertRaisesRegex(SystemExit, 'manifest is stale'):
                run()

class ReleaseAdmission(unittest.TestCase):
    def make_sdk(self, root, sdk, package, raw):
        directory = pathlib.Path(root) / sdk
        (directory / 'data').mkdir(parents=True)
        policy = (metadata_contracts.SDK_ROOT / sdk / 'release-admission.json').read_bytes()
        (directory / 'release-admission.json').write_bytes(policy)
        if sdk.endswith('js-v3'):
            name = 'mappings.json'
            doc = {'schema_version':2, 'packages':[{'package':package, 'releases':[{'version':raw, 'remove':[], 'upsert':[]}]}]}
        else:
            name = 'fixture.json'
            doc = {'module_path':package, 'releases':[{'module_version':raw, 'remove':[], 'upsert':[]}]}
        (directory / 'data' / name).write_text(json.dumps(doc))
        return directory

    def test_whole_release_holds_even_when_no_tag_rows_exist(self):
        for sdk, package, old, held in [
            ('cloudcover-aws-sdk-go-v2', 'github.com/aws/aws-sdk-go-v2/service/marketplacereporting', '1.16.0', '1.17.0'),
            ('cloudcover-aws-sdk-go-v2', 'github.com/aws/aws-sdk-go-v2/service/partnercentralanalytics', None, '1.0.0'),
            ('cloudcover-aws-sdk-js-v3', '@aws-sdk/client-marketplace-reporting', '3.1184.0', '3.1185.0'),
            ('cloudcover-aws-sdk-js-v3', '@aws-sdk/client-partnercentral-analytics', None, '3.1185.0'),
        ]:
            for raw in [held, '99.0.0']:
                with self.subTest(package=package, raw=raw), tempfile.TemporaryDirectory() as root:
                    d = self.make_sdk(root, sdk, package, raw)
                    with self.assertRaisesRegex(ValueError, 'SDK release admission blocked'):
                        metadata_contracts.manifest(d)
            if old:
                with tempfile.TemporaryDirectory() as root:
                    d = self.make_sdk(root, sdk, package, old)
                    self.assertEqual(metadata_contracts.manifest(d)['release_count'], 1)

    def test_actual_carrier_validation_binds_policy_and_raw_manifest(self):
        import tarfile
        import hashlib
        for sdk, package, old, held in [
            ('cloudcover-aws-sdk-go-v2', 'github.com/aws/aws-sdk-go-v2/service/marketplacereporting', '1.16.0', '1.17.0'),
            ('cloudcover-aws-sdk-js-v3', '@aws-sdk/client-marketplace-reporting', '3.1184.0', '3.1185.0'),
        ]:
            with self.subTest(sdk=sdk), tempfile.TemporaryDirectory() as root:
                d = self.make_sdk(root, sdk, package, old)
                recorded = metadata_contracts.manifest(d)
                (d / 'metadata-manifest.json').write_text(json.dumps(recorded))
                archive_path = pathlib.Path(root) / 'fixture.crate'
                def archive():
                    with tarfile.open(archive_path, 'w:gz') as archive:
                        for f in d.rglob('*'):
                            if f.is_file(): archive.add(f, arcname=f'{sdk}-0.0.0/{f.relative_to(d).as_posix()}')
                archive()
                self.assertEqual(metadata_contracts.validate_package_archive(archive_path), sdk)
                raw_path = next((d / 'data').glob('*.json'))
                raw_path.write_text(raw_path.read_text().replace(old, held))
                # Even a repaired source digest cannot admit an empty held release.
                recorded['sources'][raw_path.relative_to(d).as_posix()] = hashlib.sha256(raw_path.read_bytes()).hexdigest()
                (d / 'metadata-manifest.json').write_text(json.dumps(recorded))
                archive()
                with self.assertRaisesRegex(ValueError, 'SDK release admission blocked'):
                    metadata_contracts.validate_package_archive(archive_path)
                (d / 'release-admission.json').write_text('{"schema_version":1,"holds":[]}')
                archive()
                with self.assertRaisesRegex(ValueError, 'differs from reviewed source'):
                    metadata_contracts.validate_package_archive(archive_path)

    def test_bot_publication_paths_cannot_lift_admission(self):
        import validate_generated_publication as publication
        for branch, sdk in [('automation/aws-sdk-go-v2-data', 'cloudcover-aws-sdk-go-v2'),
                            ('automation/aws-sdk-js-v3-data', 'cloudcover-aws-sdk-js-v3')]:
            self.assertFalse(publication.allowed(branch, f'crates/sdks/{sdk}/release-admission.json'))
