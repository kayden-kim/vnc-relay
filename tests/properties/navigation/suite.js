// Generated-input properties of sign-in, language, routing, sign-out, request aborts, dialogs, and display formats.
// The real modules run in Chrome. The management API, the clock, and browser storage are controlled fixtures.
import { mountLogin } from '../../../web/dashboard/login/login.js';
import { mountRouter } from '../../../web/dashboard/app/router.js';
import { mountOperations } from '../../../web/dashboard/app/operations.js';
import { mountSession } from '../../../web/dashboard/app/session.js';
import { mountMetrics } from '../../../web/dashboard/app/metrics.js';
import { mountSources } from '../../../web/dashboard/app/sources.js';
import { mountLogs } from '../../../web/dashboard/app/logs.js';
import { mountSettings } from '../../../web/dashboard/app/settings.js';
import { signOutUrl, isSigningOut } from '../../../web/dashboard/app/shell.js';
import {
  ApiError, deleteSession, getLogs, getQuery, getSession, patchConfig, terminateSession,
} from '../../../web/dashboard/app/api.js';
import { createDialog } from '../../../web/dashboard/app/components/dialog.js';
import { formatBytes, formatBytesValue, formatTime } from '../../../web/dashboard/app/format.js';
import { COPY } from '../../../web/dashboard/app/copy.js';
import * as metricsFixture from '../../../web/dashboard/tests/metrics-fixture.js';
import { sourcesBody, addressItems } from '../../../web/dashboard/tests/sources-fixture.js';

// Wording copied from the CPY table of docs/specs/dashboard.md §9.3.
const SPEC = {
  ko: {
    title: 'VNC Relay 로그인', account: '계정명을 입력하십시오.', password: '비밀번호를 입력하십시오.',
    failed: '로그인할 수 없습니다. 계정명과 비밀번호를 확인한 뒤 다시 시도하십시오.',
    requestFailed: '로그인 요청을 처리하지 못했습니다. 잠시 뒤 다시 시도하십시오.',
    required: '로그인이 필요합니다.',
    unconfirmed: '로그아웃이 끝났는지 확인하지 못했습니다. 이 화면의 관리 데이터는 숨겼습니다.',
    newTab: '새 탭에서 열림', unavailable: '확인 불가', limitUnknown: '상한 확인 불가', collecting: '수집 중',
    noReload: '이 프로세스의 재로드 이력이 없습니다.', applied: (n) => `설정 ${n}개를 적용했습니다.`,
  },
  en: {
    title: 'VNC Relay sign in', account: 'Enter an account name.', password: 'Enter a password.',
    failed: 'Sign-in failed. Check the account name and password, then try again.',
    requestFailed: 'The sign-in request could not be processed. Try again later.',
    required: 'Sign-in is required.',
    unconfirmed: 'Could not confirm that sign-out finished. Management data is hidden in this screen.',
    newTab: 'opens in a new tab', unavailable: 'Unavailable', limitUnknown: 'Limit unavailable',
    collecting: 'Collecting', noReload: 'This process has no reload history.',
    applied: (n) => `Applied ${n} settings.`,
  },
};

const realSetTimeout = window.setTimeout.bind(window);
const realClearTimeout = window.clearTimeout.bind(window);
const sleep = (ms) => new Promise((resolve) => realSetTimeout(resolve, ms));
const macro = () => new Promise((resolve) => {
  const channel = new MessageChannel();
  channel.port1.onmessage = () => {
    channel.port1.close();
    resolve();
  };
  channel.port2.postMessage(0);
});
async function flush() {
  for (let i = 0; i < 6; i += 1) await macro();
  await sleep(0);
  for (let i = 0; i < 4; i += 1) await macro();
}
async function until(ready, label) {
  for (let i = 0; i < 600; i += 1) {
    if (ready()) return;
    await (i < 40 ? macro() : sleep(2));
  }
  throw new DOMException(`condition not reached: ${label}`, 'AssertionError');
}

function random(seed) {
  let s = seed >>> 0;
  const next = () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const int = (n) => Math.floor(next() * n);
  return { int, pick: (list) => list[int(list.length)], chance: (p) => next() < p };
}

// Replaces window timers so that time limits, polls, and busy delays run only when a test advances time.
function fakeClock() {
  let now = 0;
  let seq = 0;
  const timers = new Map();
  window.setTimeout = (fn, ms = 0, ...args) => {
    seq += 1;
    timers.set(1e9 + seq, { at: now + Math.max(0, ms), seq, fn: () => fn(...args) });
    return 1e9 + seq;
  };
  window.clearTimeout = (id) => {
    if (!timers.delete(id)) realClearTimeout(id);
  };
  return {
    pending: () => timers.size,
    advance(ms) {
      const end = now + ms;
      for (;;) {
        let due = null;
        for (const [id, timer] of timers) {
          if (timer.at <= end && (!due || timer.at < due[1].at || (timer.at === due[1].at && timer.seq < due[1].seq))) {
            due = [id, timer];
          }
        }
        if (!due) break;
        timers.delete(due[0]);
        now = due[1].at;
        due[1].fn();
      }
      now = end;
    },
    restore() {
      window.setTimeout = realSetTimeout;
      window.clearTimeout = realClearTimeout;
    },
  };
}

const abortError = () => new DOMException('aborted', 'AbortError');
const responseOf = (status, body) =>
  new Response(status === 204 ? null : typeof body === 'string' ? body : JSON.stringify(body), { status });

// Fake management API. A request stays pending until answered; `auto` answers at once. A cooperative request rejects
// when its signal aborts, as fetch does.
function fakeApi({ auto = null, cooperative = true } = {}) {
  const calls = [];
  const request = (path, init = {}) => {
    const url = new URL(path, 'http://relay.invalid');
    const call = {
      method: init.method ?? 'GET', path: url.pathname, query: url.searchParams, init, signal: init.signal,
      settled: false, n: calls.length,
    };
    const promise = new Promise((resolve, reject) => {
      call.reply = (status, body) => {
        if (call.settled) return;
        call.settled = true;
        resolve(responseOf(status, body));
      };
      call.fail = (error = new TypeError('network')) => {
        if (call.settled) return;
        call.settled = true;
        reject(error);
      };
    });
    calls.push(call);
    if (cooperative && call.signal) {
      if (call.signal.aborted) call.fail(abortError());
      else call.signal.addEventListener('abort', () => call.fail(abortError()));
    }
    const answer = auto?.(call);
    if (answer) queueMicrotask(() => call.reply(...answer));
    return promise;
  };
  const pending = () => calls.filter((call) => !call.settled);
  return { request, calls, pending };
}

const AS_OF = '2026-10-22T01:02:03.000Z';
const STARTED = '2026-10-22T00:30:00.000Z';
const CSRF = 'csrf-nav';

function sessionBody() {
  return { csrf_token: CSRF, dashboard: { poll_secs: 30, query_timeout_secs: 60, terminate_timeout_secs: 60 } };
}

function sessionItem(marker, bytes = [1536, 1048575], started = STARTED) {
  return {
    session_id: `sess-${marker}`, state: 'active', mode: 'mode1', viewer_transport: 'wss', target_transport: 'tcp',
    viewer_forwarded_ip: null, target_forwarded_ip: null, started_at: started,
    bytes_viewer_to_target: bytes[0], bytes_target_to_viewer: bytes[1],
    viewer_address: { ip: `viewer-${marker}`, port: 51000 }, target_address: { ip: '198.51.100.5', port: 5900 },
  };
}

function summaryBody(marker, { handshaking = 0, target = 0, relay = 1, admin = 1, waiting = 0 } = {}) {
  return {
    as_of: AS_OF, server: { state: `state-${marker}`, uptime_ms: 90061000 },
    counts: { waiting, active: 1, handshaking, target_connecting: target },
    usage: { relay_connections: { current: relay, limit: 100 }, admin_connections: { current: admin, limit: 20 } },
  };
}

function waitingBody(marker) {
  return {
    as_of: AS_OF,
    items: [{
      role: 'viewer', relay_id: `relay-${marker}`, connected_at: STARTED, waited_ms: 1000, transport: 'ws',
      address: { ip: '192.0.2.9', port: 5000 }, forwarded_ip: null,
    }],
  };
}

function configBody({ deny = [], reload = null, items = null } = {}) {
  return {
    as_of: AS_OF, revision: 'sha256:0', edit_enabled: true,
    file: { state: 'in_effect', config_keys: [], diagnostics: [] }, last_reload: reload,
    items: items ?? [
      { key: 'limits.relay_connections', value: 100, reload: 'dynamic', editable: true, min: 1, max: 65535 },
      { key: 'limits.waiting', value: 5, reload: 'dynamic', editable: true, min: 1, max: 65535 },
      { key: 'timeouts.handshake_secs', value: 10, reload: 'dynamic', editable: true, min: 1, max: 600 },
      { key: 'relay.deny.sources', value: deny, reload: 'dynamic', editable: true },
    ],
  };
}

function logsBody(marker, items = true) {
  return {
    as_of: AS_OF, max_entries: 1000, oldest_seq: 1, latest_seq: 1, has_more: false,
    items: items ? [{ seq: 1, entry: { ts: AS_OF, level: 'info', event: `event_${marker}` } }] : [],
  };
}

// Default successful answer of each route. `marker` appears in every visible value that can carry one.
function answer(call, marker = 'm') {
  const { path, method } = call;
  if (path === '/api/v1/session') return method === 'DELETE' ? [204] : [200, sessionBody()];
  if (path === '/api/v1/summary') return [200, summaryBody(marker)];
  if (path === '/api/v1/waiting') return [200, waitingBody(marker)];
  if (path === '/api/v1/sessions') return [200, { as_of: AS_OF, items: [sessionItem(marker)] }];
  if (path === '/api/v1/closed-sessions') return [200, { as_of: AS_OF, max_entries: 100, items: [] }];
  if (path.startsWith('/api/v1/sessions/')) return [200, { as_of: AS_OF, session: sessionItem(marker) }];
  if (path === '/api/v1/metrics') {
    const period = call.query.get('history_window') ?? '1h';
    const body = metricsFixture.metricsBody({ period });
    body.resource['service.version'] = `ver-${marker}`;
    return [200, body];
  }
  if (path === '/api/v1/sources') {
    const items = addressItems(2);
    items[0].ip = `ip-${marker}`;
    return [200, sourcesBody({ window: call.query.get('window'), addresses: { total: 2, items } })];
  }
  if (path === '/api/v1/config') {
    const body = configBody();
    body.items.push({ key: `limits.x_${marker}`, value: 1, reload: 'restart', editable: false });
    return [200, body];
  }
  if (path === '/api/v1/logs') return [200, logsBody(marker, !call.query.has('after'))];
  throw new Error(`unexpected request ${method} ${path}`);
}

const memoryStorage = (items = new Map()) => ({
  items,
  getItem: (key) => items.get(key) ?? null,
  setItem: (key, value) => items.set(key, String(value)),
});
const LANGUAGE_KEY = 'vnc-relay.language';

const SCREENS = {
  metrics: { prefix: 'metrics', polls: true, mount: (r, d) => mountMetrics(r, d) },
  sources: { prefix: 'sources', polls: true, mount: (r, d) => mountSources(r, d) },
  logs: { prefix: 'logs', polls: true, mount: (r, d) => mountLogs(r, d) },
  settings: { prefix: 'settings', polls: false, mount: (r, d) => mountSettings(r, d) },
  settingsEdit: { prefix: 'settings', polls: false, mount: (r, d) => mountSettings(r, d, { edit: true }) },
  operations: { prefix: 'operations', polls: true, mount: (r, d) => mountOperations(r, d) },
  session: { prefix: 'session', polls: true, mount: (r, d) => mountSession(r, 'abc', d) },
};

export async function run({ hit, assert, extended }) {
  const host = document.getElementById('host');
  const scale = extended ? 3 : 1;
  const originalUrl = location.href;
  const originalSaved = localStorage.getItem(LANGUAGE_KEY);
  // Chrome ignores history changes and fragment navigations above 200 in 10 s, so the suite stays below that rate.
  // The history-driven properties therefore keep their case counts in the extended profile.
  const stamps = [];
  async function pace(count = 1) {
    for (;;) {
      const now = performance.now();
      while (stamps.length > 0 && now - stamps[0] > 10500) stamps.shift();
      if (stamps.length + count <= 180) break;
      await sleep(stamps[0] + 10500 - now + 5);
    }
    for (let i = 0; i < count; i += 1) stamps.push(performance.now());
  }

  const freshRoot = () => {
    const root = document.createElement('div');
    host.replaceChildren(root);
    return root;
  };
  const deps = (api, extra = {}) => {
    const navigations = [];
    return {
      request: api.request, storage: memoryStorage(), preferredLanguages: ['ko-KR'],
      navigate: (url) => navigations.push(url), navigations, ...extra,
    };
  };
  const change = (select, value) => {
    select.value = value;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  };
  // Resolves pending requests until none is left.
  async function answerAll(api, marker) {
    await flush();
    for (let round = 0; api.pending().length > 0 && round < 8; round += 1) {
      for (const call of api.pending()) call.reply(...answer(call, marker));
      await flush();
    }
  }

  // Byte display: half-up rounding to one decimal, KiB until the rounded value reaches 1024.0 KiB.
  function checkBytes(text, value, label) {
    const bytes = BigInt(value);
    const match = /^(.*)\.(\d) (KiB|MiB)$/.exec(text);
    assert(match, `${label}: not a KiB/MiB value: ${text} for ${bytes}`);
    const unit = match[3] === 'KiB' ? 1024n : 1048576n;
    assert(match[3] === (bytes <= 1048524n ? 'KiB' : 'MiB'), `${label}: wrong unit ${text} for ${bytes}`);
    const shown = BigInt(match[1].replace(/\D/g, '')) * 10n + BigInt(match[2]);
    const diff = bytes * 10n - shown * unit;
    assert(diff >= -unit / 2n && diff < unit / 2n, `${label}: wrong value ${text} for ${bytes}`);
  }
  // Time display: local wall clock of the instant, then a zone name. Computed through Intl, not through Date getters.
  const wallClock = new Intl.DateTimeFormat('en-CA', {
    year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit',
    hourCycle: 'h23',
  });
  function checkTime(text, iso, label) {
    const date = new Date(iso);
    const p = Object.fromEntries(wallClock.formatToParts(date).map((part) => [part.type, part.value]));
    const stamp = `${p.year}-${p.month}-${p.day} ${p.hour}:${p.minute}:${p.second}`;
    assert(text.startsWith(`${stamp} `), `${label}: ${text} is not local time ${stamp}`);
    const zone = text.slice(stamp.length + 1);
    assert(/^[A-Z]{2,5}([+-]\d{1,2}(:\d{2})?)?$/.test(zone), `${label}: no time zone in ${text}`);
    const offset = /^(?:GMT|UTC)([+-])(\d{1,2})(?::(\d{2}))?$/.exec(zone);
    if (offset) {
      const minutes = (offset[1] === '-' ? -1 : 1) * (Number(offset[2]) * 60 + Number(offset[3] ?? 0));
      assert(minutes === -date.getTimezoneOffset(), `${label}: zone ${zone} is not the local offset`);
    }
  }

  // ---- Sign-in: empty input, one request in flight, outcomes (FV-260~263) ----
  async function credentials() {
    const rng = random(0x260);
    const spaces = [' ', '\t', '\u00a0', '\u3000', '\u2003'];
    const letters = ['a', 'B', '7', '_', '한', '.'];
    const part = (pool) => Array.from({ length: 1 + rng.int(4) }, () => rng.pick(pool)).join('');
    const account = () => rng.pick([
      () => '', () => part(spaces), () => part(letters), () => part(spaces) + part(letters) + part(spaces),
    ])();
    const password = () => rng.pick([() => '', () => part(spaces), () => part(letters)])();
    const blank = (text) => [...text].every((c) => spaces.includes(c));
    const statuses = [200, 401, 401, 500, 503, 400, 403, 404, 429, 'network', 'timeout'];
    const clock = fakeClock();
    try {
      for (let i = 0; i < 70 * scale; i += 1) {
        const lang = rng.pick(['ko', 'en']);
        const spec = SPEC[lang];
        const api = fakeApi();
        const root = freshRoot();
        const navigations = [];
        mountLogin(root, {
          request: api.request, storage: memoryStorage(), preferredLanguages: [lang], search: '',
          navigate: (url) => navigations.push(url), replaceUrl: () => {},
        });
        const $ = (role) => root.querySelector(`[data-role="${role}"]`);
        const type = (role, value) => {
          $(role).value = value;
          $(role).dispatchEvent(new Event('input', { bubbles: true }));
        };
        const who = account();
        const secret = password();
        type('account', who);
        type('password', secret);
        const label = `sign-in case ${i} ${JSON.stringify([who, secret])}`;
        $('submit').click();
        await flush();
        if (blank(who) || secret === '') {
          assert(api.calls.length === 0, `${label}: request sent with an empty field`);
          assert(root.textContent.includes(spec.account) === blank(who), `${label}: account notice`);
          assert(root.textContent.includes(spec.password) === (secret === ''), `${label}: password notice`);
          assert(document.activeElement === $(blank(who) ? 'account' : 'password'), `${label}: focus`);
          hit(who !== '' && blank(who) && secret !== '' ? '260 260/B1' : '260');
          continue;
        }
        assert(api.calls.length === 1, `${label}: one request expected, got ${api.calls.length}`);
        const call = api.calls[0];
        const sent = JSON.parse(call.init.body);
        assert(call.method === 'POST' && call.path === '/api/v1/session' && sent.account === who
          && sent.password === secret, `${label}: request content`);
        hit('260');

        // Duplicate submission while the response is pending.
        let edited = false;
        let resubmittedAfterEdit = false;
        for (let step = 0; step < 6; step += 1) {
          const action = rng.pick(['account', 'password', 'click', 'requestSubmit', 'event', 'language']);
          const form = root.querySelector('form');
          if (action === 'account' || action === 'password') {
            type(action, `x${part(letters)}`);
            edited = true;
          } else if (action === 'language') {
            change($('language'), rng.pick(['ko', 'en']));
          } else {
            if (action === 'click') $('submit').click();
            else if (action === 'requestSubmit') form.requestSubmit();
            else form.dispatchEvent(new Event('submit', { cancelable: true, bubbles: true }));
            resubmittedAfterEdit ||= edited;
          }
        }
        root.querySelector('form').requestSubmit();
        resubmittedAfterEdit ||= edited;
        await flush();
        assert(api.calls.length === 1, `${label}: duplicate submission sent ${api.calls.length} requests`);
        hit(resubmittedAfterEdit ? '261 261/B1' : '261');

        const now = SPEC[document.documentElement.lang];
        const status = rng.pick(statuses);
        let typedWhilePending = false;
        if (status === 401 && rng.chance(0.6)) {
          type('password', `again${part(letters)}`);
          typedWhilePending = true;
        }
        const accountBefore = $('account').value;
        if (status === 'timeout') {
          clock.advance(9999);
          await flush();
          assert(!call.signal.aborted && $('submit').disabled, `${label}: gave up before the 10 s limit`);
          clock.advance(1);
        } else if (status === 'network') {
          call.fail();
        } else {
          call.reply(status, status === 200 ? {} : { error: { code: status === 401 ? 'login_failed' : 'internal' } });
        }
        await flush();
        const notice = root.querySelector('[data-notice]');
        const noticeText = notice?.querySelector('.alert-title').textContent;
        if (status === 200) {
          assert(JSON.stringify(navigations) === '["/"]', `${label}: success goes to the operations page`);
          root.querySelector('form').requestSubmit();
          await flush();
          assert(api.calls.length === 1, `${label}: request sent while leaving`);
          hit('263');
          continue;
        }
        assert(navigations.length === 0, `${label}: navigated after ${status}`);
        assert(!$('submit').disabled, `${label}: retry not allowed after ${status}`);
        if (status === 401) {
          assert($('password').value === '', `${label}: password kept after a rejected sign-in`);
          assert($('account').value === accountBefore, `${label}: account name changed`);
          assert(noticeText === now.failed && document.activeElement === $('password'), `${label}: rejection notice`);
          hit(typedWhilePending ? '262 262/B1 263' : '262 263');
          continue;
        }
        assert(noticeText === now.requestFailed, `${label}: ${status} shown as ${noticeText}`);
        type('account', 'admin');
        type('password', 'retry-secret');
        $('submit').click();
        await flush();
        assert(api.calls.length === 2, `${label}: retry did not send`);
        hit(status === 'timeout' ? '263 263/B1' : '263');
        api.calls[1].reply(200, {});
        await flush();
      }
    } finally {
      clock.restore();
    }
  }

  // ---- Sign-out notice in the sign-in URL (FV-264) ----
  async function unconfirmedNotice() {
    const rng = random(0x264);
    const queries = [
      ['', false, false], ['?notice=logout-unconfirmed', true, true], ['?x=1&notice=logout-unconfirmed&y=2', true, true],
      ['?notice=logout%2Dunconfirmed', true, true], ['?notice=other', false, true], ['?notice=', false, true],
      ['?notice=logout-unconfirmed-x', false, true], ['?Notice=logout-unconfirmed', false, false],
    ];
    const pageUrl = location.href;
    try {
      for (let i = 0; i < 30 * scale; i += 1) {
        const [query, unconfirmed, consumed] = queries[i % queries.length];
        const lang = rng.pick(['ko', 'en']);
        const api = fakeApi();
        const options = { request: api.request, storage: memoryStorage(), preferredLanguages: [lang], navigate: () => {} };
        await pace(2);
        history.replaceState(null, '', `${new URL(pageUrl).pathname}${query}`);
        const label = `notice case ${query} ${lang}`;
        const shown = (root) => [...root.querySelectorAll('[data-notice] .alert-title')].map((n) => n.textContent);
        let root = freshRoot();
        mountLogin(root, options);
        const expected = unconfirmed ? SPEC[lang].unconfirmed : SPEC[lang].required;
        assert(JSON.stringify(shown(root)) === JSON.stringify([expected]), `${label}: ${shown(root)}`);
        if (consumed) {
          assert(!new URLSearchParams(location.search).has('notice'), `${label}: query not consumed`);
        }
        // Reload: the same document mounts again from the URL that the first load left.
        root = freshRoot();
        mountLogin(root, options);
        const reloaded = consumed ? SPEC[lang].required : expected;
        assert(JSON.stringify(shown(root)) === JSON.stringify([reloaded]), `${label}: after reload ${shown(root)}`);
        hit(unconfirmed ? '264 264/B1' : '264');
      }
    } finally {
      history.replaceState(null, '', pageUrl);
    }
  }

  // ---- Language choice, help link, and kept input (FV-270, 271, 273) ----
  async function languages() {
    const rng = random(0x270);
    const tags = [
      ['ko-KR', 'ko'], ['ko', 'ko'], ['KO-kr', 'ko'], ['en-US', 'en'], ['EN', 'en'], ['en-GB-oxendict', 'en'],
      ['ja-JP', null], ['fr', null], ['zh-Hant-TW', null], ['kok-IN', null], ['eng-x', null],
    ];
    const savedValues = [null, null, 'ko', 'en', 'ja', 'ko-KR', ''];
    const throwing = {
      getItem() { throw new DOMException('blocked', 'SecurityError'); },
      setItem() { throw new DOMException('blocked', 'SecurityError'); },
    };
    const preference = () => Array.from({ length: rng.int(4) }, () => rng.pick(tags));
    const fromTags = (list) => list.find(([, lang]) => lang !== null)?.[1] ?? 'en';
    for (let i = 0; i < 60 * scale; i += 1) {
      const list = i % 7 === 0 ? [['ja-JP', null], ['ko-KR', 'ko']] : preference();
      const saved = i % 7 === 0 ? null : rng.pick(savedValues);
      const kind = rng.pick(['memory', 'memory', 'real', 'blocked']);
      let storage;
      if (kind === 'blocked') {
        storage = throwing;
      } else if (kind === 'real') {
        if (saved === null) localStorage.removeItem(LANGUAGE_KEY);
        else localStorage.setItem(LANGUAGE_KEY, saved);
        storage = undefined;
      } else {
        storage = memoryStorage(new Map(saved === null ? [] : [[LANGUAGE_KEY, saved]]));
      }
      const usable = kind !== 'blocked' && (saved === 'ko' || saved === 'en');
      let expected = usable ? saved : fromTags(list);
      const label = `language case ${i} ${kind} ${saved} ${list.map(([tag]) => tag)}`;
      const preferredLanguages = list.map(([tag]) => tag);
      const api = fakeApi();
      const options = () => ({
        request: api.request, preferredLanguages, search: '', navigate: () => {},
        ...(storage === undefined ? {} : { storage }),
      });
      let root = freshRoot();
      mountLogin(root, options());
      const select = () => root.querySelector('[data-role="language"]');
      const checkPage = () => {
        assert(document.documentElement.lang === expected && select().value === expected
          && document.title === SPEC[expected].title, `${label}: expected ${expected}, got ${select().value}`);
        const help = root.querySelector('a.help-link-login');
        assert(help.getAttribute('href') === `https://kayden-kim.github.io/vnc-relay/${expected}/`
          && help.target === '_blank' && help.rel.split(' ').includes('noopener')
          && help.rel.split(' ').includes('noreferrer')
          && help.textContent.includes(SPEC[expected].newTab), `${label}: help link ${help.outerHTML}`);
      };
      checkPage();
      if (usable) hit('270');
      else if (list.length > 1 && list[0][1] === null && list[1][0] === 'ko-KR' && expected === 'ko') hit('271 271/B1');
      else hit('271');

      const account = rng.chance(0.85) ? `user-${rng.int(1000)}` : '';
      const secret = rng.chance(0.7) ? `pw-${rng.int(1000)}` : '';
      root.querySelector('[data-role="account"]').value = account;
      root.querySelector('[data-role="password"]').value = secret;
      let chosen = null;
      for (let step = 1 + rng.int(4); step > 0; step -= 1) {
        chosen = rng.pick(['ko', 'en']);
        expected = chosen;
        change(select(), chosen);
        checkPage();
        assert(root.querySelector('[data-role="account"]').value === account
          && root.querySelector('[data-role="password"]').value === secret, `${label}: input lost`);
      }
      // Opening help: the click is cancelled so that the test stays offline; the page must not change.
      const help = root.querySelector('a.help-link-login');
      help.addEventListener('click', (event) => event.preventDefault(), { once: true });
      help.click();
      assert(root.querySelector('[data-role="account"]').value === account, `${label}: input lost by opening help`);
      checkPage();
      assert(api.calls.length === 0, `${label}: a language change or help link sent a request`);
      hit(account ? '273 273/B1' : '273');

      // Open again with the other browser preference. A stored choice wins over it.
      const other = chosen === 'ko' ? 'en-US' : 'ko-KR';
      preferredLanguages.splice(0, preferredLanguages.length, other);
      expected = kind === 'blocked' ? (other === 'en-US' ? 'en' : 'ko') : chosen;
      root = freshRoot();
      mountLogin(root, options());
      checkPage();
      if (kind !== 'blocked') hit('270 270/B1');
      // The dashboard reads the same choice.
      const screen = mountOperations(freshRoot(), {
        request: api.request, preferredLanguages, navigate: () => {},
        ...(storage === undefined ? {} : { storage }),
      });
      assert(document.documentElement.lang === expected
        && document.getElementById('operations-language').value === expected, `${label}: dashboard language`);
      screen.dispose();
      if (kind !== 'blocked') hit('270 270/B1');
    }

    // Dashboard screens: the help link follows the language and unsaved inputs stay.
    for (let i = 0; i < 12 * scale; i += 1) {
      const api = fakeApi({ auto: (call) => answer(call) });
      const root = freshRoot();
      const screen = mountSettings(root, deps(api), { edit: true });
      await until(() => root.querySelector('#config-limits-waiting:not(:disabled)'), 'settings inputs');
      const typed = String(rng.int(10000));
      const input = root.querySelector('#config-limits-waiting');
      input.value = typed;
      input.dispatchEvent(new Event('input', { bubbles: true }));
      const sent = api.calls.length;
      for (let step = 1 + rng.int(3); step > 0; step -= 1) {
        const lang = rng.pick(['ko', 'en']);
        change(document.getElementById('settings-language'), lang);
        const help = root.querySelector('a.help-link');
        assert(help.getAttribute('href') === `https://kayden-kim.github.io/vnc-relay/${lang}/`
          && help.target === '_blank' && help.textContent.includes(SPEC[lang].newTab), `settings help ${lang}`);
        assert(root.querySelector('#config-limits-waiting').value === typed, `settings input lost in ${lang}`);
      }
      assert(api.calls.length === sent, 'settings language change sent a request');
      screen.dispose();
      hit('273 272');
    }
  }

  // ---- A language change sends no management request (FV-272) ----
  async function languageSendsNothing() {
    const rng = random(0x272);
    const loaded = {
      operations: 'relay-m', session: '1.5 KiB', metrics: 'ver-m', sources: 'ip-m', logs: 'event_m',
      settings: 'limits.x_m', settingsEdit: 'limits.waiting',
    };
    async function scenario(name, phase, languageSteps) {
      const screen = SCREENS[name];
      const clock = fakeClock();
      const api = fakeApi();
      const root = freshRoot();
      const mounted = screen.mount(root, deps(api));
      try {
        await flush();
        if (phase === 'first') {
          api.pending()[0].reply(...answer(api.pending()[0]));
          await flush();
        } else if (phase !== 'session') {
          await answerAll(api);
          if (phase === 'polling') {
            clock.advance(30000);
            await flush();
            assert(api.pending().length > 0, `${name}: no poll is in flight`);
          }
        }
        const before = api.calls.length;
        const inFlight = api.pending();
        const lang = () => document.getElementById(`${screen.prefix}-language`);
        for (const next of languageSteps) {
          change(lang(), next);
          await flush();
          clock.advance(0);
          assert(api.calls.length === before, `${name}/${phase}: language change to ${next} sent a request`);
          assert(inFlight.every((call) => !call.signal.aborted && !call.settled),
            `${name}/${phase}: language change replaced a running request`);
          assert(document.documentElement.lang === next, `${name}/${phase}: language not applied`);
        }
        await answerAll(api);
        assert(root.textContent.includes(loaded[name]), `${name}/${phase}: response not shown: ${root.textContent}`);
        if (languageSteps.length > 0) {
          assert(lang().value === languageSteps.at(-1), `${name}/${phase}: language lost after response`);
        }
        return api.calls.map((call) => `${call.method} ${call.path}?${call.query}`).sort().join();
      } finally {
        mounted.dispose();
        clock.restore();
      }
    }
    for (const [name, screen] of Object.entries(SCREENS)) {
      const phases = ['session', 'first', 'loaded', ...(screen.polls ? ['polling'] : [])];
      for (const phase of phases) {
        const control = await scenario(name, phase, []);
        for (let i = 0; i < scale; i += 1) {
          const steps = ['en', ...Array.from({ length: rng.int(3) }, () => rng.pick(['ko', 'en']))];
          const traffic = await scenario(name, phase, steps);
          assert(traffic === control, `${name}/${phase}: traffic differs after language change: ${traffic}`);
          hit(phase === 'polling' ? '272 272/B1' : '272');
        }
      }
    }
  }

  // ---- Time limit, parent abort, and timer release of one exchange (FV-274) ----
  async function exchanges() {
    const rng = random(0x274);
    const operations = {
      getSession: (request, timeoutMs) => getSession(request, { timeoutMs }),
      getQuery: (request, timeoutMs) => getQuery(request, '/api/v1/summary', { poll: rng.chance(0.5), timeoutMs }),
      getLogs: (request, timeoutMs, signal) => getLogs(request, {}, { timeoutMs, signal }),
      patchConfig: (request, timeoutMs) => patchConfig(request, { csrfToken: CSRF, timeoutMs, revision: 'r', changes: {} }),
      terminate: (request, timeoutMs) => terminateSession(request, 'abc', { csrfToken: CSRF, timeoutMs }),
      deleteSession: (request, timeoutMs) => deleteSession(request, { csrfToken: CSRF, timeoutMs }),
    };
    const clock = fakeClock();
    try {
      for (let i = 0; i < 150 * scale; i += 1) {
        const name = i % 2 === 0 ? 'getLogs' : rng.pick(Object.keys(operations));
        const limit = rng.pick([5, 100, 10000]);
        const kind = rng.pick(['ok', 'ok', 'ok', 'ok', '401', '500', 'badjson', 'network']);
        const headersAt = rng.pick([1, limit - 1, limit + 1]);
        const bodyAt = headersAt + rng.pick([1, 3, limit + 2]);
        const parent = name === 'getLogs' ? new AbortController() : null;
        const leaveAt = parent && rng.chance(0.75)
          ? rng.pick([0.5, headersAt + 0.5, headersAt + 0.5, limit, limit - 0.5, bodyAt + 0.5])
          : Infinity;
        const preAborted = parent !== null && rng.chance(0.05);
        const label = `exchange ${i} ${name} limit=${limit} ${kind} headers=${headersAt} body=${bodyAt} leave=${leaveAt}`;
        if (preAborted) parent.abort();
        let signal = null;
        let stream = null;
        let respond = null;
        const request = (path, init) => new Promise((resolve, reject) => {
          signal = init.signal;
          signal.addEventListener('abort', () => {
            reject(abortError());
            try { stream?.error(abortError()); } catch { /* the stream already ended */ }
          });
          respond = { resolve, reject };
        });
        let outcome = null;
        operations[name](request, limit, parent?.signal).then(
          (value) => { outcome = { value }; },
          (error) => { outcome = { error }; },
        );
        if (preAborted) {
          await flush();
          assert(outcome?.error instanceof ApiError && signal === null, `${label}: request sent for a left screen`);
          assert(clock.pending() === 0, `${label}: timer left`);
          hit('274');
          continue;
        }
        const bodyless = name === 'deleteSession' || kind === '401' || kind === 'network';
        const completes = bodyless ? headersAt : bodyAt;
        const events = [[headersAt, 'headers'], ...(bodyless ? [] : [[bodyAt, 'body']]), [leaveAt, 'leave']]
          .filter(([at]) => at !== Infinity)
          .sort((a, b) => a[0] - b[0]);
        let now = 0;
        for (const [at, event] of events) {
          // A time limit that falls on the same instant runs first.
          clock.advance(at - now);
          now = at;
          if (event === 'leave') {
            parent.abort();
          } else if (!signal.aborted && event === 'headers') {
            if (kind === 'network') {
              respond.reject(new TypeError('network'));
            } else if (bodyless) {
              respond.resolve(new Response(null, { status: kind === '401' ? 401 : 204 }));
            } else {
              const body = new ReadableStream({ start(controller) { stream = controller; } });
              respond.resolve(new Response(body, { status: kind === '500' ? 500 : 200 }));
            }
          } else if (!signal.aborted && event === 'body') {
            stream.enqueue(new TextEncoder().encode(kind === 'badjson' ? '{' : '{"error":{"code":"internal"}}'));
            stream.close();
          }
          await flush();
        }
        clock.advance(limit + 10);
        await flush();
        const stopAt = Math.min(limit, leaveAt);
        const cut = stopAt <= completes;
        assert(outcome !== null, `${label}: never settled`);
        assert(clock.pending() === 0, `${label}: timer left after the end`);
        assert(signal.aborted === cut, `${label}: aborted=${signal.aborted}`);
        if (cut) {
          assert(outcome.error instanceof ApiError, `${label}: aborted exchange reported success`);
          // An error status whose body is cut still reports its status.
          if (!(kind === '500' && headersAt < stopAt)) {
            assert(outcome.error.kind === 'timeout', `${label}: kind ${outcome.error.kind}`);
          }
        } else if (kind === '401') {
          assert(outcome.error?.kind === 'unauthorized', `${label}: 401 not reported`);
        } else if (kind === 'network') {
          assert(outcome.error?.kind === 'network', `${label}: network failure not reported`);
        } else if (name === 'deleteSession') {
          assert(!outcome.error, `${label}: ${outcome.error}`);
        } else if (kind === '500') {
          assert(outcome.error?.kind === 'failed' && outcome.error.status === 500, `${label}: 500 not reported`);
        } else if (kind === 'badjson') {
          assert(outcome.error?.kind === 'invalid', `${label}: bad body accepted`);
        } else {
          assert(outcome.value?.error.code === 'internal', `${label}: ${outcome.error}`);
        }
        // Leaving the screen afterwards must not reach a finished request.
        if (parent && !cut) {
          parent.abort();
          assert(!signal.aborted, `${label}: listener left on the screen signal`);
        }
        const overlap = leaveAt > headersAt && leaveAt < completes && limit > headersAt && limit < completes;
        hit(overlap ? '274 274/B1' : '274');
      }
    } finally {
      clock.restore();
    }
  }

  // ---- Leaving a screen: requests stop and timers are released (FV-274) ----
  async function leaving() {
    const failures = [];
    for (const [name, screen] of Object.entries(SCREENS)) {
      const phases = ['session', 'first', 'loaded', ...(screen.polls ? ['polling'] : [])];
      for (const phase of phases) {
        const clock = fakeClock();
        const api = fakeApi();
        const root = freshRoot();
        const mounted = screen.mount(root, deps(api));
        try {
          await flush();
          if (phase === 'first') {
            api.pending()[0].reply(...answer(api.pending()[0]));
            await flush();
          } else if (phase !== 'session') {
            await answerAll(api);
            if (phase === 'polling') {
              clock.advance(30000);
              await flush();
            }
          }
          const sent = api.calls.length;
          const inFlight = api.pending();
          assert(phase === 'loaded' || inFlight.length > 0, `${name}/${phase}: nothing in flight`);
          // The router leaves a screen by calling its dispose().
          mounted.dispose();
          await flush();
          const running = inFlight.filter((call) => !call.signal.aborted).map((call) => `${call.method} ${call.path}`);
          const timers = clock.pending();
          if (running.length || timers) {
            failures.push(`${name}/${phase}: ${running.join(', ')} (${timers} timers after dispose)`);
          }
          clock.advance(120000);
          await flush();
          assert(api.calls.length === sent, `${name}/${phase}: still active after leave`);
          assert(clock.pending() === 0, `${name}/${phase}: timer after timeout`);
          if (!running.length && !timers) hit('274');
        } finally {
          mounted.dispose();
          clock.restore();
        }
      }
    }
    assert(failures.length === 0, `FV-274: ${failures.join('; ')}`);
  }

  // ---- Router (FV-265, 266, 267) ----
  const ROUTES = [
    ['#/', 'operations'], ['#', 'operations'], ['#/unknown', 'operations'], ['#/metrics', 'metrics'],
    ['#/sources', 'sources'], ['#/logs', 'logs'], ['#/logs?session_id=abc', 'logs:abc'], ['#/settings', 'settings'],
    ['#/settings/edit', 'settingsEdit'], ['#/sessions/abc', 'session:abc'], ['#/sessions/def', 'session:def'],
    ['#/sessions/', 'session:'],
  ];
  let historyEvents = 0;
  const countEvent = () => { historyEvents += 1; };
  window.addEventListener('hashchange', countEvent);
  window.addEventListener('popstate', countEvent);
  async function settleHistory() {
    let seen;
    do {
      seen = historyEvents;
      await sleep(25);
    } while (seen !== historyEvents);
    await flush();
  }
  async function go(hash) {
    await pace();
    location.hash = hash;
    assert((location.hash || '#') === hash, `navigation to ${hash} was ignored by the browser`);
    await settleHistory();
  }
  async function goBack() {
    await pace();
    // A quiet interval before the browser starts the traversal is not completion.
    const from = navigation.currentEntry.key;
    history.back();
    await until(() => navigation.currentEntry.key !== from, 'history.back traversal');
    await settleHistory();
  }
  const mountedPrefixes = (root) =>
    ['operations', 'session', 'metrics', 'sources', 'logs', 'settings'].filter((p) => root.querySelector(`#${p}-logout`));

  async function routes() {
    const rng = random(0x265);
    await pace();
    history.replaceState(null, '', `${location.pathname}#/`);
    const api = fakeApi({ auto: (call) => answer(call) });
    const root = freshRoot();
    const router = mountRouter(root, deps(api));
    try {
      await flush();
      for (let i = 0; i < 40; i += 1) {
        await pace(3);
        const burst = [];
        let backThenSelect = false;
        for (let step = 1 + rng.int(3); step > 0; step -= 1) {
          const action = rng.pick(['select', 'select', 'back', 'back', 'forward']);
          if (action === 'back' && navigation.canGoBack) {
            burst.push('back');
            history.back();
          } else if (action === 'forward' && navigation.canGoForward) {
            burst.push('forward');
            history.forward();
          } else {
            const [hash] = rng.pick(ROUTES);
            backThenSelect ||= burst.includes('back');
            burst.push(hash);
            location.hash = hash;
            assert((location.hash || '#') === hash, `navigation to ${hash} was ignored by the browser`);
          }
        }
        await settleHistory();
        const hash = location.hash || '#';
        const want = ROUTES.find(([route]) => route === hash)?.[1];
        const label = `route case ${i} [${burst}] -> ${hash}`;
        assert(want !== undefined, `${label}: unknown location`);
        const [screen, detail] = want.split(':');
        const prefix = screen === 'settingsEdit' ? 'settings' : screen;
        assert(JSON.stringify(mountedPrefixes(root)) === JSON.stringify([prefix]),
          `${label}: shows ${mountedPrefixes(root)}`);
        if (screen === 'session') {
          assert((root.querySelector('.page-title .session-id')?.textContent ?? '') === detail, `${label}: wrong session`);
        } else if (screen === 'settings' || screen === 'settingsEdit') {
          assert((root.querySelector('#settings-view') !== null) === (screen === 'settingsEdit'), `${label}: view/edit`);
        } else if (screen === 'logs') {
          const last = api.calls.findLast((call) => call.path === '/api/v1/logs');
          assert(last.query.get('session_id') === (detail ?? null), `${label}: log filter ${last.query}`);
        }
        hit(backThenSelect ? '265 265/B1' : '265');
      }
    } finally {
      router.dispose();
    }
  }

  async function lateResponses() {
    const rng = random(0x266);
    const clock = fakeClock();
    let mounted = null;
    try {
      for (let round = 0; round < 6; round += 1) {
        await pace();
        history.replaceState(null, '', `${location.pathname}#/`);
        const api = fakeApi({ cooperative: rng.chance(0.3) });
        const root = freshRoot();
        const options = deps(api);
        let visit = 0;
        const owner = new Map();
        const tag = () => {
          for (const call of api.calls) if (!owner.has(call)) owner.set(call, { visit, hash: location.hash });
        };
        mounted = mountRouter(root, options);
        await flush();
        tag();
        for (let step = 0; step < 30; step += 1) {
          if (rng.chance(0.45)) {
            const [hash] = rng.pick([ROUTES[0], ROUTES[3], ROUTES[4], ROUTES[5], ROUTES[7], ROUTES[9]]);
            if (hash !== location.hash) {
              visit += 1;
              await go(hash);
              tag();
            }
            continue;
          }
          const waiting = api.pending();
          if (waiting.length === 0) continue;
          const call = rng.pick(waiting);
          const from = owner.get(call);
          const stale = from.visit !== visit;
          const status = rng.pick([200, 200, 200, 401, 500]);
          const snapshot = [root.innerHTML, document.title, options.navigations.length, api.calls.length];
          if (!stale && status === 401) continue;
          if (status === 200) call.reply(...answer(call, `v${from.visit}`));
          else call.reply(status, { error: { code: status === 401 ? 'unauthenticated' : 'internal' } });
          await flush();
          if (stale) {
            const label = `late ${status} ${call.path} from visit ${from.visit} (${from.hash}) on visit ${visit} (${location.hash})`;
            assert(root.innerHTML === snapshot[0] && document.title === snapshot[1], `${label}: screen changed`);
            assert(options.navigations.length === snapshot[2], `${label}: navigated`);
            assert(api.calls.length === snapshot[3], `${label}: sent a follow-up request`);
            hit(from.hash === location.hash ? '266 266/B1' : '266');
          } else {
            tag();
          }
        }
        mounted.dispose();
        mounted = null;
        clock.advance(120000);
        await flush();
      }
    } finally {
      mounted?.dispose();
      clock.restore();
    }
  }

  async function appliedNotice() {
    const rng = random(0x267);
    for (let i = 0; i < 9; i += 1) {
      await pace(2);
      history.replaceState(null, '', `${location.pathname}#/settings/edit`);
      const changed = rng.int(4);
      const applied = rng.int(5);
      const api = fakeApi({
        auto: (call) => call.method === 'PATCH'
          ? [200, { result: 'applied', applied: Array.from({ length: applied }, (_, n) => `k${n}`) }]
          : answer(call),
      });
      const root = freshRoot();
      const router = mountRouter(root, deps(api, { preferredLanguages: ['ko'] }));
      const label = `applied case ${i} changed=${changed} applied=${applied}`;
      try {
        await until(() => root.querySelector('#config-limits-waiting:not(:disabled)'), 'edit inputs');
        const keys = ['#config-limits-relay_connections', '#config-limits-waiting', '#config-timeouts-handshake_secs'];
        for (const key of keys.slice(0, changed)) {
          const input = root.querySelector(key);
          input.value = String(Number(input.value) + 1);
          input.dispatchEvent(new Event('input', { bubbles: true }));
        }
        root.querySelector('#settings-review').click();
        root.querySelector('dialog .dialog-actions button:last-child').click();
        await settleHistory();
        await until(() => root.querySelector('#settings-edit:not(:disabled)'), 'settings view');
        assert(api.calls.filter((call) => call.method === 'PATCH').length === (changed ? 1 : 0), `${label}: PATCH count`);
        const expected = SPEC.ko.applied(changed ? applied : 0);
        const notices = () => [...root.querySelectorAll('.alert-title')].filter((node) => node.textContent === expected).length;
        const anyNotice = () => /개를 적용했습니다/.test(root.textContent);
        assert(notices() === 1, `${label}: success notice missing: ${root.textContent}`);
        hit('267');
        const steps = [];
        for (let step = 0; step < 4; step += 1) {
          const action = rng.pick(['#/metrics', '#/', '#/settings/edit', '#/sessions/abc', 'back', 'edit-button']);
          steps.push(action);
          if (action === 'back') {
            await goBack();
          } else if (action === 'edit-button' && root.querySelector('#settings-edit:not(:disabled)')) {
            await pace();
            root.querySelector('#settings-edit').click();
            await settleHistory();
          } else {
            await go(action === 'edit-button' ? '#/logs' : action);
          }
          assert(!anyNotice(), `${label}: notice after leaving via ${steps}`);
          await go('#/settings');
          await until(() => root.querySelector('#settings-edit:not(:disabled)'), 'settings view again');
          assert(!anyNotice(), `${label}: old notice revived after ${steps}`);
          hit('267 267/B1');
        }
      } finally {
        router.dispose();
      }
    }
  }

  // ---- Sign-out outcomes and the route during sign-out (FV-268, 269) ----
  const SIGN_OUT = [204, 401, 200, 403, 500, 'network', 'timeout'];
  const failure = (status) => ({ error: { code: status === 401 ? 'unauthenticated' : 'internal' } });
  const LOGIN = '/login/';
  const UNCONFIRMED = '/login/?notice=logout-unconfirmed';

  async function signOutOutcomes() {
    const rng = random(0x269);
    const clock = fakeClock();
    try {
      for (let i = 0; i < 60 * scale; i += 1) {
        const hasToken = rng.chance(0.5);
        const read = hasToken ? null : rng.pick(['ok', 'ok', 'ok', 401, 500, 'network', 'timeout', 'badbody']);
        const end = SIGN_OUT[i % SIGN_OUT.length];
        const label = `sign-out ${i} token=${hasToken} read=${read} delete=${end}`;
        const api = fakeApi();
        let url = null;
        void signOutUrl(api.request, hasToken ? CSRF : null).then((value) => { url = value; });
        await flush();
        assert(isSigningOut() && url === null, `${label}: not held`);
        const settle = async (call, status) => {
          if (status === 'network') call.fail();
          else if (status === 'timeout') clock.advance(10000);
          else call.reply(status, status === 204 ? undefined : failure(status));
          await flush();
        };
        let expected;
        if (read === 'ok' || read === null) {
          if (read === 'ok') {
            api.calls[0].reply(200, sessionBody());
            await flush();
          }
          const call = api.calls.at(-1);
          assert(call.method === 'DELETE' && call.init.headers['X-CSRF-Token'] === CSRF, `${label}: no sign-out request`);
          assert(url === null, `${label}: finished before the response`);
          await settle(call, end);
          expected = end === 204 || end === 401 ? LOGIN : UNCONFIRMED;
        } else {
          if (read === 'badbody') {
            api.calls[0].reply(200, {});
            await flush();
          } else {
            await settle(api.calls[0], read);
          }
          assert(api.calls.length === 1, `${label}: sign-out sent without a token`);
          expected = read === 401 ? LOGIN : UNCONFIRMED;
        }
        assert(url === expected, `${label}: ${url}, expected ${expected}`);
        assert(!isSigningOut() && clock.pending() === 0, `${label}: sign-out state left`);
        hit(expected === UNCONFIRMED && (end === 'network' || end === 'timeout') && (read === 'ok' || read === null)
          ? '269 269/B1' : '269');
      }
    } finally {
      clock.restore();
    }
  }

  async function routeHeld() {
    const rng = random(0x268);
    const clicks = [];
    // Runs after the router's own link handler. Cancels every navigation so that the test page stays.
    const guard = (event) => {
      const link = event.target.closest('a[href]');
      if (!link) return;
      clicks.push({ held: event.defaultPrevented, blank: link.target === '_blank' });
      event.preventDefault();
    };
    document.addEventListener('click', guard);
    let router = null;
    try {
      const starts = ['#/', '#/sessions/abc', '#/metrics', '#/sources', '#/logs', '#/settings', '#/settings/edit'];
      for (let i = 0; i < starts.length * 3; i += 1) {
        const start = starts[i % starts.length];
        const tokenLoaded = rng.chance(0.7);
        const end = rng.pick(SIGN_OUT.filter((status) => status !== 'timeout'));
        const label = `held ${i} ${start} token=${tokenLoaded} delete=${end}`;
        await pace();
        history.replaceState(null, '', `${location.pathname}#/held`);
        await go(start);
        const api = fakeApi();
        const root = freshRoot();
        const options = deps(api);
        router = mountRouter(root, options);
        await flush();
        if (tokenLoaded) await answerAll(api);
        const prefix = mountedPrefixes(root)[0];
        root.querySelector(`#${prefix}-logout`).click();
        await flush();
        if (!tokenLoaded) {
          const read = api.pending().findLast((call) => call.path === '/api/v1/session');
          read.reply(200, sessionBody());
          await flush();
        }
        const exchange = api.calls.find((call) => call.method === 'DELETE');
        assert(exchange && !exchange.settled, `${label}: no pending sign-out`);
        const sent = api.calls.length;
        const shown = JSON.stringify(mountedPrefixes(root));
        let wentBack = false;
        for (let step = 0; step < 5; step += 1) {
          const action = rng.pick(['hash', 'back', 'link', 'link']);
          if (action === 'hash') {
            await go(rng.pick(ROUTES.filter(([hash]) => hash !== location.hash))[0]);
          } else if (action === 'back' && navigation.canGoBack) {
            wentBack = true;
            await goBack();
          } else {
            const links = [...root.querySelectorAll('a[href]')];
            if (links.length === 0) continue;
            clicks.length = 0;
            rng.pick(links).click();
            assert(clicks.length === 1 && (clicks[0].blank || clicks[0].held), `${label}: a link could leave the page`);
          }
          await flush();
          assert(api.calls.length === sent, `${label}: a protected screen started during sign-out (${location.hash})`);
          assert(JSON.stringify(mountedPrefixes(root)) === shown, `${label}: screen changed to ${mountedPrefixes(root)}`);
          assert(options.navigations.length === 0, `${label}: left early`);
          hit(wentBack ? '268 268/B1' : '268');
        }
        if (end === 'network') exchange.fail();
        else exchange.reply(end, end === 204 ? undefined : failure(end));
        await flush();
        const expected = end === 204 || end === 401 ? LOGIN : UNCONFIRMED;
        assert(JSON.stringify(options.navigations) === JSON.stringify([expected]),
          `${label}: went to ${options.navigations}`);
        assert(!/relay-m|sess-m|ip-m|event_m|ver-m|viewer-m/.test(root.textContent), `${label}: data still visible`);
        hit(end === 'network' ? '269 269/B1' : '269');
        router.dispose();
        router = null;
        // Late reads of the signed-out screen end here.
        for (const call of api.pending()) call.fail();
        await flush();
      }
    } finally {
      document.removeEventListener('click', guard);
      router?.dispose();
    }
  }

  // ---- Dialogs (FV-291, 292) ----
  async function escape(dialog) {
    if (typeof dialog.requestClose === 'function') {
      dialog.requestClose();
    } else if (dialog.dispatchEvent(new Event('cancel', { cancelable: true }))) {
      dialog.close();
    }
    // Chrome delivers the dialog's close event with the next frame.
    if (!dialog.open) await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    await flush();
  }

  async function dialogs() {
    const rng = random(0x291);
    for (let i = 0; i < 60 * scale; i += 1) {
      const root = freshRoot();
      const other = document.createElement('button');
      let opener = document.createElement('button');
      root.append(other, opener);
      const byFunction = rng.chance(0.7);
      let cancelled = 0;
      let confirmed = 0;
      const closeOnConfirm = rng.chance(0.5);
      const dialog = createDialog({
        title: 't', confirmLabel: 'ok', cancelLabel: 'no', closeOnConfirm,
        returnFocus: byFunction ? () => opener : opener,
        onCancel: () => { cancelled += 1; },
        onConfirm: () => { confirmed += 1; },
      });
      root.append(dialog.element);
      const first = rng.pick([opener, other, null]);
      if (first) first.focus();
      else document.activeElement?.blur();
      dialog.show();
      let busy = false;
      let replaced = false;
      const trace = [];
      for (let step = 0; step < 8 && dialog.element.open; step += 1) {
        const action = rng.pick(['busy', 'idle', 'escape', 'escape', 'cancel', 'confirm', 'replace']);
        trace.push(action);
        const label = `dialog ${i} [${trace}]`;
        const cancels = cancelled;
        if (action === 'busy' || action === 'idle') {
          busy = action === 'busy';
          dialog.setBusy(busy ? 'working' : null);
        } else if (action === 'replace' && byFunction) {
          const next = document.createElement('button');
          opener.replaceWith(next);
          opener = next;
          replaced = true;
        } else if (action === 'escape' || action === 'cancel') {
          if (action === 'escape') await escape(dialog.element);
          else dialog.cancel.click();
          await flush();
          if (busy) {
            assert(dialog.element.open && cancelled === cancels, `${label}: waiting dialog closed`);
            if (action === 'escape') hit('291');
          } else {
            assert(!dialog.element.open && cancelled === cancels + 1, `${label}: did not close`);
            assert(document.activeElement === opener, `${label}: focus on ${document.activeElement?.tagName}`);
            hit(replaced ? '292 292/B1' : '292');
          }
        } else if (action === 'confirm') {
          const before = confirmed;
          dialog.confirm.click();
          assert(confirmed === before + (busy ? 0 : 1), `${label}: confirm while busy`);
          assert(dialog.element.open === (busy || !closeOnConfirm), `${label}: confirm close`);
        }
      }
      if (dialog.element.open) dialog.hide();
    }
  }

  // Block and unblock confirm dialogs of the sources screen.
  async function sourceDialogs() {
    const rng = random(0x292);
    const clock = fakeClock();
    let screen = null;
    try {
      for (let i = 0; i < 14 * scale; i += 1) {
        const unblock = rng.chance(0.4);
        const items = addressItems(3, (ip) => (unblock && ip === '198.51.100.250' ? [ip] : []));
        const sources = (call) => [200, sourcesBody({
          window: call.query.get('window'), addresses: { total: 3, items: rng.chance(0.5) ? items : [...items].reverse() },
        })];
        const api = fakeApi({
          auto: (call) => (call.path === '/api/v1/sources' ? sources(call)
            : call.path === '/api/v1/session' ? answer(call) : null),
        });
        const root = freshRoot();
        screen = mountSources(root, deps(api));
        const selector = `[data-deny-action="${unblock ? 'unblock' : 'block'}"][data-deny-address="198.51.100.250"]`;
        await until(() => root.querySelector(selector), 'deny button');
        const label = `sources dialog ${i} unblock=${unblock}`;

        // Cancel or Escape returns focus to the row button, also after a poll rebuilt the rows.
        let button = root.querySelector(selector);
        document.activeElement?.blur();
        button.click();
        let dialog = root.querySelector('dialog');
        assert(dialog?.open && api.calls.every((call) => call.path !== '/api/v1/config'), `${label}: opening sent`);
        const rebuilt = rng.chance(0.6);
        if (rebuilt) {
          clock.advance(30000);
          await flush();
          assert(!button.isConnected, `${label}: rows not rebuilt`);
          button = root.querySelector(selector);
        }
        const byEscape = rng.chance(0.5);
        if (byEscape) await escape(dialog);
        else dialog.querySelector('.dialog-actions button').click();
        await flush();
        assert(!dialog.open, `${label}: dialog open after cancel`);
        assert(document.activeElement === button,
          `${label}: focus on ${document.activeElement?.outerHTML.slice(0, 120)}`);
        hit(rebuilt ? '292 292/B1' : '292');

        // While the request runs the dialog stays open.
        button.click();
        dialog = root.querySelector('dialog[open]');
        dialog.querySelector('.dialog-actions button:last-child').click();
        await flush();
        const tryEscape = async (stage) => {
          for (let n = 1 + rng.int(3); n > 0; n -= 1) await escape(dialog);
          assert(dialog.open && dialog.isConnected, `${label}: closed by Escape during ${stage}`);
          assert([...dialog.querySelectorAll('button')].every((node) => node.disabled), `${label}: ${stage} not busy`);
          hit('291 291/B1');
        };
        await tryEscape('the config read');
        api.pending()[0].reply(200, configBody({ deny: unblock ? ['198.51.100.250'] : [] }));
        await flush();
        assert(api.pending()[0]?.method === 'PATCH', `${label}: no PATCH`);
        await tryEscape('the change');
        api.pending()[0].reply(200, { result: 'applied', applied: ['relay.deny.sources'] });
        await flush();
        assert(!root.querySelector('dialog[open]'), `${label}: dialog left after the response`);
        assert(api.calls.filter((call) => call.method === 'PATCH').length === 1, `${label}: PATCH repeated`);
        screen.dispose();
        screen = null;
      }
    } finally {
      screen?.dispose();
      clock.restore();
    }
  }

  async function screenDialogs() {
    const rng = random(0x293);
    for (let i = 0; i < 8 * scale; i += 1) {
      const sessionScreen = i % 2 === 0;
      const clock = fakeClock();
      const api = fakeApi({ auto: (call) => answer(call) });
      const root = freshRoot();
      const screen = sessionScreen ? mountSession(root, 'abc', deps(api)) : mountSettings(root, deps(api), { edit: true });
      try {
        const selector = sessionScreen ? '#session-terminate' : '#settings-review';
        await until(() => root.querySelector(`${selector}:not(:disabled)`), 'opener');
        const opener = root.querySelector(selector);
        document.activeElement?.blur();
        opener.click();
        const dialog = root.querySelector('dialog[open]');
        assert(dialog, `${selector}: no dialog`);
        if (sessionScreen && rng.chance(0.5)) {
          clock.advance(30000);
          await flush();
        }
        if (rng.chance(0.5)) await escape(dialog);
        else dialog.querySelector('.dialog-actions button').click();
        await flush();
        assert(!dialog.open && document.activeElement === root.querySelector(selector),
          `${selector}: focus on ${document.activeElement?.tagName}#${document.activeElement?.id}`);
        assert(api.calls.every((call) => call.method === 'GET'), `${selector}: cancel sent a change`);
        hit('292');
      } finally {
        screen.dispose();
        clock.restore();
      }
    }
  }

  // ---- Time and byte display, unknown values (FV-347) ----
  async function formats() {
    const rng = random(0x347);
    const edges = [0n, 1n, 51n, 52n, 1023n, 1024n, 1048524n, 1048525n, 1048575n, 1048576n, 1572864n, 1073741824n,
      9007199254740991n, 18446744073709551615n];
    const wide = () => (BigInt(rng.int(2 ** 30)) << BigInt(rng.int(34))) + BigInt(rng.int(2 ** 20));
    for (let i = 0; i < 1500 * scale; i += 1) {
      const bytes = i < edges.length ? edges[i] : rng.chance(0.5) ? BigInt(rng.int(3_000_000)) : wide();
      const safe = bytes <= 9007199254740991n;
      checkBytes(formatBytes(safe && rng.chance(0.5) ? Number(bytes) : bytes), bytes, 'formatBytes');
      if (safe) checkBytes(formatBytesValue(Number(bytes)), bytes, 'formatBytesValue');
      const iso = new Date(rng.int(4_000_000) * 1000 * 997 + rng.int(1000)).toISOString();
      checkTime(formatTime(iso), iso, 'formatTime');
      hit('347');
    }
  }

  async function unknownValues() {
    const rng = random(0x348);
    const number = new Intl.NumberFormat();
    for (let i = 0; i < 24 * scale; i += 1) {
      const lang = rng.pick(['ko', 'en']);
      const spec = SPEC[lang];
      const t = COPY[lang];
      const value = () => rng.pick([null, 0, rng.int(100000)]);
      const counts = { handshaking: value(), target: value(), relay: value(), admin: value() };
      const bytes = [rng.pick([0, 1048525, rng.int(2_000_000_000)]), rng.int(3_000_000)];
      const started = new Date(Date.UTC(2026, rng.int(12), 1 + rng.int(28), rng.int(24), rng.int(60))).toISOString();
      const failed = rng.chance(0.2);
      const api = fakeApi();
      const root = freshRoot();
      const screen = mountOperations(root, deps(api, { preferredLanguages: [lang] }));
      const stat = (label) => [...root.querySelectorAll('.stat')]
        .find((node) => node.querySelector('.stat-label').textContent === label).querySelector('.stat-value').textContent;
      const statLabels = [t.serverState, t.uptime, t.waitingCount, t.activeCount, t.handshaking, t.targetConnecting];
      const label = `operations ${i} ${JSON.stringify(counts)} failed=${failed}`;
      // Before the first answer nothing reads as zero or failed.
      await flush();
      assert(statLabels.every((name) => stat(name) !== '0' && stat(name) !== spec.unavailable), `${label}: loading values`);
      api.pending()[0].reply(200, sessionBody());
      await flush();
      for (const call of api.pending()) {
        if (failed) call.reply(500, { error: { code: 'internal' } });
        else if (call.path === '/api/v1/summary') call.reply(200, summaryBody('m', counts));
        else if (call.path === '/api/v1/sessions') {
          call.reply(200, { as_of: AS_OF, items: [sessionItem('m', bytes, started)] });
        } else call.reply(...answer(call));
      }
      await flush();
      const gauges = [...root.querySelectorAll('[role="progressbar"]')];
      if (failed) {
        assert(statLabels.every((name) => stat(name) === spec.unavailable), `${label}: failed values`);
        assert(gauges.every((node) => !node.hasAttribute('aria-valuenow') && node.textContent.includes(spec.unavailable)
          && node.textContent.includes(spec.limitUnknown)), `${label}: failed gauges`);
        assert(!/ (KiB|MiB)/.test(root.textContent), `${label}: bytes without data`);
      } else {
        const shown = (v) => (v === null ? spec.unavailable : number.format(v));
        assert(stat(t.handshaking) === shown(counts.handshaking), `${label}: handshaking ${stat(t.handshaking)}`);
        assert(stat(t.targetConnecting) === shown(counts.target), `${label}: target ${stat(t.targetConnecting)}`);
        [counts.relay, counts.admin].forEach((current, index) => {
          const gauge = gauges[index];
          if (current === null) {
            assert(!gauge.hasAttribute('aria-valuenow') && gauge.textContent.includes(spec.unavailable), `${label}: gauge`);
          } else {
            assert(Number(gauge.getAttribute('aria-valuenow')) === Math.min(current, index ? 20 : 100)
              && gauge.querySelector('.gauge-value').textContent === number.format(current), `${label}: gauge value`);
          }
        });
        const cells = [...root.querySelectorAll('.cell-bytes .cell-value')];
        assert(cells.length === 2, `${label}: byte cells`);
        cells.forEach((cell, index) => checkBytes(cell.textContent, bytes[index], `${label} table`));
        checkTime(root.querySelector('.data-table-wide .cell-time-stack').textContent, started, `${label} table`);
      }
      screen.dispose();
      hit('347');

      // Session detail shows the same formats.
      if (i % 3 === 0) {
        const detailApi = fakeApi({
          auto: (call) => (call.path === '/api/v1/session' ? answer(call)
            : [200, { as_of: AS_OF, session: sessionItem('m', bytes, started) }]),
        });
        const detailRoot = freshRoot();
        const detail = mountSession(detailRoot, 'abc', deps(detailApi, { preferredLanguages: [lang] }));
        await until(() => detailRoot.textContent.includes('viewer-m'), 'session detail');
        [...detailRoot.querySelectorAll('.stat .stat-value')].forEach((node, index) =>
          checkBytes(node.textContent, bytes[index], 'session detail'));
        const startedValue = [...detailRoot.querySelectorAll('.fact')]
          .find((node) => node.querySelector('.fact-label').textContent === t.startedLabel);
        checkTime(startedValue.querySelector('.fact-value').textContent, started, 'session detail');
        detail.dispose();
        hit('347');
      }
    }
  }

  async function unknownMetrics() {
    const rng = random(0x349);
    const number = new Intl.NumberFormat();
    const { scalar, metricsBody, points, defaultMetrics } = metricsFixture;
    for (let i = 0; i < 20 * scale; i += 1) {
      const lang = rng.pick(['ko', 'en']);
      const spec = SPEC[lang];
      const t = COPY[lang];
      const names = {
        active: 'vnc_relay.session.count', waiting: 'vnc_relay.waiting.count', rejected: 'vnc_relay.connection.rejected',
        memory: 'process.memory.usage', relay: 'vnc_relay.relay_connection.usage',
        relayLimit: 'vnc_relay.relay_connection.limit', uptime: 'process.uptime', virtual: 'process.memory.virtual',
        threads: 'process.thread.count',
      };
      const states = {};
      const overrides = {};
      for (const [key, name] of Object.entries(names)) {
        const state = rng.pick(['known', 'known', 'zero', 'unavailable', 'absent']);
        const value = state === 'zero' ? 0 : 1 + rng.int(90);
        states[key] = { state, value };
        if (key === 'relayLimit' && state === 'zero') states[key] = { state: 'absent', value };
        overrides[name] = states[key].state === 'absent' ? null
          : scalar(name, 'updowncounter', '1', [[{}, value]], state !== 'unavailable');
      }
      const count = rng.pick([0, 1, 2, 12, 13]);
      const nullMemory = rng.chance(0.4);
      const nullCpu = rng.chance(0.4);
      const body = metricsBody({
        metrics: defaultMetrics(overrides),
        points: count === 0 ? [] : points(1, count, {
          ...(nullMemory ? { process_memory_usage: null } : {}), ...(nullCpu ? { process_cpu_time: null } : {}),
        }),
      });
      const failed = rng.chance(0.15);
      const api = fakeApi({
        auto: (call) => (call.path === '/api/v1/session' ? answer(call)
          : failed ? [500, { error: { code: 'internal' } }] : [200, body]),
      });
      const root = freshRoot();
      const screen = mountMetrics(root, deps(api, { preferredLanguages: [lang] }));
      await until(() => api.calls.length === 2 && api.pending().length === 0, 'metrics answer');
      await flush();
      const label = `metrics ${i} ${JSON.stringify(states)} points=${count} failed=${failed}`;
      if (failed) {
        assert(root.querySelector('.metrics-body').childElementCount === 0, `${label}: values without data`);
        assert(root.querySelector('#metrics-time').textContent.includes(spec.unavailable), `${label}: time`);
        screen.dispose();
        hit('347');
        continue;
      }
      const known = (key) => states[key].state === 'known' || states[key].state === 'zero';
      const kpi = (key) => root.querySelector(`[data-kpi="${key}"] .card-body`);
      for (const key of ['active', 'waiting', 'rejected']) {
        const want = known(key) ? number.format(states[key].value) : spec.unavailable;
        assert(kpi(key).textContent === want, `${label}: ${key} shows ${kpi(key).textContent}`);
      }
      if (known('memory')) checkBytes(kpi('memory').textContent, states.memory.value, label);
      else assert(kpi('memory').textContent === spec.unavailable, `${label}: memory ${kpi('memory').textContent}`);
      const gauge = root.querySelector('[data-kpi="relay"] .card-body');
      const bar = gauge.querySelector('[role="progressbar"]');
      if (!known('relay')) {
        assert(gauge.textContent.includes(spec.unavailable) && !bar.hasAttribute('aria-valuenow'), `${label}: usage`);
      } else if (!known('relayLimit')) {
        assert(gauge.textContent === `${number.format(states.relay.value)}${spec.limitUnknown}`,
          `${label}: limit ${gauge.textContent}`);
      }
      for (const key of ['throughput', 'cpu']) {
        const text = kpi(key).textContent;
        if (count < 2) assert(text === spec.collecting, `${label}: ${key} shows ${text}`);
        else if (key === 'cpu' && nullCpu) assert(text === spec.unavailable, `${label}: cpu shows ${text}`);
      }
      if (count < 2) assert(root.querySelector('[data-chart]') === null, `${label}: chart from too few points`);
      else if (nullMemory) {
        assert(root.querySelector('[data-chart-card="memory"] .chart-plot path.chart-line') === null, `${label}: null drawn`);
      }
      const processValue = (name) => [...root.querySelectorAll('[data-metrics-card="process"] dt')]
        .find((node) => node.textContent === name).nextElementSibling.textContent;
      for (const [key, name] of [['uptime', t.uptime], ['virtual', t.virtualMemory], ['threads', t.threadCount]]) {
        if (!known(key)) assert(processValue(name) === spec.unavailable, `${label}: ${key} ${processValue(name)}`);
      }
      screen.dispose();
      hit('347');
    }

    // A process without reload history (DASH-033).
    for (let i = 0; i < 6 * scale; i += 1) {
      const lang = rng.pick(['ko', 'en']);
      const at = new Date(Date.UTC(2026, rng.int(12), 1 + rng.int(28), rng.int(24))).toISOString();
      const reload = i % 2 === 0 ? null : { at, result: 'applied', trigger: 'file_watch', config_keys: [] };
      const api = fakeApi({
        auto: (call) => (call.path === '/api/v1/session' ? answer(call) : [200, configBody({ reload })]),
      });
      const root = freshRoot();
      const screen = mountSettings(root, deps(api, { preferredLanguages: [lang] }));
      await until(() => root.querySelector('#settings-edit:not(:disabled)'), 'settings view');
      assert(root.textContent.includes(SPEC[lang].noReload) === (reload === null), `reload history ${i} ${lang}`);
      if (reload === null) {
        assert(!root.textContent.includes('1970') && root.querySelector('.config-reload') === null, 'reload values');
      } else {
        checkTime(root.querySelector('.config-reload-row dd').textContent, at, 'last reload');
      }
      screen.dispose();
      hit('347');
    }
  }

  try {
    // `leaving` runs last: a failure there leaves the other properties judged.
    for (const property of [formats, credentials, unconfirmedNotice, languages, languageSendsNothing, exchanges,
      dialogs, sourceDialogs, screenDialogs, unknownValues, unknownMetrics, signOutOutcomes, routes, lateResponses,
      appliedNotice, routeHeld, leaving]) {
      await property();
    }
  } finally {
    window.removeEventListener('hashchange', countEvent);
    window.removeEventListener('popstate', countEvent);
    history.replaceState(null, '', originalUrl);
    if (originalSaved === null) localStorage.removeItem(LANGUAGE_KEY);
    else localStorage.setItem(LANGUAGE_KEY, originalSaved);
    host.replaceChildren();
  }
}
