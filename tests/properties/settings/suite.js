// FV-293~305·352~355: settings view/edit (SCR-004·005) property tests in a real browser.
// The product screens (mountSettings, mountRouter) run against an in-memory management API fixture.
// Expected values come from the adopted screen spec (docs/specs/dashboard.md) and the configuration contract,
// built by construction in the generators; nothing is read back from the product's own tables.
// Every assertion message carries `group#iteration`; generators are seeded per iteration, so a failure replays.
import { mountSettings } from '../../../web/dashboard/app/settings.js';
import { mountRouter } from '../../../web/dashboard/app/router.js';
import { createHistoryPacer } from '../../../web/dashboard/tests/history-fixture.js';

// ---- deterministic generation -------------------------------------------------------------------------------

function rng(seed) {
  let a = seed >>> 0;
  const next = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const int = (lo, hi) => lo + Math.floor(next() * (hi - lo + 1));
  const pick = (items) => items[int(0, items.length - 1)];
  const chance = (p) => next() < p;
  const shuffle = (items) => {
    const out = [...items];
    for (let i = out.length - 1; i > 0; i -= 1) {
      const j = int(0, i);
      [out[i], out[j]] = [out[j], out[i]];
    }
    return out;
  };
  const sample = (items, count) => shuffle(items).slice(0, count);
  return { next, int, pick, chance, shuffle, sample };
}

const hex = (r, n) => Array.from({ length: n }, () => r.int(0, 15).toString(16)).join('');
const revision = (r) => `sha256:${hex(r, 64)}`;
const clone = (value) => JSON.parse(JSON.stringify(value));
const stable = (value) => JSON.stringify(value, (_key, v) => (v && typeof v === 'object' && !Array.isArray(v) ?
  Object.fromEntries(Object.entries(v).sort(([a], [b]) => (a < b ? -1 : 1))) : v));
const same = (a, b) => stable(a) === stable(b);

// ---- contract data ------------------------------------------------------------------------------------------

// Full key order of the settings response (configuration contract 1.2).
const ORDERED_KEYS = `
admin.accounts_file admin.argon2.memory_kib admin.argon2.iterations admin.argon2.parallelism
relay.tcp_viewer.enabled relay.tcp_viewer.listen relay.tcp_viewer.allow
relay.tcp_server.enabled relay.tcp_server.listen relay.tcp_server.allow
relay.ws.listen relay.ws.trusted_proxies relay.ws.viewer.enabled relay.ws.viewer.allow relay.ws.viewer.allowed_origins
relay.ws.server.enabled relay.ws.server.allow relay.ws.server.allowed_origins
relay.wss.listen relay.wss.trusted_proxies relay.wss.cert_file relay.wss.key_file relay.wss.viewer.enabled
relay.wss.viewer.allow relay.wss.viewer.allowed_origins relay.wss.server.enabled relay.wss.server.allow
relay.wss.server.allowed_origins
relay.ticket.viewer.enabled relay.ticket.viewer.issuer relay.ticket.viewer.relay_host
relay.ticket.viewer.public_keys_file relay.ticket.viewer.max_lifetime_secs
relay.ticket.server.enabled relay.ticket.server.issuer relay.ticket.server.relay_host
relay.ticket.server.public_keys_file relay.ticket.server.max_lifetime_secs
relay.deny.sources
mode1.enabled mode1.allow_targets mode2.enabled
limits.relay_connections limits.admin_connections limits.waiting limits.buffer_bytes limits.ws_message_bytes
timeouts.handshake_secs timeouts.tls_upgrade_secs timeouts.wait_secs timeouts.connect_secs timeouts.close_secs
timeouts.shutdown_grace_secs
keepalive.tcp_idle_secs keepalive.tcp_interval_secs keepalive.tcp_probes keepalive.ws_ping_secs
keepalive.ws_pong_timeout_secs
management.listen management.cert_file management.key_file management.config_edit
management.login_limit.per_account management.login_limit.per_source management.login_limit.window_secs
management.login_limit.lockout_secs
management.session.idle_secs management.session.max_lifetime_secs dashboard.poll_secs
dashboard.query_timeout_secs recent_closed.max_entries recent_logs.max_entries
status.listen metrics.enabled log.output reload.settle_secs reload.poll_secs ip_info.country_db ip_info.asn_db
`.trim().split(/\s+/);

const DENY = 'relay.deny.sources';
const WAITING = 'limits.waiting';
const RELAY_LIMIT = 'limits.relay_connections';
const ROLES = ['viewer', 'server'];
const ALLOW_LISTS = ['relay.tcp_viewer.allow', 'relay.tcp_server.allow', 'relay.ws.viewer.allow',
  'relay.ws.server.allow', 'relay.wss.viewer.allow', 'relay.wss.server.allow'];
const PROXY_LISTS = ['relay.ws.trusted_proxies', 'relay.wss.trusted_proxies'];
const ORIGIN_LISTS = ['relay.ws.viewer.allowed_origins', 'relay.ws.server.allowed_origins',
  'relay.wss.viewer.allowed_origins', 'relay.wss.server.allowed_origins'];
const TARGETS = 'mode1.allow_targets';
const LIST_KEYS = [...ALLOW_LISTS, ...PROXY_LISTS, ...ORIGIN_LISTS, DENY, TARGETS];
const RANGES = {
  'limits.relay_connections': [2, 65535], 'limits.admin_connections': [1, 1024], 'limits.waiting': [1, 65535],
  'limits.buffer_bytes': [16384, 4194304], 'limits.ws_message_bytes': [65536, 16777216],
  'timeouts.handshake_secs': [1, 120], 'timeouts.tls_upgrade_secs': [1, 120], 'timeouts.wait_secs': [10, 86400],
  'timeouts.connect_secs': [1, 120], 'timeouts.close_secs': [1, 120], 'timeouts.shutdown_grace_secs': [0, 600],
  'keepalive.tcp_idle_secs': [10, 3600], 'keepalive.tcp_interval_secs': [1, 300], 'keepalive.tcp_probes': [1, 20],
  'keepalive.ws_ping_secs': [5, 300], 'keepalive.ws_pong_timeout_secs': [5, 300],
  'relay.ticket.viewer.max_lifetime_secs': [10, 600], 'relay.ticket.server.max_lifetime_secs': [10, 600],
};
const TICKET_STRINGS = ROLES.flatMap((role) => [`relay.ticket.${role}.issuer`, `relay.ticket.${role}.relay_host`]);
const TICKET_FLAGS = ROLES.map((role) => `relay.ticket.${role}.enabled`);
// SCR-005 screen order: six sections (DASH-035), contract key order inside each section.
const SCREEN_ORDER = [
  ...ALLOW_LISTS, ...PROXY_LISTS, ...ORIGIN_LISTS, DENY, TARGETS,
  ...ORDERED_KEYS.filter((key) => key.startsWith('limits.')),
  ...ORDERED_KEYS.filter((key) => key.startsWith('timeouts.')),
  ...ORDERED_KEYS.filter((key) => key.startsWith('keepalive.')),
  ...ROLES.flatMap((role) => ['enabled', 'issuer', 'relay_host', 'max_lifetime_secs']
    .map((name) => `relay.ticket.${role}.${name}`)),
];
const RELOADABLE_PATHS = ['relay.wss.cert_file', 'relay.wss.key_file', 'relay.ticket.viewer.public_keys_file',
  'relay.ticket.server.public_keys_file', 'management.cert_file', 'management.key_file'];

// Adopted CPY wording used as the oracle.
const WORDS = {
  ko: {
    empty: '빈 목록', null: '값 없음', dynamic: '재시작 없이 적용', restart: '재시작 필요', differs: '파일과 다름',
    previous: '이전 값', next: '새 값', added: '추가한 항목', removed: '뺀 항목', noChanges: '바뀐 설정이 없습니다.',
    emptyAllow: '빈 허용 목록은 해당 키가 검사하는 모든 새 접속·요청을 거절합니다.',
    emptyProxies: '빈 trusted_proxies 목록은 전달 헤더를 신뢰하지 않습니다. 소켓 상대 IP로 클라이언트 주소를 검사합니다.',
    emptyOrigins: '빈 allowed_origins 목록은 Origin이 있는 요청을 거절합니다. Origin이 없는 요청은 IP 검사를 하고, 그 역할에 접속 ticket 확인을 켰으면 ticket도 확인합니다.',
    denyChange: '예외: 차단 목록에 새로 넣거나 바꾼 항목에 해당하는 주소의 열린 세션과 대기 연결은 저장 직후 끊깁니다.',
    enableTicket: '접속 ticket 확인을 켜면 이 역할의 WS·WSS 업그레이드 요청 가운데 유효한 ticket이 없는 요청을 거절합니다. 기존 중계 세션은 계속 동작합니다.',
    line: (n, message) => `${n}줄: ${message}`,
    codes: {
      config_missing_key: '필수 설정 값이 없습니다.',
      config_type_mismatch: '설정 값의 자료형이 맞지 않습니다.',
      config_value_out_of_range: '설정 값이 허용 범위를 벗어났습니다.',
      config_relation_violated: '설정 키 사이의 관계를 만족하지 않습니다.',
      config_ip_item_invalid: 'IP·CIDR·범위 항목의 형식이 올바르지 않습니다.',
      config_ip_range_reversed: 'IP 범위의 시작 주소는 끝 주소 이하여야 합니다.',
      config_ip_range_family_mixed: 'IP 범위의 두 주소는 모두 IPv4이거나 모두 IPv6여야 합니다.',
      config_origin_invalid: 'Origin 항목의 형식이 올바르지 않습니다.',
      config_target_item_invalid: 'Mode I 대상 항목의 형식이 올바르지 않습니다.',
      config_deny_overlaps_proxy: '차단 항목이 신뢰 프록시 주소와 겹칩니다. 프록시 주소는 차단할 수 없습니다.',
    },
  },
  en: {
    empty: 'Empty list', null: 'No value', dynamic: 'Applies without restart', restart: 'Restart required',
    differs: 'Differs from file', previous: 'Previous value', next: 'New value', added: 'Added items',
    removed: 'Removed items', noChanges: 'No settings have changed.',
    emptyAllow: 'An empty allow list rejects all new connections or requests checked by this key.',
    emptyProxies: 'An empty trusted_proxies list does not trust forwarded headers. The socket peer IP is used as the client address.',
    emptyOrigins: 'An empty allowed_origins list rejects requests with Origin. Requests without Origin use the IP check, and also the ticket check when access tickets are on for the role.',
    denyChange: 'Exception: Open sessions and waiting connections from addresses covered by new or changed deny list entries are closed immediately after saving.',
    enableTicket: "Turning on access ticket checks rejects this role's WS and WSS upgrade requests that have no valid ticket. Existing relay sessions continue.",
    line: (n, message) => `Line ${n}: ${message}`,
    codes: {
      config_missing_key: 'A required setting value is missing.',
      config_type_mismatch: 'The setting value has an invalid type.',
      config_value_out_of_range: 'The setting value is outside its allowed range.',
      config_relation_violated: 'The relationship between setting keys is not valid.',
      config_ip_item_invalid: 'The IP, CIDR, or range item has an invalid format.',
      config_ip_range_reversed: 'The start address of an IP range must not exceed its end address.',
      config_ip_range_family_mixed: 'Both addresses in an IP range must be IPv4 or both must be IPv6.',
      config_origin_invalid: 'The Origin item has an invalid format.',
      config_target_item_invalid: 'The Mode I target item has an invalid format.',
      config_deny_overlaps_proxy: 'A deny entry overlaps a trusted proxy address. Proxy addresses cannot be blocked.',
    },
  },
};
const CODES = Object.keys(WORDS.ko.codes);

// ---- configuration and edit generators ----------------------------------------------------------------------

const POOLS = {
  ip: ['192.0.2.1', '192.0.2.10', '198.51.100.0/24', '198.51.100.7', '203.0.113.5-203.0.113.9', '203.0.113.9',
    '2001:db8::1', '2001:db8::/32', '10.0.0.0/8', '172.16.0.0/12'],
  origin: ['https://a.example', 'https://b.example:8443', 'http://c.example', 'https://d.example', 'null'],
  target: ['198.51.100.7:5900', '192.0.2.4:5901', '[2001:db8::4]:5900', 'vnc.example:5900', 'b.example:5902'],
};
const poolFor = (key) => (ORIGIN_LISTS.includes(key) ? POOLS.origin : key === TARGETS ? POOLS.target : POOLS.ip);

function randomText(r, bytes) {
  // Mixes 1-, 2-, 3- and 4-byte UTF-8 characters and fills exactly `bytes` bytes; spaces are allowed.
  const units = [['a', 1], ['Z', 1], ['7', 1], ['.', 1], ['-', 1], [' ', 1], ['é', 2], ['가', 3], ['😀', 4]];
  let out = '';
  let left = bytes;
  while (left > 0) {
    const [char, size] = r.pick(units.filter(([, n]) => n <= left));
    out += char;
    left -= size;
  }
  return out;
}

function randomConfig(r) {
  const values = new Map();
  for (const key of ORDERED_KEYS) {
    let value;
    if (LIST_KEYS.includes(key)) value = r.sample(poolFor(key), r.int(0, 3));
    else if (RANGES[key]) value = r.int(...RANGES[key]);
    else if (TICKET_FLAGS.includes(key)) value = r.chance(0.5);
    else if (TICKET_STRINGS.includes(key)) value = r.chance(0.3) ? null : `issuer-${hex(r, 4)}.example`;
    else if (key.endsWith('.enabled') || key === 'management.config_edit') value = true;
    else if (key.endsWith('.listen')) value = `127.0.0.1:${r.int(1024, 65535)}`;
    else if (key.startsWith('admin.argon2.') || key.startsWith('management.login_limit.') ||
      key.startsWith('management.session.') || key.startsWith('dashboard.') || key.endsWith('.max_entries') ||
      key.startsWith('reload.')) value = r.int(1, 9999);
    else if (key === 'log.output') value = 'stdout';
    else if (key.startsWith('ip_info.')) value = r.chance(0.5) ? null : `/settings/${key}.mmdb`;
    else value = `/settings/${key}-${hex(r, 4)}.pem`;
    values.set(key, value);
  }
  if (values.get(WAITING) > values.get(RELAY_LIMIT)) values.set(WAITING, values.get(RELAY_LIMIT));
  const items = ORDERED_KEYS.map((key) => {
    const editable = SCREEN_ORDER.includes(key);
    const item = { key, value: values.get(key), editable,
      reload: editable || RELOADABLE_PATHS.includes(key) ? 'dynamic' : 'restart' };
    if (RANGES[key]) [item.min, item.max] = RANGES[key];
    return item;
  });
  return {
    as_of: '2026-11-08T05:00:00.000Z', revision: revision(r), edit_enabled: true,
    file: { state: 'in_effect', config_keys: [], diagnostics: [] },
    last_reload: { at: '2026-11-08T04:59:00.000Z', result: 'applied', trigger: 'file_watch', config_keys: [] },
    items,
  };
}

const valueOf = (config, key) => config.items.find((item) => item.key === key).value;
// Text shown in an input for an execution value.
const rawOf = (value) => (Array.isArray(value) ? value.join('\n') : typeof value === 'boolean' ? value :
  value === null ? '' : String(value));

// List text with blank lines that must be ignored.
function withBlanks(r, items) {
  const lines = [];
  for (const item of items) {
    while (r.chance(0.25)) lines.push('');
    lines.push(item);
  }
  while (r.chance(0.2)) lines.push('');
  return lines.join('\n');
}

// A valid value that differs from the old one.
function changedValue(r, key, old) {
  if (LIST_KEYS.includes(key)) {
    const fresh = poolFor(key).filter((entry) => !old.includes(entry));
    const ops = [() => [...old, r.pick(fresh)]];
    if (old.length) {
      ops.push(() => old.slice(1), () => [], () => [r.pick(fresh), ...old.slice(1)]);
    }
    if (old.length > 1) ops.push(() => [...old.slice(1), old[0]]);
    return r.pick(ops)();
  }
  if (RANGES[key]) {
    const [lo, hi] = RANGES[key];
    const next = r.pick([lo, hi, r.int(lo, hi)]);
    return next === old ? (old === lo ? lo + 1 : lo) : next;
  }
  if (TICKET_FLAGS.includes(key)) return !old;
  const text = randomText(r, r.pick([1, 2, 256, r.int(1, 256)]));
  return text === old ? `${text.length < 200 ? text : ''}x` : text;
}

// Builds edits for `keys`; returns the raw input per key and the changes a correct screen must send.
function planEdits(r, config, keys, { blanks = true } = {}) {
  const next = new Map(keys.map((key) => [key, changedValue(r, key, valueOf(config, key))]));
  const current = (key) => next.get(key) ?? valueOf(config, key);
  if (current(WAITING) > current(RELAY_LIMIT)) {
    if (next.has(RELAY_LIMIT)) next.set(RELAY_LIMIT, current(WAITING));
    else next.set(WAITING, current(RELAY_LIMIT));
  }
  const raws = new Map();
  const changes = {};
  for (const [key, value] of next) {
    raws.set(key, Array.isArray(value) && blanks ? withBlanks(r, value) : rawOf(value));
    if (!same(value, valueOf(config, key))) changes[key] = value;
  }
  return { raws, changes };
}

// At least one key is changed for real, even after the waiting <= relay adjustment.
function someEdits(r, config, { must = [], extra = 3, blanks = true } = {}) {
  const pool = SCREEN_ORDER.filter((key) => key !== WAITING && key !== RELAY_LIMIT && !must.includes(key));
  const first = must.length ? [] : [r.pick(pool)];
  return planEdits(r, config, [...new Set([...first, ...must, ...r.sample(SCREEN_ORDER, r.int(0, extra))])], { blanks });
}

// ---- management API fixture ---------------------------------------------------------------------------------

const json = (status, body) => new Response(JSON.stringify(body), {
  status, headers: { 'Content-Type': 'application/json' },
});
const ok = (body) => json(200, body);
const fail = (status, code, extra = {}) => json(status, { error: { code, message: 'SERVER_MESSAGE', ...extra } });
const never = () => new Promise(() => {});
function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

function makeServer(config, { token = 'csrf-0', timeoutSecs = 30, ignoreAbort = false } = {}) {
  const calls = [];
  const world = {
    config, token, timeoutSecs, calls,
    session: () => ok({
      csrf_token: world.token,
      dashboard: { poll_secs: 60, query_timeout_secs: world.timeoutSecs, terminate_timeout_secs: 10 },
    }),
    get: () => ok(world.config),
    patch: (call) => ok({ as_of: world.config.as_of, result: 'applied', revision: world.config.revision,
      applied: Object.keys(call.body.changes) }),
    del: () => new Response(null, { status: 204 }),
    of: (kind) => calls.filter((call) => call.kind === kind),
    count: (kind) => calls.reduce((sum, call) => sum + (call.kind === kind ? 1 : 0), 0),
  };
  const kinds = { 'GET /api/v1/session': 'session', 'GET /api/v1/config': 'get', 'PATCH /api/v1/config': 'patch',
    'DELETE /api/v1/session': 'del' };
  world.request = (path, init = {}) => {
    const method = init.method ?? 'GET';
    const kind = kinds[`${method} ${path}`] ?? 'other';
    const call = { kind, path, method, headers: new Headers(init.headers), signal: init.signal,
      body: init.body ? JSON.parse(init.body) : null };
    calls.push(call);
    return new Promise((resolve, reject) => {
      const abort = () => reject(new DOMException('aborted', 'AbortError'));
      if (!ignoreAbort) {
        if (init.signal?.aborted) { abort(); return; }
        init.signal?.addEventListener('abort', abort, { once: true });
      }
      Promise.resolve().then(() => (kind === 'other' ? fail(404, 'not_found') : world[kind](call)))
        .then(resolve, reject);
    });
  };
  return world;
}

// ---- browser helpers ----------------------------------------------------------------------------------------

let channel = null;
const waiting = [];
const tick = () => new Promise((resolve) => { waiting.push(resolve); channel.port2.postMessage(0); });
async function settle(rounds = 6) {
  for (let i = 0; i < rounds; i += 1) await tick();
}

const host = () => document.getElementById('host');
const inputsOf = (root) => [...root.querySelectorAll('input[data-config-key], textarea[data-config-key]')];
const inputOf = (root, key) => inputsOf(root).find((node) => node.dataset.configKey === key) ?? null;
const button = (root, id) => root.querySelector(`#settings-${id}`);
const enabledButton = (root, id) => { const node = button(root, id); return node !== null && !node.disabled; };
const dialogOf = (root) => root.querySelector('dialog.dialog');
const dialogOpen = (root) => dialogOf(root)?.open === true;
const cancelOf = (root) => dialogOf(root).querySelector('.dialog-actions button:first-child');
const confirmOf = (root) => dialogOf(root).querySelector('.dialog-actions button:last-child');
const snapshot = (root) => inputsOf(root).map((node) =>
  [node.dataset.configKey, node.type === 'checkbox' ? node.checked : node.value]);
const serverRaws = (config) => SCREEN_ORDER.filter((key) => config.items.find((item) => item.key === key).editable)
  .map((key) => [key, rawOf(valueOf(config, key))]);
const fieldErrors = (root, key) => [...(root.querySelector(`[id="config-${key.replaceAll('.', '-')}-error"]`)
  ?.querySelectorAll('.config-field-error') ?? [])].map((node) => node.textContent);
const invalidKeys = (root) => inputsOf(root).filter((node) => node.getAttribute('aria-invalid') === 'true')
  .map((node) => node.dataset.configKey);

function type(root, key, raw) {
  const input = inputOf(root, key);
  if (!input) throw new Error(`missing input ${key}`);
  if (input.disabled) throw new Error(`input ${key} is disabled`);
  if (input.type === 'checkbox') {
    if (input.checked !== raw) input.click();
    return;
  }
  input.value = raw;
  input.dispatchEvent(new Event('input', { bubbles: true }));
}
const typeAll = (root, raws) => { for (const [key, raw] of raws) type(root, key, raw); };

function switchLanguage(root, lang) {
  const select = root.querySelector('#settings-language');
  select.value = lang;
  select.dispatchEvent(new Event('change', { bubbles: true }));
}

function lineRange(text, line) {
  const lines = text.split('\n');
  const start = lines.slice(0, line - 1).reduce((sum, value) => sum + value.length + 1, 0);
  return [start, start + lines[line - 1].length];
}

function changeCards(root) {
  return new Map([...dialogOf(root).querySelectorAll('.config-change')]
    .map((card) => [card.querySelector('.card-title').textContent, card]));
}
function comparison(card) {
  const out = {};
  let label = null;
  for (const child of card.querySelector('.config-body').children) {
    if (child.matches('.alert')) continue;
    if (child.matches('p.config-help')) { label = child.textContent; continue; }
    out[label] = child.matches('.config-value-list') ?
      [...child.querySelectorAll('.config-data')].map((node) => node.textContent) : child.textContent;
  }
  return out;
}

// ---- suite --------------------------------------------------------------------------------------------------

export async function run({ hit, assert, extended }) {
  const big = typeof extended === 'function' ? extended() : Boolean(extended);
  const rounds = (normal) => (big ? normal * 2 : normal);
  const pace = createHistoryPacer();
  channel = new MessageChannel();
  channel.port1.onmessage = () => waiting.shift()?.();
  const originalUrl = location.href;
  const originalLang = document.documentElement.lang;
  const originalTitle = document.title;
  // The navigation links point at `/#/...`; from path `/` they are same-document fragment navigations.
  history.replaceState(null, '', '/');
  const pageErrors = [];
  const onError = (event) => pageErrors.push(String(event.error ?? event.reason ?? event.message));
  window.addEventListener('error', onError);
  window.addEventListener('unhandledrejection', onError);
  const disposers = [];
  let tag = '';
  const check = (condition, message) => assert(Boolean(condition), `[${tag}] ${message}`);

  function cleanup() {
    while (disposers.length) disposers.pop()();
    host().replaceChildren();
  }

  async function until(ready, label, ms = 5000) {
    const deadline = performance.now() + ms;
    while (!ready()) {
      check(performance.now() < deadline, `timed out waiting for ${label}`);
      if (performance.now() >= deadline) throw new Error(`[${tag}] timed out waiting for ${label}`);
      await tick();
    }
  }

  function environment(server, lang, navigations) {
    const stored = new Map();
    return {
      request: server.request, preferredLanguages: [lang],
      storage: { getItem: (key) => stored.get(key) ?? null, setItem: (key, value) => stored.set(key, value) },
      navigate: (url, options = {}) => navigations.push({ url, options }),
    };
  }

  // Direct mount: navigation requests are recorded, the screen is not replaced.
  function mount(server, { edit = true, lang = 'ko', applied = null } = {}) {
    cleanup();
    const root = document.createElement('div');
    host().append(root);
    const navigations = [];
    const handle = mountSettings(root, environment(server, lang, navigations), { edit, applied });
    disposers.push(() => handle.dispose());
    return { root, navigations, handle };
  }

  // Routed mount: the real hash router owns entry, leaving and re-entry.
  async function route(server, { edit = true, lang = 'ko', historyChanges = 2 } = {}) {
    cleanup();
    // Normally one replaceState and one navigation by the mounted screen.
    await pace(historyChanges);
    const hash = edit ? '#/settings/edit' : '#/settings';
    history.replaceState(null, '', `/${hash}`);
    check(location.hash === hash, `browser did not enter ${hash}`);
    const root = document.createElement('div');
    host().append(root);
    const navigations = [];
    const handle = mountRouter(root, environment(server, lang, navigations));
    disposers.push(() => handle.dispose());
    return { root, navigations };
  }

  async function loaded(root, label = 'editable screen') {
    await until(() => enabledButton(root, 'review'), label);
  }
  async function idle(root) {
    await until(() => enabledButton(root, 'refresh'), 'read/save to finish');
  }
  async function review(root) {
    button(root, 'review').click();
    check(dialogOpen(root), 'review dialog opens');
  }
  async function apply(root, server) {
    const before = server.count('patch');
    await review(root);
    confirmOf(root).click();
    await until(() => server.count('patch') === before + 1, 'PATCH');
  }
  // No way left to edit or apply.
  function noEditing(root, label) {
    check(inputsOf(root).length === 0, `${label}: no inputs`);
    check(!enabledButton(root, 'review'), `${label}: no review action`);
    check(!dialogOpen(root), `${label}: no open dialog`);
  }

  // ---- FV-293: one config read at a time --------------------------------------------------------------------
  async function singleRead() {
    for (let i = 0; i < rounds(24); i += 1) {
      tag = `293#${i}`;
      const r = rng(29300 + i);
      const server = makeServer(randomConfig(r));
      const sessionGate = deferred();
      const getGate = deferred();
      const firstSession = server.session;
      server.session = () => sessionGate.promise.then(firstSession);
      server.get = () => getGate.promise.then(() => ok(server.config));
      const edit = r.chance(0.6);
      const lang = r.pick(['ko', 'en']);
      const { root } = mount(server, { edit, lang });
      const releaseAt = r.int(0, 5);
      let language = lang;
      for (let step = 0; step < 8; step += 1) {
        if (step === releaseAt) sessionGate.resolve();
        const action = step === 0 ? 'refresh' : r.pick(['refresh', 'refresh', 'language', 'wait']);
        if (action === 'refresh') button(root, 'refresh').click();
        else if (action === 'language') { language = language === 'ko' ? 'en' : 'ko'; switchLanguage(root, language); }
        await settle(r.int(1, 3));
        check(server.count('session') === 1, `session reads while entering: ${server.count('session')}`);
        check(server.count('get') === (step >= releaseAt ? 1 : 0), `config reads while entering: ${server.count('get')}`);
      }
      getGate.resolve();
      await idle(root);
      await settle();
      check(server.count('get') === 1 && server.count('session') === 1, 'no queued read after the entry read');
      // A manual reload in flight blocks further reloads too.
      const second = deferred();
      server.get = () => second.promise.then(() => ok(server.config));
      for (let k = r.int(2, 5); k > 0; k -= 1) {
        button(root, 'refresh').click();
        if (r.chance(0.4)) { language = language === 'ko' ? 'en' : 'ko'; switchLanguage(root, language); }
        await settle(2);
        check(server.count('get') === 2, `one reload in flight, got ${server.count('get') - 1}`);
      }
      second.resolve();
      await idle(root);
      await settle();
      check(server.count('get') === 2 && server.count('session') === 1, 'reload did not repeat');
      hit('293 293/B1');
    }
  }

  // ---- FV-294: edit permission = enabled && revision && file state ------------------------------------------
  async function editPermission() {
    const states = ['in_effect', 'pending', 'restart_required', 'invalid', 'unreadable'];
    let index = 0;
    for (let repeat = 0; repeat < rounds(1); repeat += 1) {
      for (const enabled of [true, false]) {
        for (const hasRevision of [true, false]) {
          for (const state of states) {
            for (const edit of [true, false]) {
              tag = `294#${index} enabled=${enabled} revision=${hasRevision} state=${state} edit=${edit}`;
              const r = rng(29400 + index);
              index += 1;
              const config = randomConfig(r);
              config.edit_enabled = enabled;
              if (!hasRevision) config.revision = null;
              config.file = { state, config_keys: state === 'restart_required' ? ['management.listen'] : [],
                diagnostics: [] };
              const allowed = enabled && hasRevision && (state === 'in_effect' || state === 'pending');
              const server = makeServer(config);
              const { root, navigations } = await route(server, { edit, lang: r.pick(['ko', 'en']) });
              await until(() => server.count('get') === 1, 'config read');
              await idle(root);
              if (edit) {
                check(inputsOf(root).length === (allowed ? SCREEN_ORDER.length : 0),
                  `inputs ${inputsOf(root).length} for allowed=${allowed}`);
                check(enabledButton(root, 'review') === allowed, 'review action follows permission');
              } else {
                check(enabledButton(root, 'edit') === allowed, 'edit entry follows permission');
                check(inputsOf(root).length === 0, 'view has no inputs');
                button(root, 'edit').click();
                await settle();
                check((location.hash === '#/settings/edit') === allowed, 'edit navigation follows permission');
              }
              check(navigations.length === 0, 'stays in the application');
              hit(edit && (!enabled || !hasRevision) ? '294 294/B1' : '294');
            }
          }
        }
      }
    }
  }

  // ---- FV-295: never save from a config whose re-read failed ------------------------------------------------
  async function staleAfterFailedRead() {
    const failures = [
      () => fail(500, 'internal_error'),
      () => Promise.reject(new TypeError('network')),
      () => new Response('<html>', { status: 200 }),
      () => ok({ items: 'no' }),
      () => new Response('bad gateway', { status: 502 }),
      never,
    ];
    for (let i = 0; i < rounds(18); i += 1) {
      tag = `295#${i}`;
      const r = rng(29500 + i);
      // The timeout failure costs a full second, so only a few cases use it.
      const kind = i < 2 ? failures.length - 1 : r.int(0, failures.length - 2);
      const server = makeServer(randomConfig(r), { timeoutSecs: kind === failures.length - 1 ? 1 : 30 });
      const edit = i % 3 !== 2;
      const lang = r.pick(['ko', 'en']);
      const { root, navigations } = mount(server, { edit, lang });
      if (edit) await loaded(root);
      else await until(() => enabledButton(root, 'edit'), 'view loaded');
      const plan = edit ? someEdits(r, server.config) : null;
      if (plan) typeAll(root, plan.raws);
      server.get = failures[kind];
      button(root, 'refresh').click();
      await until(() => server.count('get') === 2 && enabledButton(root, 'refresh'), 'failed read');
      const retries = () => {
        if (edit) {
          check(!enabledButton(root, 'review'), 'review disabled after failed read');
          button(root, 'review').click();
          check(!dialogOpen(root), 'no confirm dialog from the stale config');
        } else {
          check(!enabledButton(root, 'edit'), 'edit disabled after failed read');
          button(root, 'edit').click();
          check(navigations.length === 0, 'no edit entry from the stale config');
        }
        check(server.count('patch') === 0, 'no PATCH from the stale config');
      };
      retries();
      switchLanguage(root, lang === 'ko' ? 'en' : 'ko');
      retries();
      // A second failed attempt keeps it blocked.
      if (r.chance(0.4) && kind !== failures.length - 1) {
        button(root, 'refresh').click();
        await until(() => server.count('get') === 3 && enabledButton(root, 'refresh'), 'second failed read');
        retries();
      }
      // Success replaces execution values and revision; old input is gone.
      const next = randomConfig(r);
      server.config = next;
      server.get = () => ok(server.config);
      const reads = server.count('get');
      button(root, 'refresh').click();
      await until(() => server.count('get') === reads + 1 && enabledButton(root, 'refresh'), 'recovery read');
      if (edit) {
        check(same(snapshot(root), serverRaws(next)), 'inputs show the newly read values');
        const fresh = someEdits(r, next);
        typeAll(root, fresh.raws);
        await apply(root, server);
        const [sent] = server.of('patch');
        check(sent.body.revision === next.revision, 'PATCH uses the newly read revision');
        check(same(sent.body.changes, fresh.changes), 'PATCH holds only changes against the newly read values');
        hit('295 295/B1');
      } else {
        check(enabledButton(root, 'edit'), 'edit available again');
        hit('295');
      }
    }
  }

  // ---- FV-296: input errors block the dialog and focus the first one ----------------------------------------
  async function inputErrors() {
    const integerKeys = SCREEN_ORDER.filter((key) => RANGES[key]);
    for (let i = 0; i < rounds(60); i += 1) {
      tag = `296#${i}`;
      const r = rng(29600 + i);
      const config = randomConfig(r);
      const server = makeServer(config);
      const lang = r.pick(['ko', 'en']);
      const { root } = mount(server, { lang });
      await loaded(root);
      // Valid edits elsewhere must not let the dialog open.
      const good = someEdits(r, config, { extra: 2 });
      const bad = new Map();
      const badLine = new Map();
      let boundary = false;
      const mode = i % 4;
      if (mode === 0) {
        // Waiting limit above the total limit, both values inside their own ranges.
        const total = r.int(2, 65534);
        bad.set(RELAY_LIMIT, null);
        good.raws.set(RELAY_LIMIT, String(total));
        good.raws.delete(WAITING);
        bad.set(WAITING, String(r.pick([total + 1, r.int(total + 1, 65535)])));
        bad.delete(RELAY_LIMIT);
        boundary = true;
      } else if (mode === 1) {
        const key = r.pick(TICKET_STRINGS);
        bad.set(key, r.pick(['a'.repeat(257), `${'가'.repeat(85)}ab`, `${'😀'.repeat(64)}a`, randomText(r, 257)]));
        boundary = true;
      }
      for (let n = r.int(mode < 2 ? 0 : 1, 3); n > 0; n -= 1) {
        const key = r.pick(SCREEN_ORDER.filter((k) => !TICKET_FLAGS.includes(k) && !bad.has(k) &&
          !(mode === 0 && k === RELAY_LIMIT)));
        if (LIST_KEYS.includes(key)) {
          const space = r.pick([' ', '\t', '\u00a0', '\u3000']);
          const broken = r.pick([space, `${space}192.0.2.1`, `192.0.2.1${space}`, `192.0.${space}2.1`]);
          const lines = [];
          for (let k = r.int(0, 4); k > 0; k -= 1) lines.push(r.pick(['', '192.0.2.9', 'https://a.example']));
          badLine.set(key, lines.length + 1);
          lines.push(broken);
          if (r.chance(0.4)) lines.push('', broken);
          bad.set(key, lines.join('\n'));
        } else if (integerKeys.includes(key)) {
          const [lo, hi] = RANGES[key];
          // A total limit below the waiting limit would add a second, relation, error.
          const below = key === RELAY_LIMIT ? [] : [String(lo - 1)];
          bad.set(key, r.pick(['', '1.5', '1e2', 'abc', '0x10', '12a', String(hi + 1), ...below]));
        } else {
          bad.set(key, r.pick(['', 'a'.repeat(257)]));
          // An execution value of null left empty is unchanged, not an error.
          if (bad.get(key) === '' && valueOf(config, key) === null) bad.set(key, 'a'.repeat(257));
          if (bad.get(key).length > 256) boundary = true;
        }
      }
      const raws = new Map([...good.raws, ...bad]);
      // Keep the waiting relation valid unless it is the error under test.
      if (mode !== 0 && (raws.has(RELAY_LIMIT) || raws.has(WAITING)) && !bad.has(WAITING) && !bad.has(RELAY_LIMIT)) {
        raws.delete(RELAY_LIMIT);
        raws.delete(WAITING);
      }
      if (mode !== 0 && bad.has(RELAY_LIMIT)) raws.delete(WAITING);
      if (mode !== 0 && bad.has(WAITING) && !bad.has(RELAY_LIMIT)) raws.delete(RELAY_LIMIT);
      // Text into the integer list above may push waiting over the total; that is then also an error on waiting.
      const relationAlso = /^\d+$/.test(bad.get(WAITING) ?? '') && !bad.has(RELAY_LIMIT) && mode !== 0 &&
        Number(bad.get(WAITING)) > valueOf(config, RELAY_LIMIT);
      typeAll(root, raws);
      button(root, 'review').click();
      await settle(2);
      const expected = SCREEN_ORDER.filter((key) => bad.has(key));
      check(!dialogOpen(root), `no dialog with errors ${expected}${relationAlso ? ' (relation)' : ''}`);
      check(server.count('patch') === 0, 'no PATCH');
      check(same(invalidKeys(root), expected), `invalid fields ${invalidKeys(root)} expected ${expected}`);
      for (const key of expected) check(fieldErrors(root, key).length > 0, `${key} has an error message`);
      const first = inputOf(root, expected[0]);
      check(document.activeElement === first, `focus on first error ${expected[0]}, got ${document.activeElement?.id}`);
      if (badLine.has(expected[0])) {
        const range = lineRange(bad.get(expected[0]), badLine.get(expected[0]));
        check(same([first.selectionStart, first.selectionEnd], range), 'first bad line selected');
      }
      // Fixing the input opens the dialog again.
      const original = new Map(serverRaws(config));
      typeAll(root, [...raws.keys()].map((key) => [key, original.get(key)]));
      await review(root);
      check(server.count('patch') === 0, 'no PATCH before confirmation');
      hit(boundary ? '296 296/B1' : '296');
    }
  }

  // ---- FV-297: cancelling the review keeps input and sends nothing ------------------------------------------
  async function cancelReview() {
    check(typeof HTMLDialogElement.prototype.requestClose === 'function', 'requestClose (Escape path) exists');
    for (let i = 0; i < rounds(24); i += 1) {
      tag = `297#${i}`;
      const r = rng(29700 + i);
      const config = randomConfig(r);
      const server = makeServer(config);
      const lang = r.pick(['ko', 'en']);
      const { root, navigations } = mount(server, { lang });
      await loaded(root);
      const deny = i % 2 === 0;
      const plan = someEdits(r, config, { must: deny ? [DENY] : [] });
      typeAll(root, plan.raws);
      const before = snapshot(root);
      const shown = [];
      const escape = [];
      for (let k = 0; k < 3; k += 1) {
        button(root, 'review').focus();
        await review(root);
        shown.push([...changeCards(root).keys()].sort());
        escape.push(k === 0 ? i % 4 < 2 : r.chance(0.5));
        const dialog = dialogOf(root);
        // requestClose() runs the browser's close-request path that Escape uses: `cancel`, then `close`.
        if (escape[k]) dialog.requestClose();
        else cancelOf(root).click();
        await until(() => !dialog.open && document.activeElement === button(root, 'review'),
          'dialog closed and focus back on the review button');
        await settle(2);
        check(server.count('patch') === 0, 'cancel sends no PATCH');
        check(navigations.length === 0, 'cancel stays on the screen');
        check(same(snapshot(root), before), 'cancel keeps every input');
      }
      for (const keys of shown) check(same(keys, Object.keys(plan.changes).sort()), 'each review shows the edits');
      hit(deny && escape[0] ? '297 297/B1' : '297');
    }
  }

  // ---- FV-298: leaving without saving discards input --------------------------------------------------------
  const LEAVE = ['cancel', 'view', '/#/metrics', '/#/sources', '/#/logs', '/#/settings', 'back'];
  async function leaveWith(root, how) {
    if (how === 'cancel') button(root, 'cancel').click();
    else if (how === 'view') button(root, 'view').click();
    else if (how === 'back') history.back();
    else root.querySelector(`nav a[href="${how}"]`).click();
  }
  async function leaveDiscards() {
    for (let i = 0; i < rounds(28); i += 1) {
      tag = `298#${i}`;
      const r = rng(29800 + i);
      const config = randomConfig(r);
      const server = makeServer(config);
      const how = LEAVE[i % LEAVE.length];
      // `back` needs a previous entry, so it enters through the view screen's edit button.
      // Entry, optional edit, leave, re-entry and apply.
      const { root, navigations } = await route(server, {
        edit: how !== 'back', lang: r.pick(['ko', 'en']), historyChanges: 5,
      });
      if (how === 'back') {
        await until(() => enabledButton(root, 'edit'), 'view loaded');
        button(root, 'edit').click();
      }
      await loaded(root);
      const plan = someEdits(r, config);
      typeAll(root, plan.raws);
      if (r.chance(0.5)) { await review(root); cancelOf(root).click(); }
      const reads = server.count('get');
      await leaveWith(root, how);
      await until(() => location.hash !== '#/settings/edit' && inputsOf(root).length === 0, `left by ${how}`);
      await settle();
      check(!root.querySelector('#settings-review') && !dialogOpen(root), 'edit screen removed');
      check(server.count('patch') === 0, `no PATCH on leave by ${how}`);
      // Re-enter: a fresh read, fields hold execution values.
      history.pushState(null, '', '/#/settings/edit');
      window.dispatchEvent(new HashChangeEvent('hashchange'));
      await loaded(root, 're-entry');
      check(server.count('get') > reads, 're-entry reads the configuration again');
      check(same(snapshot(root), serverRaws(config)), 'no discarded input comes back');
      await review(root);
      check(changeCards(root).size === 0, 'nothing pending to apply');
      confirmOf(root).click();
      await until(() => location.hash === '#/settings', 'no-change apply leaves');
      await settle();
      check(server.count('patch') === 0 && navigations.length === 0, 'discarded input is never sent');
      hit(how === '/#/metrics' ? '298 298/B1' : '298');
    }
  }

  // ---- FV-299: no real change, no PATCH ---------------------------------------------------------------------
  async function noChangeNoPatch() {
    for (let i = 0; i < rounds(32); i += 1) {
      tag = `299#${i}`;
      const r = rng(29900 + i);
      const config = randomConfig(r);
      const server = makeServer(config);
      const { root, navigations } = mount(server, { lang: r.pick(['ko', 'en']) });
      await loaded(root);
      const original = new Map(serverRaws(config));
      if (i > 0) {
        // Edit and revert, or re-type the same value in another spelling.
        for (const key of r.sample(SCREEN_ORDER, r.int(1, 10))) {
          const old = valueOf(config, key);
          if (TICKET_FLAGS.includes(key)) {
            type(root, key, !old);
            type(root, key, old);
          } else if (LIST_KEYS.includes(key)) {
            type(root, key, 'changed');
            type(root, key, r.chance(0.5) ? `\n\n${old.join('\n\n')}\n` : withBlanks(r, old));
          } else if (RANGES[key]) {
            type(root, key, String(RANGES[key][0]));
            type(root, key, r.chance(0.5) ? `00${old}` : String(old));
          } else {
            type(root, key, 'changed');
            type(root, key, original.get(key));
          }
        }
      }
      await review(root);
      check(changeCards(root).size === 0, `no change entries: ${[...changeCards(root).keys()]}`);
      check(dialogOf(root).textContent.includes(WORDS[root.querySelector('#settings-language').value].noChanges),
        'dialog says nothing changed');
      confirmOf(root).click();
      await until(() => navigations.length === 1, 'return to view');
      await settle();
      check(server.count('patch') === 0, 'no PATCH without changes');
      check(navigations[0].url === '/#/settings' && navigations[0].options.applied === 0, 'view with 0 applied');
      hit('299 299/B1');
    }
  }

  // ---- FV-300: exactly one PATCH with the reviewed changes and the read revision ----------------------------
  async function applyOnce() {
    for (let i = 0; i < rounds(30); i += 1) {
      tag = `300#${i}`;
      const r = rng(30000 + i);
      const token = `csrf-${hex(r, 12)}`;
      const server = makeServer(randomConfig(r), { token });
      const lang = r.pick(['ko', 'en']);
      const { root, navigations } = mount(server, { lang });
      await loaded(root);
      if (r.chance(0.4)) {
        // A newer read supplies the revision that must be sent.
        server.config = randomConfig(r);
        button(root, 'refresh').click();
        await until(() => server.count('get') === 2 && enabledButton(root, 'review'), 'second read');
      }
      const readRevision = server.config.revision;
      const plan = someEdits(r, server.config);
      typeAll(root, plan.raws);
      const otherAdmin = i % 3 === 0;
      if (otherAdmin) server.config = { ...server.config, revision: revision(r) };
      const gate = deferred();
      const accept = server.patch;
      server.patch = (call) => gate.promise.then(() => (call.body.revision === server.config.revision ?
        accept(call) : fail(409, 'config_conflict')));
      await review(root);
      const confirm = confirmOf(root);
      confirm.click();
      await until(() => server.count('patch') === 1, 'PATCH');
      for (let k = r.int(2, 6); k > 0; k -= 1) {
        const again = r.pick(['review', 'refresh', 'confirm', 'language']);
        if (again === 'confirm') confirm.click();
        else if (again === 'language') switchLanguage(root, r.pick(['ko', 'en']));
        else button(root, again)?.click();
        await settle(1);
        check(server.count('patch') === 1, `one PATCH while saving (${again})`);
        check(!dialogOpen(root), 'no second confirmation while saving');
        check(inputsOf(root).every((node) => node.disabled), 'inputs are locked while saving');
      }
      const [sent] = server.of('patch');
      check(sent.body.revision === readRevision, 'revision of the read config');
      check(same(sent.body.changes, plan.changes), `changes ${stable(sent.body.changes)} expected ${stable(plan.changes)}`);
      check(sent.headers.get('X-CSRF-Token') === token, 'CSRF token of the session');
      check(sent.headers.get('Content-Type') === 'application/json', 'JSON body');
      check(!sent.headers.has('X-Relay-Poll'), 'not marked as a poll');
      gate.resolve();
      if (otherAdmin) {
        await idle(root);
        await settle();
        check(navigations.length === 0, 'conflict stays on the screen');
      } else {
        await until(() => navigations.length === 1, 'success leaves');
        await settle();
        check(navigations[0].options.applied === Object.keys(plan.changes).length, 'applied count from the response');
      }
      check(server.count('patch') === 1, 'exactly one PATCH');
      hit('300 300/B1');
    }
  }

  // ---- FV-301: unknown, conflict, rejected results need a new read before saving again ----------------------
  async function noSaveAfterUnverified() {
    const unknown = [
      () => Promise.reject(new TypeError('network')), () => fail(500, 'internal_error'),
      () => new Response('oops', { status: 502 }), () => new Response('not json', { status: 200 }),
      () => ok({ result: 'queued' }), () => ok({ result: 'applied' }), () => fail(503, 'unavailable'),
    ];
    const rejected = [
      [400, 'invalid_request'], [403, 'csrf_invalid'], [403, 'origin_forbidden'], [404, 'not_found'],
      [409, 'other_conflict'], [413, 'payload_too_large'], [415, 'unsupported_media_type'], [422, 'future_code'],
    ];
    for (let i = 0; i < rounds(30); i += 1) {
      tag = `301#${i}`;
      const r = rng(30100 + i);
      const kind = ['unknown', 'conflict', 'rejected'][i % 3];
      const timeout = i === 0;
      const server = makeServer(randomConfig(r), { timeoutSecs: timeout ? 1 : 30 });
      const lang = r.pick(['ko', 'en']);
      const { root, navigations } = mount(server, { lang });
      await loaded(root);
      const plan = someEdits(r, server.config);
      typeAll(root, plan.raws);
      const accept = server.patch;
      if (kind === 'conflict') server.patch = () => fail(409, 'config_conflict');
      else if (kind === 'rejected') {
        const [status, code] = r.pick(rejected);
        server.patch = () => fail(status, code);
      } else server.patch = timeout ? never : r.pick(unknown);
      await apply(root, server);
      await idle(root);
      const blocked = (label) => {
        check(!enabledButton(root, 'review'), `${label}: review stays disabled`);
        button(root, 'review')?.click();
        check(!dialogOpen(root), `${label}: no confirmation`);
        check(server.count('patch') === 1, `${label}: no further PATCH`);
      };
      blocked(`${kind} response`);
      // Unknown keeps the plain refresh; conflict and rejection also offer the explicit reload.
      const reloadId = () => (button(root, 'reload') && r.chance(0.7) ? 'reload' : 'refresh');
      const goodGet = server.get;
      const goodSession = server.session;
      let failedReload = false;
      for (let k = r.int(1, 4); k > 0; k -= 1) {
        const action = k === 1 ? 'reload' : r.pick(['reload', 'language', 'edit', 'wait']);
        if (action === 'language') switchLanguage(root, r.pick(['ko', 'en']));
        else if (action === 'edit') {
          const key = r.pick(SCREEN_ORDER.filter((entry) => LIST_KEYS.includes(entry)));
          if (!inputOf(root, key).disabled) type(root, key, '192.0.2.200');
        } else if (action === 'reload') {
          const id = reloadId();
          if (id === 'reload' && r.chance(0.3)) server.session = () => fail(500, 'internal_error');
          else server.get = r.pick([() => fail(500, 'internal_error'), () => Promise.reject(new TypeError('network')),
            () => ok({})]);
          const before = server.count('get') + server.count('session');
          button(root, id).click();
          await until(() => server.count('get') + server.count('session') > before && enabledButton(root, 'refresh'),
            'failed reload');
          server.get = goodGet;
          server.session = goodSession;
          failedReload = true;
        }
        await settle(2);
        blocked(action);
      }
      // A successful read of a new configuration restores saving.
      server.config = randomConfig(r);
      server.token = `csrf-${hex(r, 8)}`;
      const id = button(root, 'reload') ? 'reload' : 'refresh';
      const reads = server.count('get');
      button(root, id).click();
      await until(() => server.count('get') === reads + 1 && enabledButton(root, 'review'), 'successful reload');
      check(same(snapshot(root), serverRaws(server.config)), 'old input replaced by the new configuration');
      const fresh = someEdits(r, server.config);
      typeAll(root, fresh.raws);
      server.patch = accept;
      await apply(root, server);
      await until(() => navigations.length === 1, 'save after the new read');
      const sent = server.of('patch')[1];
      check(sent.body.revision === server.config.revision && same(sent.body.changes, fresh.changes),
        'second PATCH uses the new revision and edits');
      hit(kind === 'conflict' && failedReload ? '301 301/B1' : '301');
    }
  }

  // ---- FV-302: validation or write failure keeps the input ---------------------------------------------------
  async function failureKeepsInput() {
    for (let i = 0; i < rounds(30); i += 1) {
      tag = `302#${i}`;
      const r = rng(30200 + i);
      const server = makeServer(randomConfig(r));
      const lang = r.pick(['ko', 'en']);
      const { root, navigations } = mount(server, { lang });
      await loaded(root);
      const plan = someEdits(r, server.config, { extra: 6 });
      typeAll(root, plan.raws);
      const before = snapshot(root);
      const accept = server.patch;
      const writeFailure = i % 2 === 0;
      const failures = r.int(1, 3);
      const invalid = () => {
        const key = r.pick([...Object.keys(plan.changes), 'management.listen']);
        return r.pick([[], [{ code: 'config_value_out_of_range', key, message: 'm' }],
          [{ code: 'config_relation_violated', key, message: 'm' },
            { code: 'config_future', key: 'future.key', message: 'm' }]]);
      };
      server.patch = () => (writeFailure ? fail(500, 'config_write_failed') :
        fail(400, 'config_invalid', { diagnostics: invalid() }));
      for (let k = 1; k <= failures; k += 1) {
        await review(root);
        check(same([...changeCards(root).keys()].sort(), Object.keys(plan.changes).sort()), 'same changes reviewed');
        confirmOf(root).click();
        await until(() => server.count('patch') === k && enabledButton(root, 'refresh'), 'failed save');
        await settle(2);
        check(same(snapshot(root), before), 'raw input kept, blank lines included');
        check(navigations.length === 0, 'no success navigation');
        check(enabledButton(root, 'review'), 'explicit retry available');
        check(server.count('patch') === k, 'no automatic resend');
        if (r.chance(0.3)) {
          switchLanguage(root, r.pick(['ko', 'en']));
          check(same(snapshot(root), before), 'language change keeps input');
        }
      }
      server.patch = accept;
      await apply(root, server);
      await until(() => navigations.length === 1, 'retry succeeds');
      const sent = server.of('patch');
      for (const call of sent) {
        check(same(call.body, { revision: server.config.revision, changes: plan.changes }), 'identical retry body');
      }
      check(navigations[0].options.applied === Object.keys(plan.changes).length, 'success reported once');
      hit(writeFailure ? '302 302/B1' : '302');
    }
  }

  // ---- FV-303: server diagnostics point at the submitted input line -----------------------------------------
  async function diagnosticLines() {
    for (let i = 0; i < rounds(32); i += 1) {
      tag = `303#${i}`;
      const r = rng(30300 + i);
      const server = makeServer(randomConfig(r));
      let lang = r.pick(['ko', 'en']);
      const { root } = mount(server, { lang });
      await loaded(root);
      const keys = r.sample(LIST_KEYS, r.int(1, 3));
      const expected = [];
      const diagnostics = [];
      let boundary = false;
      for (const key of keys) {
        const items = r.sample(poolFor(key), r.int(3, 5));
        const lines = [];
        const lineOf = [];
        for (const item of items) {
          while (r.chance(0.35)) lines.push('');
          lines.push(item);
          lineOf.push(lines.length);
        }
        // Boundary: a blank line before the item reported as index 2.
        const forced = i % 2 === 0 && key === keys[0];
        if (forced && lineOf[2] === 3) {
          lines.splice(r.int(0, 2), 0, '');
          for (let k = 0; k < lineOf.length; k += 1) lineOf[k] = lines.indexOf(items[k]) + 1;
        }
        const index = forced ? 2 : r.int(0, items.length - 1);
        if (index === 2 && lineOf[2] > 3) boundary = true;
        const code = r.pick(CODES);
        type(root, key, lines.join('\n'));
        diagnostics.push({ code, key: `${key}[${index}]`, message: 'SERVER_MESSAGE' });
        expected.push({ key, code, line: lineOf[index], raw: lines.join('\n') });
      }
      // Always have a change so the screen sends the PATCH.
      type(root, 'timeouts.close_secs', String((valueOf(server.config, 'timeouts.close_secs') % 120) + 1));
      const gate = deferred();
      server.patch = () => gate.promise.then(() => fail(400, 'config_invalid', { diagnostics: r.shuffle(diagnostics) }));
      await apply(root, server);
      if (r.chance(0.4)) { lang = lang === 'ko' ? 'en' : 'ko'; switchLanguage(root, lang); }
      gate.resolve();
      await idle(root);
      await settle(2);
      const verify = () => {
        for (const entry of expected) {
          const message = WORDS[lang].line(entry.line, WORDS[lang].codes[entry.code]);
          check(same(fieldErrors(root, entry.key), [message]),
            `${entry.key}: ${fieldErrors(root, entry.key)} expected ${message}`);
        }
        check(same(invalidKeys(root), SCREEN_ORDER.filter((key) => keys.includes(key))), 'only diagnosed fields invalid');
      };
      verify();
      const first = expected.find((entry) => entry.key === SCREEN_ORDER.find((key) => keys.includes(key)));
      const input = inputOf(root, first.key);
      check(input.value === first.raw, 'submitted text kept');
      check(document.activeElement === input, 'first diagnosed field focused');
      check(same([input.selectionStart, input.selectionEnd], lineRange(first.raw, first.line)),
        `line ${first.line} selected, got ${input.selectionStart}-${input.selectionEnd}`);
      lang = lang === 'ko' ? 'en' : 'ko';
      switchLanguage(root, lang);
      verify();
      hit(boundary ? '303 303/B1 355' : '303 355');
    }
  }

  // ---- FV-304: a not-editable response removes inputs and apply actions --------------------------------------
  async function notEditableResponses() {
    const followUps = ['unreadable', 'invalid', 'restart_required', 'disabled', 'no_revision', 'http_error',
      'network', 'recovered', 'unauthorized'];
    for (let i = 0; i < rounds(36); i += 1) {
      tag = `304#${i}`;
      const r = rng(30400 + i);
      const server = makeServer(randomConfig(r));
      const lang = r.pick(['ko', 'en']);
      const { root, navigations } = mount(server, { lang });
      await loaded(root);
      typeAll(root, someEdits(r, server.config).raws);
      const kind = ['disabled', 'restart', 'invalid_with', 'invalid_without'][i % 4 === 3 ? 3 : r.int(0, 3)];
      const followUp = followUps[Math.floor(i / 4) % followUps.length];
      tag = `304#${i} ${kind}/${followUp}`;
      let next = null;
      server.patch = () => {
        if (kind === 'disabled') return fail(403, 'config_edit_disabled');
        if (kind === 'restart') return fail(409, 'config_restart_pending', { config_keys: ['management.listen'] });
        if (kind === 'invalid_with') {
          return fail(409, 'config_file_invalid', { diagnostics: [{ code: r.pick(CODES), key: WAITING, message: 'm' }] });
        }
        // The file changed under the screen; the follow-up read tells which way.
        next = randomConfig(r);
        if (followUp === 'disabled') next.edit_enabled = false;
        else if (followUp === 'no_revision') next.revision = null;
        else if (followUp !== 'recovered') next.file = { state: followUp, config_keys: [], diagnostics: [] };
        server.config = next;
        if (followUp === 'http_error') server.get = () => fail(500, 'internal_error');
        else if (followUp === 'network') server.get = () => Promise.reject(new TypeError('network'));
        else if (followUp === 'unauthorized') server.get = () => fail(401, 'unauthenticated');
        return fail(409, 'config_file_invalid', r.chance(0.5) ? { diagnostics: [] } : {});
      };
      await apply(root, server);
      if (kind === 'invalid_without' && followUp === 'unauthorized') {
        await until(() => navigations.length === 1, 'login');
        check(navigations[0].url === '/login/', 'session expiry goes to login');
        noEditing(root, 'after 401');
        check(server.count('get') === 2, 'file state was read again');
      } else {
        await idle(root);
        await settle();
        const reads = kind === 'invalid_without' ? 2 : 1;
        check(server.count('get') === reads, `config reads ${server.count('get')} expected ${reads}`);
        check(server.of('get').every((call) => !call.headers.has('X-Relay-Poll')), 'reads are user requests');
        check(server.count('patch') === 1, 'no resend');
        if (kind === 'invalid_without' && followUp === 'recovered') {
          check(same(snapshot(root), serverRaws(next)), 'editable again only with the newly read values');
        } else {
          noEditing(root, 'after not-editable response');
          switchLanguage(root, lang === 'ko' ? 'en' : 'ko');
          noEditing(root, 'after language change');
          check(server.count('patch') === 1, 'still no resend');
        }
      }
      hit(kind === 'invalid_without' ? '304 304/B1' : '304');
    }
  }

  // ---- FV-305: a late save response does not move the current screen ----------------------------------------
  async function lateSaveResponse() {
    const leaves = ['cancel', 'view', '/#/metrics', '/#/logs', '/#/sources', '/#/settings', 'logout', 'dispose'];
    const replies = ['success', '401', 'conflict', 'server_error', 'network', 'invalid', 'file_invalid', 'empty_applied'];
    for (let i = 0; i < rounds(48); i += 1) {
      const r = rng(30500 + i);
      const how = leaves[i % leaves.length];
      const reply = replies[(i + Math.floor(i / leaves.length)) % replies.length];
      const followUp = i % 7 === 3;
      tag = `305#${i} leave=${how} reply=${followUp ? `follow-up ${reply}` : reply}`;
      const server = makeServer(randomConfig(r), { ignoreAbort: true });
      const direct = how === 'dispose';
      const view = direct ? mount(server) : await route(server, { lang: r.pick(['ko', 'en']) });
      const { root, navigations } = view;
      await loaded(root);
      typeAll(root, someEdits(r, server.config).raws);
      const gate = deferred();
      const answer = () => {
        if (reply === 'success') return ok({ result: 'applied', applied: ['limits.waiting'] });
        if (reply === 'empty_applied') return ok({ result: 'applied', applied: [] });
        if (reply === '401') return fail(401, 'unauthenticated');
        if (reply === 'conflict') return fail(409, 'config_conflict');
        if (reply === 'server_error') return fail(500, 'config_write_failed');
        if (reply === 'network') return Promise.reject(new TypeError('network'));
        if (reply === 'invalid') return fail(400, 'config_invalid', { diagnostics: [] });
        return fail(409, 'config_file_invalid', { diagnostics: [] });
      };
      if (followUp) {
        // Leave while the follow-up read of a diagnostics-free file error is still running.
        server.patch = () => fail(409, 'config_file_invalid', { diagnostics: [] });
      } else {
        server.patch = () => gate.promise.then(answer);
      }
      await review(root);
      if (followUp) {
        // Only the follow-up read is held; the next screen reads normally.
        const normalGet = server.get;
        server.get = () => {
          server.get = normalGet;
          return gate.promise.then(() => (reply === '401' ? fail(401, 'unauthenticated') :
            reply === 'network' ? Promise.reject(new TypeError('network')) :
              reply === 'success' ? ok(server.config) : fail(500, 'internal_error')));
        };
      }
      confirmOf(root).click();
      await until(() => server.count('patch') === 1 && (!followUp || server.count('get') === 2), 'request in flight');
      const held = followUp ? server.of('get')[1] : server.of('patch')[0];
      if (how === 'dispose') {
        view.handle.dispose();
        const marker = document.createElement('p');
        marker.textContent = 'other screen';
        root.replaceChildren(marker);
      } else if (how === 'logout') {
        root.querySelector('#settings-logout').click();
        await until(() => navigations.length === 1, 'sign-out');
      } else {
        await leaveWith(root, how);
        await until(() => location.hash !== '#/settings/edit' && !root.querySelector('#settings-review'), 'left');
        if (['cancel', 'view', '/#/settings'].includes(how)) {
          await until(() => enabledButton(root, 'edit'), 'view loaded');
        }
      }
      await settle();
      check(held.signal.aborted, 'the in-flight request is aborted on leaving');
      const hash = location.hash;
      const count = navigations.length;
      const heading = root.querySelector('#settings-title') ?? root.firstElementChild;
      const counts = () => [server.count('patch'), server.count('get'), server.count('session')].join();
      const requests = counts();
      gate.resolve();
      await settle(12);
      check(location.hash === hash, `hash stays ${hash}, got ${location.hash}`);
      check(navigations.length === count, `no new navigation, got ${navigations.map((n) => n.url)}`);
      check(!heading || heading.isConnected, 'current screen not re-rendered by the old screen');
      check(!root.querySelector('#settings-review') && !dialogOpen(root), 'old edit screen does not come back');
      check(counts() === requests, 'no request issued for the left screen');
      hit(!followUp && (reply === 'success' || reply === '401' || reply === 'empty_applied') ? '305 305/B1' : '305');
    }
  }

  // ---- FV-352: view shows every key, sectioned, execution value apart from file difference -------------------
  async function viewAllKeys() {
    for (let i = 0; i < rounds(24); i += 1) {
      tag = `352#${i}`;
      const r = rng(35200 + i);
      const config = randomConfig(r);
      for (const item of config.items) {
        if (r.chance(0.08)) item.value = Array.isArray(item.value) ? [] : null;
        if (r.chance(0.1)) item.editable = false;
        // Contents of referenced files are not part of the value; a stray field must not be shown.
        if (item.key.endsWith('_file') || item.key.endsWith('_db')) item.contents = 'SECRET-FILE-CONTENTS';
      }
      const long = config.items.find((item) => item.key === 'relay.wss.key_file');
      long.value = `/settings/${'very-long-directory-name/'.repeat(r.int(1, 20))}key.pem`;
      const state = r.pick(['in_effect', 'pending', 'restart_required']);
      const differing = state === 'in_effect' ? [] : r.sample(ORDERED_KEYS, r.int(1, 8));
      config.file = { state, config_keys: differing, diagnostics: [] };
      config.edit_enabled = r.chance(0.7);
      const server = makeServer(config);
      const lang = r.pick(['ko', 'en']);
      const words = WORDS[lang];
      const { root } = mount(server, { edit: false, lang });
      await until(() => server.count('get') === 1 && enabledButton(root, 'refresh'), 'view loaded');
      const rows = [...root.querySelectorAll('.config-row')];
      check(same(rows.map((row) => row.dataset.configKey), ORDERED_KEYS), 'all keys in contract order');
      config.items.forEach((item, index) => {
        const row = rows[index];
        const table = item.key.slice(0, item.key.lastIndexOf('.'));
        check(row.closest('.card').querySelector('.card-title').textContent === `[${table}]`, `${item.key} section`);
        check(row.querySelector('dt').textContent === item.key, `${item.key} name`);
        const cell = row.querySelector('.config-value');
        if (item.value === null) check(cell.textContent === words.null, `${item.key} null`);
        else if (Array.isArray(item.value) && !item.value.length) {
          check(cell.textContent === words.empty, `${item.key} empty list`);
        } else if (Array.isArray(item.value)) {
          check(same([...cell.querySelectorAll('.config-data')].map((node) => node.textContent), item.value),
            `${item.key} list`);
        } else check(cell.textContent === String(item.value), `${item.key} value ${cell.textContent}`);
        const application = row.querySelector('.config-application').textContent;
        check(application.includes(item.reload === 'dynamic' ? words.dynamic : words.restart), `${item.key} apply class`);
        check(application.includes(words.differs) === differing.includes(item.key), `${item.key} file difference mark`);
      });
      const tables = [...new Set(ORDERED_KEYS.map((key) => `[${key.slice(0, key.lastIndexOf('.'))}]`))];
      const titles = [...root.querySelectorAll('.config-list')].map((list) =>
        list.closest('.card').querySelector('.card-title').textContent);
      check(same(titles, tables), 'one section per table, in contract order');
      check(!root.textContent.includes('SECRET-FILE-CONTENTS'), 'no referenced file contents');
      check(inputsOf(root).length === 0, 'view has no inputs');
      hit('352');
    }
  }

  // ---- FV-353: inputs only for keys the response marks editable ---------------------------------------------
  async function editableOnly() {
    for (let i = 0; i < rounds(30); i += 1) {
      tag = `353#${i}`;
      const r = rng(35300 + i);
      const config = randomConfig(r);
      const share = r.pick([0.1, 0.5, 0.9]);
      const choose = (target) => {
        for (const item of target.items) if (SCREEN_ORDER.includes(item.key)) item.editable = r.chance(share);
        if (i === 0) for (const item of target.items) item.editable = item.key === DENY;
      };
      choose(config);
      const server = makeServer(config);
      const { root } = mount(server, { lang: r.pick(['ko', 'en']) });
      const expectKeys = (current) => {
        const keys = SCREEN_ORDER.filter((key) => current.items.find((item) => item.key === key).editable);
        const actual = inputsOf(root).map((node) => node.dataset.configKey);
        check(same(actual, keys), `inputs ${actual} expected ${keys}`);
        check(root.querySelectorAll('input, textarea').length === keys.length, 'no other input');
        for (const key of keys) {
          const input = inputOf(root, key);
          const type = TICKET_FLAGS.includes(key) ? 'checkbox' : LIST_KEYS.includes(key) ? 'textarea' : 'text';
          check(input.type === type, `${key} input kind ${input.type}`);
        }
      };
      await until(() => server.count('get') === 1 && enabledButton(root, 'refresh'), 'edit loaded');
      expectKeys(config);
      // A later read with other flags replaces the inputs.
      const next = randomConfig(r);
      choose(next);
      server.config = next;
      button(root, 'refresh').click();
      await until(() => server.count('get') === 2 && enabledButton(root, 'refresh'), 'second read');
      expectKeys(next);
      hit('353');
    }
  }

  // ---- FV-354: the review shows old/new, added/removed, and warnings only where they apply ------------------
  async function reviewContents() {
    for (let i = 0; i < rounds(48); i += 1) {
      tag = `354#${i}`;
      const r = rng(35400 + i);
      const config = randomConfig(r);
      const server = makeServer(config);
      const lang = r.pick(['ko', 'en']);
      const words = WORDS[lang];
      const { root } = mount(server, { lang });
      await loaded(root);
      const must = r.sample([...LIST_KEYS, ...TICKET_FLAGS], r.int(2, 6));
      if (i % 3 === 0 && !must.includes(DENY)) must.push(DENY);
      const plan = someEdits(r, config, { must, extra: 4 });
      // Force some lists to empty so every empty-list meaning is judged.
      for (const key of r.sample(LIST_KEYS, r.int(0, 3))) {
        plan.raws.set(key, r.pick(['', '\n\n']));
        if (valueOf(config, key).length) plan.changes[key] = [];
        else delete plan.changes[key];
      }
      typeAll(root, plan.raws);
      await review(root);
      const cards = changeCards(root);
      check(same([...cards.keys()].sort(), Object.keys(plan.changes).sort()),
        `cards ${[...cards.keys()]} expected ${Object.keys(plan.changes)}`);
      const shown = (value) => (Array.isArray(value) ? value : String(value));
      for (const [key, value] of Object.entries(plan.changes)) {
        const old = valueOf(config, key);
        const card = cards.get(key);
        const table = comparison(card);
        const oldShown = old === null ? words.null : shown(old);
        check(same(table[words.previous], oldShown), `${key} previous ${stable(table[words.previous])}`);
        check(same(table[words.next], shown(value)), `${key} new ${stable(table[words.next])}`);
        const warnings = [];
        if (Array.isArray(value)) {
          check(same(table[words.added], value.filter((entry) => !old.includes(entry))), `${key} added`);
          check(same(table[words.removed], old.filter((entry) => !value.includes(entry))), `${key} removed`);
          if (!value.length && (ALLOW_LISTS.includes(key) || key === TARGETS)) warnings.push(words.emptyAllow);
          if (!value.length && PROXY_LISTS.includes(key)) warnings.push(words.emptyProxies);
          if (!value.length && ORIGIN_LISTS.includes(key)) warnings.push(words.emptyOrigins);
          if (key === DENY && value.some((entry) => !old.includes(entry))) warnings.push(words.denyChange);
        } else {
          check(!(words.added in table) && !(words.removed in table), `${key} has no list rows`);
          if (TICKET_FLAGS.includes(key) && old === false && value === true) warnings.push(words.enableTicket);
        }
        const actual = [...card.querySelectorAll('.alert')].map((node) => node.textContent.trim());
        check(same(actual, warnings), `${key} warnings ${stable(actual)} expected ${stable(warnings)}`);
      }
      const all = dialogOf(root).querySelectorAll('.alert').length;
      const inCards = dialogOf(root).querySelectorAll('.config-change .alert').length;
      check(all === inCards + (Object.keys(plan.changes).length ? 0 : 1), 'no warning outside a change entry');
      hit('354');
    }
  }

  // ---- FV-355: known diagnostic codes are translated, unknown ones shown with their code ---------------------
  async function diagnosticWording() {
    const unknownCodes = ['config_future_rule', 'config_missing_key_v2', 'CONFIG_MISSING_KEY', 'future'];
    const surfaces = ['view', 'edit_blocked', 'file_invalid', 'config_invalid'];
    for (let i = 0; i < rounds(48); i += 1) {
      const r = rng(35500 + i);
      const surface = surfaces[i % surfaces.length];
      tag = `355#${i} ${surface}`;
      let lang = i % 8 < 4 ? 'ko' : 'en';
      const config = randomConfig(r);
      const listKeys = r.sample(LIST_KEYS, 1);
      const make = (code, key) => ({ code, key, message: `SERVER <img src=x> ${code} ${hex(r, 4)}` });
      const known = r.sample(CODES, r.int(1, 4));
      if (i < 40) known[0] = CODES[Math.floor(i / 4) % CODES.length];
      const diagnostics = [
        ...[...new Set(known)].map((code, index) => make(code,
          index === 0 ? WAITING : index === 1 ? 'management.listen' : `future.key_${index}`)),
        make(r.pick(unknownCodes), `${listKeys[0]}[0]`),
        make(r.pick(unknownCodes), 'future.other'),
      ];
      const blocked = surface === 'view' || surface === 'edit_blocked';
      if (blocked) config.file = { state: 'invalid', config_keys: [], diagnostics };
      const server = makeServer(config);
      const { root } = mount(server, { edit: surface !== 'view', lang });
      await until(() => server.count('get') === 1 && enabledButton(root, 'refresh'), 'loaded');
      if (!blocked) {
        type(root, listKeys[0], '192.0.2.250');
        server.patch = () => (surface === 'file_invalid' ?
          fail(409, 'config_file_invalid', { diagnostics }) : fail(400, 'config_invalid', { diagnostics }));
        await apply(root, server);
        await idle(root);
        await settle(2);
      }
      const verify = () => {
        const words = WORDS[lang];
        // Text of every diagnostic surface: file notice rows, field errors, screen-level alerts.
        const shown = [...root.querySelectorAll('.config-diagnostic p, .config-field-error, .settings-main > .alert')]
          .map((node) => node.textContent);
        for (const diagnostic of diagnostics) {
          const text = words.codes[diagnostic.code];
          if (text) {
            check(shown.some((entry) => entry.includes(text)), `${diagnostic.code} translated (${lang})`);
            check(!root.textContent.includes(diagnostic.message), `${diagnostic.code} hides the server message`);
          } else {
            const raw = `${diagnostic.message} (${diagnostic.code})`;
            check(shown.some((entry) => entry.includes(raw)), `${diagnostic.code} shown with message and code`);
          }
        }
        check(root.querySelector('img, script') === null, 'diagnostic text is not markup');
      };
      verify();
      lang = lang === 'ko' ? 'en' : 'ko';
      switchLanguage(root, lang);
      verify();
      hit('355');
    }
  }

  try {
    for (const group of [singleRead, editPermission, staleAfterFailedRead, inputErrors, cancelReview, leaveDiscards,
      noChangeNoPatch, applyOnce, noSaveAfterUnverified, failureKeepsInput, diagnosticLines, notEditableResponses,
      lateSaveResponse, viewAllKeys, editableOnly, reviewContents, diagnosticWording]) {
      await group();
      cleanup();
      tag = group.name;
      check(pageErrors.length === 0, `uncaught page errors: ${pageErrors.join(' | ')}`);
    }
  } finally {
    cleanup();
    window.removeEventListener('error', onError);
    window.removeEventListener('unhandledrejection', onError);
    history.replaceState(null, '', originalUrl);
    document.documentElement.lang = originalLang;
    document.title = originalTitle;
    channel.port1.close();
    channel.port2.close();
    waiting.length = 0;
  }
}
