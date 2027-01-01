"""Properties of the catalog writer, revision reader and scene span parser."""

from contextlib import closing, redirect_stdout, redirect_stderr
from io import StringIO
from hashlib import sha256
from itertools import product
from pathlib import Path
import subprocess
import tempfile

from unittest.mock import patch

import design_catalog
from design_catalog import emit
from design_check import History, Scenes


def history(folder, extended, hit):
    # Only the generated object database is ever mutated; no commits or branches.
    def git(*args, data=None):
        return subprocess.run(['git', *args], cwd=folder, input=data, stdout=subprocess.PIPE, check=True).stdout.strip()

    git('init', '--quiet')
    payloads = [bytes((i * 37) % 256 for i in range(size)) for size in (0, 1, 7, 127, 256, 4096)]
    objects = [(git('hash-object', '-w', '--stdin', data=payload), payload) for payload in payloads]
    for turn in range(len(objects) if extended else 2):
        with closing(History(folder)) as reader:
            for oid, expected in objects[turn:] + objects[:turn]:
                assert reader.object(oid) == ('blob', oid, expected), oid
                assert reader.object(b'0' * len(oid))[0] == 'missing'
                assert reader.object(oid + b'\n')[0] == 'unavailable'
                assert reader.object(oid) == ('blob', oid, expected)
            worker = reader.batch
            if turn % 2:
                worker.stdin.close()
                worker.wait()
                assert reader.object(objects[0][0])[0] == 'unavailable'
                assert reader.batch is False
        assert worker.returncode is not None and worker.stdin.closed and worker.stdout.closed
        hit('414')


def publication(folder, hit):
    design = folder / 'docs/design/DESIGN.md'
    design.parent.mkdir(parents=True)
    design.write_text('|항목|값|\n|---|---|\n|상태|Accepted|\n', encoding='utf-8')
    review = folder / '.work/tmp/design-compare'
    review.mkdir(parents=True)
    entry = review / 'compare.html'
    sides = [review / side / (page + '.html') for side in ('before', 'after') for page in design_catalog.PAGES]
    # Supply the two design data sets at the input boundary, not a preordered
    # output mapping. The real main chooses order, renders pages and calls emit.
    old = dict(name='old', css='', themes=[], sections={}, status='Accepted')
    doc = dict(rules={}, source='')
    write = Path.write_text
    for broken in [*sides, None]:
        entry.write_text('stale', encoding='utf-8')
        for path in sides:
            path.unlink(missing_ok=True)
        attempted = []

        def store(path, text, **kwargs):
            attempted.append(path)
            if path == broken:
                raise OSError('injected write failure')
            if path == entry:
                assert all(p.is_file() for p in sides), attempted
            return write(path, text, **kwargs)

        with (patch.object(design_catalog, 'catalog', return_value=dict(old, name='new')),
              patch.object(design_catalog, 'accepted_catalog', return_value=('abc', old, doc)),
              patch.object(design_catalog, 'document_rules', return_value=doc),
              patch.object(Path, 'write_text', store),
              redirect_stdout(StringIO()), redirect_stderr(StringIO()) as errors):
            result = design_catalog.main(folder, compare='HEAD')
        if broken:
            assert result == 1 and attempted and attempted[-1] == broken, errors.getvalue()
            assert not entry.exists() and entry not in attempted
        else:
            assert result == 0 and attempted[-1] == entry and entry.read_text(encoding='utf-8') != 'stale'
        hit('415')


def read_only(folder, extended, hit):
    for n in range(1, 6 if extended else 3):
        paths = [folder / side / f'page-{i}.html' for side in ('before', 'after') for i in range(n)]
        entry = folder / 'index.html'
        outputs = {path: f'{i} 새 내용' for i, path in enumerate([*paths, entry])}
        emit(outputs, False, 'design-catalog')
        stamps = [p.stat().st_mtime_ns for p in outputs]
        emit(outputs, True, 'design-catalog')
        assert stamps == [p.stat().st_mtime_ns for p in outputs]
        hit('416')
        for changed, missing in product([*paths, entry], [True, False]):
            emit(outputs, False, 'design-catalog')
            if missing:
                changed.unlink()
            else:
                changed.write_text('local edits', encoding='utf-8')
            before = {p: (p.stat().st_mtime_ns, p.read_bytes()) for p in outputs if p.exists()}
            try:
                emit(outputs, True, 'design-catalog')
            except ValueError:
                assert {p: (p.stat().st_mtime_ns, p.read_bytes()) for p in outputs if p.exists()} == before
            else:
                raise AssertionError(f'failed to report {changed}')
            hit('416')
        for path in outputs:
            path.unlink(missing_ok=True)


def scenes(extended, hit):
    for tag, inner, depth in product(('section', 'div', 'aside'), ('div', 'section', 'article'), range(1, 10 if extended else 4)):
        def digest(text):
            errors = []
            parser = Scenes(Path('scene.html'), lambda *err: errors.append(err))
            frames = parser.snapshot(text)
            assert not errors, errors
            return frames[('a', 'ready', '')].digest

        core = f'<{inner}>' * depth + '중첩\n' + f'</{inner}>' * depth
        frame = f'<{tag} id="one" data-screen="a" data-state="ready">{core}끝</{tag}>'
        expected = sha256(frame.removesuffix(f'</{tag}>').encode()).digest()
        assert digest(f'<body>앞\n{frame}밖</body>') == expected
        assert digest(frame + '<i>changed</i>') == expected
        assert digest(frame.replace('끝', '수정')) != expected
        hit('417')


def run(hit, extended, reads):
    reads.update(f'scripts/{name}.py' for name in ('design_catalog', 'design_sources', 'design_compare', 'design_check', 'docs_check'))
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp).resolve()
        history(folder, extended, hit)
        reads.update(f'scripts/catalog{suffix}' for suffix in ('.html', '.css', '_compare.html'))
        publication(folder, hit)
        read_only(folder, extended, hit)
    scenes(extended, hit)
