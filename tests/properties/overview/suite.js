// Properties of the operations overview, the session detail screen, and their panel builders
// (FV-275 to 290, FV-348 to 351). The real screens run against a controlled request function and a virtual clock.
// Expected labels and values come from dashboard.md, DESIGN.md, and the management API contract, not from copy.js.
import { mountOperations } from '../../../web/dashboard/app/operations.js';
import { mountSession } from '../../../web/dashboard/app/session.js';
import { mountRouter } from '../../../web/dashboard/app/router.js';
import { closeCauseBadge } from '../../../web/dashboard/app/panels.js';
import { COPY } from '../../../web/dashboard/app/copy.js';
import { STORAGE_KEY } from '../../../web/dashboard/app/language.js';

const BASE_TIME = Date.UTC(2031, 4, 6, 7, 8, 9);
const AS_OF = '2031-05-06T07:08:09.000Z';

const SUMMARY = '/api/v1/summary';
const WAITING = '/api/v1/waiting';
const ACTIVE = '/api/v1/sessions';
const CLOSED = '/api/v1/closed-sessions';
const SESSION = '/api/v1/session';
const PATHS = [SUMMARY, WAITING, ACTIVE, CLOSED];
const LIST_PATHS = [WAITING, ACTIVE, CLOSED];
const detailPath = (id) => `/api/v1/sessions/${id}`;

// Strings of dashboard.md §9.3 that the oracles compare.
const T = {
  en: {
    lastSuccess: 'Last successful update: ',
    unavailable: 'Unavailable',
    loading: 'Loading',
    refreshing: 'Updating',
    failed: 'Failed to load',
    stale: 'Stale data',
    staleMessage: 'Loading failed. The values below are from an earlier update.',
    failedMessage: 'Loading failed. Use Refresh to try again.',
    title: {
      [SUMMARY]: 'VNC Relay summary',
      [WAITING]: 'Waiting connections',
      [ACTIVE]: 'Active sessions',
      [CLOSED]: 'Recently closed sessions',
    },
    empty: {
      [WAITING]: 'No waiting connections',
      [ACTIVE]: 'No active sessions',
      [CLOSED]: 'No recently closed sessions',
    },
    count: (n) => (n === 1 ? '1 item' : `${n.toLocaleString()} items`),
    viewer: 'Viewer address',
    server: 'Server address',
    viewerForwarded: 'Viewer forwarded address',
    serverForwarded: 'Server forwarded address',
    forwarded: 'Forwarded address',
    viewerTransport: 'Viewer transport',
    serverTransport: 'Server transport',
    info: 'Session information',
    transfer: 'Transfer',
    notFound: 'The current session was not found',
    invalid: 'Invalid session ID',
    terminateFailed: 'Session termination failed. Check the status again.',
    terminateUnknown:
      'The termination result cannot be confirmed. The session may have ended. The request is not sent again automatically. Check the status again.',
    terminateRejected: 'The request was not processed. Check the screen, then request termination again.',
    chip: (id) => `Session ${id}`,
    cause: {
      peer_eof: 'Normal EOF',
      connection_error: 'Connection error',
      admin_terminated: 'Terminated by administrator',
      dead_connection: 'Dead connection detected',
      close_timeout: 'Cleanup time limit exceeded',
      server_shutdown: 'VNC Relay shutdown',
      internal_error: 'Internal error',
      session_expired: 'Session expired',
      ip_denied: 'Closed by deny list',
    },
  },
  ko: {
    lastSuccess: '마지막 성공 갱신: ',
    unavailable: '확인 불가',
    loading: '조회 중',
    refreshing: '갱신 중',
    failed: '조회 실패',
    stale: '오래된 데이터',
    staleMessage: '조회에 실패했습니다. 아래 값은 이전 데이터입니다.',
    failedMessage: '조회에 실패했습니다. 새로고침으로 다시 시도하십시오.',
    title: {
      [SUMMARY]: 'VNC Relay 요약',
      [WAITING]: '대기 연결',
      [ACTIVE]: '활성 세션',
      [CLOSED]: '최근 종료 목록',
    },
    empty: { [WAITING]: '대기 없음', [ACTIVE]: '활성 없음', [CLOSED]: '최근 종료 없음' },
    count: (n) => (n === 1 ? '1건' : `${n.toLocaleString()}건`),
    viewer: '뷰어 주소',
    server: '서버 주소',
    viewerForwarded: '뷰어 전달 주소',
    serverForwarded: '서버 전달 주소',
    forwarded: '전달 주소',
    viewerTransport: '뷰어 전송 경로',
    serverTransport: '서버 전송 경로',
    info: '세션 정보',
    transfer: '전송량',
    notFound: '현재 세션을 찾을 수 없음',
    invalid: '잘못된 세션 식별자',
    terminateFailed: '세션 종료에 실패했습니다. 상태를 다시 확인하십시오.',
    terminateUnknown:
      '종료 결과를 확인할 수 없습니다. 세션이 끝났을 수 있습니다. 요청을 자동으로 다시 보내지 않습니다. 상태를 다시 확인하십시오.',
    terminateRejected: '요청을 처리하지 못했습니다. 화면을 다시 확인한 뒤 종료를 다시 요청하십시오.',
    chip: (id) => `세션 ${id}`,
    cause: {
      peer_eof: '정상 EOF',
      connection_error: '연결 오류',
      admin_terminated: '관리자 종료',
      dead_connection: '끊긴 연결 감지',
      close_timeout: '정리 제한 시간 초과',
      server_shutdown: 'VNC Relay 종료',
      internal_error: '내부 오류',
      session_expired: '세션 만료',
      ip_denied: '차단 목록으로 종료',
    },
  },
};

const TRANSPORT_LABEL = { tcp: 'TCP', ws: 'WS', wss: 'WSS' };
const transportLabel = (value) => (Object.hasOwn(TRANSPORT_LABEL, value) ? TRANSPORT_LABEL[value] : value);
const socketText = ({ ip, port }) => (ip.includes(':') ? `[${ip}]:${port}` : `${ip}:${port}`);

// DESIGN.md 상태 색: warning and destructive close causes. Every other value, known or not, is neutral.
const CAUSE_TONE = {
  connection_error: 'destructive',
  internal_error: 'destructive',
  dead_connection: 'warning',
  close_timeout: 'warning',
};

// ---------------------------------------------------------------- random

function rng(seed) {
  let a = seed >>> 0;
  const next = () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const int = (n) => Math.floor(next() * n);
  const pick = (values) => values[int(values.length)];
  const chance = (p) => next() < p;
  const shuffle = (values) => {
    const out = [...values];
    for (let i = out.length - 1; i > 0; i -= 1) {
      const j = int(i + 1);
      [out[i], out[j]] = [out[j], out[i]];
    }
    return out;
  };
  const text = (alphabet, length) => Array.from({ length }, () => alphabet[int(alphabet.length)]).join('');
  return { next, int, pick, chance, shuffle, text };
}

const ID_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-';
const sessionIdOf = (r, length = 1 + r.int(64)) => r.text(ID_ALPHABET, length);

// ---------------------------------------------------------------- response bodies

function sessionBody({ poll = 5, timeout = 600, terminate = 20, token = 'token' } = {}) {
  return {
    csrf_token: token,
    dashboard: { poll_secs: poll, query_timeout_secs: timeout, terminate_timeout_secs: terminate },
  };
}

function addressOf(r) {
  const ip = r.chance(0.3) ? `2001:db8::${1 + r.int(9000)}` : `203.0.113.${1 + r.int(250)}`;
  return { ip, port: 1 + r.int(65535) };
}

function sessionItemOf(r, id, over = {}) {
  return {
    session_id: id,
    state: 'active',
    mode: r.pick(['mode1', 'mode2']),
    viewer_transport: r.pick(['tcp', 'ws', 'wss']),
    target_transport: r.pick(['tcp', 'ws', 'wss']),
    started_at: AS_OF,
    bytes_viewer_to_target: r.int(1000) * 1024,
    bytes_target_to_viewer: r.int(1000) * 1024,
    viewer_address: addressOf(r),
    target_address: addressOf(r),
    viewer_forwarded_ip: null,
    target_forwarded_ip: null,
    ...over,
  };
}

function closedItemOf(r, id, over = {}) {
  return {
    ...sessionItemOf(r, id),
    ended_at: AS_OF,
    duration_ms: r.int(200000000),
    close_cause: r.pick(Object.keys(T.en.cause)),
    ...over,
  };
}

function waitingItemOf(r, id, over = {}) {
  return {
    role: r.pick(['viewer', 'server']),
    relay_id: id,
    connected_at: AS_OF,
    waited_ms: r.int(100000),
    transport: r.pick(['tcp', 'ws', 'wss']),
    address: addressOf(r),
    forwarded_ip: null,
    ...over,
  };
}

function summaryBody(r, mark = 1 + r.int(900)) {
  return {
    as_of: AS_OF,
    server: { state: 'ready', uptime_ms: r.int(1000000) },
    counts: { waiting: mark, active: mark + 1, handshaking: 0, target_connecting: null },
    usage: { relay_connections: { current: 3, limit: 100 }, admin_connections: { current: null, limit: 10 } },
  };
}

const waitingBody = (items) => ({ as_of: AS_OF, items });
const activeBody = (items) => ({ as_of: AS_OF, items });
const closedBody = (items) => ({ as_of: AS_OF, max_entries: 100, items });
const detailBody = (item) => ({ as_of: AS_OF, session: item });
const terminateBody = (r, id, result = 'terminated') => ({
  as_of: AS_OF,
  result,
  closed_session: closedItemOf(r, id),
});

// A list or summary body with `n` rows. Returns the body and what identifies its rows on the page.
let serial = 0;
function bodyFor(r, path, n) {
  if (path === SUMMARY) {
    const mark = 1 + r.int(900);
    return { body: summaryBody(r, mark), marks: [String(mark)] };
  }
  const marks = Array.from({ length: n }, () => `id-${(serial += 1)}`);
  if (path === WAITING) return { body: waitingBody(marks.map((id) => waitingItemOf(r, id))), marks };
  if (path === ACTIVE) return { body: activeBody(marks.map((id) => sessionItemOf(r, id))), marks };
  return { body: closedBody(marks.map((id) => closedItemOf(r, id))), marks };
}

// Ways a query can fail without ending the management session. Each settles the entry at once.
const FAILURES = {
  network: (entry) => entry.fail(),
  internal: (entry) => entry.reply(500, { error: { code: 'internal' } }),
  unavailable: (entry) => entry.reply(503, 'no'),
  garbage: (entry) => entry.reply(200, '{'),
  shape: (entry) => entry.reply(200, {}),
  invalidRequest: (entry) => entry.reply(400, { error: { code: 'invalid_request' } }),
};
const FAILURE_NAMES = Object.keys(FAILURES);

// ---------------------------------------------------------------- environment

async function settle() {
  for (let i = 0; i < 40; i += 1) await null;
}

// Runs one case with a virtual clock, a controlled request function, and its own container.
async function withEnv(assert, label, body) {
  const realSetTimeout = globalThis.setTimeout;
  const realClearTimeout = globalThis.clearTimeout;
  const realNow = Date.now;
  let now = BASE_TIME;
  let seq = 0;
  const timers = new Map();
  globalThis.setTimeout = (fn, ms = 0) => {
    seq += 1;
    timers.set(seq, { id: seq, at: now + ms, ms, fn });
    return seq;
  };
  globalThis.clearTimeout = (id) => {
    timers.delete(id);
  };
  Date.now = () => now;

  const log = [];
  const request = (path, init = {}) =>
    new Promise((resolve, reject) => {
      const entry = { method: init.method ?? 'GET', path, headers: { ...init.headers }, at: now, pending: true };
      entry.reply = (status, payload, bodyReady) => {
        assert(entry.pending, `${label}: reply to a settled request ${path}`);
        entry.pending = false;
        const text = typeof payload === 'string' ? payload : JSON.stringify(payload);
        resolve({
          status, ok: status >= 200 && status < 300,
          async text() {
            if (bodyReady) await bodyReady;
            return text;
          },
        });
      };
      entry.fail = () => {
        assert(entry.pending, `${label}: fail of a settled request ${path}`);
        entry.pending = false;
        reject(new TypeError('network'));
      };
      init.signal?.addEventListener('abort', () => {
        if (!entry.pending) return;
        entry.pending = false;
        entry.aborted = true;
        reject(new DOMException('aborted', 'AbortError'));
      });
      log.push(entry);
    });

  const container = document.createElement('div');
  document.getElementById('host').append(container);
  const disposers = [];
  const navigations = [];
  const location = { hash: '' };

  const env = {
    log,
    request,
    root: container,
    navigations,
    timers,
    get now() {
      return now;
    },
    assert(condition, message) {
      assert(condition, `${label}: ${message}`);
    },
    pending(path) {
      return log.filter((entry) => entry.pending && (path === undefined || entry.path === path));
    },
    // The single pending request of a path.
    one(path, method = 'GET') {
      const found = env.pending(path).filter((entry) => entry.method === method);
      env.assert(found.length === 1, `expected one pending ${method} ${path}, found ${found.length}`);
      return found[0];
    },
    async advance(ms) {
      const target = now + ms;
      for (;;) {
        let next = null;
        for (const timer of timers.values()) {
          if (timer.at <= target && (!next || timer.at < next.at || (timer.at === next.at && timer.id < next.id))) {
            next = timer;
          }
        }
        if (!next) break;
        timers.delete(next.id);
        now = next.at;
        next.fn();
        await settle();
      }
      now = target;
      await settle();
    },
    async reply(entry, status, payload) {
      entry.reply(status, payload);
      await settle();
    },
    async failWith(entry, kind) {
      FAILURES[kind](entry);
      await settle();
    },
    async click(target) {
      env.assert(target, 'click target is missing');
      target.click();
      await settle();
    },
    $(selector) {
      return container.querySelector(selector);
    },
    deps(lang = 'en') {
      const saved = new Map([[STORAGE_KEY, lang]]);
      return {
        request,
        storage: { getItem: (key) => saved.get(key) ?? null, setItem: (key, value) => saved.set(key, value) },
        preferredLanguages: [lang],
        navigate: (url) => navigations.push(url),
        location,
      };
    },
    async operations(lang = 'en') {
      const screen = mountOperations(container, env.deps(lang));
      disposers.push(() => screen.dispose());
      await settle();
      return screen;
    },
    async session(id, lang = 'en') {
      const screen = mountSession(container, id, env.deps(lang));
      disposers.push(() => screen.dispose());
      await settle();
      return screen;
    },
    async router(hash, lang = 'en') {
      location.hash = hash;
      const router = mountRouter(container, env.deps(lang));
      disposers.push(() => router.dispose());
      await settle();
    },
    async go(hash) {
      location.hash = hash;
      globalThis.dispatchEvent(new HashChangeEvent('hashchange'));
      await settle();
    },
  };

  try {
    await body(env);
  } finally {
    for (const dispose of disposers) dispose();
    for (const entry of log) entry.pending = false;
    container.remove();
    globalThis.setTimeout = realSetTimeout;
    globalThis.clearTimeout = realClearTimeout;
    Date.now = realNow;
  }
}

// ---------------------------------------------------------------- page readers

function card(env, title) {
  const found = [...env.root.querySelectorAll('.card')].filter(
    (node) => node.querySelector('.card-heading').textContent === title,
  );
  env.assert(found.length === 1, `card "${title}" count ${found.length}`);
  return found[0];
}

function chrome(env, title) {
  const node = card(env, title);
  return [
    node.querySelector('.card-status')?.textContent ?? '',
    node.querySelector('.card-alert .alert-title')?.textContent ?? '',
    node.querySelector('.card-alert .alert-message')?.textContent ?? '',
  ].join('|');
}

const dataRows = (node) => [...node.querySelectorAll('tbody tr:not(.data-table-empty)')];
const cell = (row, index) => row.querySelectorAll('td')[index];
const countBadge = (node) => node.querySelector('.card-title .badge')?.textContent ?? null;
const ID_COLUMN = { [WAITING]: 1, [ACTIVE]: 0, [CLOSED]: 0 };
const rowIds = (node, path) => dataRows(node).map((row) => cell(row, ID_COLUMN[path]).textContent);
const labeledLines = (node) =>
  [...node.querySelectorAll('.cell-line')].map((line) => [
    line.querySelector('.cell-label')?.textContent ?? '',
    line.querySelector('.cell-value').textContent,
  ]);

function metaTime(ms) {
  const date = new Date(ms);
  const pad = (value) => String(value).padStart(2, '0');
  return (
    `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ` +
    `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`
  );
}

function assertMeta(env, t, lastSuccess, message) {
  const text = env.$('.page-meta').textContent;
  if (lastSuccess === null) {
    env.assert(text === `${t.lastSuccess}${t.unavailable}`, `${message}: meta before success is "${text}"`);
  } else {
    const prefix = `${t.lastSuccess}${metaTime(lastSuccess)}`;
    env.assert(text.startsWith(prefix), `${message}: meta "${text}" does not start with "${prefix}"`);
  }
}

async function changeLanguage(env, lang) {
  const select = env.$('select');
  select.value = lang;
  select.dispatchEvent(new Event('change'));
  await settle();
}

const terminateButton = (env) => env.$('#session-terminate');
const dialogOf = (env) => env.$('dialog');
const dialogButtons = (env) => [...env.root.querySelectorAll('.dialog-actions button')];
const terminatePosts = (env) => env.log.filter((entry) => entry.method === 'POST');
const noticeTitle = (env) => env.$('.session-notice .alert-title')?.textContent ?? null;

async function confirmTerminate(env) {
  env.assert(!terminateButton(env).disabled, 'terminate is disabled before confirm');
  await env.click(terminateButton(env));
  env.assert(dialogOf(env).open, 'confirmation dialog did not open');
  await env.click(dialogButtons(env)[1]);
}

// Signs in and answers the first reads of the overview with successful bodies.
async function readyOperations(env, r, { lang = 'en', counts = [1, 1, 1], ...settings } = {}) {
  await env.operations(lang);
  await env.reply(env.one(SESSION), 200, sessionBody(settings));
  const marks = {};
  for (const [index, path] of PATHS.entries()) {
    const made = bodyFor(r, path, index === 0 ? 0 : counts[index - 1]);
    marks[path] = made.marks;
    await env.reply(env.one(path), 200, made.body);
  }
  return marks;
}

// Signs in and answers the first detail read of one session.
async function readyDetail(env, r, id, { lang = 'en', item, ...settings } = {}) {
  await env.session(id, lang);
  await env.reply(env.one(SESSION), 200, sessionBody(settings));
  const shown = item ?? sessionItemOf(r, id);
  await env.reply(env.one(detailPath(id)), 200, detailBody(shown));
  return shown;
}

// Terminate outcomes of the contract and the transport, with the notice the spec requires for each.
const OUTCOMES = {
  terminateFailed: {
    notice: 'terminateFailed',
    settle: (env, entry) => env.reply(entry, 500, { error: { code: 'terminate_failed' } }),
  },
  csrf: {
    notice: 'terminateRejected',
    settle: (env, entry) => env.reply(entry, 403, { error: { code: 'csrf_invalid' } }),
  },
  methodNotAllowed: {
    notice: 'terminateRejected',
    settle: (env, entry) => env.reply(entry, 405, { error: { code: 'invalid_request' } }),
  },
  network: {
    notice: 'terminateUnknown',
    lost: true,
    settle: async (env, entry) => {
      entry.fail();
      await settle();
    },
  },
  timeout: {
    notice: 'terminateUnknown',
    lost: true,
    settle: async (env, entry) => {
      await env.advance(20000);
      env.assert(entry.aborted, 'terminate was not aborted at its time limit');
    },
  },
  internal: {
    notice: 'terminateUnknown',
    settle: (env, entry) => env.reply(entry, 500, { error: { code: 'internal' } }),
  },
  plain500: { notice: 'terminateUnknown', settle: (env, entry) => env.reply(entry, 500, 'oops') },
  gateway: { notice: 'terminateUnknown', settle: (env, entry) => env.reply(entry, 502, 'bad gateway') },
  garbage: { notice: 'terminateUnknown', settle: (env, entry) => env.reply(entry, 200, '<html>') },
  unknownResult: {
    notice: 'terminateUnknown',
    settle: (env, entry, r, id) => env.reply(entry, 200, terminateBody(r, id, 'accepted')),
  },
};
const OUTCOME_NAMES = Object.keys(OUTCOMES);

// ---------------------------------------------------------------- properties

// FV-275: no protected query before the management session is confirmed.
async function protectedAfterSession(r, seed, hit, assert, index) {
  const lang = r.pick(['en', 'ko']);
  const detail = index % 2 === 1;
  const id = sessionIdOf(r);
  const protectedPaths = detail ? [detailPath(id)] : PATHS;
  const failures = index % 8 < 2 ? 0 : 1 + r.int(3);
  const unauthorized = r.chance(0.2);
  await withEnv(assert, `FV-275 seed=${seed}`, async (env) => {
    if (detail) await env.session(id, lang);
    else await env.operations(lang);
    const refresh = () => env.$(detail ? '#session-refresh' : '#operations-refresh');
    const onlySessionReads = (count) => {
      env.assert(
        env.log.length === count && env.log.every((entry) => entry.path === SESSION && entry.method === 'GET'),
        `requests before confirmation: ${env.log.map((entry) => entry.path).join(' ')} (expected ${count} session reads)`,
      );
    };
    for (let attempt = 0; attempt <= failures; attempt += 1) {
      onlySessionReads(attempt + 1);
      for (let step = r.int(4); step > 0; step -= 1) {
        const action = r.int(3);
        if (action === 0) await env.click(refresh());
        else if (action === 1) await changeLanguage(env, r.pick(['en', 'ko']));
        else await env.advance(r.int(3000));
        onlySessionReads(attempt + 1);
      }
      const entry = env.one(SESSION);
      if (attempt === failures) break;
      const kind = r.pick([...FAILURE_NAMES, 'timeout', 'noToken', 'badPoll']);
      if (kind === 'timeout') await env.advance(10000);
      else if (kind === 'noToken') await env.reply(entry, 200, sessionBody({ token: '' }));
      else if (kind === 'badPoll') await env.reply(entry, 200, sessionBody({ poll: 0 }));
      else await env.failWith(entry, kind);
      await env.advance(r.int(60000));
      onlySessionReads(attempt + 1);
      await env.click(refresh());
      onlySessionReads(attempt + 2);
    }
    if (unauthorized) {
      await env.reply(env.one(SESSION), 401, {});
      await env.advance(60000);
      onlySessionReads(failures + 1);
      assert(env.navigations.join() === '/login/', `FV-275 seed=${seed}: 401 navigation ${env.navigations}`);
    } else {
      await env.reply(env.one(SESSION), 200, sessionBody());
      const sent = env.log.slice(failures + 1).map((entry) => entry.path);
      env.assert(sent.join() === protectedPaths.join(), `protected reads after confirmation: ${sent.join(' ')}`);
    }
  });
  hit(failures > 0 ? '275 275/B1' : '275');
}

// FV-276: one query never overlaps itself.
async function noOverlap(r, seed, hit, assert) {
  let mixedRefresh = false;
  await withEnv(assert, `FV-276 seed=${seed}`, async (env) => {
    const poll = 1 + r.int(5);
    await env.operations(r.pick(['en', 'ko']));
    await env.reply(env.one(SESSION), 200, sessionBody({ poll }));
    const check = () => {
      for (const path of PATHS) {
        env.assert(env.pending(path).length <= 1, `${env.pending(path).length} requests of ${path} at once`);
      }
    };
    for (let step = 0; step < 40; step += 1) {
      const action = r.int(5);
      if (action <= 1 && env.pending().length > 0) {
        const entry = r.pick(env.pending());
        if (r.chance(0.7)) await env.reply(entry, 200, bodyFor(r, entry.path, r.int(3)).body);
        else await env.failWith(entry, r.pick(FAILURE_NAMES));
      } else if (action === 2) {
        await env.advance(r.pick([1, poll * 1000 - 1, poll * 1000, poll * 2000, 700]));
      } else if (action === 3) {
        const busy = PATHS.filter((path) => env.pending(path).length > 0);
        const mark = env.log.length;
        await env.click(env.$('#operations-refresh'));
        const sent = env.log.slice(mark).map((entry) => entry.path);
        const idle = PATHS.filter((path) => !busy.includes(path));
        env.assert(sent.join() === idle.join(), `refresh with ${busy.join(' ')} pending sent ${sent.join(' ')}`);
        const lists = LIST_PATHS.filter((path) => busy.includes(path)).length;
        if (lists > 0 && lists < LIST_PATHS.length) mixedRefresh = true;
      } else {
        await changeLanguage(env, r.pick(['en', 'ko']));
      }
      check();
    }
  });
  hit(mixedRefresh ? '276 276/B1' : '276');
}

// FV-277: a settled query is read again exactly P after it settled, also when it failed.
async function polledAgain(r, seed, hit, assert, index) {
  const poll = index % 3 === 0 ? 2 : index % 3 === 1 ? 1 + r.int(60) : r.pick([1, 3, 30]);
  const oneFails = index % 4 !== 3;
  const failing = r.pick(PATHS);
  await withEnv(assert, `FV-277 seed=${seed} P=${poll}`, async (env) => {
    const timeout = 5000;
    await readyOperations(env, r, { poll, timeout: timeout / 1000 });
    await env.advance(poll * 1000);
    for (let round = 0; round < 3; round += 1) {
      // Each event is the response of a pending read or the time its next read is due.
      const events = PATHS.map((path) => {
        const fails = oneFails ? path === failing : r.chance(0.5);
        const kind = fails ? r.pick([...FAILURE_NAMES, 'timeout']) : null;
        const entry = env.one(path);
        const at = kind === 'timeout' ? entry.at + timeout : env.now + 1 + r.int(timeout - 1);
        return { type: 'reply', path, kind, at };
      });
      const reread = [];
      while (events.length > 0) {
        events.sort((a, b) => a.at - b.at || (a.type === 'due' ? 1 : 0) - (b.type === 'due' ? 1 : 0));
        const event = events.shift();
        if (event.type === 'reply') {
          if (event.kind === 'timeout') {
            await env.advance(event.at - env.now);
          } else {
            if (event.at > env.now) await env.advance(event.at - env.now);
            const entry = env.one(event.path);
            if (event.kind) await env.failWith(entry, event.kind);
            else await env.reply(entry, 200, bodyFor(r, event.path, 1).body);
          }
          env.assert(env.pending(event.path).length === 0, `${event.path} still pending after settling`);
          events.push({ type: 'due', path: event.path, at: env.now + poll * 1000 });
        } else {
          // Events due in the same millisecond fire together, so the start time of the read tells whether P elapsed.
          if (event.at - 1 > env.now) await env.advance(event.at - 1 - env.now);
          if (env.now < event.at) {
            env.assert(env.pending(event.path).length === 0, `${event.path} read before P elapsed`);
            await env.advance(event.at - env.now);
          }
          const entry = env.one(event.path);
          env.assert(entry.at === event.at, `${event.path} read at ${entry.at}, expected ${event.at}`);
          reread.push(event.path);
        }
      }
      env.assert(reread.length === PATHS.length, `only ${reread.length} queries were read again`);
      // A re-read that started early may near its time limit while the others finish; answer and restart together.
      for (const path of PATHS) await env.reply(env.one(path), 200, bodyFor(r, path, 1).body);
      await env.advance(poll * 1000);
    }
  });
  hit(oneFails ? '277 277/B1' : '277');
}

// FV-278: only automatic reads carry the poll header.
async function pollHeader(r, seed, hit, assert, index) {
  const detail = index % 3 === 2;
  const id = sessionIdOf(r);
  let manualSeen = 0;
  let autoSeen = 0;
  let crossed = false;
  await withEnv(assert, `FV-278 seed=${seed} detail=${detail}`, async (env) => {
    const poll = 1 + r.int(5);
    const expect = (from, automatic) => {
      for (const entry of env.log.slice(from)) {
        const names = Object.keys(entry.headers).filter((name) => /relay-poll/i.test(name));
        if (automatic) {
          env.assert(entry.headers['X-Relay-Poll'] === '1', `automatic read ${entry.path} lacks the poll header`);
          autoSeen += 1;
        } else {
          env.assert(names.length === 0, `user read ${entry.path} carries the poll header`);
          manualSeen += 1;
        }
      }
    };
    const paths = detail ? [detailPath(id)] : PATHS;
    if (detail) await env.session(id);
    else await env.operations();
    expect(0, false);
    await env.reply(env.one(SESSION), 200, sessionBody({ poll }));
    expect(1, false);
    for (let step = 0; step < 30; step += 1) {
      const action = r.int(3);
      const mark = env.log.length;
      if (action === 0 && env.pending().length > 0) {
        const entry = r.pick(env.pending());
        const body = detail ? detailBody(sessionItemOf(r, id)) : bodyFor(r, entry.path, 1).body;
        if (r.chance(0.8)) await env.reply(entry, 200, body);
        else await env.failWith(entry, r.pick(['network', 'internal', 'garbage']));
        env.assert(env.log.length === mark, 'a response started a read by itself');
      } else if (action === 1) {
        await env.advance(r.pick([poll * 1000, poll * 1000, 500]));
        expect(mark, true);
      } else {
        const waiting = paths.some((path) => env.pending(path).some((entry) => entry.headers['X-Relay-Poll']));
        await env.click(env.$(detail ? '#session-refresh' : '#operations-refresh'));
        if (waiting) crossed = true;
        expect(mark, false);
      }
    }
  });
  // The boundary: a user refresh while an automatic read ran, with both kinds of reads in one case.
  hit(crossed && autoSeen > 0 && manualSeen > (detail ? 1 : PATHS.length) ? '278 278/B1' : '278');
}

// FV-279: after a 401 or a completed sign-out no protected data and no refresh remain.
async function endedHoldsNothing(r, seed, hit, assert, index) {
  const detail = index % 4 === 3;
  const how = index % 4 < 2 ? '401' : r.pick(['logout204', 'logout401', 'logout500', 'logoutNetwork']);
  const id = `secret-${sessionIdOf(r, 12)}`;
  let lateSuccess = false;
  await withEnv(assert, `FV-279 seed=${seed} detail=${detail} how=${how}`, async (env) => {
    const poll = 2 + r.int(5);
    let marks;
    if (detail) {
      const item = await readyDetail(env, r, id, { poll });
      marks = [id, socketText(item.viewer_address)];
    } else {
      const shown = await readyOperations(env, r, { poll, counts: [1 + r.int(3), 1 + r.int(3), 1 + r.int(3)] });
      marks = LIST_PATHS.flatMap((path) => shown[path]);
    }
    env.assert(marks.every((mark) => env.root.textContent.includes(mark)), 'setup does not show the data');
    await env.advance(poll * 1000);
    let outstanding = env.pending();
    env.assert(outstanding.length === (detail ? 1 : 4), `${outstanding.length} automatic reads`);
    if (!detail && r.chance(0.5)) {
      const early = r.pick(outstanding);
      await env.reply(early, 200, bodyFor(r, early.path, 1).body);
      outstanding = env.pending();
    }
    let expectedUrl = '/login/';
    let releaseBody;
    if (how === '401') {
      // A list response already received can finish decoding after a different
      // read ends the session. Keep the other requests cancellable.
      const denied = r.pick(outstanding);
      const list = outstanding.find((entry) => entry !== denied && LIST_PATHS.includes(entry.path));
      const bodyReady = new Promise((resolve) => { releaseBody = resolve; });
      list.reply(200, bodyFor(r, list.path, 2).body, bodyReady);
      await settle();
      await env.reply(denied, 401, { error: { code: 'unauthenticated' } });
    } else {
      await env.click(env.$(detail ? '#session-logout' : '#operations-logout'));
      const exit = env.one(SESSION, 'DELETE');
      // Responses that arrive while sign-out is running must not restart anything.
      for (const entry of outstanding.slice(0, r.int(outstanding.length + 1))) {
        const late = detail ? detailBody(sessionItemOf(r, id)) : bodyFor(r, entry.path, 1).body;
        await env.reply(entry, 200, late);
      }
      if (how === 'logout204') await env.reply(exit, 204, '');
      else if (how === 'logout401') await env.reply(exit, 401, {});
      else if (how === 'logout500') await env.reply(exit, 500, {});
      else {
        exit.fail();
        await settle();
      }
      if (how === 'logout500' || how === 'logoutNetwork') expectedUrl = '/login/?notice=logout-unconfirmed';
    }
    const sent = env.log.length;
    const gone = () => {
      env.assert(env.root.childElementCount === 0, `page content remains: ${env.root.textContent.slice(0, 80)}`);
      env.assert(env.log.length === sent, 'a request was sent after the session ended');
      env.assert(env.navigations.join() === expectedUrl, `navigation ${env.navigations}`);
    };
    gone();
    if (releaseBody) {
      releaseBody();
      await settle();
      gone();
      lateSuccess = true;
    }
    for (const entry of r.shuffle(env.pending())) {
      const late = detail ? detailBody(sessionItemOf(r, id)) : bodyFor(r, entry.path, 2).body;
      await env.reply(entry, 200, late);
      gone();
    }
    env.assert(env.timers.size === 0, `${env.timers.size} timers remain after the session ended`);
    await env.advance(poll * 10000);
    gone();
  });
  hit(how === '401' && lateSuccess && !detail ? '279 279/B1' : '279');
}

// FV-280: a failed read is not an empty success, and keeps the last data and its time.
async function failureKeepsData(r, seed, hit, assert, index) {
  const lang = r.pick(['en', 'ko']);
  const t = T[lang];
  // Every other case follows the boundary script on one list: empty success, failure, success.
  const scripted = index % 2 === 0 ? r.pick(LIST_PATHS) : null;
  const history = Object.fromEntries(PATHS.map((path) => [path, '']));
  await withEnv(assert, `FV-280 seed=${seed} lang=${lang}`, async (env) => {
    await env.operations(lang);
    await env.reply(env.one(SESSION), 200, sessionBody({ poll: 600 }));
    const data = Object.fromEntries(PATHS.map((path) => [path, null]));
    let lastSuccess = null;
    const check = (path, failed) => {
      const title = t.title[path];
      const expected = failed
        ? data[path]
          ? `${t.stale}|${t.failed}|${t.staleMessage}`
          : `|${t.failed}|${t.failedMessage}`
        : '||';
      env.assert(chrome(env, title) === expected, `${path} chrome "${chrome(env, title)}" expected "${expected}"`);
      const node = card(env, title);
      if (path === SUMMARY) {
        const values = [...node.querySelectorAll('.stat')].map((stat) => stat.querySelector('.stat-value').textContent);
        const waiting = data[path] ? data[path][0] : t.unavailable;
        env.assert(values[2] === waiting, `summary waiting count "${values[2]}" expected "${waiting}"`);
      } else if (data[path] === null) {
        env.assert(!node.querySelector('table'), `${path} shows a table without data`);
        env.assert(countBadge(node) === null, `${path} shows a count without data`);
      } else {
        env.assert(rowIds(node, path).join() === data[path].join(), `${path} rows ${rowIds(node, path)}`);
        env.assert(countBadge(node) === t.count(data[path].length), `${path} count ${countBadge(node)}`);
        const empty = node.querySelector('.data-table-empty td')?.textContent ?? null;
        env.assert(empty === (data[path].length === 0 ? t.empty[path] : null), `${path} empty text ${empty}`);
      }
      assertMeta(env, t, lastSuccess, path);
    };
    for (let round = 0; round < 6; round += 1) {
      if (round > 0) await env.click(env.$('#operations-refresh'));
      for (const path of r.shuffle(PATHS)) {
        await env.advance(1 + r.int(5000));
        const script = path === scripted && round < 3;
        const fails = script ? round === 1 : r.chance(0.4);
        const entry = env.one(path);
        if (fails) {
          await env.failWith(entry, r.pick(FAILURE_NAMES));
          history[path] += 'f';
        } else {
          const made = bodyFor(r, path, script && round === 0 ? 0 : r.int(3));
          await env.reply(entry, 200, made.body);
          data[path] = made.marks;
          lastSuccess = env.now;
          history[path] += made.marks.length === 0 ? 'e' : 's';
        }
        check(path, fails);
      }
    }
  });
  const boundary = LIST_PATHS.some((path) => /ef+[se]/.test(history[path]));
  hit(boundary ? '280 280/B1' : '280');
}

// FV-280 on the session detail screen: the last detail and its time survive failed reads.
async function detailFailureKeepsData(r, seed, hit, assert) {
  const lang = r.pick(['en', 'ko']);
  const t = T[lang];
  const id = sessionIdOf(r);
  await withEnv(assert, `FV-280 detail seed=${seed}`, async (env) => {
    await env.session(id, lang);
    await env.reply(env.one(SESSION), 200, sessionBody({ poll: 600 }));
    let shown = null;
    let lastSuccess = null;
    for (let round = 0; round < 6; round += 1) {
      if (round > 0) await env.click(env.$('#session-refresh'));
      await env.advance(1 + r.int(5000));
      const fails = r.chance(0.5);
      const entry = env.one(detailPath(id));
      if (fails) {
        await env.failWith(entry, r.pick(['network', 'internal', 'unavailable', 'garbage', 'shape']));
      } else {
        shown = sessionItemOf(r, id);
        await env.reply(entry, 200, detailBody(shown));
        lastSuccess = env.now;
      }
      const expected = fails
        ? shown
          ? `${t.stale}|${t.failed}|${t.staleMessage}`
          : `|${t.failed}|${t.failedMessage}`
        : '||';
      env.assert(chrome(env, t.info) === expected, `chrome "${chrome(env, t.info)}" expected "${expected}"`);
      const text = card(env, t.info).textContent;
      if (shown) env.assert(text.includes(socketText(shown.viewer_address)), 'last viewer address is gone');
      else env.assert(!card(env, t.info).querySelector('.fact'), 'values shown before any success');
      assertMeta(env, t, lastSuccess, `round ${round}`);
    }
  });
  hit('280');
}

// FV-281: an automatic read shows its busy state only after one second, and a settled read never shows it later.
async function delayedBusy(r, seed, hit, assert, index) {
  const lang = r.pick(['en', 'ko']);
  const t = T[lang];
  const detail = index % 3 === 2;
  const prior = index % 6 < 3 ? 'stale' : r.pick(['ok', 'failed']);
  const delay = index % 2 === 0 ? r.pick([0, 1, 400, 999]) : r.pick([0, 999, 1000, 1001, 2500]);
  const fails = index % 4 === 0 || r.chance(0.4);
  const id = sessionIdOf(r);
  const target = detail ? detailPath(id) : r.pick(PATHS);
  const title = detail ? t.info : t.title[target];
  await withEnv(assert, `FV-281 seed=${seed} prior=${prior} delay=${delay} fails=${fails}`, async (env) => {
    const all = detail ? [target] : PATHS;
    const good = (path) => (detail ? detailBody(sessionItemOf(r, id)) : bodyFor(r, path, 1).body);
    if (detail) await env.session(id, lang);
    else await env.operations(lang);
    await env.reply(env.one(SESSION), 200, sessionBody({ poll: 7 }));
    for (const path of all) {
      if (prior === 'failed') await env.failWith(env.one(path), 'internal');
      else await env.reply(env.one(path), 200, good(path));
    }
    if (prior === 'stale') {
      await env.click(env.$(detail ? '#session-refresh' : '#operations-refresh'));
      for (const path of all) await env.failWith(env.one(path), 'network');
    }
    await env.advance(7000);
    for (const path of all) if (path !== target) await env.reply(env.one(path), 200, good(path));
    const hasData = prior !== 'failed';
    const before = chrome(env, title);
    const beforeContent = card(env, title).querySelector('.card-content').innerHTML;
    const unchanged = (when) => {
      env.assert(chrome(env, title) === before, `${when}: chrome "${chrome(env, title)}" was "${before}"`);
      env.assert(card(env, title).querySelector('.card-content').innerHTML === beforeContent, `${when}: content`);
    };
    const busy = `${hasData ? t.refreshing : t.loading}||`;
    const entry = env.one(target);
    let elapsed = 0;
    const to = async (ms) => {
      await env.advance(ms - elapsed);
      elapsed = ms;
    };
    if (delay >= 1000) {
      await to(999);
      unchanged('999 ms');
      await to(1000);
      env.assert(chrome(env, title) === busy, `1000 ms: chrome "${chrome(env, title)}" expected "${busy}"`);
    }
    await to(delay);
    if (delay > 0 && delay < 1000) unchanged(`${delay} ms`);
    if (fails) await env.failWith(entry, r.pick(['network', 'internal', 'garbage']));
    else await env.reply(entry, 200, good(target));
    const settled = fails
      ? hasData
        ? `${t.stale}|${t.failed}|${t.staleMessage}`
        : `|${t.failed}|${t.failedMessage}`
      : '||';
    const check = (when) =>
      env.assert(chrome(env, title) === settled, `${when}: chrome "${chrome(env, title)}" expected "${settled}"`);
    check('settled');
    if (delay < 1000) {
      for (const ms of [999, 1000, 1001, 1999]) {
        if (ms > elapsed) {
          await to(ms);
          check(`${ms} ms after start`);
        }
      }
    }
  });
  hit(prior === 'stale' && fails && delay < 1000 ? '281 281/B1' : '281');
}

// FV-282: a refresh during an automatic read sends nothing for it, shows it busy at once, and drops the delay timer.
async function refreshShowsBusy(r, seed, hit, assert, index) {
  const lang = r.pick(['en', 'ko']);
  const t = T[lang];
  const detail = index % 3 === 2;
  const prior = r.pick(['ok', 'stale', 'failed']);
  const elapsed = index % 2 === 0 ? 999 : r.pick([0, 1, 500, 1000, 1500]);
  const id = sessionIdOf(r);
  await withEnv(assert, `FV-282 seed=${seed} prior=${prior} at=${elapsed}`, async (env) => {
    const all = detail ? [detailPath(id)] : PATHS;
    const titles = (path) => (detail ? t.info : t.title[path]);
    const good = (path) => (detail ? detailBody(sessionItemOf(r, id)) : bodyFor(r, path, 1).body);
    const refresh = () => env.$(detail ? '#session-refresh' : '#operations-refresh');
    if (detail) await env.session(id, lang);
    else await env.operations(lang);
    await env.reply(env.one(SESSION), 200, sessionBody({ poll: 7 }));
    for (const path of all) {
      if (prior === 'failed') await env.failWith(env.one(path), 'internal');
      else await env.reply(env.one(path), 200, good(path));
    }
    if (prior === 'stale') {
      await env.click(refresh());
      for (const path of all) await env.failWith(env.one(path), 'network');
    }
    await env.advance(7000);
    await env.advance(elapsed);
    const busy = `${prior === 'failed' ? t.loading : t.refreshing}||`;
    const mark = env.log.length;
    await env.click(refresh());
    env.assert(env.log.length === mark, `refresh sent ${env.log.slice(mark).map((entry) => entry.path)}`);
    for (const path of all) {
      env.assert(chrome(env, titles(path)) === busy, `${path} chrome "${chrome(env, titles(path))}"`);
    }
    const delayed = [...env.timers.values()].filter((timer) => timer.ms === 1000).length;
    env.assert(delayed === 0, `${delayed} busy delay timers survive the refresh`);
    await env.advance(2000);
    for (const path of all) {
      env.assert(chrome(env, titles(path)) === busy, `${path} chrome later "${chrome(env, titles(path))}"`);
      await env.reply(env.one(path), 200, good(path));
      env.assert(chrome(env, titles(path)) === '||', `${path} chrome after the response`);
    }
  });
  hit(elapsed === 999 ? '282 282/B1' : '282');
}

// FV-283: an address with an invalid session id starts no read and no terminate.
async function invalidId(r, seed, hit, assert, index) {
  const lang = r.pick(['en', 'ko']);
  const t = T[lang];
  const base = sessionIdOf(r, 1 + r.int(20));
  const insert = (part) => {
    const at = r.int(base.length + 1);
    return base.slice(0, at) + part + base.slice(at);
  };
  const kind = ['empty', 'undecodable', 'long', 'character', 'encodedCharacter', 'slash'][index % 6];
  const suffix = {
    empty: '',
    undecodable: insert(r.pick(['%zz', '%E0%A4%A', '%FF', '%C3', '%%'])),
    long: sessionIdOf(r, r.pick([65, 66, 80 + r.int(200)])),
    // Only characters a browser leaves unencoded in location.hash; the others arrive percent encoded.
    character: insert(r.pick(['.', '~', '!', ':', ';', '=', '&', ',', '?', '#', '(', '*', '+', '@', '$'])),
    encodedCharacter: insert(
      r.pick(['%20', '%2F', '%00', '%2E', '%3F', '%0A', '%3C', '%ED%95%9C', '%C3%A9', '%EF%BC%BF']),
    ),
    slash: insert('/'),
  }[kind];
  await withEnv(assert, `FV-283 seed=${seed} suffix=${JSON.stringify(suffix)}`, async (env) => {
    await env.router(`#/sessions/${suffix}`, lang);
    for (let step = 0; step < 5; step += 1) {
      env.assert(env.log.length === 0, `requests sent: ${env.log.map((entry) => entry.path)}`);
      env.assert(noticeTitle(env) === t.invalid, `notice ${noticeTitle(env)}`);
      env.assert(!env.$('#session-refresh'), 'refresh is offered');
      env.assert(!terminateButton(env), 'terminate is offered');
      if (step % 2 === 0) await env.advance(r.int(100000));
      else await changeLanguage(env, lang);
    }
  });
  hit(kind === 'empty' || kind === 'undecodable' ? '283 283/B1' : '283');
}

// The valid control of FV-283: ids of the contract format, also percent encoded, are read as written.
async function validId(r, seed, assert) {
  const id = sessionIdOf(r, r.pick([1, 64, 1 + r.int(64)]));
  const encoded = [...id]
    .map((char) => (r.chance(0.3) ? `%${char.charCodeAt(0).toString(16).padStart(2, '0')}` : char))
    .join('');
  await withEnv(assert, `FV-283 valid seed=${seed} id=${encoded}`, async (env) => {
    await env.router(`#/sessions/${encoded}`);
    await env.reply(env.one(SESSION), 200, sessionBody());
    env.one(detailPath(id));
  });
}

// FV-284: a detail response of an older generation changes nothing.
async function staleGenerationDropped(r, seed, hit, assert, index) {
  const id = sessionIdOf(r);
  const outcome = index % 3 === 0 ? 'completed' : r.pick(['terminateFailed', 'csrf', 'network', 'internal']);
  // When the older read arrives: before the terminate response, after it, or after the newer read.
  const order = outcome === 'completed' ? r.pick(['before', 'after']) : r.pick(['before', 'after', 'last']);
  const oldFails = order !== 'before' && r.chance(0.25);
  await withEnv(assert, `FV-284 seed=${seed} outcome=${outcome} order=${order}`, async (env) => {
    const marked = (kib) =>
      sessionItemOf(r, id, { bytes_viewer_to_target: kib * 1024, bytes_target_to_viewer: kib * 1024 });
    await readyDetail(env, r, id, { poll: 3, item: marked(111) });
    if (r.chance(0.5)) await env.advance(3000);
    else await env.click(env.$('#session-refresh'));
    const old = env.one(detailPath(id));
    await confirmTerminate(env);
    const post = env.one(`${detailPath(id)}/terminate`, 'POST');
    const view = () => env.$('.grid').innerHTML + env.$('.page-meta').textContent + String(noticeTitle(env));
    const deliverOld = async () => {
      await env.advance(1000);
      const before = view();
      const sent = env.log.length;
      if (oldFails) await env.failWith(old, r.pick(['network', 'internal', 'garbage']));
      else await env.reply(old, 200, detailBody(marked(999)));
      env.assert(!env.root.textContent.includes('999.0 KiB'), 'the older response was applied');
      env.assert(view() === before, 'the older response changed the page');
      env.assert(env.log.length === sent, 'the older response sent a request');
    };
    if (order === 'before') await deliverOld();
    if (outcome === 'completed') {
      await env.reply(post, 200, terminateBody(r, id));
    } else {
      await OUTCOMES[outcome].settle(env, post, r, id);
    }
    if (order === 'after') await deliverOld();
    if (outcome !== 'completed') {
      const fresh = env.pending(detailPath(id)).filter((entry) => entry !== old);
      env.assert(fresh.length === 1, `${fresh.length} reads follow the terminate`);
      await env.reply(fresh[0], 200, detailBody(marked(222)));
      env.assert(env.root.textContent.includes('222.0 KiB'), 'the newest read was not applied');
      if (order === 'last') await deliverOld();
    } else {
      env.assert(env.pending(detailPath(id)).every((entry) => entry === old), 'a read follows a completion');
    }
    env.assert(!env.root.textContent.includes('999.0 KiB'), 'the older response appears at the end');
  });
  hit(outcome === 'completed' && order === 'after' && !oldFails ? '284 284/B1' : '284');
}

// FV-285: a gone session leaves no detail data, no polling, no dialog, and focus on the list action.
async function goneIsFinal(r, seed, hit, assert, index) {
  const lang = r.pick(['en', 'ko']);
  const t = T[lang];
  const id = sessionIdOf(r, 20);
  const route = ['dialog404', 'auto404', 'manual404', 'reread404', 'terminated', 'already_closed', 'terminate404'][
    index % 7
  ];
  await withEnv(assert, `FV-285 seed=${seed} route=${route}`, async (env) => {
    const item = await readyDetail(env, r, id, { lang, poll: 3 });
    const notFound = { error: { code: 'not_found' } };
    const path = detailPath(id);
    if (route === 'dialog404') {
      if (r.chance(0.5)) await env.advance(3000);
      await env.click(terminateButton(env));
      env.assert(dialogOf(env).open, 'dialog did not open');
      if (env.pending(path).length === 0) await env.advance(3000);
      await env.reply(env.one(path), 404, notFound);
    } else if (route === 'auto404' || route === 'manual404') {
      if (route === 'auto404') await env.advance(3000);
      else await env.click(env.$('#session-refresh'));
      await env.reply(env.one(path), 404, notFound);
    } else {
      await confirmTerminate(env);
      const post = env.one(`${path}/terminate`, 'POST');
      if (route === 'reread404') {
        await OUTCOMES[r.pick(OUTCOME_NAMES)].settle(env, post, r, id);
        await env.reply(env.one(path), 404, notFound);
      } else if (route === 'terminate404') {
        await env.reply(post, 404, notFound);
      } else {
        await env.reply(post, 200, terminateBody(r, id, route));
      }
    }
    const sent = env.log.length;
    const gone = (when) => {
      const text = env.root.textContent;
      env.assert(!text.includes(socketText(item.viewer_address)), `${when}: viewer address remains`);
      env.assert(!text.includes(socketText(item.target_address)), `${when}: server address remains`);
      env.assert(!env.$('.fact') && !env.$('.direction-mark'), `${when}: detail values remain`);
      env.assert(noticeTitle(env) === t.notFound, `${when}: notice ${noticeTitle(env)}`);
      env.assert(!dialogOf(env).open, `${when}: dialog is open`);
      env.assert(terminateButton(env).disabled, `${when}: terminate is enabled`);
      env.assert(!env.$('#session-refresh'), `${when}: refresh is offered`);
      env.assert(env.log.length === sent, `${when}: a request was sent`);
    };
    gone('at once');
    env.assert(document.activeElement === env.$('.session-notice a'), 'focus is not on the list action');
    env.assert(env.pending().length === 0, 'a request is still pending');
    env.assert(env.timers.size === 0, `${env.timers.size} timers remain`);
    await env.advance(100000);
    await changeLanguage(env, lang === 'en' ? 'ko' : 'en');
    await changeLanguage(env, lang);
    gone('later');
  });
  hit(route === 'dialog404' ? '285 285/B1' : '285');
}

// FV-286: a pollable detail screen has a read running or scheduled P after the last one settled.
async function detailStaysPolled(r, seed, hit, assert, index) {
  const id = sessionIdOf(r);
  let boundary = false;
  await withEnv(assert, `FV-286 seed=${seed}`, async (env) => {
    const poll = 1 + r.int(5);
    const path = detailPath(id);
    await readyDetail(env, r, id, { poll });
    // Reads that settled, so the next one is due P later. Probing keeps the screen in the same state.
    const probe = async () => {
      if (env.pending(path).length > 0) return;
      const sent = env.log.length;
      await env.advance(poll * 1000);
      const started = env.log.slice(sent);
      env.assert(started.length === 1 && started[0].path === path, `no read P after settling (${started.length})`);
    };
    const failRead = () => env.failWith(env.one(path), r.pick(['network', 'internal', 'garbage', 'shape']));
    const terminate = async (name) => {
      // Reads of the generation that the confirmation drops must not count as the running read.
      const dropped = env.pending(path);
      await confirmTerminate(env);
      const token = env.pending(SESSION)[0];
      if (token && r.chance(0.3)) {
        // A failed token read sends nothing and still follows up with a detail read.
        await env.failWith(token, 'network');
      } else {
        if (token) await env.reply(token, 200, sessionBody({ poll }));
        await OUTCOMES[name].settle(env, env.one(`${path}/terminate`, 'POST'), r, id);
      }
      for (const entry of dropped) if (entry.pending) await env.failWith(entry, 'network');
    };
    for (let step = 0; step < 25; step += 1) {
      const forced = index % 2 === 0 && step === 0;
      const action = forced ? 5 : r.int(6);
      if (action === 0 && env.pending(path).length > 0) {
        await env.reply(env.one(path), 200, detailBody(sessionItemOf(r, id)));
      } else if (action === 1 && env.pending(path).length > 0) {
        await env.failWith(env.one(path), 'internal');
      } else if (action === 2) {
        await env.click(env.$('#session-refresh'));
      } else if (action === 3) {
        await env.advance(r.int(poll * 2000));
      } else if (action === 4) {
        await changeLanguage(env, r.pick(['en', 'ko']));
      } else if (action === 5 && !terminateButton(env).disabled) {
        await terminate(r.pick(OUTCOME_NAMES));
        if (forced || r.chance(0.5)) {
          env.assert(env.pending(path).length === 1, 'no follow-up read after an unfinished terminate');
          await failRead();
          boundary = true;
        }
      }
      await probe();
    }
  });
  hit(boundary ? '286 286/B1' : '286');
}

// FV-287: exactly one terminate per confirmation, for the confirmed session.
async function terminateConfirmedOnly(r, seed, hit, assert, index) {
  const ids = [sessionIdOf(r, 10), sessionIdOf(r, 11), sessionIdOf(r, 12)];
  const confirmed = [];
  let dropped = null;
  let boundary = false;
  await withEnv(assert, `FV-287 seed=${seed}`, async (env) => {
    await env.router('#/');
    const sent = () => terminatePosts(env).map((entry) => entry.path);
    const check = () => {
      const expected = confirmed.map((id) => `${detailPath(id)}/terminate`);
      env.assert(sent().join() === expected.join(), `terminate requests ${sent()} expected ${expected}`);
    };
    for (let step = 0; step < 8; step += 1) {
      const id = index % 2 === 0 ? ids[step % ids.length] : r.pick(ids);
      await env.go('#/');
      await env.go(`#/sessions/${id}`);
      await env.reply(env.pending(SESSION).at(-1), 200, sessionBody({ poll: 3 }));
      await env.reply(env.pending(detailPath(id)).at(-1), 200, detailBody(sessionItemOf(r, id)));
      check();
      const action = index % 2 === 0 ? ['cancel', 'confirm', 'gone', 'confirm'][step % 4] : r.pick(['cancel', 'confirm', 'gone', 'idle']);
      if (action === 'idle') continue;
      await env.click(terminateButton(env));
      env.assert(dialogOf(env).open, 'dialog did not open');
      env.assert(dialogOf(env).textContent.includes(id), 'dialog does not name the session');
      check();
      if (action === 'cancel') {
        await env.click(dialogButtons(env)[0]);
        env.assert(!dialogOf(env).open, 'cancel did not close the dialog');
        dropped = id;
      } else if (action === 'gone') {
        await env.advance(3000);
        await env.reply(env.pending(detailPath(id)).at(-1), 404, { error: { code: 'not_found' } });
        env.assert(!dialogOf(env).open, 'gone did not close the dialog');
        dropped = id;
      } else {
        await env.click(dialogButtons(env)[1]);
        confirmed.push(id);
        if (dropped !== null && dropped !== id) boundary = true;
        check();
        // A second press while the request runs must not send another one.
        await env.click(terminateButton(env));
        env.assert(!dialogOf(env).open, 'a second confirmation is possible while the request runs');
        const post = env.pending(`${detailPath(id)}/terminate`).at(-1);
        if (r.chance(0.6)) await OUTCOMES[r.pick(OUTCOME_NAMES)].settle(env, post, r, id);
      }
      await env.advance(r.int(10000));
      check();
    }
  });
  hit(boundary ? '287 287/B1' : '287');
}

// FV-288: after the screen is left or signed out no new terminate is sent.
async function noTerminateAfterLeave(r, seed, hit, assert, index) {
  const id = sessionIdOf(r, 16);
  const phase = ['tokenRefetch', 'tokenRefetch', 'dialogOpen', 'terminatePending', 'rereadPending'][index % 5];
  const leave =
    phase === 'dialogOpen' ? r.pick(['operations', 'otherSession']) : r.pick(['operations', 'otherSession', 'logout']);
  await withEnv(assert, `FV-288 seed=${seed} phase=${phase} leave=${leave}`, async (env) => {
    await env.router(`#/sessions/${id}`);
    await env.reply(env.one(SESSION), 200, sessionBody({ poll: 3 }));
    await env.reply(env.one(detailPath(id)), 200, detailBody(sessionItemOf(r, id)));
    let token = null;
    if (phase === 'tokenRefetch' || phase === 'rereadPending') {
      await confirmTerminate(env);
      await OUTCOMES.csrf.settle(env, env.one(`${detailPath(id)}/terminate`, 'POST'));
      if (phase === 'tokenRefetch') {
        await env.reply(env.one(detailPath(id)), 200, detailBody(sessionItemOf(r, id)));
        await confirmTerminate(env);
        token = env.one(SESSION);
      }
    } else if (phase === 'dialogOpen') {
      await env.click(terminateButton(env));
      env.assert(dialogOf(env).open, 'dialog did not open');
    } else {
      await confirmTerminate(env);
    }
    const posts = terminatePosts(env).length;
    env.assert(posts === (phase === 'dialogOpen' ? 0 : 1), `${posts} terminate requests before leaving`);
    if (leave === 'logout') await env.click(env.$('#session-logout'));
    else await env.go(leave === 'operations' ? '#/' : `#/sessions/${sessionIdOf(r, 9)}`);
    // Every request that is still open now answers successfully, in a random order.
    for (let round = 0; round < 4; round += 1) {
      for (const entry of r.shuffle(env.pending())) {
        if (!entry.pending) continue;
        if (entry.method === 'DELETE') await env.reply(entry, 204, '');
        else if (entry.method === 'POST') await OUTCOMES[r.pick(['csrf', 'network', 'terminateFailed'])].settle(env, entry);
        else if (entry.path === SESSION) await env.reply(entry, 200, sessionBody({ poll: 3 }));
        else if (entry.path.startsWith(`${ACTIVE}/`)) {
          await env.reply(entry, 200, detailBody(sessionItemOf(r, entry.path.slice(ACTIVE.length + 1))));
        } else await env.reply(entry, 200, bodyFor(r, entry.path, 0).body);
      }
      await env.advance(3000);
      env.assert(terminatePosts(env).length === posts, 'a terminate was sent after leaving');
    }
    if (token) env.assert(!token.pending, 'the token read was never answered');
  });
  hit(phase === 'tokenRefetch' ? '288 288/B1' : '288');
}

// FV-289: an unfinished terminate is not sent again before a detail read succeeds.
async function noResendBeforeReread(r, seed, hit, assert, index) {
  const id = sessionIdOf(r);
  const name = OUTCOME_NAMES[index % OUTCOME_NAMES.length];
  const failedReads = OUTCOMES[name].lost ? 1 + r.int(3) : r.int(4);
  const olderRead = r.chance(0.4);
  await withEnv(assert, `FV-289 seed=${seed} outcome=${name} failedReads=${failedReads}`, async (env) => {
    const path = detailPath(id);
    await readyDetail(env, r, id, { poll: 3 });
    let old = null;
    if (olderRead) {
      await env.advance(3000);
      old = env.one(path);
    }
    await confirmTerminate(env);
    await OUTCOMES[name].settle(env, env.one(`${path}/terminate`, 'POST'), r, id);
    const blocked = async (when) => {
      env.assert(terminateButton(env).disabled, `${when}: terminate is enabled`);
      await env.click(terminateButton(env));
      env.assert(!dialogOf(env).open, `${when}: the dialog opens`);
      env.assert(terminatePosts(env).length === 1, `${when}: terminate was sent again`);
    };
    await blocked('after the outcome');
    // A read that started before the terminate does not count.
    if (old?.pending) {
      await env.reply(old, 200, detailBody(sessionItemOf(r, id)));
      await blocked('after an older success');
    }
    const current = () => {
      const open = env.pending(path).filter((entry) => entry !== old);
      env.assert(open.length === 1, `${open.length} detail reads`);
      return open[0];
    };
    for (let attempt = 0; attempt < failedReads; attempt += 1) {
      await blocked('while the read runs');
      await env.failWith(current(), r.pick(['network', 'internal', 'garbage', 'shape']));
      await blocked('after a failed read');
      if (r.chance(0.5)) await env.click(env.$('.session-notice button'));
      else await env.advance(3000);
    }
    await blocked('before the successful read');
    await env.reply(current(), 200, detailBody(sessionItemOf(r, id)));
    env.assert(terminatePosts(env).length === 1, 'the successful read resent the terminate');
    await confirmTerminate(env);
    if (env.pending(SESSION).length > 0) await env.reply(env.one(SESSION), 200, sessionBody({ poll: 3 }));
    env.assert(terminatePosts(env).length === 2, 'a confirmed retry after the read was not sent');
  });
  hit(OUTCOMES[name].lost && failedReads > 0 ? '289 289/B1' : '289');
}

// FV-290: an explicit failure, an unknown result, and a rejection are told apart and never shown as completion.
async function outcomeNotices(r, seed, hit, assert, index) {
  const lang = r.pick(['en', 'ko']);
  const t = T[lang];
  const id = sessionIdOf(r);
  const names = [...OUTCOME_NAMES, 'completed', 'alreadyClosed'];
  const name = names[index % names.length];
  await withEnv(assert, `FV-290 seed=${seed} outcome=${name}`, async (env) => {
    const item = await readyDetail(env, r, id, { lang, poll: 3 });
    await confirmTerminate(env);
    const post = env.one(`${detailPath(id)}/terminate`, 'POST');
    env.assert(noticeTitle(env) === null, 'a notice shows before the response');
    if (name === 'completed' || name === 'alreadyClosed') {
      await env.reply(post, 200, terminateBody(r, id, name === 'completed' ? 'terminated' : 'already_closed'));
      env.assert(noticeTitle(env) === t.notFound, `completion notice ${noticeTitle(env)}`);
      return;
    }
    await OUTCOMES[name].settle(env, post, r, id);
    const expected = t[OUTCOMES[name].notice];
    const check = (when) => {
      env.assert(noticeTitle(env) === expected, `${when}: notice "${noticeTitle(env)}" expected "${expected}"`);
      env.assert(!env.root.textContent.includes(t.notFound), `${when}: shown as completed`);
      env.assert(env.root.textContent.includes(socketText(item.viewer_address)), `${when}: detail was removed`);
    };
    check('at the outcome');
    await env.failWith(env.one(detailPath(id)), 'network');
    check('after a failed read');
    await env.click(env.$('.session-notice button'));
    await env.reply(env.one(detailPath(id)), 200, detailBody(item));
    check('after a successful read');
  });
  hit(name === 'terminateFailed' || OUTCOMES[name]?.lost ? '290 290/B1' : '290');
}

// FV-348: each count badge equals the number of items of its own response.
async function countBadges(r, seed, hit, assert, index) {
  const lang = r.pick(['en', 'ko']);
  const counts = LIST_PATHS.map(() => r.pick([0, 0, 1, 2, 2 + r.int(12)]));
  if (index % 16 === 3) counts[r.int(3)] = 1000 + r.int(40);
  await withEnv(assert, `FV-348 seed=${seed} counts=${counts}`, async (env) => {
    await env.operations(lang);
    await env.reply(env.one(SESSION), 200, sessionBody({ poll: 600 }));
    for (const path of LIST_PATHS) env.assert(countBadge(card(env, T[lang].title[path])) === null, 'early badge');
    const marks = {};
    for (const path of r.shuffle(PATHS)) {
      const made = bodyFor(r, path, path === SUMMARY ? 0 : counts[LIST_PATHS.indexOf(path)]);
      marks[path] = made.marks;
      await env.reply(env.one(path), 200, made.body);
    }
    const check = (language) => {
      const t = T[language];
      for (const [position, path] of LIST_PATHS.entries()) {
        const node = card(env, t.title[path]);
        const n = counts[position];
        env.assert(countBadge(node) === t.count(n), `${path} badge ${countBadge(node)} for ${n}`);
        env.assert(rowIds(node, path).join() === marks[path].join(), `${path} rows differ`);
        const empty = node.querySelector('.data-table-empty td')?.textContent ?? null;
        env.assert(empty === (n === 0 ? t.empty[path] : null), `${path} empty text ${empty}`);
        env.assert(chrome(env, t.title[path]) === '||', `${path} shows ${chrome(env, t.title[path])}`);
      }
    };
    check(lang);
    const other = lang === 'en' ? 'ko' : 'en';
    await changeLanguage(env, other);
    check(other);
  });
  hit('348');
}

// FV-349: both transports and forwarded addresses are shown apart from socket addresses, unknown values as received.
async function transportsAndAddresses(r, seed, hit, assert) {
  const lang = r.pick(['en', 'ko']);
  const t = T[lang];
  const transport = () =>
    r.pick(['tcp', 'ws', 'wss', 'quic', 'TCP', 'constructor', `x-${r.text('abc<>&"', 1 + r.int(5))}`]);
  const forwarded = () =>
    r.chance(0.5) ? null : r.chance(0.5) ? `198.51.100.${1 + r.int(250)}` : `2001:db8:ffff::${1 + r.int(900)}`;
  const addresses = () => ({ viewer_forwarded_ip: forwarded(), target_forwarded_ip: forwarded() });
  const transports = () => ({ viewer_transport: transport(), target_transport: transport() });
  const waiting = Array.from({ length: 1 + r.int(4) }, (_, i) =>
    waitingItemOf(r, `w${i}`, { transport: transport(), forwarded_ip: forwarded() }),
  );
  const active = Array.from({ length: 1 + r.int(4) }, (_, i) =>
    sessionItemOf(r, `a${i}`, { ...transports(), ...addresses() }),
  );
  const closed = Array.from({ length: 1 + r.int(4) }, (_, i) =>
    closedItemOf(r, `c${i}`, { ...transports(), ...addresses() }),
  );
  const badges = (node) => [...node.querySelectorAll('.badge')].map((badge) => badge.textContent);
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  await withEnv(assert, `FV-349 seed=${seed}`, async (env) => {
    await env.operations(lang);
    await env.reply(env.one(SESSION), 200, sessionBody({ poll: 600 }));
    await env.reply(env.one(SUMMARY), 200, summaryBody(r));
    await env.reply(env.one(WAITING), 200, waitingBody(waiting));
    await env.reply(env.one(ACTIVE), 200, activeBody(active));
    await env.reply(env.one(CLOSED), 200, closedBody(closed));

    for (const [i, row] of dataRows(card(env, t.title[WAITING])).entries()) {
      const item = waiting[i];
      env.assert(same(badges(cell(row, 2)), [transportLabel(item.transport)]), `waiting transport ${badges(cell(row, 2))}`);
      const expected = [['', socketText(item.address)]];
      if (item.forwarded_ip !== null) expected.push([t.forwarded, item.forwarded_ip]);
      env.assert(same(labeledLines(cell(row, 3)), expected), `waiting address ${JSON.stringify(labeledLines(cell(row, 3)))}`);
    }
    const both = (item) => [transportLabel(item.viewer_transport), transportLabel(item.target_transport)];
    for (const [i, row] of dataRows(card(env, t.title[ACTIVE])).entries()) {
      const item = active[i];
      env.assert(same(badges(cell(row, 2)), both(item)), `active transports ${badges(cell(row, 2))}`);
      const expected = [
        [t.viewer, socketText(item.viewer_address)],
        [t.server, socketText(item.target_address)],
      ];
      env.assert(same(labeledLines(cell(row, 5)), expected), `active addresses ${JSON.stringify(labeledLines(cell(row, 5)))}`);
    }
    for (const [i, row] of dataRows(card(env, t.title[CLOSED])).entries()) {
      const item = closed[i];
      env.assert(same(badges(cell(row, 3)), both(item)), `closed transports ${badges(cell(row, 3))}`);
      const expected = [[t.viewer, socketText(item.viewer_address)]];
      if (item.viewer_forwarded_ip !== null) expected.push([t.viewerForwarded, item.viewer_forwarded_ip]);
      expected.push([t.server, socketText(item.target_address)]);
      if (item.target_forwarded_ip !== null) expected.push([t.serverForwarded, item.target_forwarded_ip]);
      env.assert(same(labeledLines(cell(row, 6)), expected), `closed addresses ${JSON.stringify(labeledLines(cell(row, 6)))}`);
    }
  });
  await withEnv(assert, `FV-349 detail seed=${seed}`, async (env) => {
    const item = active[0];
    await readyDetail(env, r, item.session_id, { lang, item });
    const facts = Object.fromEntries(
      [...env.root.querySelectorAll('.fact')].map((fact) => [
        fact.querySelector('dt').textContent,
        fact.querySelector('dd').textContent,
      ]),
    );
    const expected = {
      [t.viewerTransport]: transportLabel(item.viewer_transport),
      [t.serverTransport]: transportLabel(item.target_transport),
      [t.viewer]: socketText(item.viewer_address),
      [t.server]: socketText(item.target_address),
      [t.viewerForwarded]: item.viewer_forwarded_ip ?? undefined,
      [t.serverForwarded]: item.target_forwarded_ip ?? undefined,
    };
    for (const [label, value] of Object.entries(expected)) {
      env.assert(facts[label] === value, `detail ${label}: ${facts[label]} expected ${value}`);
    }
  });
  hit('349');
}

// FV-350: the logs link of a session detail or a closed entry opens the logs screen filtered to that session.
async function logsLinks(r, seed, hit, assert, index) {
  const lang = r.pick(['en', 'ko']);
  const t = T[lang];
  const fromDetail = index % 2 === 0;
  const ids = Array.from({ length: 2 + r.int(3) }, (_, i) =>
    i === 0 ? sessionIdOf(r, r.pick([1, 64, 2 + r.int(40)])) : sessionIdOf(r, 8 + i),
  );
  const id = fromDetail ? ids[0] : r.pick(ids);
  await withEnv(assert, `FV-350 seed=${seed} id=${id} detail=${fromDetail}`, async (env) => {
    await env.router(fromDetail ? `#/sessions/${id}` : '#/', lang);
    await env.reply(env.one(SESSION), 200, sessionBody({ poll: 600 }));
    let link;
    if (fromDetail) {
      await env.reply(env.one(detailPath(id)), 200, detailBody(sessionItemOf(r, id)));
      link = env.$('#session-view-logs');
    } else {
      await env.reply(env.one(SUMMARY), 200, summaryBody(r));
      await env.reply(env.one(WAITING), 200, waitingBody([]));
      await env.reply(env.one(ACTIVE), 200, activeBody([]));
      await env.reply(env.one(CLOSED), 200, closedBody(ids.map((value) => closedItemOf(r, value))));
      const row = dataRows(card(env, t.title[CLOSED]))[ids.indexOf(id)];
      link = row.querySelector('a[href*="/logs"]');
    }
    env.assert(link, 'no logs link');
    // The click stays in this document; the router receives the hash the link points to.
    let target = null;
    env.root.addEventListener('click', (event) => {
      const anchor = event.target.closest('a[href]');
      if (!anchor) return;
      event.preventDefault();
      target = new URL(anchor.href);
    });
    await env.click(link);
    env.assert(target && target.pathname === '/', `link leaves the dashboard: ${target}`);
    const mark = env.log.length;
    await env.go(target.hash);
    if (env.pending(SESSION).length > 0) await env.reply(env.one(SESSION), 200, sessionBody({ poll: 600 }));
    const reads = env.log.slice(mark).filter((entry) => entry.path.startsWith('/api/v1/logs'));
    env.assert(reads.length === 1, `${reads.length} log reads`);
    const query = new URL(reads[0].path, 'http://relay.invalid').searchParams;
    env.assert([...query.keys()].join() === 'session_id', `log filters ${reads[0].path}`);
    env.assert(query.get('session_id') === id, `log filter ${query.get('session_id')}`);
    const chip = env.$('.chip');
    env.assert(chip?.getAttribute('aria-label') === t.chip(id), `chip ${chip?.getAttribute('aria-label')}`);
  });
  hit('350');
}

// FV-351: close causes map to fixed labels and tones, unknown values stay raw, closed entries have no terminate.
async function closeCauses(r, seed, hit, assert) {
  const lang = r.pick(['en', 'ko']);
  const t = T[lang];
  const known = Object.keys(T.en.cause);
  const unknown = () =>
    r.pick([
      'relay_reset',
      'constructor',
      'toString',
      '__proto__',
      'hasOwnProperty',
      'PEER_EOF',
      `${r.pick(known)}_`,
      r.text('abcdefg_<>& ', 1 + r.int(20)),
    ]);
  const causes = r.shuffle([...known, unknown(), unknown()]);
  const label = (cause) => (known.includes(cause) ? t.cause[cause] : cause);
  const tone = (cause) => (Object.hasOwn(CAUSE_TONE, cause) ? CAUSE_TONE[cause] : 'neutral');
  const checkBadge = (env, badge, cause) => {
    env.assert(badge.textContent === label(cause), `${cause}: label "${badge.textContent}"`);
    env.assert(badge.dataset.tone === tone(cause), `${cause}: tone ${badge.dataset.tone}`);
  };
  await withEnv(assert, `FV-351 seed=${seed}`, async (env) => {
    for (const cause of causes) checkBadge(env, closeCauseBadge(COPY[lang], cause), cause);
    await env.operations(lang);
    await env.reply(env.one(SESSION), 200, sessionBody({ poll: 600 }));
    await env.reply(env.one(SUMMARY), 200, summaryBody(r));
    await env.reply(env.one(WAITING), 200, waitingBody([]));
    await env.reply(env.one(ACTIVE), 200, activeBody([]));
    const items = causes.map((cause, i) => closedItemOf(r, `c${i}`, { close_cause: cause }));
    await env.reply(env.one(CLOSED), 200, closedBody(items));
    const node = card(env, t.title[CLOSED]);
    const rows = dataRows(node);
    env.assert(rows.length === causes.length, `${rows.length} closed rows`);
    for (const [i, row] of rows.entries()) checkBadge(env, cell(row, 1).querySelector('.badge'), causes[i]);
    env.assert(node.querySelectorAll('button').length === 0, 'closed entries offer a button');
    const links = [...node.querySelectorAll('a')].map((anchor) => anchor.getAttribute('href'));
    env.assert(
      links.join() === causes.map((_, i) => `/#/logs?session_id=c${i}`).join(),
      `closed entry links ${links}`,
    );
  });
  hit('351');
}

export async function run({ hit, assert, extended }) {
  // Three times as many cases stay inside the runner's 90 second limit.
  const scale = extended ? 3 : 1;
  const properties = [
    [32, protectedAfterSession],
    [24, noOverlap],
    [18, polledAgain],
    [18, pollHeader],
    [32, endedHoldsNothing],
    [24, failureKeepsData],
    [8, detailFailureKeepsData],
    [36, delayedBusy],
    [24, refreshShowsBusy],
    [36, invalidId],
    [24, staleGenerationDropped],
    [28, goneIsFinal],
    [16, detailStaysPolled],
    [16, terminateConfirmedOnly],
    [30, noTerminateAfterLeave],
    [30, noResendBeforeReread],
    [36, outcomeNotices],
    [32, countBadges],
    [24, transportsAndAddresses],
    [20, logsLinks],
    [16, closeCauses],
  ];
  for (const [position, [cases, property]] of properties.entries()) {
    for (let index = 0; index < cases * scale; index += 1) {
      const seed = 0x5eed0000 + position * 10000 + index;
      await property(rng(seed), seed, hit, assert, index);
    }
  }
  const r = rng(0x1d);
  for (let index = 0; index < 12 * scale; index += 1) await validId(r, index, assert);
}
