# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Check subsystem TLA+ models, source drift and fault detection."""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from contextlib import nullcontext
from pathlib import Path

from formal_contract import design_folders, fields, read, text, unique_ids

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / '.work/tmp/verification'
JAR = ROOT / '.work/downloads/tla2tools-1.7.4.jar'
URL = 'https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar'
SHA256 = '936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88'
JAVA = os.environ.get('JAVA') or shutil.which('java')


def baseline(design, *, compare=True):
    path = design / 'coverage.json'
    record = read(path)
    fields(record, {'sync_commit', 'covers'}, set(), path)
    revision = record['sync_commit']
    if not isinstance(revision, str) or not re.fullmatch('[0-9a-f]{40}', revision):
        raise ValueError(f'{design.name}: 잘못된 동기화 커밋')
    if not isinstance(record['covers'], list) or not record['covers']:
        raise ValueError(f'{design.name}: 코드 대조 대상 누락')
    paths = set()
    for entry in record['covers']:
        fields(entry, {'path', 'symbols'}, {'checks', 'role'}, path)
        target = text(entry['path'], path)
        if target in paths or not unique_ids(entry['symbols'], path):
            raise ValueError(f'{design.name}: 중복 경로 또는 심볼 누락: {target}')
        paths.add(target)
    if not compare:
        return dict.fromkeys(paths)
    output = subprocess.check_output(['git', 'ls-tree', '-r', revision, '--', *sorted(paths)], cwd=ROOT)
    expected = {}
    for row in output.decode().splitlines():
        meta, path = row.split('\t')
        expected[path] = meta.split()[2]
    if paths != expected.keys():
        raise ValueError(f'{revision}: 대상 경로 오류 {paths - expected.keys()}')
    return expected


def changes(expected):
    changed = []
    for path, ref in expected.items():
        file = ROOT / path
        if not file.is_file():
            changed.append(path)
            continue
        data = file.read_bytes().replace(b'\r\n', b'\n')
        if hashlib.sha1(f'blob {len(data)}\0'.encode() + data).hexdigest() != ref:
            changed.append(path)
    return changed


def copy_workspace(root):
    # Use working bytes, including new regression tests. Never link to the originals.
    paths = subprocess.check_output([
        'git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard', '--',
        'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo/config.toml',
        'src', 'crates', 'xtask', 'tests', 'examples', 'web/dashboard', ':(exclude)tests/formal',
    ], cwd=ROOT)
    for name in paths.decode().split('\0'):
        if name and (ROOT / name).is_file():
            dest = root / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / name, dest)


def probe(root, case, log, broken):
    command = ['cargo', 'test', '--locked', '--color', 'never', *case['cargo']]
    print('  ', '변형' if broken else '원복', ' '.join(command))
    # Keep mutant artifacts out of regular builds, even with CARGO_TARGET_DIR set.
    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / 'target/verification'),
               CARGO_PROFILE_TEST_DEBUG='0')
    with log.open('wb') as output:
        try:
            status = subprocess.run(command, cwd=root, env=env, stdout=output,
                                    stderr=subprocess.STDOUT, timeout=600).returncode
        except subprocess.TimeoutExpired:
            print(f'  실행 시간 초과: {log}')
            return False
    text = log.read_text(encoding='utf-8', errors='replace')
    results = re.findall(r'^test (\S+) \.\.\. (ok|FAILED)$', text, re.M)
    target = case['fails']
    expected = 'FAILED' if broken else 'ok'
    ok = (status == (101 if broken else 0) and len(results) == 1
          and results[0][0].split('::')[-1] == target.split('::')[-1]
          and results[0][1] == expected)
    if broken:
        ok = ok and 'panicked at' in text and case.get('message', '') in text
    if not ok:
        print(f'  예상한 시험 결과 아님: {target} {expected}, 종료 {status}: {log}\n{text[-1200:]}')
    return ok


def scratch(design, root, expected, faults):
    first = json.loads((design / 'scratch.json').read_text(encoding='utf-8'))
    results = []
    for case in [first, *first.get('additional', [])]:
        path, fault = case['file'], case['fault']
        if path not in expected or fault not in faults:
            raise ValueError(f'{design.name}: {path} 또는 {fault}가 대상 목록에 없음')
        file = root / path
        original = file.read_bytes()
        source = original.decode().replace('\r\n', '\n')
        if source.count(case['before']) != 1 or case['before'] == case['after']:
            raise ValueError(f'{path}: {fault} 변형 위치 불일치')
        folder = WORK / design.name / fault
        folder.mkdir(parents=True, exist_ok=True)
        try:
            file.write_text(source.replace(case['before'], case['after']), encoding='utf-8')
            detected = probe(root, case, folder / 'mutant.log', True)
        finally:
            file.write_bytes(original)
        restored = probe(root, case, folder / 'restored.log', False)
        if file.read_bytes() != (ROOT / path).read_bytes():
            raise ValueError(f'{path}: 검사 중 원본 변경 또는 사본 복구 실패')
        results.append(detected and restored)
        if detected and restored:
            print(f'  {fault}: 실제 변형 검출 · 원복 통과')
    print(f'  {design.name} 실제 코드 결함 주입 검출률 {sum(results)}/{len(results)} '
          f'({100 * sum(results) / len(results):.2f}%, 지정 시험 실패 및 원복 통과 기준)')
    return all(results)


def java_binary():
    # PATH may point to a version-manager shim rather than the JVM that runs TLC.
    process = subprocess.run(['java', '-XshowSettings:properties', '-version'],
                             capture_output=True, text=True, errors='replace')
    home = re.search(r'^\s*java.home = (.+)$', process.stderr, re.M)
    if process.returncode or not home:
        raise ValueError('Java 실행 환경을 확인하지 못했습니다')
    binary = Path(home[1].strip()) / 'bin' / ('java.exe' if os.name == 'nt' else 'java')
    return binary.resolve()


def configurations(folder, *, full=False):
    return sorted(c for c in (folder / 'model').glob('*.cfg') if c.stem != 'Full' or full)


def configured(configs):
    # Here the registry uses plural blocks; other models use one directive per line.
    keys = set()
    for cfg in configs:
        prefix = f'{cfg.parent.parent.name}/{cfg.stem}/'
        block = False
        for line in cfg.read_text(encoding='utf-8').splitlines():
            line = line.partition('\\*')[0].strip()
            if not line:
                continue
            if line in ('INVARIANTS', 'PROPERTIES'):
                block = True
                continue
            if block and re.fullmatch(r'\w+', line):
                keys.add(prefix + line)
                continue
            block = False
            match = re.fullmatch(r'(?:INVARIANT|PROPERTY)\s+(\w+)', line)
            if match:
                keys.add(prefix + match[1])
    return keys

MESSAGE = re.compile(r'@!@!@STARTMSG (\d+):(\d+) @!@!@\r?\n(.*?)@!@!@ENDMSG \1 @!@!@', re.S)


def checked_predicates(log):
    """Use the final TLC coverage report, not names in the configuration or model source."""
    checked = None
    predicate = None
    for match in MESSAGE.finditer(log):
        code, body = int(match[1]), match[3].strip()
        if code == 2201:  # TLC_COVERAGE_START; discard any intermediate report.
            checked = set()
            predicate = None
            complete = False
        elif checked is None or complete:
            continue
        elif code == 2774:  # TLC_COVERAGE_PROPERTY
            match = re.fullmatch(r'<(\S+) line .+>', body)
            predicate = match[1] if match else None
        elif code in (2772, 2773):  # NEXT or INIT
            predicate = None
        elif predicate and code in (2221, 2775):  # Expression evaluations, optionally followed by cost.
            count = re.search(r': (\d+)(?::\d+)?$', body)
            if count and int(count[1]) > 0:
                checked.add(predicate)
                predicate = None
        elif code in (2202, 2777):
            complete = True
            predicate = None
    return sorted(checked) if checked and complete else []


class SelectedRun:
    """One isolated TLC batch. Keep property verdicts distinct from mutation failures."""

    def __init__(self, trace):
        self.trace = trace
        self.files = {Path(__file__).resolve(), ROOT / 'scripts/formal_contract.py'}
        self.results = {}
        self.complete = True

    def record(self, cfg, log, ok, violated, count):
        workload = {}
        if count:
            workload['states'] = int(count[1].replace(',', ''))
            if depth := re.search(r'search is (\d+)', log):
                workload['depth'] = int(depth[1])
            workload['checked_predicates'] = checked_predicates(log)
        for key in configured([cfg]):
            prop = key.rsplit('/', 1)[1]
            status = 'passed' if ok else 'failed' if prop == violated else 'not_run'
            self.results[key] = {'status': status, 'workload': workload}

    def record_fault(self, cfg, rule, name, verdict):
        key = f'{cfg.parent.parent.name}/{cfg.stem}/{rule}'
        if key not in self.results:
            raise ValueError(f'{name}: 정상 설정에 없는 명제 {key}')
        row = self.results[key]
        # The normal workload is shared by sibling predicates; the mutation is not.
        if 'tlc_faults' not in row['workload']:
            row['workload'] = dict(row['workload'], tlc_faults={})
        row['workload']['tlc_faults'][name] = verdict if row['status'] == 'passed' else 'inconclusive'

    def parsed(self, module, cfg, log):
        # TLC receives only the copied module/config and the checksum-pinned distribution.
        # The parser lists every imported module, including the standard modules.
        parsed = {Path(path.strip()).name for path in re.findall(r'^Parsing file (.+)$', log, re.M)}
        if module.name not in parsed or parsed - {module.name, 'Naturals.tla', 'Integers.tla',
                                                'Sequences.tla', 'FiniteSets.tla'}:
            self.complete = False
        self.files.update((module, cfg))
        print(log)

    def save(self):
        self.trace.write_text(json.dumps({
            'files': sorted(path.relative_to(ROOT).as_posix() for path in self.files),
            'complete': self.complete,
        }), encoding='utf-8')
        Path(os.environ['FORMAL_RESULT']).write_text(json.dumps(self.results), encoding='utf-8')


def _faults(module):
    cases = {}
    source = module.read_text(encoding='utf-8')
    for name, rule, config in re.findall(r'^\\\* fault: (\w+) (\w+)(?: (\w+))? *$', source, re.M):
        if name in cases:
            raise ValueError(f'{module}: 중복 고장 {name}')
        cases[name] = (module.with_name(f'{config or module.stem}.cfg'), rule)
    if not cases:
        raise ValueError(f'{module}: 고장 목록 누락')
    return cases


def registered_faults():
    """The same module declarations drive both the runner and the coverage denominator."""
    cases = {}
    for folder in design_folders().values():
        for module in (folder / 'model').glob('*.tla'):
            for fault, (cfg, rule) in _faults(module).items():
                cases[f'{folder.name}/{fault}'] = (f'{folder.name}/{cfg.stem}/{rule}', fault)
    return cases


def tlc(module, cfg, fault='none', rule=None, *, coverage=None):
    slug = module.parent.parent.name
    name = cfg.stem if rule is None else fault
    folder = WORK / slug / name
    folder.mkdir(parents=True, exist_ok=True)
    config = cfg.read_text(encoding='utf-8')
    if config.count('Break = "none"') != 1:
        raise ValueError(f'{cfg}: Break 설정 오류')
    shutil.copyfile(module, folder / module.name)
    (folder / module.with_suffix('.cfg').name).write_text(
        config.replace('Break = "none"', f'Break = "{fault}"'), encoding='utf-8')
    with tempfile.TemporaryDirectory(dir=folder) as temp:
        measure = coverage is not None and not rule
        result = subprocess.run([JAVA, '-XX:+UseParallelGC', *(['-XX:TieredStopAtLevel=1'] if rule else []),
                                 '-Xmx' + ('4g' if name == 'Full' else '512m'),
                                 '-Djava.io.tmpdir=.', '-Duser.home=.', '-cp', str(JAR), 'tlc2.TLC',
                                 *(['-tool', '-coverage', '0'] if measure else []), '-fp', '0', '-workers',
                                 'auto' if name == 'Full' else '1', '-metadir', temp, module.name],
                                cwd=folder, capture_output=True, encoding='utf-8', errors='replace')
    log = result.stdout + result.stderr
    (folder / 'tlc.log').write_text(log, encoding='utf-8')
    violation = re.search(r'(?:Invariant|property) (\w+) is violated', log)
    count = re.search(r'([\d,]+) distinct states found, 0 states left on queue', log)
    ok = (result.returncode == 0 and count and not violation) if not rule else (
        result.returncode in (11, 12, 13) and violation and violation[1] == rule)
    if isinstance(coverage, SelectedRun):
        coverage.parsed(module, cfg, log)
    if coverage is not None and rule is None:
        coverage.record(cfg, log, ok, violation[1] if violation and result.returncode in (11, 12, 13) else '', count)
    if not ok:
        print(f'  {name} 실패 (기대: {rule or "위반 없음"}): {folder / "tlc.log"}\n{log[-1200:] if not violation else log[log.find("Error:"):][:400]}')
    else:
        print(f'  {name}: ' + (f'{rule} 위반 검출' if rule else f'{count[1]} 상태 통과'), flush=True)
    if rule is None:
        return 'passed' if ok else 'failed'
    if ok:
        return 'detected'
    return 'survived' if result.returncode == 0 and count and not violation else 'inconclusive'


def check(folder, options, root):
    # The selector checks source drift even for a reused pass.
    selected = isinstance(options.coverage, SelectedRun)
    expected = {} if selected else baseline(folder)
    drift = changes(expected)
    if drift:
        print('  동기화 필요:', ', '.join(drift))
    model = folder / 'model'
    module, = model.glob('*.tla')
    faults = _faults(module)
    results = []
    if root is not None:
        results.append(scratch(folder, root, expected, faults))
    configs = configurations(folder, full=options.full)
    if not configs:
        raise ValueError(f'{module}: 설정 누락')
    results.extend(tlc(module, cfg, coverage=options.coverage) == 'passed' for cfg in configs)
    with ThreadPoolExecutor(3) as pool:
        jobs = {name: pool.submit(tlc, module, cfg, name, rule, coverage=options.coverage)
                for name, (cfg, rule) in faults.items()}
        for name, job in jobs.items():
            verdict = job.result()
            results.append(verdict == 'detected')
            if selected:
                cfg, rule = faults[name]
                options.coverage.record_fault(cfg, rule, name, verdict)
    return 1 if not all(results) else 2 if drift else 0


def main():
    global WORK
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('systems', nargs='*', help='서브시스템 이름. 생략하면 전체')
    parser.add_argument('--full', action='store_true', help='매칭의 연결 5개 범위 포함')
    parser.add_argument('--scratch', action='store_true', help='실제 소스 사본 변형·원복 후 각각 지정한 시험 실행')
    options = parser.parse_args()
    options.coverage = None
    folders = {key.removeprefix('verify-'): path for key, path in design_folders(ROOT).items()}
    systems = options.systems or list(folders)
    if not systems or set(systems) - folders.keys():
        parser.error('대상: ' + ', '.join(folders))
    if not JAVA:
        parser.error('Java 11 이상 필요')
    if trace := os.environ.get('FORMAL_READS'):
        if len(systems) != 1 or options.scratch or options.full:
            parser.error('선택 실행은 설계 묶음 하나의 기본 검사만 지원합니다')
        options.coverage = SelectedRun(Path(trace))
        WORK = Path(trace).parent / 'tlc'
    WORK.mkdir(parents=True, exist_ok=True)
    if not JAR.exists():
        JAR.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=JAR.parent) as tmp:
            download = Path(tmp) / JAR.name
            with urllib.request.urlopen(URL, timeout=60) as response:
                download.write_bytes(response.read())
            if hashlib.sha256(download.read_bytes()).hexdigest() != SHA256:
                sys.exit(f'{URL}: SHA-256 불일치')
            if not JAR.exists():
                download.replace(JAR)
    if hashlib.sha256(JAR.read_bytes()).hexdigest() != SHA256:
        sys.exit(f'{JAR}: SHA-256 불일치')
    statuses = []
    with (tempfile.TemporaryDirectory(dir=WORK) if options.scratch else nullcontext()) as temp:
        root = Path(temp) if temp else None
        if root:
            copy_workspace(root)
        for i, name in enumerate(systems, 1):
            print(f'{i}/{len(systems)} {name} 시작', flush=True)
            status = check(folders[name], options, root)
            statuses.append(status)
            print(f'{i}/{len(systems)} {name} ' + ['통과', '실패', '코드 대조 필요'][status], flush=True)
    if options.coverage is not None:
        options.coverage.save()
    print('결과:', WORK)
    return 1 if 1 in statuses else max(statuses)


if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8', line_buffering=True)
    sys.exit(main())
