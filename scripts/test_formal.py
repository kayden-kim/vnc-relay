# /// script
# requires-python = ">=3.11"
# dependencies = ["jsonschema==4.25.1", "markdown-it-py==4.0.0", "mdurl==0.1.2"]
# ///
"""Exercise design and implementation selection and current coverage in an isolated Git work tree."""

from contextlib import chdir, redirect_stderr, redirect_stdout
from io import StringIO
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True
import formal
import formal_coverage
import formal_impact


SOURCE = Path(__file__).resolve().parent
A = 'verify-orders'
B = 'verify-balances'
CHECK = '''from pathlib import Path
from tempfile import NamedTemporaryFile
import os
import sys
from product import limit

name = sys.argv[1]
with NamedTemporaryFile('w', dir='.work', prefix='invocation-', delete=False) as log:
    print(name, file=log)
value = int(Path(f'config/{name}.txt').read_text())
print(value)
if value > limit:
    sys.exit(1)
Path(os.environ['FORMAL_WORKLOAD']).write_text('{"states": 1, "checked_predicates": ["Limit"]}')
'''


PROPERTY_CHECK = '''from pathlib import Path
from tempfile import NamedTemporaryFile
import sys
import unittest
from implementation import limit


class Limit(unittest.TestCase):
    def test_limit(self):
        name = sys.argv[1]
        with NamedTemporaryFile('w', dir='.work', prefix='invocation-', delete=False) as log:
            print(name, file=log)
        value = int(Path(f'config/{name}.txt').read_text())
        self.assertLessEqual(value, limit)
'''


class ManifestTest(unittest.TestCase):
    def test_duplicate_source_cannot_hide_a_sync_target(self):
        import formal_tlc
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / 'tests/formal/relay'
            folder.mkdir(parents=True)
            (folder / 'coverage.json').write_text(
                '{"sync_commit":"' + 'a' * 40 + '","covers":[{"path":"a.rs","path":"b.rs","symbols":["f"]}]}',
                encoding='utf-8')
            with self.assertRaisesRegex(ValueError, '중복 키: path'):
                formal_tlc.baseline(folder)

    def test_interrupted_tlc_does_not_pass_other_invariants(self):
        failed, unseen = 'relay/Mode/Duplicate', 'relay/Mode/Deadline'
        commands = {failed: [], unseen: []}
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'result.json'
            path.write_text(json.dumps({failed: {'status': 'failed', 'workload': {}},
                                        unseen: {'status': 'not_run', 'workload': {}}}), encoding='utf-8')
            rows = {key: row['status'] for key, row, _ in formal.tlc_results(Path(tmp), commands, commands, 1)}
            self.assertEqual(rows, {failed: 'failed', unseen: 'not_run'})
            with self.assertRaises(ValueError):
                list(formal.tlc_results(Path(tmp), commands, commands, 0))

    def test_surviving_fault_invalidates_a_normal_pass(self):
        with tempfile.TemporaryDirectory() as tmp:
            checks = {'a': {'policy': {'kind': 'model'}}}
            row = {'a': {'status': 'passed', 'workload': {'states': 3}}}
            (Path(tmp) / 'result.json').write_text(json.dumps(row), encoding='utf-8')
            with self.assertRaisesRegex(ValueError, '고장 검출 실패'):
                list(formal.tlc_results(Path(tmp), checks, checks, 1))

    def test_missed_fault_blocks_reuse_but_preserves_its_own_evidence(self):
        import formal_tlc
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            cfg = folder / 'relay/model/Mode.cfg'
            cfg.parent.mkdir(parents=True)
            cfg.write_text('INVARIANT Once\nINVARIANT Other\n', encoding='utf-8')
            selection = formal_tlc.SelectedRun(folder / 'reads.json')
            selection.record(cfg, '', True, '', ('', '3'))
            selection.record_fault(cfg, 'Once', 'repeat', 'survived')
            selection.record_fault(cfg, 'Other', 'stale', 'detected')
            (folder / 'result.json').write_text(json.dumps(selection.results), encoding='utf-8')
            contracts = {key: {'policy': {'kind': 'model'}} for key in selection.results}
            rows = {key: (item, details) for key, item, details in formal.tlc_results(folder, contracts, contracts, 1)}
            item, details = rows['relay/Mode/Once']
            self.assertEqual(item['status'], 'not_run')
            self.assertIn('repeat', item['reason'])
            self.assertEqual(details['tlc_faults'], {'repeat': 'survived'})
            self.assertEqual(rows['relay/Mode/Other'][0]['status'], 'passed')
            self.assertEqual(rows['relay/Mode/Other'][1]['tlc_faults'], {'stale': 'detected'})
            with self.assertRaisesRegex(ValueError, '고장 검출 실패'):
                list(formal.tlc_results(folder, contracts, contracts, 0))

    def test_copyable_template_and_minimal_manifest_use_the_same_contract(self):
        validator = formal.manifest_validator()
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            path = folder / 'manifest.json'
            shutil.copyfile(formal.MANIFEST_SCHEMA.with_name('formal-manifest.template.json'), path)
            example = formal.manifest(folder, validator)
            self.assertIn('cancel/retry/RefundOnce', example['commands'])
            minimal = {'schema_version': 1, 'inputs': [], 'commands': {'check': ['verify']}}
            path.write_text(json.dumps(minimal), encoding='utf-8')
            self.assertEqual(formal.manifest(folder, validator), minimal)

    def test_rejects_other_formats_before_resolving_tools(self):
        validator = formal.manifest_validator()
        base = {'schema_version': 1, 'inputs': ['src/orders'], 'commands': {'check': ['verify']}}
        invalid = [
            {key: value for key, value in base.items() if key != missing} for missing in base
        ] + [dict(base, **change) for change in (
            {'schema_version': 2}, {'schema_version': '1'}, {'schema_version': True}, {'extra': []},
            {'inputs': 'src'}, {'inputs': ['../outside']}, {'inputs': ['C:/outside']}, {'inputs': ['']},
            {'commands': {}}, {'commands': {'': ['verify']}}, {'commands': {'check': 'verify --all'}},
            {'commands': {'check': []}}, {'commands': {'check': ['verify', 1]}},
            {'commands': {'check': ['verify', ' ']}}, {'env': {'TOKEN': 'value'}},
            {'env': ['TOKEN=value']}, {'tools': [None]}, {'tools': ['tool ']},
        )]
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            path = folder / 'manifest.json'
            for data in invalid:
                with self.subTest(data=data), self.assertRaisesRegex(ValueError, 'manifest.json'):
                    path.write_text(json.dumps(data), encoding='utf-8')
                    formal.manifest(folder, validator)
            path.write_text('{"schema_version":1,"inputs":[],"commands":{"check":["a"],"check":["b"]}}', encoding='utf-8')
            with self.assertRaisesRegex(ValueError, '중복 키'):
                formal.manifest(folder, validator)


class FormalTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith('GIT_')
                    and k not in ('FORMAL_CI_JOB_ID', 'FORMAL_GUARD_SHA256', 'FORMAL_SCENARIO_RUN', 'FORMAL_MUTATION_RUN')}
        self.env.update(PYTHONUTF8='1', FORMAL_REGION='us')
        self.cmd('git', 'init', '-q')
        (self.root / 'scripts').mkdir()
        schema = self.root / formal.MANIFEST_SCHEMA
        schema.parent.mkdir(parents=True)
        shutil.copyfile(SOURCE.parent / formal.MANIFEST_SCHEMA, schema)
        for file in ('formal.py', 'formal_workspace.py', 'formal_contract.py', 'formal_coverage.py', 'formal_python.py',
                     'formal_guard.py', 'formal_mutations.py', 'formal_verify.py', 'docs_check.py'):
            shutil.copyfile(SOURCE / file, self.root / 'scripts' / file)
        self.put('product.py', 'from rules import limit')
        self.put('rules.py', 'limit = 4')
        self.put('.gitignore', '/.work/\n')
        self.put('README.md', 'Overview')
        self.put('docs/specs/limits.md', """| 항목 | 값 |
| --- | --- |
| 상태 | Accepted |

| 시나리오 ID | 요구사항 ID | 기대 결과 |
| --- | --- | --- |
| SCN-1 | FR-1 | 한도 내 허용 |
""")
        self.put('formal-coverage.json', {'revision': 'v1', 'check_policy': {
            k: {'kind': 'model', 'required_predicates': ['Limit']} for k in (A, B)}, 'rules': [
            {'id': 'limit', 'source': 'rules', 'scenarios': ['limits.md:SCN-1'], 'description': 'limit',
             'coverage': 'direct', 'checks': [A, B]}]})
        for group in (A, B):
            self.put(f'config/{group}.txt', '3')
            self.put(self.file(group, 'coverage.json'), {'sync_commit': 'base'})
            self.put(self.file(group, 'check.py'), CHECK)
            self.put(self.file(group, 'manifest.json'), {
                'schema_version': 1,
                'inputs': [f'config/{group}.txt', 'product.py', 'rules.py', 'scripts/formal_python.py'],
                'env': ['FORMAL_REGION'] if group == A else [],
                'commands': {group: [sys.executable, 'scripts/formal_python.py', self.file(group, 'check.py'), group]},
            })

    def file(self, group, name):
        return f'tests/formal/{group.removeprefix("verify-")}/{name}'

    def put(self, name, value):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(value if isinstance(value, str) else json.dumps(value), encoding='utf-8')

    def cmd(self, *argv, expected=0):
        proc = subprocess.run(argv, env=self.env, cwd=self.root, capture_output=True, encoding='utf-8', errors='replace')
        self.assertEqual(proc.returncode, expected, proc.stdout + proc.stderr)
        return proc.stdout + proc.stderr

    def invoke(self, entry, argv, expected):
        output = StringIO()
        with chdir(self.root), patch.dict(os.environ, self.env, clear=True), redirect_stdout(output), redirect_stderr(output):
            status = entry(argv)
        self.assertEqual(status, expected, output.getvalue())
        return output.getvalue()

    def formal(self, *argv, expected=0):
        return self.invoke(formal.main, argv, expected)

    def coverage(self, *argv, expected=0):
        return self.invoke(formal_coverage.main, ('--current', *argv), expected)

    def runs(self, *names):
        # Parallel appends to a shared file can overwrite one another on Windows.
        records = list((self.root / '.work').glob('invocation-*'))
        self.assertCountEqual((path.read_text().strip() for path in records), names)
        for path in records:
            path.unlink()

    def test_moving_a_model_preserves_its_id_but_not_its_old_pass(self):
        source = self.root / '.agents/skills' / A
        destination = self.root / 'tests/formal/orders'
        source.parent.mkdir(parents=True)
        destination.rename(source)
        self.put(source / 'SKILL.md', 'Review orders')
        manifest = formal.read(source / 'manifest.json')
        manifest['commands'][A][2] = f'.agents/skills/{A}/check.py'
        self.put(source / 'manifest.json', manifest)
        self.formal('--skill', A)
        self.runs(A)
        self.formal()
        self.runs(B)
        self.coverage('--strict')

        destination.mkdir()
        for file in ('manifest.json', 'coverage.json', 'check.py'):
            (source / file).rename(destination / file)
        manifest['commands'][A][2] = self.file(A, 'check.py')
        self.put(destination / 'manifest.json', manifest)
        self.coverage('--strict', expected=1)
        self.assertEqual(formal.read(self.root / formal_coverage.DEFAULT_OUTPUT)['missing_results'], [A])
        self.formal()
        self.runs(A)
        self.coverage('--strict')
        (source / 'SKILL.md').unlink()
        self.formal()
        self.runs()
        self.put(source / 'SKILL.md', 'Read the model first')
        self.put(source / 'references/steps.md', 'Check the callers')
        self.formal()
        self.runs()
        manifest['inputs'].append(f'.agents/skills/{A}/references/steps.md')
        self.put(destination / 'manifest.json', manifest)
        self.formal()
        self.runs(A)
        self.put(source / 'references/steps.md', 'Check persisted state')
        self.formal()
        self.runs(A)

    def test_model_guide_is_not_an_input_unless_declared(self):
        guide = self.file(A, 'README.md')
        nested = self.file(A, 'model/README.md')

        def impact(path):
            with chdir(self.root):
                return formal_impact.query(self.root, paths=[path])

        self.formal()
        self.runs(A, B)
        for text in ('Read the model', 'Review the lock boundary'):
            self.put(guide, text)
            self.formal()
            self.runs()
            result = impact(guide)
            self.assertEqual(result['checks'], {})
            self.assertEqual(result['gaps'], [])
        (self.root / guide).unlink()
        self.formal()
        self.runs()

        self.put(nested, 'Input used by the model')
        self.formal()
        self.runs(A)
        self.assertEqual(set(impact(nested)['checks']), {A})
        self.assertEqual(set(impact(self.file(A, 'coverage.json'))['checks']), {A})

        self.put(guide, 'Shared with balances')
        manifest_path = self.file(B, 'manifest.json')
        manifest = formal.read(self.root / manifest_path)
        manifest['inputs'].append(guide)
        self.put(manifest_path, manifest)
        self.formal()
        self.runs(B)
        self.put(guide, 'Shared input changed')
        self.formal()
        self.runs(B)
        self.assertEqual(set(impact(guide)['checks']), {B})

    def test_tool_caches_do_not_declare_models_or_hide_incomplete_ones(self):
        self.put('tests/formal/__pycache__/helpers.cpython-313.pyc', 'cache')
        self.put('tests/formal/.pytest_cache/v/cache/nodeids', '[]')
        self.formal('--plan')
        self.put('tests/formal/__pycache__/manifest.json', '{}')
        self.assertIn('__pycache__', self.formal('--plan', expected=2))
        self.runs()

    def test_duplicate_or_incomplete_design_cannot_hide_behind_selection(self):
        self.put(f'.agents/skills/{A}/SKILL.md', 'Read the model')
        self.put(f'.agents/skills/{A}/coverage.json', {'sync_commit': 'base'})
        self.assertIn(A, self.formal('--subsystem', 'balances', '--plan', expected=2))
        self.coverage('--strict', expected=2)
        self.runs()
        shutil.rmtree(self.root / '.agents')
        self.put('tests/formal/refunds/proofs/check.py', CHECK)
        self.assertIn('manifest.json', self.formal('--subsystem', 'balances', '--plan', expected=2))
        self.runs()

    def test_only_changed_inputs_run_and_selection_does_not_clear_other_changes(self):
        self.formal('--plan')
        self.assertFalse((self.root / '.work').exists())
        self.formal()
        self.runs(A, B)
        self.put('README.md', 'More information')
        self.put(self.file(A, 'coverage.json'), {'sync_commit': 'reviewed'})
        self.formal()
        self.runs()
        self.put(f'config/{A}.txt', '2')
        self.assertIn(f'config/{A}.txt', self.formal('--plan'))
        self.runs()
        self.formal('--subsystem', 'balances')
        self.runs(B)
        self.formal()
        self.runs(A)
        self.put(self.file(B, 'check.py'), CHECK + '\nprint(limit)')
        self.formal()
        self.runs(B)
        self.env['FORMAL_REGION'] = 'eu'
        self.formal()
        self.runs(A)
        self.put('rules.py', 'limit = 5')
        self.formal()
        self.runs(A, B)
        self.formal('--fresh')
        self.runs(A, B)
        self.formal('--skill', 'verify-unknown', expected=2)
        self.assertEqual(json.loads((self.root / self.file(A, 'coverage.json')).read_text()), {'sync_commit': 'reviewed'})

    def test_unknown_changes_and_missing_manifest_never_silently_skip(self):
        self.formal()
        self.runs(A, B)
        path = self.root / 'new_entry.py'
        self.put(path, 'from product import limit')
        self.assertIn('미분류 new_entry.py', self.formal())
        self.runs(A, B)
        path.rename(self.root / 'moved.py')
        self.formal()
        self.runs(A, B)
        (self.root / 'moved.py').unlink()
        self.formal()
        self.runs(A, B)
        (self.root / self.file(A, 'manifest.json')).unlink()
        self.assertIn('manifest.json', self.formal(expected=2))
        self.runs(B)
        self.coverage(expected=2)

    def test_declaring_an_unclassified_file_reruns_the_others_only_if_it_also_changed(self):
        manifest = self.root / self.file(A, 'manifest.json')
        data = json.loads(manifest.read_text(encoding='utf-8'))
        for name, edited, expected in (('same.py', False, (A,)), ('edited.py', True, (A, B))):
            with self.subTest(name=name):
                self.put(name, 'before')
                self.formal()
                self.runs(A, B)
                data['inputs'].append(name)
                self.put(manifest, data)
                if edited:
                    self.put(name, 'after')
                self.formal()
                self.runs(*expected)

    def test_a_record_of_another_runner_version_is_rerun(self):
        self.formal()
        self.runs(A, B)
        path = self.root / f'.work/reports/formal/{A}/last.json'
        record = json.loads(path.read_text(encoding='utf-8'))['record']
        record['inputs'].update({'실행기': 'older', '미분류 경로': 'one digest for all'})
        self.put(path, {'record': record, 'digest': formal.digest(record)})
        self.assertIn(f'실행 {A}: 실행기', self.formal())
        self.runs(A)

    def test_schema_change_invalidates_every_skill_even_if_one_declares_it(self):
        path = self.root / self.file(A, 'manifest.json')
        data = json.loads(path.read_text(encoding='utf-8'))
        data['inputs'].append(formal.MANIFEST_SCHEMA.as_posix())
        self.put(path, data)
        self.formal()
        self.runs(A, B)
        self.coverage('--strict')
        schema = self.root / formal.MANIFEST_SCHEMA
        definition = json.loads(schema.read_text(encoding='utf-8'))
        definition['properties']['inputs']['minItems'] = 1
        self.put(schema, definition)
        self.coverage('--strict', expected=1)
        summary = self.root / '.work/reports/formal-coverage/summary.json'
        self.assertCountEqual(json.loads(summary.read_bytes())['missing_results'], [A, B])
        self.formal()
        self.runs(A, B)

    def test_incompatible_version_blocks_execution_and_cached_coverage(self):
        self.formal()
        self.runs(A, B)
        path = self.root / self.file(A, 'manifest.json')
        data = json.loads(path.read_text(encoding='utf-8'))
        data['schema_version'] = 2
        self.put(path, data)
        self.assertIn('schema_version', self.formal('--plan', expected=2))
        self.coverage('--strict', expected=2)
        self.runs()
        self.formal(expected=2)
        self.runs(B)

    def test_undeclared_runtime_input_fails_even_when_owned_by_another_skill(self):
        self.put(self.file(A, 'check.py'), CHECK + f"\nPath('config/{B}.txt').read_text()")
        self.assertIn(f'config/{B}.txt', self.formal(expected=2))
        self.runs(A, B)
        self.formal(expected=2)
        self.runs(A)
        self.coverage('--strict', expected=1)

    def test_unobserved_execution_and_damaged_evidence_are_not_reused(self):
        path = self.root / self.file(A, 'manifest.json')
        data = json.loads(path.read_text())
        data['commands'][A] = [sys.executable, '-c', 'print(42)']
        self.put(path, data)
        self.assertIn('결과 수집 오류', self.formal('--jobs', '2', expected=2))
        self.assertIn(f'실행 {A}', self.formal('--plan'))
        self.coverage('--strict', expected=1)
        self.put(f'.work/reports/formal/{B}/1.log', 'broken')
        self.formal(expected=2)
        self.runs(B, B)
        self.put(f'.work/reports/formal/{B}/last.json', '{')
        self.formal(expected=2)
        self.runs(B)

    def test_mid_run_edit_invalidates_results(self):
        self.put(self.file(A, 'check.py'), CHECK + "\nPath('rules.py').write_text('limit = 8')")
        self.assertIn('입력이 바뀌었습니다', self.formal(expected=2))
        self.coverage('--strict', expected=1)
        self.runs(A, B)
        self.formal()
        self.runs(A, B)

    def test_coverage_distinguishes_stale_evidence_and_counterexamples_without_running(self):
        self.formal()
        self.runs(A, B)
        self.coverage('--strict')
        summary = self.root / '.work/reports/formal-coverage/summary.json'
        original = summary.read_bytes()
        self.coverage('--check', '--strict')
        self.put(f'config/{A}.txt', '9')
        self.coverage('--check', expected=1)
        self.assertEqual(summary.read_bytes(), original)
        self.coverage('--strict', expected=1)
        self.assertEqual(json.loads(summary.read_bytes())['missing_results'], [A])
        self.runs()
        self.formal(expected=1)
        self.runs(A)
        self.coverage('--strict', expected=1)
        self.assertEqual(json.loads(summary.read_bytes())['rules']['limit']['status'], 'failed')
        self.formal(expected=1)
        self.runs(A)
        self.put(f'config/{A}.txt', '3')
        self.formal()
        self.runs(A)
        self.coverage('--strict')

    def test_forced_failure_supersedes_a_pass_for_identical_inputs(self):
        self.put(self.file(A, 'check.py'), CHECK + "\nif Path('.work/interrupt').exists(): sys.exit(2)")
        self.formal()
        self.runs(A, B)
        self.put('.work/interrupt', '')
        self.formal('--skill', A, expected=2)
        self.runs(A)
        self.coverage('--strict', expected=1)
        (self.root / '.work/interrupt').unlink()
        self.formal()
        self.runs(A)

    def property_suite(self):
        key = 'orders/limit'
        self.put('implementation.py', 'limit = 4')
        self.put('tests/properties/check.py', PROPERTY_CHECK)
        self.put('config/native.txt', '3')
        self.put('config/extended.txt', '5')
        for profile, name in [('manifest', 'native'), ('extended', 'extended')]:
            self.put(f'tests/properties/{profile}.json', {
                'schema_version': 1,
                'inputs': ['implementation.py', f'config/{name}.txt', 'scripts/formal_python.py', 'tests/properties/check.py'],
                'commands': {key: [sys.executable, 'scripts/formal_python.py', 'tests/properties/check.py', name]},
            })
        data = json.loads((self.root / 'formal-coverage.json').read_bytes())
        data['rules'][0]['properties'] = {'coverage': 'direct', 'checks': [key]}
        data['check_policy'][key] = {'kind': 'test'}
        self.put('formal-coverage.json', data)

    def test_native_changes_do_not_recheck_models_or_borrow_their_verdicts(self):
        self.property_suite()
        shutil.copyfile(SOURCE.parent / 'justfile', self.root / 'justfile')
        self.cmd('just', 'formal')
        self.runs(A, B)
        self.cmd('just', 'formal-coverage', '--current', '--strict', expected=1)
        self.cmd('just', 'properties')
        self.cmd('just', 'properties')
        self.runs('native', 'native')
        extra = self.root / 'tests/properties/extended.json'
        extended = json.loads(extra.read_bytes())
        self.put('tests/properties/long.txt', '5')
        extended['inputs'].append('tests/properties/long.txt')
        self.put(extra, extended)
        self.cmd('just', 'formal-coverage', '--current', '--strict')
        self.put('tests/properties/long.txt', '6')
        self.cmd('just', 'formal-coverage', '--current', '--strict')
        self.cmd('just', 'properties-extended', expected=1)
        self.runs('extended')
        self.cmd('just', 'formal-coverage', '--current', '--strict')
        self.put('implementation.py', 'limit = 2')
        self.cmd('just', 'formal')
        self.runs()
        self.cmd('just', 'formal-coverage', '--current', '--strict', expected=1)
        self.cmd('just', 'properties', expected=1)
        self.runs('native')
        self.cmd('just', 'formal-coverage', '--current', '--strict', expected=1)
        summary = json.loads((self.root / '.work/reports/formal-coverage/summary.json').read_bytes())
        self.assertEqual(summary['rules']['limit']['status'], 'passed')
        self.assertEqual(summary['properties']['rules']['limit']['status'], 'failed')
        self.put('implementation.py', 'limit = 4')
        self.cmd('just', 'properties')
        self.put('config/' + A + '.txt', '5')
        self.cmd('just', 'formal', expected=1)
        self.runs('native', A)
        self.cmd('just', 'formal-coverage', '--current', '--strict', expected=1)
        summary = json.loads((self.root / '.work/reports/formal-coverage/summary.json').read_bytes())
        self.assertEqual(summary['properties']['rules']['limit']['status'], 'passed')
        self.assertEqual(summary['rules']['limit']['status'], 'failed')

    def test_extended_requires_both_manifests_and_runs_only_extended_commands(self):
        self.property_suite()
        base = self.root / 'tests/properties/manifest.json'
        extra = base.with_name('extended.json')
        original = base.read_bytes()
        base.unlink()
        self.formal('--scope', 'properties-extended', expected=2)
        base.write_bytes(original)
        extra_data = json.loads(extra.read_bytes())
        extra.unlink()
        self.formal('--scope', 'properties-extended', expected=2)
        self.runs()
        extra_data['inputs'] = ['config/extended.txt']
        self.put(extra, extra_data)
        self.put('config/extended.txt', '2')
        self.formal('--scope', 'properties-extended')
        self.runs('extended')

    def test_missing_and_duplicate_property_commands_cannot_pass(self):
        self.formal('--scope', 'properties', expected=2)
        self.property_suite()
        path = self.root / 'tests/properties/manifest.json'
        data = json.loads(path.read_bytes())
        data['commands']['duplicate'] = data['commands']['orders/limit']
        self.put(path, data)
        self.formal('--scope', 'properties', expected=2)
        self.coverage(expected=2)
        self.runs()

    def test_unregistered_property_file_blocks_selection_until_owned(self):
        self.property_suite()
        self.formal('--scope', 'properties')
        self.runs('native')
        orphan = 'tests/properties/orders/retry.py'
        self.put(orphan, 'from implementation import limit')
        for args in (('--changed', '--plan'), ('--changed',), ()):
            self.assertIn(orphan, self.formal('--scope', 'properties', *args, expected=2))
        self.assertIn(orphan, self.coverage('--strict', expected=2))
        self.runs()
        path = self.root / 'tests/properties/manifest.json'
        data = formal.read(path)
        data['inputs'].append('tests/properties/orders')
        self.put(path, data)
        self.formal('--scope', 'properties', '--changed')
        self.runs('native')
        self.assertIn('변경 없음', self.formal('--scope', 'properties', '--changed'))

    def test_generated_cases_are_not_method_counts_and_under_budget_never_passes(self):
        self.property_suite()
        source = 'tests/properties/check.py'
        key = 'orders/limit'
        path = self.root / formal.OUTPUT / 'properties.json'
        policy = formal.read(self.root / formal.INVENTORY)
        policy['check_policy'][key] = {'kind': 'generated'}
        self.put(formal.INVENTORY, policy)
        self.assertIn('cases', self.formal('--scope', 'properties', expected=2))
        write_cases = '\nimport os\nPath(os.environ["FORMAL_WORKLOAD"]).write_text(\'{"cases":%d}\')\n'
        self.put(source, PROPERTY_CHECK + write_cases % 0)
        self.formal('--scope', 'properties', expected=2)
        result = formal.read(path)['properties'][key]
        self.assertEqual((result['status'], result['executed'], result['run']['workload']['cases']), ('not_run', 1, 0))
        self.assertIn('cases', result['reason'])
        self.formal('--scope', 'properties', '--changed', expected=2)
        self.put(source, PROPERTY_CHECK + write_cases % 3)
        self.formal('--scope', 'properties')
        policy['minimums'] = {key: {'cases': 4}}
        self.put(formal.INVENTORY, policy)
        self.assertIn('최소 조건 미달', self.formal('--scope', 'properties', '--changed', expected=2))
        self.put(source, PROPERTY_CHECK)
        self.assertIn('필수 통계 누락', self.formal('--scope', 'properties', expected=2))
        self.put(source, PROPERTY_CHECK + write_cases % 4)
        self.formal('--scope', 'properties')
        self.formal()
        self.coverage('--strict')
        self.put(source, PROPERTY_CHECK + write_cases % 0)
        self.formal('--scope', 'properties-extended', expected=1)
        extended = formal.read(path.with_name('properties-extended.json'))
        self.assertEqual(extended['properties'][key]['status'], 'failed')
        self.put('config/extended.txt', '3')
        self.formal('--scope', 'properties-extended', expected=2)
        self.assertEqual(formal.read(path.with_name('properties-extended.json'))['properties'][key]['status'], 'not_run')

    def test_completion_rejects_unknown_serial_check_before_running(self):
        shutil.copyfile(SOURCE.parent / 'justfile', self.root / 'justfile')
        output = self.cmd('just', 'formal_evidence=--serial missing/generated', 'formal-verify', expected=2)
        self.assertIn('--serial: 필수 검사 목록에 없는 검사', output)
        self.assertIn('missing/generated', output)
        self.runs()

    def test_completion_requires_review_and_cannot_skip_missing_axes(self):
        shutil.copyfile(SOURCE.parent / 'justfile', self.root / 'justfile')
        # The copied recipe's serial checks belong to the host project, not this catalog.
        verify = ('just', f'formal_evidence=--jobs 2 --serial {A}', 'formal-verify')
        self.cmd(*verify)
        self.runs(A, B)
        spec = self.root / 'docs/specs/limits.md'
        spec.write_text(spec.read_text(encoding='utf-8') + '| SCN-2 | FR-1 | 거절 |\n', encoding='utf-8')
        self.assertIn('미검토: limits.md:SCN-2', self.cmd(*verify, expected=1))
        self.property_suite()
        (self.root / 'tests/properties/manifest.json').unlink()
        self.assertIn('manifest.json', self.cmd(*verify, expected=2))
        self.put(formal.INVENTORY, {'revision': 'v1', 'rules': [], 'check_policy': {}})
        self.assertIn('필수 검사가 없습니다', self.cmd(*verify, expected=2))
        (self.root / formal.INVENTORY).unlink()
        self.assertIn('formal-coverage.json', self.cmd(*verify, expected=2))

    def input_cost(self):
        """The receipt's input cost, after checking that the two sources add up to what each stage read."""
        metrics = formal.read(self.root / formal.OUTPUT / 'formal.json')['metrics']
        cost = metrics['input_cost']
        for stage, prefix in (('collect', ''), ('recheck', 'recheck_')):
            if cost[stage] is None:
                continue
            for field in ('files', 'bytes'):
                self.assertEqual(cost[stage]['unclassified'][field] + cost[stage]['other'][field],
                                 metrics[f'{prefix}hashed_{field}'])
        return cost, cost['unclassified'], {row['path']: row for row in cost['unclassified']['paths']}

    def test_just_targets_forward_selection_and_reporting_options(self):
        shutil.copyfile(SOURCE.parent / 'justfile', self.root / 'justfile')
        self.cmd('just', 'formal', '--plan', '--jobs', '2', '--serial', A)
        self.runs()
        self.cmd('just', 'formal', '--subsystem', 'orders')
        self.runs(A)
        self.cmd('just', 'formal')
        self.runs(B)
        tests = '.work/tests.json'
        self.put(tests, {'revision': 'v1', 'tests': {
            'order': {'scenarios': ['limits.md:SCN-1'], 'status': 'failed', 'evidence': 'ci/log'}}})
        args = ('--current', '--strict', '--require-reviewed', '--scenario-results', tests)
        self.cmd('just', 'formal-coverage', *args, expected=1)
        self.cmd('just', 'formal-coverage', *args, '--check', expected=1)
        summary = self.root / '.work/reports/formal-coverage/summary.json'
        entry = json.loads(summary.read_bytes())['scenarios']['limits.md:SCN-1']
        self.assertEqual(entry['test_status'], 'failed')
        self.assertEqual(entry['rules']['limit']['design']['status'], 'passed')
        summary.rename(self.root / '.work/before.json')
        self.cmd('just', 'formal-coverage', '--current', '--strict', '--scenario-baseline', '.work/before.json')
        self.assertEqual(json.loads(summary.read_bytes())['scenario_changes'], {})
        self.runs()


if __name__ == '__main__':
    unittest.main()
