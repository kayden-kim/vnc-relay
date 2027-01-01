"""Run a VNC Relay generated suite. Each hit follows one oracle, not one generated value."""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import sys
import traceback


SUITES = Path('tests/properties')


class Meter:
    def __init__(self):
        self.cases = Counter()
        self.attempted = set()
        self.hits = {}
        self.reads = {Path(__file__).resolve().relative_to(Path.cwd()).as_posix()}

    def hit(self, classes, test):
        keys = classes.split()
        if not keys or len(set(keys)) != len(keys) or any(not re.fullmatch(r'\d{3}(/B\d+)?', k) for k in keys):
            raise ValueError(f'{test}: invalid rule or boundary {classes!r}')
        self.cases[test] += 1
        self.hits.setdefault(test, Counter()).update('FV-' + key for key in keys)

    def workload(self):
        total = Counter()
        for hits in self.hits.values():
            total.update(hits)
        return dict(cases=sum(self.cases.values()), test_cases=self.cases, class_hits=total, test_class_hits=self.hits)


def execute(folder, extended, meter, integration_test):
    if (folder / 'suite.js').is_file():
        from property_browser import run
        meter.attempted.add(folder.name)
        meter.reads.add('scripts/property_browser.py')
        run(folder, extended, meter)
    elif (folder / 'suite.py').is_file():
        import runpy
        source = folder / 'suite.py'
        if not __debug__:
            raise RuntimeError('assertions are disabled')
        meter.attempted.add(folder.name)
        meter.reads.add(source.as_posix())
        runpy.run_path(str(source))['run'](lambda keys: meter.hit(keys, folder.name), extended, meter.reads)
    else:
        from property_rust import run
        meter.reads.add('scripts/property_rust.py')
        run(folder, extended, meter, integration_test)


def write(variable, data):
    Path(os.environ[variable]).write_text(json.dumps(data, ensure_ascii=False), encoding='utf-8')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('suite')
    parser.add_argument('--extended', action='store_true')
    parser.add_argument('--test', help='run a single Rust integration target (diagnostics only)')
    args = parser.parse_args()
    folder = SUITES / args.suite
    if not re.fullmatch('[a-z][a-z0-9-]*', args.suite) or not folder.is_dir():
        parser.error('unknown property suite')
    if args.test and ('FORMAL_RESULT' in os.environ or not any(folder.glob('*.rs'))):
        parser.error('--test is only for a local Rust diagnostic')
    meter = Meter()
    reason = None
    try:
        execute(folder, args.extended, meter, args.test)
        if not meter.cases:
            raise ValueError('no generated case reached its oracle')
        status = 'passed'
    except (AssertionError, OSError, ValueError, RuntimeError) as error:
        traceback.print_exc()
        status = 'failed' if isinstance(error, AssertionError) else 'not_run'
        reason = str(error).strip() or type(error).__name__
    work = meter.workload()
    print(f'{folder.name}: {status}, {work["cases"]} cases, {len(work["class_hits"])} classes')
    if 'FORMAL_RESULT' in os.environ:
        count = len(meter.attempted)
        result = dict(check=os.environ['FORMAL_CHECK_ID'], status=status, collected=count,
                      executed=count if status != 'not_run' else len(meter.cases),
                      skipped=0, test_ids=sorted(meter.attempted))
        if reason:
            result.update(reason=reason, replay=' '.join(['python', *sys.argv]))
        if meter.cases:
            write('FORMAL_WORKLOAD', work)
        write('FORMAL_READS', {'files': sorted(meter.reads), 'complete': status != 'not_run'})
        write('FORMAL_RESULT', result)
    elif meter.cases:
        print(json.dumps(work, sort_keys=True))
    return {'passed': 0, 'failed': 1, 'not_run': 2}[status]


if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8', line_buffering=True)
    sys.stderr.reconfigure(encoding='utf-8')
    sys.exit(main())
