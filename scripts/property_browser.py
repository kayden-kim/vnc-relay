"""Exercise actual modules in a disposable, loopback-only dashboard test page."""

from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import tempfile
import threading
import time
from urllib.parse import unquote, urlsplit
from websockets.exceptions import WebSocketException
from websockets.sync.client import connect


PAGE = '''<!doctype html><meta charset="utf-8"><main id="host"></main>
<script type="module">
const report = fetch.bind(window);
const hits = [];
const hit = keys => hits.push(keys);
const assert = (pass, label) => { if (!pass) throw new DOMException(label, 'AssertionError'); };
const failures = [];
window.addEventListener('error', e => failures.push(e.error?.stack ?? e.message));
window.addEventListener('unhandledrejection', e => failures.push(e.reason?.stack ?? String(e.reason)));
let failure;
try {
  const {run} = await import('./SUITE/suite.js');
  await run({hit, assert, extended: EXTENDED});
  if (failures.length) throw new Error(failures.join('\\n'));
} catch (error) {
  failure = {kind: error.name, detail: String(error) + '\\n' + (error.stack ?? '')};
}
await report('/REPORT', {method: 'POST', body: JSON.stringify({hits, failure})});
</script>'''
TYPES = {'.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.html': 'text/html',
         '.svg': 'image/svg+xml', '.json': 'application/json', '.png': 'image/png', '.woff2': 'font/woff2'}


def browser():
    candidates = [os.environ.get('DASHBOARD_BROWSER'), 'google-chrome', 'chromium', 'chrome', 'msedge']
    for env in ('ProgramFiles', 'ProgramFiles(x86)', 'LOCALAPPDATA'):
        if home := os.environ.get(env):
            candidates += [str(Path(home) / path) for path in ('Google/Chrome/Application/chrome.exe',
                                                                'Microsoft/Edge/Application/msedge.exe')]
    for name in candidates:
        if name and (path := shutil.which(name)):
            return path
    raise ValueError('set DASHBOARD_BROWSER to a Chromium executable')


@contextmanager
def test_profile():
    # An OS profile is not part of the evidence. Windows can briefly keep a
    # LevelDB handle open even after the headless parent has exited.
    scratch = Path('.work/tmp/property-browsers')
    scratch.mkdir(parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(dir=scratch)).resolve()
    try:
        yield folder
    finally:
        deadline = time.monotonic() + 30
        while True:
            try:
                shutil.rmtree(folder)
                break
            except PermissionError as error:
                if getattr(error, 'winerror', None) not in (5, 32) or time.monotonic() >= deadline:
                    raise
                time.sleep(0.1)


def close_browser(profile, child):
    if child.poll() is not None:
        return
    # Closing a tab doesn't stop the browser or its profile writers.
    port_file = profile / 'DevToolsActivePort'
    if port_file.is_file():
        try:
            port, path = port_file.read_text().splitlines()
            with connect(f'ws://127.0.0.1:{int(port)}{path}', proxy=None,
                         open_timeout=5, close_timeout=3) as chrome:
                chrome.send('{"id":1,"method":"Browser.close"}')
            child.wait(15)
            return
        except (OSError, WebSocketException, subprocess.TimeoutExpired):
            if child.poll() is not None:
                return
    if os.name == 'nt':
        subprocess.run(['taskkill', '/T', '/F', '/PID', str(child.pid)], capture_output=True)
    else:
        child.terminate()
    try:
        child.wait(5)
    except subprocess.TimeoutExpired:
        child.kill()


def build_help(meter):
    # Use the same mdBook version check, theme, fonts and bilingual pages as
    # the site shipped by xtask, but never replace the developer's preview.
    target = Path.cwd() / 'target/properties/build'
    env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_NET_OFFLINE='true')
    if os.name == 'nt':
        env.setdefault('AWS_LC_SYS_PREBUILT_NASM', '1')
    result = subprocess.run(['cargo', 'run', '--locked', '--offline', '--package', 'xtask', '--', 'help-site'], env=env)
    if result.returncode:
        raise RuntimeError('cargo xtask help-site failed')
    files = ['.cargo/config.toml', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'docs/help',
             'docs/design/DESIGN.md', 'web/help', 'web/dashboard/fonts', 'xtask', 'crates/*/Cargo.toml']
    tracked = subprocess.check_output(['git', 'ls-files', '--cached', '--others', '--exclude-standard', '-z', '--', *files])
    meter.reads.update(name for name in tracked.decode().split('\0') if name)
    return target / 'help-site'


def run(folder, extended, meter):
    token = secrets.token_hex(16)
    page = PAGE.replace('SUITE', folder.name).replace('EXTENDED', json.dumps(extended)).replace('REPORT', token)
    done = threading.Event()
    response = {}
    root = Path.cwd()
    books = build_help(meter) if folder.name == 'help' else None

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def send(self, content, content_type):
            self.send_response(200)
            self.send_header('Content-Type', content_type + '; charset=utf-8')
            self.send_header('Content-Length', str(len(content)))
            # A profile belongs to one run. Bilingual chapter switches can reuse
            # that build's identical theme scripts, styles and fonts.
            self.send_header('Cache-Control', 'no-store' if content_type == 'text/html' else 'private, max-age=3600')
            self.end_headers()
            try:
                self.wfile.write(content)
            except (BrokenPipeError, ConnectionAbortedError, ConnectionResetError):
                # Navigating away from an iframe cancels its outstanding requests.
                return

        def do_GET(self):
            path = unquote(urlsplit(self.path).path)
            if path == '/tests/properties/runner.html':
                return self.send(page.encode(), 'text/html')
            if books and path.startswith('/books/'):
                file = (books / path.removeprefix('/books/')).resolve()
                if file.is_dir():
                    file = file / 'index.html'
                if file.is_relative_to(books) and file.is_file() and file.suffix in TYPES:
                    return self.send(file.read_bytes(), TYPES[file.suffix])
                return self.send_error(404)
            file = (root / path.lstrip('/')).resolve()
            if not (file.is_relative_to(root / 'web') or file.is_relative_to(root / folder)
                    or file == root / 'scripts/catalog_compare.html') or file.suffix not in TYPES or not file.is_file():
                return self.send_error(404)
            meter.reads.add(file.relative_to(root).as_posix())
            self.send(file.read_bytes(), TYPES[file.suffix])

        def do_POST(self):
            if self.path != '/' + token or self.headers.get('Origin') != origin:
                return self.send_error(404)
            count = int(self.headers.get('Content-Length', '0'))
            if not 0 < count < 16_000_000:
                return self.send_error(400)
            response.update(json.loads(self.rfile.read(count)))
            self.send(b'ok', 'text/plain')
            done.set()

    class AssetServer(ThreadingHTTPServer):
        # ES modules and iframe assets arrive in bursts on a new connection.
        request_queue_size = 64

    with test_profile() as profile, AssetServer(('127.0.0.1', 0), Handler) as server:
        origin = f'http://127.0.0.1:{server.server_port}'
        command = [browser(), '--headless', '--remote-debugging-port=0', '--no-first-run', '--disable-sync', '--no-proxy-server',
                   '--disable-default-apps', '--disable-extensions', '--disable-background-networking',
                   '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1', '--window-size=1440,960',
                   '--user-data-dir=' + str(Path(profile).resolve()), origin + '/tests/properties/runner.html']
        web = threading.Thread(target=server.serve_forever, args=(0.05,), daemon=True)
        web.start()
        try:
            # Renderer and crash reporter scratch files can outlive chrome.exe.
            # Keep them with the profile, outside the evidence collector's tempdir.
            scratch = str(profile / 'tmp')
            os.mkdir(scratch)
            env = dict(os.environ, TMP=scratch, TEMP=scratch, TMPDIR=scratch)
            with subprocess.Popen(command, env=env, stderr=subprocess.DEVNULL, stdout=subprocess.DEVNULL) as child:
                try:
                    limit = 900 if books else 180
                    if not done.wait(limit):
                        raise RuntimeError(f'no browser result for {folder.name} in {limit}s')
                finally:
                    close_browser(profile, child)
        finally:
            server.shutdown()
            web.join()
    for keys in response['hits']:
        meter.hit(keys, folder.name)
    if error := response.get('failure'):
        kind = AssertionError if error['kind'] == 'AssertionError' else RuntimeError
        raise kind(error['detail'])
