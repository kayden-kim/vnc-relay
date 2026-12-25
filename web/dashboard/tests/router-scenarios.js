// Scenario check for the hash router: the operations list opens a session detail and returns to the list
// (dashboard.md DASH-006), and a language chosen on one screen holds on the other (DASH-025). The page mounts
// app/router.js, the same entry as app/main.js, and drives it with hash changes. One page load runs one case,
// ?case=dash-006&lang=ko|en or ?case=dash-025, against a fake management API.
// The result goes to <main id="result">. Wording comes from app/copy.js, which holds the spec §9.3 CPY table.
import { mountRouter, routeOf } from '../app/router.js';
import { COPY } from '../app/copy.js';
import { STORAGE_KEY } from '../app/language.js';
import { metricsBody, points } from './metrics-fixture.js';
import { sourcesBody } from './sources-fixture.js';

const host = document.getElementById('host');
const result = document.getElementById('result');
const failures = [];
let cspViolations = 0;
document.addEventListener('securitypolicyviolation', () => {
  cspViolations += 1;
});

const lang = new URLSearchParams(location.search).get('lang') === 'en' ? 'en' : 'ko';
const t = COPY[lang];

const AS_OF = '2026-10-22T01:02:03.000Z';
const STARTED = '2026-10-22T00:30:00.000Z';
const SESSION_ID = 'sess_1';
const LIST = 'GET /api/v1/sessions';
const DETAIL = `GET /api/v1/sessions/${SESSION_ID}`;
const DETAIL_HASH = `#/sessions/${SESSION_ID}`;

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
// Waits until `ready()` holds or `ms` passes; the caller's check then reports the outcome either way.
// Each step is one 20 ms timer, so the bound is page time. A wall-clock bound ended early when the
// system clock stepped forward during the wait; the WSL clock stepped by about 32 s.
async function waitFor(ready, ms = 5000) {
  for (let steps = Math.ceil(ms / 20); steps > 0 && !ready(); steps -= 1) await wait(20);
}
const check = (label, passed) => {
  if (!passed) failures.push(label);
};

// Fake management API. Routes are keyed "METHOD path" and receive their call number for that key.
const json = (status, body) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
const ok = (body) => json(200, body);
const fail = (status, code) => json(status, { error: { code } });

// Poll interval 60 s, so no automatic poll adds a list read during the check.
const DEFAULT_ROUTES = {
  'GET /api/v1/session': () =>
    ok({
      csrf_token: 'csrf-token-1',
      dashboard: { poll_secs: 60, query_timeout_secs: 5, terminate_timeout_secs: 10 },
    }),
  'GET /api/v1/summary': () =>
    ok({
      as_of: AS_OF,
      server: { state: 'ready', uptime_ms: 90061000 },
      counts: { waiting: 0, active: 1, handshaking: 0, target_connecting: null },
      usage: {
        relay_connections: { current: 1, limit: 100 },
        admin_connections: { current: 1, limit: 20 },
      },
    }),
  'GET /api/v1/waiting': () => ok({ as_of: AS_OF, items: [] }),
  [LIST]: () =>
    ok({
      as_of: AS_OF,
      items: [
        {
          session_id: SESSION_ID,
          state: 'active',
          mode: 'mode1',
          viewer_transport: 'wss',
          target_transport: 'tcp',
          viewer_forwarded_ip: null,
          target_forwarded_ip: null,
          started_at: STARTED,
          bytes_viewer_to_target: 1536,
          bytes_target_to_viewer: 1048575,
          viewer_address: { ip: '192.0.2.10', port: 51000 },
          target_address: { ip: '198.51.100.5', port: 5900 },
        },
      ],
    }),
  'GET /api/v1/closed-sessions': () => ok({ as_of: AS_OF, max_entries: 100, items: [] }),
  [DETAIL]: () =>
    ok({
      as_of: AS_OF,
      session: {
        session_id: SESSION_ID,
        state: 'active',
        mode: 'mode1',
        viewer_transport: 'wss',
        target_transport: 'tcp',
        viewer_forwarded_ip: null,
        target_forwarded_ip: null,
        started_at: STARTED,
        bytes_viewer_to_target: 1536,
        bytes_target_to_viewer: 1048575,
        viewer_address: { ip: '192.0.2.10', port: 51000 },
        target_address: { ip: '198.51.100.5', port: 5900 },
      },
    }),
};

function fakeApi(overrides = {}) {
  const calls = [];
  const counts = new Map();
  const routes = { ...DEFAULT_ROUTES, ...overrides };
  const request = (path, init = {}) => {
    const key = `${init.method ?? 'GET'} ${path}`;
    const n = (counts.get(key) ?? 0) + 1;
    counts.set(key, n);
    calls.push({ key, text: `${path} ${JSON.stringify(init)}` });
    const route = routes[key];
    return Promise.resolve().then(() => (route ? route(n, init) : fail(404, 'not_found')));
  };
  return { request, calls, count: (key) => counts.get(key) ?? 0 };
}

// Browser storage stand-in that keeps the saved language in `items`.
function storageOf(items) {
  return {
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => items.set(key, String(value)),
  };
}

// A language value in a request: a ko or en tag, or a lang or locale key.
const LANGUAGE_VALUE = /(^|[^a-z])(ko|en)(-[a-z]{2})?([^a-z]|$)|lang|locale/i;

const linkNamed = (root, text) =>
  [...root.querySelectorAll('a')].find((link) => link.textContent.trim() === text) ?? null;
const detailLinkOf = (root) => linkNamed(root, t.details);
const backOf = (root) => linkNamed(root, t.back);
const titleOf = (root) => root.querySelector('.page-title')?.textContent.trim() ?? null;
const terminateOf = (root) => root.querySelector('#session-terminate');
const enabled = (root) => terminateOf(root) !== null && !terminateOf(root).disabled;

function checkLayout(label) {
  const page = document.documentElement;
  check(`${label}: no horizontal scroll`, page.scrollWidth <= page.clientWidth);
  const links = [...host.querySelectorAll('.navbar-nav .navbar-item')];
  const route = routeOf(location.hash).name;
  const currentIndex = { metrics: 1, sources: 2, logs: 3, settings: 4 }[route] ?? 0;
  const copy = COPY[document.documentElement.lang];
  check(`${label}: five navigation destinations are available`, links.length === 5
    && links[0].textContent === copy.navOperations && links[1].textContent === copy.metrics
    && links[2].textContent === copy.sources && links[3].textContent === copy.logs
    && links[4].textContent === copy.settings
    && links[0].getAttribute('href') === '/' && links[1].getAttribute('href') === '/#/metrics'
    && links[2].getAttribute('href') === '/#/sources' && links[3].getAttribute('href') === '/#/logs'
    && links[4].getAttribute('href') === '/#/settings');
  check(`${label}: current screen navigation is active`,
    links[currentIndex]?.getAttribute('aria-current') === 'page'
    && links.every((link, index) => index === currentIndex || !link.hasAttribute('aria-current')));
  if (window.innerWidth < 1024) {
    const nav = host.querySelector('.navbar-nav');
    const tools = host.querySelector('.navbar-tools');
    check(`${label}: mobile navigation is visible below the tools`, links.every((link) => link.getBoundingClientRect().height > 0)
      && nav.getBoundingClientRect().top >= tools.getBoundingClientRect().bottom);
  }
}

// DASH-006: a list row opens the selected active session through the router, and the back link returns to the list.
async function caseDash006() {
  check('DASH-006: settings view has a protected route', routeOf('#/settings').name === 'settings'
    && routeOf('#/settings').edit === false);
  check('DASH-006: settings edit has a protected route', routeOf('#/settings/edit').name === 'settings'
    && routeOf('#/settings/edit').edit === true);
  let waiting = 5;
  let revision = `sha256:${'0'.repeat(64)}`;
  const configRead = () => ok({
    as_of: AS_OF, revision, edit_enabled: true,
    file: { state: 'in_effect', config_keys: [], diagnostics: [] }, last_reload: null,
    items: [
      { key: 'limits.relay_connections', value: 100, reload: 'dynamic', editable: true, min: 1, max: 65535 },
      { key: 'limits.waiting', value: waiting, reload: 'dynamic', editable: true, min: 1, max: 65535 },
    ],
  });
  const api = fakeApi({
    'GET /api/v1/config': configRead,
    'PATCH /api/v1/config': (_, init) => {
      const body = JSON.parse(init.body);
      check('settings router save: only the changed key is sent', JSON.stringify(body.changes) === '{"limits.waiting":7}');
      check('settings router save: current revision is sent', body.revision === revision);
      waiting = body.changes['limits.waiting'];
      revision = `sha256:${'1'.repeat(64)}`;
      return ok({ as_of: AS_OF, result: 'applied', revision, applied: ['limits.waiting'] });
    },
  });
  const navigations = [];
  const router = mountRouter(host, {
    request: api.request,
    storage: { getItem: () => null, setItem() {} },
    preferredLanguages: [lang === 'en' ? 'en-US' : 'ko-KR'],
    navigate: (url) => navigations.push(url),
  });

  await waitFor(() => detailLinkOf(host) !== null);
  const link = detailLinkOf(host);
  check('DASH-006: list row links to the selected session', link?.getAttribute('href') === `/${DETAIL_HASH}`);

  // A click would leave this page, because the link is root-relative and this page lives under /tests/.
  // The hash that the link names is applied instead. That hash change is what the router handles.
  location.hash = DETAIL_HASH;
  await waitFor(() => enabled(host));
  check(
    'DASH-006: detail title shows the selected session id',
    titleOf(host) === t.sessionTitle.replace('{session_id}', SESSION_ID),
  );
  check('DASH-006: terminate action enabled for an active session', enabled(host));
  check('DASH-006: list screen removed on detail', detailLinkOf(host) === null);
  check('DASH-006: one detail read', api.count(DETAIL) === 1);
  check('DASH-006: list not queried again for the detail', api.count(LIST) === 1);
  check('DASH-006: back link goes to the list', backOf(host)?.getAttribute('href') === '/');
  checkLayout('DASH-006 detail navigation');

  location.hash = '';
  await waitFor(() => detailLinkOf(host) !== null);
  check('DASH-006: back shows the list again', detailLinkOf(host) !== null);
  check('DASH-006: detail removed on back', terminateOf(host) === null);
  check('DASH-006: list queried again on return', api.count(LIST) === 2);
  check('DASH-006: router stayed on this page', navigations.length === 0);

  // The test document is under /tests/. Adapt the root-relative link destination to
  // its hash while still exercising the actual visible navigation link's click.
  function clickNav(index) {
    const link = host.querySelectorAll('.navbar-nav .navbar-item')[index];
    link.addEventListener('click', (event) => {
      event.preventDefault();
      location.hash = new URL(link.href).hash;
    }, { once: true });
    link.click();
  }
  const input = () => host.querySelector('input[data-config-key="limits.waiting"]');
  const readyView = () => host.querySelector('#settings-edit')?.disabled === false;
  const readyEdit = () => input() !== null && !host.querySelector('#settings-review')?.disabled;
  const changeWaiting = (value) => {
    input().value = value;
    input().dispatchEvent(new Event('input', { bubbles: true }));
  };
  clickNav(4);
  await waitFor(readyView);
  check('settings router: navigation opens settings view', titleOf(host) === t.settingsTitle);
  checkLayout('settings router view navigation');
  host.querySelector('#settings-edit').click();
  await waitFor(readyEdit);
  check('settings router: edit action opens edit route', location.hash === '#/settings/edit'
    && titleOf(host) === t.settingsEditTitle);
  changeWaiting('9');
  clickNav(4);
  await waitFor(readyView);
  check('settings router: settings navigation discards draft without PATCH', api.count('PATCH /api/v1/config') === 0);
  host.querySelector('#settings-edit').click();
  await waitFor(readyEdit);
  check('settings router: revisiting edit reloads original value', input()?.value === '5');
  changeWaiting('7');
  host.querySelector('#settings-review').click();
  await waitFor(() => host.querySelector('.dialog[open]') !== null);
  host.querySelector('.dialog-actions button:last-child').click();
  await waitFor(readyView);
  const appliedMessage = t.settingsApplied.replace('{n}', '1');
  check('settings router: save returns to view with applied count', location.hash === '#/settings'
    && host.textContent.includes(appliedMessage) && api.count('PATCH /api/v1/config') === 1);
  const readsAfterSave = api.count('GET /api/v1/config');
  clickNav(0);
  await waitFor(() => detailLinkOf(host) !== null);
  clickNav(4);
  await waitFor(readyView);
  check('settings router: applied notice is consumed once', !host.textContent.includes(appliedMessage));
  check('settings router: revisiting view performs a fresh read', api.count('GET /api/v1/config') === readsAfterSave + 1);
  location.hash = '#/settings/edit';
  await waitFor(readyEdit);
  check('settings router: direct edit hash mounts saved values', input()?.value === '7');
  changeWaiting('8');
  clickNav(0);
  await waitFor(() => detailLinkOf(host) !== null);
  check('settings router: operations navigation discards edit without another PATCH',
    api.count('PATCH /api/v1/config') === 1 && titleOf(host) === t.operations);
  check('settings router: internal routes never leave the dashboard', navigations.length === 0);
  checkLayout('DASH-006');
  router.dispose();
  location.hash = '';
  await malformedDetailHashes();
  await signOutKeepsTheRoute();
}

function mountPlainRouter(api, navigations) {
  return mountRouter(host, {
    request: api.request,
    storage: { getItem: () => null, setItem() {} },
    preferredLanguages: [lang === 'en' ? 'en-US' : 'ko-KR'],
    navigate: (url) => navigations.push(url),
  });
}

// An empty id or one with a slash is an invalid session id, not another screen.
async function malformedDetailHashes() {
  for (const hash of ['#/sessions/', '#/sessions/a/b']) {
    location.hash = hash;
    const api = fakeApi();
    const router = mountPlainRouter(api, []);
    await wait(60);
    check(`router ${hash}: invalid id notice`, host.textContent.includes(t.invalidSessionId));
    check(`router ${hash}: no API request`, api.calls.length === 0);
    router.dispose();
    location.hash = '';
    await wait(20);
  }
}

// While the sign-out exchange runs, no link or hash change mounts another screen.
async function signOutKeepsTheRoute() {
  let answer;
  const api = fakeApi({ 'DELETE /api/v1/session': () => new Promise((done) => { answer = done; }) });
  const navigations = [];
  const router = mountPlainRouter(api, navigations);
  await waitFor(() => detailLinkOf(host) !== null);
  host.querySelector('#operations-logout').click();
  await waitFor(() => api.count('DELETE /api/v1/session') === 1);
  const before = api.calls.length;
  let held = false;
  const record = (event) => { held = event.defaultPrevented; event.preventDefault(); };
  document.addEventListener('click', record, { once: true });
  host.querySelectorAll('.navbar-nav .navbar-item')[0].click();
  check('router sign-out: a link that loads a new document is held', held);
  location.hash = '#/metrics';
  await wait(100);
  check('router sign-out: a hash change mounts no screen', api.calls.length === before && host.querySelector('.metrics-main') === null);
  answer(fail(500, 'internal'));
  await waitFor(() => navigations.length > 0);
  check('router sign-out: the exchange chooses the notice', JSON.stringify(navigations) === '["/login/?notice=logout-unconfirmed"]');
  router.dispose();
  location.hash = '';
}

// DASH-025: a language chosen on the list holds on the detail screen and after going back. No request carries it.
async function caseDash025() {
  const items = new Map();
  const api = fakeApi();
  const navigations = [];
  mountRouter(host, {
    request: api.request,
    storage: storageOf(items),
    preferredLanguages: ['ko-KR'],
    navigate: (url) => navigations.push(url),
  });

  await waitFor(() => linkNamed(host, COPY.ko.details) !== null);
  check('DASH-025 start: browser preference gives Korean', document.documentElement.lang === 'ko');
  const listLanguage = host.querySelector('#operations-language');
  listLanguage.value = 'en';
  listLanguage.dispatchEvent(new Event('change'));
  await waitFor(() => document.documentElement.lang === 'en');
  check('DASH-025 list: copy changes to English', titleOf(host) === COPY.en.operations);
  check('DASH-025 list: choice saved', items.get(STORAGE_KEY) === 'en');

  // The row link is root-relative, so the hash change stands in for the click, as in DASH-006.
  location.hash = DETAIL_HASH;
  await waitFor(() => enabled(host));
  check('DASH-025 detail: language kept', document.documentElement.lang === 'en');
  check(
    'DASH-025 detail: title in English',
    titleOf(host) === COPY.en.sessionTitle.replace('{session_id}', SESSION_ID),
  );
  check(
    'DASH-025 detail: language select shows English',
    host.querySelector('#session-language')?.value === 'en',
  );

  location.hash = '';
  await waitFor(() => linkNamed(host, COPY.en.details) !== null);
  check('DASH-025 back: language kept on the list', document.documentElement.lang === 'en');
  check('DASH-025 back: copy in English', titleOf(host) === COPY.en.operations);
  check(
    'DASH-025 back: language select shows English',
    host.querySelector('#operations-language')?.value === 'en',
  );

  check(
    'DASH-025: no request carries a language value',
    api.calls.every((call) => !LANGUAGE_VALUE.test(call.text)),
  );
  check('DASH-025: router stayed on this page', navigations.length === 0);
  checkLayout('DASH-025');
}
async function caseDash028() {
  const api = fakeApi({
    'GET /api/v1/metrics': () => ok(metricsBody()),
    'GET /api/v1/sources?window=1h': () => ok(sourcesBody()),
    'GET /api/v1/logs': () =>
      ok({
        as_of: AS_OF,
        max_entries: 1000,
        oldest_seq: 1,
        latest_seq: 1,
        has_more: false,
        items: [{ seq: 1, entry: { ts: AS_OF, level: 'info', event: 'server_ready' } }],
      }),
  });
  location.hash = '';
  const router = mountRouter(host, { request: api.request, storage: { getItem: () => lang, setItem() {} } });
  await waitFor(() => linkNamed(host, t.details) !== null);

  const navItems = [...host.querySelectorAll('.navbar-nav .navbar-item')];
  check('DASH-028: five nav items present', navItems.length === 5);
  check('DASH-028: nav order is operations, metrics, sources, logs, settings',
    navItems[0]?.textContent.includes(t.navOperations) &&
    navItems[1]?.textContent.includes(t.metrics) &&
    navItems[2]?.textContent.includes(t.sources) &&
    navItems[3]?.textContent.includes(t.logs) &&
    navItems[4]?.textContent.includes(t.settings));
  check('DASH-028: operations item is current on root', navItems[0]?.getAttribute('aria-current') === 'page');

  location.hash = '#/metrics';
  await waitFor(() => host.querySelector('h1.page-title')?.textContent === t.metrics);
  const metricsNavItems = [...host.querySelectorAll('.navbar-nav .navbar-item')];
  check('DASH-028: metrics item is current on #/metrics', metricsNavItems[1]?.getAttribute('aria-current') === 'page');
  checkLayout('DASH-028 metrics');

  location.hash = '#/sources';
  await waitFor(() => host.querySelector('h1.page-title')?.textContent === t.sources);
  const sourcesNavItems = [...host.querySelectorAll('.navbar-nav .navbar-item')];
  check('DASH-028: sources item is current on #/sources', sourcesNavItems[2]?.getAttribute('aria-current') === 'page');
  checkLayout('DASH-028 sources');

  // Navigate to logs
  location.hash = '#/logs';
  await waitFor(() => host.querySelector('h1.page-title')?.textContent === t.logs);
  const logsNavItems = [...host.querySelectorAll('.navbar-nav .navbar-item')];
  check('DASH-028: logs item is current on #/logs', logsNavItems[3]?.getAttribute('aria-current') === 'page');

  checkLayout('DASH-028');
  router.dispose();
}

// DASH-068 (router part): the metrics item opens SCR-007 with a first request that has no history_after and no
// X-Relay-Poll. Leaving stops the automatic polls, a late response does not touch the next screen, and coming back
// reads the whole trend again.
async function caseDash068() {
  const metricsCalls = [];
  const lateGate = { resolve: () => {} };
  const late = new Promise((resolve) => { lateGate.resolve = resolve; });
  const api = fakeApi({
    'GET /api/v1/session': () => ok({
      csrf_token: 'csrf-token-1',
      dashboard: { poll_secs: 1, query_timeout_secs: 5, terminate_timeout_secs: 10 },
    }),
  });
  const request = (path, init = {}) => {
    if (!path.startsWith('/api/v1/metrics')) return api.request(path, init);
    metricsCalls.push({ path, poll: init.headers?.['X-Relay-Poll'] ?? null });
    if (metricsCalls.length === 2) return late;
    return Promise.resolve(ok(metricsBody({ points: points(5, 7) })));
  };
  location.hash = '';
  const navigations = [];
  const router = mountRouter(host, {
    request,
    storage: { getItem: () => lang, setItem() {} },
    navigate: (url) => navigations.push(url),
  });
  await waitFor(() => titleOf(host) === t.operations);
  const link = [...host.querySelectorAll('.navbar-nav .navbar-item')][1];
  check('DASH-068: the metrics item names the metrics route', link?.getAttribute('href') === '/#/metrics');
  location.hash = new URL(link?.href ?? location.href).hash;
  await waitFor(() => metricsCalls.length >= 1 && host.querySelector('[data-kpi]') !== null);
  check('DASH-068: metrics screen opens', titleOf(host) === t.metrics);
  check('DASH-068: metrics item is the current item',
    [...host.querySelectorAll('.navbar-nav .navbar-item')][1]?.getAttribute('aria-current') === 'page');
  check('DASH-068: first request has no history_after and no X-Relay-Poll',
    metricsCalls[0]?.path === '/api/v1/metrics' && metricsCalls[0].poll === null);

  await waitFor(() => metricsCalls.length === 2, 3000);
  check('DASH-068: automatic poll carries X-Relay-Poll and the largest seq',
    metricsCalls[1]?.poll === '1' && metricsCalls[1].path === '/api/v1/metrics?history_after=7');
  location.hash = '#/logs';
  await waitFor(() => titleOf(host) === t.logs);
  lateGate.resolve(ok(metricsBody({ points: points(5, 9) })));
  await wait(300);
  check('DASH-068: a late response does not draw metrics on the next screen',
    titleOf(host) === t.logs && host.querySelector('.metrics-main') === null && host.querySelector('[data-kpi]') === null);
  await wait(1600);
  check('DASH-068: leaving stops the automatic polls', metricsCalls.length === 2);

  location.hash = '#/metrics';
  await waitFor(() => metricsCalls.length === 3, 3000);
  check('DASH-068: coming back reads the trend from the start',
    metricsCalls[2]?.path === '/api/v1/metrics' && metricsCalls[2].poll === null);
  check('DASH-068: router stayed on this page', navigations.length === 0);
  router.dispose();
  location.hash = '';
}

// DASH-082 (router part): the sources item opens SCR-008 with a first request for the last hour and no X-Relay-Poll.
// Leaving stops the automatic polls, a late response does not touch the next screen, and coming back starts again
// from the last hour even after the last 24 hours was chosen.
async function caseDash082() {
  const sourceCalls = [];
  const lateGate = { resolve: () => {} };
  const late = new Promise((resolve) => { lateGate.resolve = resolve; });
  const api = fakeApi({
    'GET /api/v1/session': () => ok({
      csrf_token: 'csrf-token-1',
      dashboard: { poll_secs: 1, query_timeout_secs: 5, terminate_timeout_secs: 10 },
    }),
  });
  const request = (path, init = {}) => {
    if (!path.startsWith('/api/v1/sources')) return api.request(path, init);
    const window = new URL(path, location.origin).searchParams.get('window');
    sourceCalls.push({ path, poll: init.headers?.['X-Relay-Poll'] ?? null });
    if (sourceCalls.length === 3) return late;
    return Promise.resolve(ok(sourcesBody({ window })));
  };
  location.hash = '';
  const navigations = [];
  const router = mountRouter(host, {
    request,
    storage: { getItem: () => lang, setItem() {} },
    navigate: (url) => navigations.push(url),
  });
  await waitFor(() => titleOf(host) === t.operations);
  const link = [...host.querySelectorAll('.navbar-nav .navbar-item')][2];
  check('DASH-082: the sources item names the sources route', link?.getAttribute('href') === '/#/sources'
    && link.textContent === t.sources);
  location.hash = new URL(link?.href ?? location.href).hash;
  await waitFor(() => sourceCalls.length >= 1 && host.querySelector('[data-kpi] .metric') !== null);
  check('DASH-082: sources screen opens', titleOf(host) === t.sources);
  check('DASH-082: sources item is the current item',
    [...host.querySelectorAll('.navbar-nav .navbar-item')][2]?.getAttribute('aria-current') === 'page');
  check('DASH-082: first request asks for the last hour without X-Relay-Poll',
    sourceCalls[0]?.path === '/api/v1/sources?window=1h' && sourceCalls[0].poll === null);
  checkLayout('DASH-082 sources');

  const select = host.querySelector('#sources-period');
  select.value = '24h';
  select.dispatchEvent(new Event('change'));
  await waitFor(() => sourceCalls.length === 2 && host.querySelector('#sources-refresh')?.disabled === false);
  check('DASH-082: the chosen period is asked for', sourceCalls[1]?.path === '/api/v1/sources?window=24h');
  await waitFor(() => sourceCalls.length === 3, 3000);
  check('DASH-082: automatic poll carries X-Relay-Poll and the chosen window',
    sourceCalls[2]?.poll === '1' && sourceCalls[2].path === '/api/v1/sources?window=24h');
  location.hash = '#/logs';
  await waitFor(() => titleOf(host) === t.logs);
  lateGate.resolve(ok(sourcesBody({ window: '24h' })));
  await wait(300);
  check('DASH-082: a late response does not draw sources on the next screen',
    titleOf(host) === t.logs && host.querySelector('.sources-main') === null && host.querySelector('[data-kpi]') === null);
  await wait(1600);
  check('DASH-082: leaving stops the automatic polls', sourceCalls.length === 3);

  location.hash = '#/sources';
  await waitFor(() => sourceCalls.length === 4, 3000);
  check('DASH-082: coming back starts again from the last hour',
    sourceCalls[3]?.path === '/api/v1/sources?window=1h' && sourceCalls[3].poll === null
    && host.querySelector('#sources-period')?.value === '1h');
  check('DASH-082: router stayed on this page', navigations.length === 0);
  router.dispose();
  location.hash = '';
}

// DASH-066: the log link of a closed row opens SCR-006 with that session's filter. The hash change stands in for
// activating the link, as in DASH-006, because the root-relative link would leave this page.
async function caseDash066() {
  const closedId = 'sess_closed_1';
  const api = fakeApi({
    'GET /api/v1/closed-sessions': () => ok({
      as_of: AS_OF,
      max_entries: 100,
      items: [{
        session_id: closedId, mode: 'mode2', viewer_transport: 'ws', target_transport: 'tcp',
        started_at: STARTED, ended_at: AS_OF, duration_ms: 1923000,
        bytes_viewer_to_target: 0, bytes_target_to_viewer: 0,
        viewer_address: { ip: '192.0.2.10', port: 51000 }, target_address: { ip: '198.51.100.5', port: 5900 },
        viewer_forwarded_ip: null, target_forwarded_ip: null, close_cause: 'peer_eof',
      }],
    }),
  });
  // Log reads carry a query string, so they are answered here and their paths are kept.
  const logPaths = [];
  const request = (path, init) => {
    if (!path.startsWith('/api/v1/logs?')) return api.request(path, init);
    logPaths.push(path);
    return Promise.resolve(ok({
      as_of: AS_OF, max_entries: 1000, oldest_seq: 1, latest_seq: 1, has_more: false,
      items: [{ seq: 1, entry: { ts: AS_OF, level: 'info', event: 'session_started', session_id: closedId } }],
    }));
  };
  location.hash = '';
  const navigations = [];
  const router = mountRouter(host, {
    request,
    storage: { getItem: () => lang, setItem() {} },
    navigate: (url) => navigations.push(url),
  });
  await waitFor(() => linkNamed(host, t.viewLogs) !== null);
  const link = linkNamed(host, t.viewLogs);
  check('DASH-066: closed row log link names the session filter', link?.getAttribute('href') === `/#/logs?session_id=${closedId}`);
  link?.focus();
  check('DASH-066: log link takes keyboard focus', !!link && document.activeElement === link);
  location.hash = new URL(link?.href ?? location.href).hash;
  await waitFor(() => titleOf(host) === t.logs && logPaths.length > 0 && host.querySelector('.chip') !== null);
  check('DASH-066: SCR-006 opens', titleOf(host) === t.logs);
  check('DASH-066: log reads carry the session filter', logPaths.length > 0
    && logPaths.every((path) => new URLSearchParams(path.split('?')[1]).get('session_id') === closedId));
  check('DASH-066: session filter chip names the session', host.querySelector('.chip')?.textContent.includes(closedId) === true);
  check('DASH-066: router stayed on this page', navigations.length === 0);
  checkLayout('DASH-066');
  router.dispose();
  location.hash = '';
}

const CASES = {
  'dash-006': caseDash006,
  'dash-025': caseDash025,
  'dash-028': caseDash028,
  'dash-066': caseDash066,
  'dash-068': caseDash068,
  'dash-082': caseDash082,
};

const caseName = new URLSearchParams(location.search).get('case');
const run = CASES[caseName];
if (!run) {
  failures.push(`unknown case: ${caseName}`);
} else {
  try {
    await run();
  } catch (error) {
    failures.push(`${caseName} threw: ${error?.message ?? error}`);
  }
}
check('no CSP violations', cspViolations === 0);
result.dataset.result = failures.length === 0 ? 'pass' : 'fail';
result.dataset.failures = failures.join('\n');
result.dataset.cspViolations = String(cspViolations);
