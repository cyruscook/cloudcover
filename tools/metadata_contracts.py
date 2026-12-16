#!/usr/bin/env python3
"""Validate SDK history contracts and reproduce auditable sidecar manifests."""
import argparse
import hashlib
import json
import pathlib
import re
import tarfile
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
SDK_ROOT = ROOT / 'crates/sdks'

def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(',', ':'), ensure_ascii=False).encode()).hexdigest()

def version(raw):
    if not isinstance(raw, str) or not re.fullmatch(r'(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)', raw):
        raise ValueError(f'invalid exact stable version: {raw!r}')
    return tuple(map(int, raw.split('.')))

def mapping_key(raw, javascript):
    arity = 2 if javascript else 3
    if not isinstance(raw, list) or len(raw) != arity:
        raise ValueError(f'mapping key must be an array of length {arity}')
    for position, value in enumerate(raw):
        if javascript and position == 0 and value is None:
            continue
        if not isinstance(value, str) or not value:
            raise ValueError('mapping key fields must be nonempty strings; only JS receiver may be null')
    return tuple(raw)

def api_pairs(raw, javascript):
    if not isinstance(raw, list):
        raise ValueError('API methods must be an array')
    pairs = []
    for api in raw:
        if javascript:
            if not isinstance(api, dict) or set(api) != {'service', 'name'}:
                raise ValueError('JS API methods must have service and name fields')
            api = [api['service'], api['name']]
        if not isinstance(api, list) or len(api) != 2 or any(not isinstance(x, str) or not x for x in api):
            raise ValueError('API tuple must be an array of two nonempty strings')
        pairs.append(tuple(api))
    return tuple(sorted(set(pairs)))

def validate_terraform_authorization(raw_version, release):
    if raw_version == '6.75.0':
        raise ValueError('Terraform AWS provider 6.75.0 snapshot is withheld; request-scoped restore requires a reviewed metadata contract, not a partial snapshot')
    for row in release['upsert']:
        if not isinstance(row, list) or len(row) != 4:
            raise ValueError('Terraform mapping must be a compact four-field row')
        if any(name.lower() == 'restorefromdbbackup' for _, name in api_pairs(row[3], False)):
            raise ValueError('withheld Terraform restore mapping: the flat contract cannot enforce request applicability and NEW_RESOURCE; refusing the complete snapshot')

def apply(release, state, javascript=False, allow_empty=False):
    removes, upserts = release['remove'], release['upsert']
    if not isinstance(removes, list) or not isinstance(upserts, list):
        raise ValueError('remove and upsert must be arrays')
    keys = set()
    for raw in removes:
        key = mapping_key(raw, javascript)
        if key in keys or key not in state:
            raise ValueError(f'duplicate or missing removal: {key}')
        keys.add(key)
    additions = {}
    for row in upserts:
        if javascript:
            if not isinstance(row, dict) or set(row) != {'receiver', 'method', 'api_methods'}:
                raise ValueError('JS mapping row must have receiver, method and api_methods fields')
            key = mapping_key([row['receiver'], row['method']], True)
            apis = api_pairs(row['api_methods'], True)
        else:
            if not isinstance(row, list) or len(row) != 4:
                raise ValueError('mapping row must be an array of length four')
            key = mapping_key(row[:3], False)
            apis = api_pairs(row[3], False)
        if key in keys or key in additions:
            raise ValueError(f'duplicate or conflicting key: {key}')
        if not apis and not allow_empty:
            raise ValueError(f'empty API list: {key}')
        if state.get(key) == apis:
            raise ValueError(f'redundant upsert: {key}')
        additions[key] = apis
    for key in keys: del state[key]
    state.update(additions)

def admission_floors(directory):
    if directory.name not in ('cloudcover-aws-sdk-go-v2', 'cloudcover-aws-sdk-js-v3'):
        return {}
    policy = json.loads((directory / 'release-admission.json').read_bytes())
    if set(policy) != {'schema_version', 'holds'} or policy['schema_version'] != 1 or not isinstance(policy['holds'], list) or not policy['holds']:
        raise ValueError('invalid release admission policy')
    floors = {}
    for hold in policy['holds']:
        if set(hold) != {'package', 'from_version', 'reason'} or not isinstance(hold['package'], str) or not hold['package'] or hold['package'] in floors or not isinstance(hold['reason'], str) or not hold['reason'].strip():
            raise ValueError('invalid release admission hold')
        floors[hold['package']] = version(hold['from_version'])
    return floors

def manifest(directory):
    javascript = directory.name.endswith('js-v3')
    terraform = 'terraform' in directory.name
    files = sorted((directory / 'data').glob('*.json'))
    docs = [json.loads(path.read_bytes()) for path in files]
    if javascript:
        if docs[0].get('schema_version', 1) not in (1, 2): raise ValueError('unsupported JS schema')
        groups = [(g['package'], g['releases']) for g in docs[0]['packages']]
    elif terraform:
        groups = [('terraform-provider-aws', sorted(docs, key=lambda d: version(d['provider_version'])))]
    else:
        groups = [(d['module_path'], d['releases']) for d in docs]
    floors = admission_floors(directory)
    identities = set(); release_count = 0; snapshots = set(); stream = hashlib.sha256(); no_calls = 0; unique_rows = set(); api_lists = set()
    for identity, releases in groups:
        if not identity or identity in identities or not releases: raise ValueError('duplicate/empty SDK identity or history')
        identities.add(identity); previous = None; state = {}; snapshot_hash = digest([])
        for release in releases:
            raw = release.get('version', release.get('module_version', release.get('provider_version')))
            current = version(raw)
            if terraform: validate_terraform_authorization(raw, release)
            if identity in floors and current >= floors[identity]:
                raise ValueError(f'SDK release admission blocked: {identity}@{raw}; defer the whole release')
            if previous is not None and previous >= current: raise ValueError('versions must increase strictly')
            previous = current; release_count += 1
            unsupported = release.get('unsupported_reason')
            if unsupported:
                if unsupported != 'aws_sdk_go_v1' or release['remove'] or release['upsert']: raise ValueError('invalid unsupported release')
                status = 'unsupported'
            else:
                apply(release, state, javascript, terraform)
                if release['remove'] or release['upsert']:
                    snapshot_hash = digest(sorted(((key, apis) for key, apis in state.items()), key=lambda item: tuple((x is not None, x or "") for x in item[0])))
                if release['remove'] or release['upsert']:
                    unique_rows.update((identity, key, apis) for key, apis in state.items())
                    api_lists.update(state.values())
                status = 'legacy_unverified'  # Historical extraction completeness was not recorded.
                no_calls += sum(not apis for apis in state.values()) if terraform else 0
            snapshots.add(snapshot_hash)
            stream.update((json.dumps([identity, raw, status, snapshot_hash], separators=(',', ':'))+'\n').encode())
    sources = {p.relative_to(directory).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest() for p in files}
    extractor_files = sorted([p for p in (directory/'generator').rglob('*') if p.is_file() and 'node_modules' not in p.parts] + list((directory/'src/bin').glob('*.rs')) + [directory/p for p in ('src/data.rs', 'src/admission.rs', 'release-admission.json') if (directory/p).exists()])
    extractors = {p.relative_to(directory).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest() for p in extractor_files}
    return {'schema_version': 1, 'sdk_identity': directory.name, 'sources': sources,
        'extractor_sources': extractors, 'source_identity': 'legacy: exact upstream release names retained in histories',
        'source_content_digest': None, 'extraction_options': None,
        'coverage_status': 'legacy_unverified',
        'diagnostics': ['Historical upstream commit/content digests and extraction options are unavailable; no completeness claim is inferred.'],
        'release_count': release_count, 'unique_mapping_rows': len(unique_rows), 'unique_api_lists': len(api_lists), 'distinct_snapshot_hashes': sorted(snapshots),
        'release_snapshot_index_sha256': stream.hexdigest(),
        'known_no_call_memberships': no_calls,
        'dependency_artifact_digests': {}}

def validate_package_archive(path):
    """Read-only check of the actual raw-data carrier; never extract tar paths."""
    with tarfile.open(path) as archive:
        members = archive.getmembers()
        names = [m.name for m in members]
        if len(names) != len(set(names)) or not names:
            raise ValueError('empty or ambiguous package archive')
        roots = {pathlib.PurePosixPath(name).parts[0] for name in names}
        if len(roots) != 1:
            raise ValueError('package archive must have one root')
        root = roots.pop()
        files = {}
        for member in members:
            name = pathlib.PurePosixPath(member.name)
            if member.name != name.as_posix() or '..' in name.parts or name.is_absolute() or not member.isfile():
                raise ValueError('invalid package archive member')
            relative = name.relative_to(root).as_posix()
            files[relative] = archive.extractfile(member).read()
        recorded = json.loads(files['metadata-manifest.json'])
        sdk = recorded['sdk_identity']
        if sdk not in ('cloudcover-aws-sdk-go-v2', 'cloudcover-aws-sdk-js-v3') or not root.startswith(sdk + '-'):
            raise ValueError('unsupported SDK package archive')
        # Archive policy is not authority: bind it to this reviewed source tree.
        if files['release-admission.json'] != (SDK_ROOT / sdk / 'release-admission.json').read_bytes():
            raise ValueError('package admission policy differs from reviewed source')
        with tempfile.TemporaryDirectory() as temporary:
            directory = pathlib.Path(temporary) / sdk
            (directory / 'data').mkdir(parents=True)
            (directory / 'release-admission.json').write_bytes(files['release-admission.json'])
            for name, contents in files.items():
                relative = pathlib.PurePosixPath(name)
                if relative.parts[0] == 'data':
                    if len(relative.parts) != 2 or relative.suffix != '.json':
                        raise ValueError('unexpected raw SDK data carrier')
                    (directory / name).write_bytes(contents)
            actual = manifest(directory)
            for field in ('sources', 'release_count', 'release_snapshot_index_sha256'):
                if actual[field] != recorded[field]:
                    raise ValueError(f'package raw-data manifest mismatch: {field}')
    return sdk

def main():
    parser = argparse.ArgumentParser(); parser.add_argument('--write', action='store_true'); parser.add_argument('--package-archive', type=pathlib.Path); args = parser.parse_args()
    if args.package_archive:
        if args.write: parser.error('--package-archive is read-only')
        print(f'{validate_package_archive(args.package_archive)}: packaged raw SDK data admitted')
        return
    results = {d.name: manifest(d) for d in sorted(SDK_ROOT.iterdir()) if (d/'data').is_dir()}
    tf = results['cloudcover-terraform-provider-aws']
    tf['dependency_artifact_digests'] = {key: digest(value['sources']) for key, value in results.items() if 'go-v' in key}
    tf['diagnostics'].append('Dependency digests identify the migrated SDK inventory; historical per-release dependency selection was not recorded.')
    for name, value in results.items():
        path = SDK_ROOT/name/'metadata-manifest.json'
        output = (json.dumps(value, sort_keys=True, indent=2)+'\n').encode('utf-8')
        if args.write: path.write_bytes(output)
        elif not path.exists() or path.read_bytes() != output: raise SystemExit(f'{path}: manifest is stale; run python3 tools/metadata_contracts.py --write')
        print(f'{name}: {value["release_count"]} releases verified; snapshot index {value["release_snapshot_index_sha256"]}')

if __name__ == '__main__': main()
