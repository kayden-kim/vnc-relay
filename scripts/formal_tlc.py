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

from formal_coverage import fields, read

ROOT = Path(__file__).resolve().parents[1]
SKILLS = ROOT / '.agents/skills'
WORK = ROOT / '.work/tmp/verification'
JAR = ROOT / '.work/downloads/tla2tools-1.7.4.jar'
URL = 'https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar'
SHA256 = '936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88'
JAVA = os.environ.get('JAVA') or shutil.which('java')


def baseline(skill):
    path = skill / 'coverage.json'
    record = read(path)
    fields(record, {'sync_commit', 'sources'}, set(), path)
    revision = record.get('sync_commit')
    sources = record.get('sources')
    if not isinstance(revision, str) or not re.fullmatch('[0-9a-f]{40}', revision):
        raise ValueError(f'{skill.name}: 잘못된 동기화 커밋')
    if not isinstance(sources, dict) or not sources or any(
        not isinstance(symbols, list) or not symbols or
        any(not isinstance(symbol, str) or not symbol.strip() for symbol in symbols)
        for symbols in sources.values()
    ):
        raise ValueError(f'{skill.name}: 코드 대조 대상 또는 심볼 누락')
    paths = set(sources)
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
        'src', 'crates', 'xtask', 'tests', 'examples', 'web/dashboard',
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


def scratch(skill, root, expected, faults):
    first = json.loads((skill / 'scratch.json').read_text(encoding='utf-8'))
    results = []
    for case in [first, *first.get('additional', [])]:
        path, fault = case['file'], case['fault']
        if path not in expected or fault not in faults:
            raise ValueError(f'{skill.name}: {path} 또는 {fault}가 대상 목록에 없음')
        file = root / path
        original = file.read_bytes()
        source = original.decode().replace('\r\n', '\n')
        if source.count(case['before']) != 1 or case['before'] == case['after']:
            raise ValueError(f'{path}: {fault} 변형 위치 불일치')
        folder = WORK / skill.name.removeprefix('verify-') / fault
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
    return all(results)


class Coverage:
    """Export only normal TLC runs from this invocation, never prior logs or mutants."""

    def __init__(self):
        self.path = ROOT / '.work/reports/formal-coverage/results.json'
        self.path.unlink(missing_ok=True)
        inventory = json.loads((ROOT / 'formal-coverage.json').read_text(encoding='utf-8-sig'))
        self.revision = inventory['revision']
        self.results = {}
        mapped = {key for row in inventory['rules'] for item in [row, *row.get('boundaries', [])]
                  for key in item.get('checks', [])}
        unknown = mapped - self.configured()
        if unknown:
            raise ValueError(f'검사 설정에 없는 ID: {sorted(unknown)}')
        self.by_config = {}
        for key in sorted(mapped):
            config, prop = key.rsplit('/', 1)
            self.by_config.setdefault(config, []).append(prop)

    @staticmethod
    def configured(configs=None):
        # Here the registry uses plural blocks; other models use one directive per line.
        keys = set()
        for cfg in SKILLS.glob('verify-*/*.cfg') if configs is None else configs:
            prefix = f'{cfg.parent.name[7:]}/{cfg.stem}/'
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

    def record(self, slug, cfg, log_path, ok, violated):
        config = f'{slug}/{cfg.stem}'
        if config not in self.by_config:
            return
        evidence = self.path.parent / 'tlc' / f'{config}.log'
        evidence.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(log_path, evidence)
        relative = evidence.relative_to(ROOT).as_posix()
        for prop in self.by_config[config]:
            # A stopped search gives no verdict about the other properties.
            status = 'passed' if ok else 'failed' if prop == violated else 'not_run'
            self.results[f'{config}/{prop}'] = {'status': status, 'evidence': relative}

    def save(self):
        self.path.parent.mkdir(parents=True, exist_ok=True)
        data = {'revision': self.revision, 'results': self.results}
        self.path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
        print(f'정상 모델 실행 결과: {self.path}')


class SelectedRun:
    """One isolated TLC batch. Keep property verdicts distinct from mutation failures."""

    def __init__(self, skill, trace):
        self.trace = trace
        self.files = {Path(__file__).resolve(), *skill.glob('*.tla')}
        self.results = {}
        self.complete = True

    def record(self, slug, cfg, log_path, ok, violated):
        self.files.add(cfg)
        for key in Coverage.configured([cfg]):
            prop = key.rsplit('/', 1)[1]
            self.results[key] = 'passed' if ok else 'failed' if prop == violated else 'not_run'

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
            'complete': self.complete, 'properties': self.results,
        }), encoding='utf-8')


def tlc(module, cfg, fault='none', rule=None, *, coverage=None):
    slug = module.parent.name.removeprefix('verify-')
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
        result = subprocess.run([JAVA, '-XX:+UseParallelGC', *(['-XX:TieredStopAtLevel=1'] if rule else []),
                                 '-Xmx' + ('4g' if name == 'Full' else '512m'),
                                 '-Djava.io.tmpdir=.', '-cp', str(JAR), 'tlc2.TLC', '-workers',
                                 'auto' if name == 'Full' else '1', '-metadir', temp, module.name],
                                cwd=folder, capture_output=True, encoding='utf-8', errors='replace')
    log = result.stdout + result.stderr
    (folder / 'tlc.log').write_text(log, encoding='utf-8')
    violation = re.search(r'(?:Invariant|property) (\w+) is violated', log)
    count = re.search(r'(\d+) distinct states found, 0 states left on queue', log)
    ok = (result.returncode == 0 and count and not violation) if not rule else (violation and violation[1] == rule)
    if isinstance(coverage, SelectedRun):
        coverage.parsed(module, cfg, log)
    if coverage is not None and rule is None:
        coverage.record(slug, cfg, folder / 'tlc.log', ok, violation[1] if violation else '')
    if not ok:
        print(f'  {name} 실패 (기대: {rule or "위반 없음"}): {folder / "tlc.log"}\n{log[-1200:] if not violation else log[log.find("Error:"):][:400]}')
        return False
    print(f'  {name}: ' + (f'{rule} 위반 검출' if rule else f'{count[1]} 상태 통과'), flush=True)
    return True


def check(skill, options, root):
    # The selector checks source drift even for a reused pass.
    selected = isinstance(options.coverage, SelectedRun)
    expected = {} if selected else baseline(skill)
    drift = changes(expected)
    if drift:
        print('  동기화 필요:', ', '.join(drift))
    module, = skill.glob('*.tla')
    text = module.read_text(encoding='utf-8')
    faults = {}
    for name, rule, config in re.findall(r'^\\\* fault: (\w+) (\w+)(?: (\w+))? *$', text, re.M):
        faults[name] = (skill / f'{config or module.stem}.cfg', rule)
    if not faults:
        raise ValueError(f'{module}: 고장 목록 누락')
    results = []
    if root is not None:
        results.append(scratch(skill, root, expected, faults))
    configs = sorted(c for c in skill.glob('*.cfg') if c.stem != 'Full' or options.full)
    if not configs:
        raise ValueError(f'{module}: 설정 누락')
    results.extend(tlc(module, cfg, coverage=options.coverage) for cfg in configs)
    with ThreadPoolExecutor(3) as pool:
        jobs = [pool.submit(tlc, module, cfg, name, rule, coverage=options.coverage)
                for name, (cfg, rule) in faults.items()]
        results.extend(job.result() for job in jobs)
    return 1 if not all(results) else 2 if drift else 0


def main():
    global WORK
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('systems', nargs='*', help='서브시스템 이름. 생략하면 전체')
    parser.add_argument('--full', action='store_true', help='매칭의 연결 5개 범위 포함')
    parser.add_argument('--scratch', action='store_true', help='실제 소스 사본 변형·원복 후 각각 지정한 시험 실행')
    parser.add_argument('--coverage-results', action='store_true', help='이번 정상 모델 실행 결과를 커버리지 집계용 JSON으로 저장')
    options = parser.parse_args()
    try:
        options.coverage = Coverage() if options.coverage_results else None
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
    skills = {p.name[7:]: p for p in sorted(SKILLS.glob('verify-*')) if (p / 'SKILL.md').is_file()}
    systems = options.systems or list(skills)
    if not systems or set(systems) - skills.keys():
        parser.error('대상: ' + ', '.join(skills))
    if not JAVA:
        parser.error('Java 11 이상 필요')
    if trace := os.environ.get('FORMAL_READS'):
        if len(systems) != 1 or options.scratch or options.coverage or options.full:
            parser.error('선택 실행은 스킬 하나의 기본 검사만 지원합니다')
        options.coverage = SelectedRun(skills[systems[0]], Path(trace))
        WORK = Path(trace).parent / 'tlc'
    WORK.mkdir(parents=True, exist_ok=True)
    if not JAR.exists():
        JAR.parent.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(URL, timeout=60) as response:
            JAR.write_bytes(response.read())
    if hashlib.sha256(JAR.read_bytes()).hexdigest() != SHA256:
        sys.exit(f'{JAR}: SHA-256 불일치')
    statuses = []
    with (tempfile.TemporaryDirectory(dir=WORK) if options.scratch else nullcontext()) as temp:
        root = Path(temp) if temp else None
        if root:
            copy_workspace(root)
        for i, name in enumerate(systems, 1):
            print(f'{i}/{len(systems)} {name} 시작', flush=True)
            status = check(skills[name], options, root)
            statuses.append(status)
            print(f'{i}/{len(systems)} {name} ' + ['통과', '실패', '코드 대조 필요'][status], flush=True)
    if options.coverage is not None:
        options.coverage.save()
    print('결과:', WORK)
    return 1 if 1 in statuses else max(statuses)


if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8', line_buffering=True)
    sys.exit(main())
