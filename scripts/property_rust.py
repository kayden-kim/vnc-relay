"""Compile property children alongside private modules without exposing a product test API.

Each suite adds test declarations and a Cargo cache marker to its own mirror.
Ordinary Cargo tests and the product binaries never include these children.
"""

from collections import defaultdict
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib


ROOT = Path.cwd()
SUITES = Path('tests/properties')
CACHE = (ROOT / os.environ.get('CARGO_TARGET_DIR', 'target') / 'properties').resolve()
STAGES = CACHE / 'suites'
FILES = ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo/config.toml', 'clippy.toml',
         'src', 'xtask', 'crates', 'examples', 'web/dashboard']
TESTS = Path('tests')
DESIGN = TESTS / 'formal'
SUPPORT = '''
#[cfg(test)]
mod fv {
    pub fn extended() -> bool { std::env::var_os("FV_EXTENDED").is_some() }
    pub fn hit(keys: &str) { println!("FV-HIT {keys}"); }
}
'''


@contextmanager
def preparing(stage):
    # A developer run and an evidence run can target the same projection.
    stage.parent.mkdir(exist_ok=True, parents=True)
    with stage.with_suffix('.lock').open('a+b') as lock:
        if os.name == 'nt':
            import msvcrt
            # LK_LOCK gives up after ten seconds. Wait for the holder instead of
            # failing another suite while the initial workspace is being copied.
            import errno
            while True:
                try:
                    msvcrt.locking(lock.fileno(), msvcrt.LK_LOCK, 1)
                    break
                except OSError as error:
                    if error.errno != errno.EDEADLK:
                        raise
        else:
            import fcntl
            fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def crate(target):
    folder = next(p for p in target.parents if (p / 'Cargo.toml').is_file())
    name = tomllib.loads((folder / 'Cargo.toml').read_text(encoding='utf-8'))['package']['name']
    relative = target.relative_to(folder)
    if relative.parts[0] == 'tests':
        entry = relative.parts[1]
        return target, (name, '--test', Path(entry).stem)
    if (folder / 'src/lib.rs').is_file():
        return folder / 'src/lib.rs', (name, '--lib')
    return folder / 'src/main.rs', (name, '--bin', name)


def attachments(sources, stage):
    children = defaultdict(list)
    targets = set()
    roots = set()
    for source in sources:
        with source.open(encoding='utf-8') as file:
            line = file.readline().strip()
            observe = re.fullmatch(r'// observe: (\w+)', file.readline().strip())
        match = re.fullmatch(r'// attach: ([a-zA-Z0-9_/.-]+\.rs)(?:::(\w+))?', line)
        if not match:
            raise ValueError(f'{source}: expected // attach: path.rs or path.rs::tests')
        target = Path(match[1])
        if not target.is_file() or target.is_absolute() or '..' in target.parts:
            raise ValueError(f'{source}: missing target {target}')
        root, package = crate(target)
        slug = source.parent.name
        roots.add(root)
        targets.add(package)
        name = f'fv_{slug}_{source.stem}'.replace('-', '_')
        declaration = f'\n#[cfg(test)]\n#[path = r"{(stage / source).as_posix()}"]\nmod {name};\n'
        if observe:
            # A private, test-only observer at an external OS boundary. Never
            # publish a real tray icon or change the user's desktop in a test.
            declaration += f'#[cfg(test)]\nuse {name}::{observe[1]};\n'
        children[target].append((match[2], declaration))
    return children, targets, roots


def project(path, data, children, roots, slug):
    if path in (Path('Cargo.toml'), Path('xtask/Cargo.toml')) or path.match('crates/*/Cargo.toml'):
        # Cargo can otherwise reuse a path crate with the same name and version
        # from a different mirror. Partition local artifacts, not registry crates.
        return data + f'\n[features]\ndefault = ["fv_{slug}"]\nfv_{slug} = []\n'.encode()
    if path not in children and path not in roots:
        return data
    text = data.decode('utf-8')
    for parent, child in children.get(path, []):
        if parent:
            matches = list(re.finditer(rf'(?m)^\s*(?:pub(?:\(crate\))?\s+)?mod\s+{parent}\s*\{{', text))
            if len(matches) != 1:
                raise ValueError(f'{path}: expected one inline mod {parent}')
            at = matches[0].end()
            # Preserve leading inner attributes and module documentation.
            prefix = re.match(r'(?:\s*(?://![^\n]*|#!\[[^\n]+\]))*', text[at:])
            at += prefix.end()
            text = text[:at] + child + text[at:]
        else:
            text += child
    if path in roots:
        text += SUPPORT
    return text.encode('utf-8')


def manifests(folders, *, write):
    common = [*FILES, 'scripts/property_rust.py', 'scripts/property_suite.py',
              *(path.as_posix() for path in TESTS.iterdir() if path not in (DESIGN, SUITES)
                and (path.is_dir() or path.suffix == '.rs'))]
    env = ['CARGO_HOME', 'RUSTUP_HOME', 'RUSTUP_TOOLCHAIN', 'ProgramData', 'ProgramFiles',
           'ProgramFiles(x86)', 'SystemDrive', 'LOCALAPPDATA', 'APPDATA', 'AWS_LC_SYS_PREBUILT_NASM',
           'COMPUTERNAME', 'DASHBOARD_BROWSER', 'NUMBER_OF_PROCESSORS', 'PROCESSOR_ARCHITECTURE', 'WINDIR']
    for folder, sources in folders.items():
        attachments(sources, STAGES / folder.name)
        inputs = sorted([*common, *(path.as_posix() for path in sources)])
        check = f'{folder.name}/generated'
        argv = ['python', 'scripts/property_suite.py', folder.name]
        base = dict(schema_version=1, inputs=inputs, commands={check: argv}, env=env, tools=['cargo', 'rustc', 'git'])
        extended = dict(schema_version=1, inputs=[], commands={check: [*argv, '--extended']})
        for name, data in [('manifest.json', base), ('extended.json', extended)]:
            path = folder / name
            if path.exists() and json.loads(path.read_text(encoding='utf-8')) == data:
                continue
            if not write:
                sys.exit(f'{path}: refresh with python scripts/property_rust.py --write-manifests')
            path.write_text(json.dumps(data, indent=2) + '\n', encoding='utf-8', newline='\n')


def assemble(meter, folder, stage):
    with preparing(stage):
        children, targets, roots = attachments(sorted(folder.glob('*.rs')), stage)
        names = subprocess.check_output(['git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard',
                                         '--', *FILES, TESTS, f':(exclude){DESIGN.as_posix()}'])
        staged = set()
        for raw in names.split(b'\0'):
            if not raw:
                continue
            path = Path(raw.decode())
            if path.is_relative_to(SUITES) and (path.parent != folder or path.suffix != '.rs'):
                continue
            if path.is_symlink() or not path.is_file():
                raise ValueError(f'not an ordinary input: {path}')
            data = project(path, path.read_bytes(), children, roots, folder.name)
            dest = stage / path
            if not dest.is_file() or dest.read_bytes() != data:
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(data)
            staged.add(dest)
            meter.reads.add(path.as_posix())
        # Remove only obsolete inputs previously created by this projection.
        index = stage.with_suffix('.txt')
        if index.exists():
            for name in index.read_text(encoding='utf-8').splitlines():
                path = (stage / name).resolve()
                if path.is_relative_to(stage) and path not in staged:
                    path.unlink(missing_ok=True)
        index.write_text(''.join(f'{p.relative_to(stage).as_posix()}\n' for p in sorted(staged)), encoding='utf-8')
        return targets


def assertion_failure(output, stage):
    # assert!(condition, "custom message") prints no libtest assertion
    # prefix. Check its call site; setup panics and compilation failures are
    # not evidence of a broken product rule.
    if re.search(r'(?m)^assertion (?:`.*` failed|failed:)', output):
        return True
    for path, number in re.findall(r"(?m)^thread .* panicked at (.+):(\d+):\d+:$", output):
        source = stage / path
        if source.parent == stage / SUITES / stage.name:
            line = source.read_text(encoding='utf-8').splitlines()[int(number) - 1]
            if re.match(r'\s*assert!\(', line):
                return True
    return False


def cargo(target, stage, extended, meter):
    name, *args = target
    slug = stage.name
    prefix = 'fv_' + slug.replace('-', '_') + '_'
    build = stage / 'target'
    # These two slow library targets own disjoint scratch directories and
    # loopback listeners. Console and process-wide OS fixtures stay serial.
    threads = 3 if args == ['--lib'] and slug in ('reload', 'upgrade') else 1
    command = ['cargo', 'test', '--offline', '--locked', '--target-dir', str(build),
               '-p', name, *args, prefix, '--', '--show-output', f'--test-threads={threads}']
    env = dict(os.environ, CARGO_TERM_COLOR='never', CARGO_BUILD_BUILD_DIR=str(CACHE / 'build-cache'))
    if os.name == 'nt':
        env.setdefault('AWS_LC_SYS_PREBUILT_NASM', '1')
    # Several suites may be running while Cargo compiles a newly selected
    # dependency graph. Cap concurrent rustc processes on Windows builders.
    env.setdefault('CARGO_BUILD_JOBS', '2')
    env['CARGO_PROFILE_TEST_DEBUG'] = '0'
    env.pop('FV_EXTENDED', None)
    if extended:
        env['FV_EXTENDED'] = '1'
    print(subprocess.list2cmdline(command), flush=True)
    result = subprocess.run(command, cwd=stage, env=env, stdout=subprocess.PIPE, encoding='utf-8', errors='replace')
    expected = set()
    current = None
    for line in result.stdout.splitlines():
        if match := re.fullmatch(r'test (\S+) \.\.\. (ok|FAILED)', line):
            test = match[1].split('::')[-1]
            if test in meter.attempted:
                raise ValueError(f'{slug}: duplicate test ID {test}')
            meter.attempted.add(test)
            expected.add(test)
        if match := re.fullmatch(r'---- (\S+) stdout ----', line):
            current = match[1].split('::')[-1]
        if line.startswith('FV-HIT ') and current:
            meter.hit(line[7:], current)
        else:
            print(line)
    if result.returncode:
        if assertion_failure(result.stdout, stage):
            raise AssertionError(f'{slug}: Rust assertion failed (see input above)')
        raise RuntimeError(f'{name}: cargo exited {result.returncode}')
    if not expected or expected - meter.cases.keys() or not re.search(
            rf'test result: ok\. {len(expected)} passed; 0 failed; 0 ignored;', result.stdout):
        raise ValueError(f'{target}: no tests, ignored, duplicate names or missing measurements: {expected - meter.cases.keys()}')


def run(folder, extended, meter, integration_test):
    stage = STAGES / folder.name
    targets = assemble(meter, folder, stage)
    if integration_test:
        targets = {t for t in targets if t[1:] == ('--test', integration_test)}
    if not targets:
        raise ValueError(f'{folder}: no attached property modules for this target')
    failures = []
    for target in sorted(targets):
        try:
            cargo(target, stage, extended, meter)
        except AssertionError as error:
            failures.append(f'{target}: {error}')
    if failures:
        raise AssertionError('\n'.join(failures))


if __name__ == '__main__':
    if sys.argv[1:] not in (['--check'], ['--write-manifests']):
        sys.exit('usage: property_rust.py --check | --write-manifests')
    folders = defaultdict(list)
    for path in sorted(SUITES.glob('*/*.rs')):
        if path.parent.name != 'relay-stream':
            folders[path.parent].append(path)
    manifests(folders, write=sys.argv[1] == '--write-manifests')
    if sys.argv[1] == '--check':
        sources = [path for group in folders.values() for path in group]
        subprocess.run(['rustfmt', '--edition', '2024', '--check', *sources], check=True)
