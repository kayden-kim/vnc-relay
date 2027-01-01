// Generated interaction sequences against the real recent-logs screen (mountLogs) in a real browser.
// The relay is a fixture that follows management contract 1.15; timers and Date are a controlled clock.
// Each case judges its own oracle and records a hit only after every check passed.

import { mountLogs } from '../../../web/dashboard/app/logs.js';
import { COPY } from '../../../web/dashboard/app/copy.js';
import { STORAGE_KEY } from '../../../web/dashboard/app/language.js';

const LEVELS = ['info', 'warn', 'error'];
const EVENTS = ['server_ready', 'session_started', 'connection_rejected', 'startup_failed'];
const SESSION = 'ses_3k9d2m7q4x8v1b6n5c0z2h4w7y';
const TS = '2027-01-01T00:00:00.000Z';
const EPOCH_MS = Date.UTC(2027, 0, 1, 23, 59, 57);

// ---------- deterministic generators ----------
function rng(seed) {
  let a = seed >>> 0;
  const next = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  next.int = (lo, hi) => lo + Math.floor(next() * (hi - lo + 1));
  next.pick = (list) => list[Math.floor(next() * list.length)];
  next.bool = () => next() < 0.5;
  return next;
}

function check(condition, message) {
  if (!condition) throw new Error(message);
}
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// ---------- controlled clock ----------
const channel = new MessageChannel();
let tick;
channel.port1.onmessage = () => tick();
// One task turn drains every promise continuation the last step queued.
const settle = () => new Promise((resolve) => { tick = resolve; channel.port2.postMessage(0); });

const RealDate = Date;
const realSetTimeout = window.setTimeout;
const realClearTimeout = window.clearTimeout;
let now = 0;
let timerId = 0;
const timers = new Map();

function installClock() {
  window.setTimeout = (fn, ms = 0) => {
    timers.set(++timerId, { fn, due: now + Math.max(0, ms) });
    return timerId;
  };
  window.clearTimeout = (id) => { timers.delete(id); };
  window.Date = class extends RealDate {
    constructor(...args) {
      if (args.length) super(...args);
      else super(EPOCH_MS + now);
    }
    static now() { return EPOCH_MS + now; }
  };
}

function restoreClock() {
  window.setTimeout = realSetTimeout;
  window.clearTimeout = realClearTimeout;
  window.Date = RealDate;
}

async function advance(ms) {
  const end = now + ms;
  await settle();
  for (;;) {
    let next = null;
    for (const [id, timer] of timers) {
      if (timer.due <= end && (next === null || timer.due < next[1].due)) next = [id, timer];
    }
    if (next === null) break;
    timers.delete(next[0]);
    now = next[1].due;
    next[1].fn();
    await settle();
  }
  now = end;
}

// ---------- fixture relay ----------
const lower = (text) => text.replace(/[A-Z]/g, (c) => c.toLowerCase());
const leaves = (value) => (value !== null && typeof value === 'object'
  ? Object.values(value).flatMap(leaves)
  : [String(value)]);

function matches(entry, params) {
  const level = params.get('level');
  if (level && !level.split(',').includes(entry.level)) return false;
  const event = params.get('event');
  if (event && entry.event !== event) return false;
  const q = params.get('q');
  if (q && !leaves(entry).some((value) => lower(value).includes(lower(q)))) return false;
  const session = params.get('session_id');
  return !session || entry.session_id === session;
}

// The retained buffer with the page selection rules of contract 1.15. `cap` shortens pages to force pagination.
class Relay {
  constructor({ count = 0, max = 10000, cap = 200, first = 1, make = entryOf } = {}) {
    this.max = max;
    this.cap = cap;
    this.make = make;
    this.entries = [];
    this.next = first;
    this.add(count);
  }
  add(count) {
    for (let i = 0; i < count; i += 1) {
      const seq = this.next++;
      this.entries.push({ seq, entry: this.make(seq) });
    }
    if (this.entries.length > this.max) this.entries.splice(0, this.entries.length - this.max);
  }
  page(params) {
    const limit = Math.min(Number(params.get('limit') ?? 200), this.cap);
    let found = this.entries.filter((item) => matches(item.entry, params));
    let items;
    if (params.has('after')) {
      found = found.filter((item) => item.seq > Number(params.get('after')));
      items = found.slice(0, limit);
    } else {
      if (params.has('before')) found = found.filter((item) => item.seq < Number(params.get('before')));
      items = found.slice(-limit);
    }
    return body(items, {
      max_entries: this.max,
      oldest_seq: this.entries[0]?.seq ?? null,
      latest_seq: this.entries.at(-1)?.seq ?? null,
      has_more: found.length > items.length,
    });
  }
}

function entryOf(seq) {
  return {
    ts: TS,
    level: LEVELS[seq % 3],
    event: EVENTS[seq % 4],
    session_id: seq % 2 ? SESSION : 'ses_other',
    conn_id: `c-${seq}`,
    detail: seq % 5 ? `Value ${seq}` : `한글 😀 "q"\n\u2028 ${seq}`,
  };
}

function body(items, extra = {}) {
  return {
    as_of: TS,
    max_entries: 1000,
    oldest_seq: items[0]?.seq ?? null,
    latest_seq: items.at(-1)?.seq ?? null,
    has_more: false,
    items,
    ...extra,
  };
}
const items = (...seqs) => seqs.map((seq) => ({ seq, entry: entryOf(seq) }));
const range = (lo, hi) => Array.from({ length: Math.max(0, hi - lo + 1) }, (_, i) => lo + i);

const response = (status, text) => ({ status, ok: status >= 200 && status < 300, text: async () => text });

// A request stays pending until the case replies, unless `auto` answers it at once.
function fakeApi({ pollSecs = 1, timeoutSecs = 30, auto = null, honorAbort = false, holdSession = false } = {}) {
  const api = { calls: [], sessions: [], deletes: 0, auto, pollSecs };
  api.request = (path, init = {}) => {
    const url = new URL(path, location.origin);
    if (url.pathname === '/api/v1/session') {
      if (init.method === 'DELETE') {
        api.deletes += 1;
        return Promise.resolve(response(204, ''));
      }
      const answer = response(200, JSON.stringify({
        csrf_token: 'fixture',
        dashboard: { poll_secs: pollSecs, query_timeout_secs: timeoutSecs, terminate_timeout_secs: 1 },
      }));
      if (!holdSession) return Promise.resolve(answer);
      return new Promise((resolve) => api.sessions.push(() => resolve(answer)));
    }
    check(url.pathname === '/api/v1/logs', `unexpected path ${path}`);
    return new Promise((resolve, reject) => {
      const call = {
        params: url.searchParams,
        poll: init.headers?.['X-Relay-Poll'] === '1',
        signal: init.signal,
        done: false,
        reply(spec) {
          check(!call.done, 'fixture replied twice');
          call.done = true;
          if (spec === 'network') reject(new TypeError('network'));
          else if (typeof spec === 'number') resolve(response(spec, JSON.stringify({ error: { code: 'x' } })));
          else if (typeof spec === 'string') resolve(response(200, spec));
          else resolve(response(200, JSON.stringify(spec)));
        },
      };
      if (honorAbort) {
        init.signal.addEventListener('abort', () => {
          if (!call.done) { call.done = true; reject(new DOMException('aborted', 'AbortError')); }
        });
      }
      api.calls.push(call);
      const spec = api.auto?.(call);
      if (spec !== undefined) call.reply(spec);
    });
  };
  api.pending = () => api.calls.filter((call) => !call.done);
  api.last = () => api.calls.at(-1);
  api.polls = (from = 0) => api.calls.slice(from).filter((call) => call.poll).length;
  return api;
}

// ---------- screen ----------
let host;
let screen = null;
const $ = (selector) => host.querySelector(selector);
const rows = () => [...host.querySelectorAll('.log-row')].map((row) => Number(row.id.slice(6)));
const text = () => host.textContent;
const failureAlert = () => $('.alert[data-tone="destructive"] .alert-message')?.textContent ?? null;
const titles = () => [...host.querySelectorAll('.alert-title')].map((node) => node.textContent);

async function open(api, { lang = 'en', sessionId = null, ownReplaceUrl = true } = {}) {
  screen?.handle.dispose();
  const navigations = [];
  const urls = [];
  const deps = {
    request: api.request,
    storage: { getItem: (key) => (key === STORAGE_KEY ? lang : null), setItem() {} },
    preferredLanguages: [lang],
    navigate: (url) => navigations.push(url),
  };
  if (ownReplaceUrl) deps.replaceUrl = (url) => urls.push(url);
  const handle = mountLogs(host, deps, { sessionId });
  screen = { handle, navigations, urls, t: COPY[lang], lang };
  await settle();
  return screen;
}

async function click(selector) {
  const node = $(selector);
  check(node, `missing ${selector}`);
  node.click();
  await settle();
}
const level = (name) => click(`#logs-level-${name}`);
const toggleAuto = () => click('#logs-auto-refresh');
const detail = (seq) => click(`#log-r-${seq} .act button`);
async function chooseEvent(value) {
  const select = $('#logs-event');
  select.value = value;
  select.dispatchEvent(new Event('change'));
  await settle();
}
function type(value) {
  const input = $('#logs-q');
  input.value = value;
  input.dispatchEvent(new Event('input'));
}
async function search(value, byButton = false) {
  type(value);
  if (byButton) $('#logs-search').click();
  else $('form').requestSubmit();
  await settle();
}
async function language(value) {
  const select = $('#logs-language');
  select.value = value;
  select.dispatchEvent(new Event('change'));
  await settle();
}
async function reply(call, spec) {
  call.reply(spec);
  await settle();
}
const expanded = () => [...host.querySelectorAll('.log-row')]
  .filter((row) => !$(`#log-d-${row.id.slice(6)}`).hidden)
  .map((row) => Number(row.id.slice(6)));

// Page downloads are recorded instead of saved.
const saved = [];
async function fileText(entry) {
  const bytes = new Uint8Array(await entry.blob.arrayBuffer());
  return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
}

function expectedFilter(filter) {
  const selected = LEVELS.filter((name) => filter.levels[name]);
  return {
    level: selected.length < 3 ? selected.join(',') : null,
    event: filter.event || null,
    q: filter.q || null,
    session_id: filter.session,
  };
}
const filterOf = (params) => ({
  level: params.get('level'),
  event: params.get('event'),
  q: params.get('q'),
  session_id: params.get('session_id'),
});
const defaultFilter = () => ({ levels: { info: true, warn: true, error: true }, event: '', q: '', session: null });

async function randomFilter(r) {
  const filter = defaultFilter();
  for (const name of LEVELS) {
    if (r() < 0.3 && LEVELS.filter((n) => filter.levels[n]).length > 1) {
      filter.levels[name] = false;
      await level(name);
    }
  }
  if (r.bool()) {
    filter.event = r.pick(EVENTS);
    await chooseEvent(filter.event);
  }
  if (r.bool()) {
    filter.q = r.pick(['value', 'c-1', '한글', 'SES_']);
    await search(filter.q, r.bool());
  }
  return filter;
}

// ---------- FV-306: a completed new filter shows only its own results ----------
async function case306Sequence(r, hit) {
  const api = fakeApi();
  const filter = defaultFilter();
  const s = await open(api, { sessionId: r.bool() ? SESSION : null });
  filter.session = $('#logs-session-clear') ? SESSION : null;
  let generation = 0;
  let succeeded = -1;
  let up = 1_000_000;
  let down = 999_999;
  const owner = new Map();
  const stale = new Set();
  const issued = new WeakMap();
  const note = () => {
    for (const call of api.calls) if (!issued.has(call)) issued.set(call, generation);
  };
  note();

  const release = async (call) => {
    const gen = issued.get(call);
    if (r() < 0.12) {
      await reply(call, 500);
      note();
      return;
    }
    const count = r.int(1, 3);
    let seqs;
    if (call.params.has('before')) {
      seqs = range(down - count + 1, down);
      down -= count;
    } else {
      seqs = range(up, up + count - 1);
      up += count;
    }
    for (const seq of seqs) {
      owner.set(seq, gen);
      if (gen !== generation) stale.add(seq);
    }
    if (gen === generation && !call.params.has('after') && !call.params.has('before')) succeeded = gen;
    await reply(call, body(items(...seqs), { oldest_seq: 1, latest_seq: up - 1, has_more: r() < 0.3 }));
    note();
  };
  const changed = async (action) => {
    generation += 1;
    await action();
    note();
    check(same(filterOf(api.last().params), expectedFilter(filter)), `filter change must query ${JSON.stringify(expectedFilter(filter))}, got ${api.last().params}`);
    check(!api.last().params.has('after') && !api.last().params.has('before'), 'filter change must restart without a cursor');
  };

  const steps = [];
  for (let step = 0; step < 30; step += 1) {
    const kind = r.pick(['release', 'release', 'release', 'release', 'tick', 'tick', 'level', 'event', 'search', 'refresh', 'older', 'session']);
    steps.push(kind);
    if (kind === 'release') {
      if (api.pending().length) await release(r.pick(api.pending()));
    } else if (kind === 'tick') {
      await advance(1000);
      note();
    } else if (kind === 'level') {
      const name = r.pick(LEVELS);
      if (filter.levels[name] && LEVELS.filter((n) => filter.levels[n]).length === 1) continue;
      filter.levels[name] = !filter.levels[name];
      await changed(() => level(name));
    } else if (kind === 'event') {
      const value = r.pick(['', ...EVENTS].filter((e) => e !== filter.event));
      filter.event = value;
      await changed(() => chooseEvent(value));
    } else if (kind === 'search') {
      filter.q = r.pick(['', 'a', 'Value 1', '한글']);
      await changed(() => search(filter.q, r.bool()));
    } else if (kind === 'refresh') {
      if (!$('#logs-refresh').disabled) {
        await click('#logs-refresh');
        note();
      }
    } else if (kind === 'older') {
      if ($('#logs-older') && !$('#logs-older').disabled) {
        await click('#logs-older');
        note();
      }
    } else if (filter.session) {
      filter.session = null;
      await changed(() => click('#logs-session-clear'));
    }
    const shown = rows();
    check(shown.every((seq) => !stale.has(seq)), `a response of an older filter was applied (steps ${steps})`);
    check(new Set(shown).size === shown.length, 'duplicate rows');
    if (succeeded === generation) {
      check(shown.every((seq) => owner.get(seq) === generation), `rows mix filter generations after the new filter loaded (steps ${steps})`);
    }
  }
  check(s.navigations.length === 0, 'unexpected navigation');
  hit('306');
}

async function case306LatePoll(r, hit) {
  const api = fakeApi();
  await open(api, { lang: r.pick(['ko', 'en']), sessionId: r.bool() ? SESSION : null });
  await reply(api.last(), body(items(10, 11), { oldest_seq: 1 }));
  await advance(1000);
  let old = api.last();
  check(old.poll && old.params.get('after') === '11', 'poll after confirmed cursor');
  let seq = 11;
  for (let page = r.int(0, 2); page > 0; page -= 1) {
    seq += 1;
    await reply(old, body(items(seq), { oldest_seq: 1, latest_seq: 40, has_more: true }));
    old = api.last();
  }
  const change = r.pick(['level', 'event', 'search', ...($('#logs-session-clear') ? ['session'] : [])]);
  if (change === 'level') await level(r.pick(LEVELS));
  else if (change === 'event') await chooseEvent(r.pick(EVENTS));
  else if (change === 'search') await search('later');
  else await click('#logs-session-clear');
  const fresh = api.last();
  check(fresh !== old && !fresh.params.has('after'), 'new filter loads from the latest');
  await reply(fresh, body(items(20, 30), { oldest_seq: 1, latest_seq: 40 }));
  check(same(rows(), [30, 20]), 'new filter result shown');
  const count = api.calls.length;
  await reply(old, r.pick([body(items(seq + 1, seq + 2), { oldest_seq: 1, latest_seq: 60, has_more: true }), 500, 401]));
  check(same(rows(), [30, 20]), 'late incremental page of the previous filter changed the list');
  check(api.calls.length === count && screen.navigations.length === 0 && failureAlert() === null, 'late previous-filter response had an effect');
  await advance(1000);
  check(api.last().params.get('after') === '40', `cursor of the previous filter leaked: ${api.last().params}`);
  hit('306 306/B1');
}

// ---------- FV-307: no level stops reads; a level again reads fresh ----------
const PHASES_307 = ['session', 'initial', 'idle', 'poll', 'refresh', 'older', 'failed'];
async function case307(r, hit, phase) {
  const api = fakeApi({ holdSession: phase === 'session', honorAbort: r.bool() });
  const s = await open(api, { lang: r.pick(['ko', 'en']) });
  if (phase !== 'session' && phase !== 'initial') {
    await reply(api.last(), phase === 'failed' ? 500 : body(items(5, 6), { oldest_seq: 1, has_more: true }));
  }
  if (phase === 'poll') await advance(1000);
  if (phase === 'refresh') await click('#logs-refresh');
  if (phase === 'older') await click('#logs-older');
  const inFlight = api.pending();
  const before = rows();

  const order = [...LEVELS];
  for (let i = order.length - 1; i > 0; i -= 1) {
    const j = r.int(0, i);
    [order[i], order[j]] = [order[j], order[i]];
  }
  for (const name of order) await level(name);
  check(inFlight.every((call) => call.signal.aborted), 'running log read not aborted');
  check(text().includes(s.t.levelRequiredError), 'missing level message');
  const count = api.calls.length;
  await advance(10_000);
  check(api.calls.length === count, 'read sent while no level selected');
  check($('#logs-refresh').disabled && $('#logs-download')?.disabled !== false, 'refresh or download enabled without a level');
  check(!$('#logs-older') || $('#logs-older').disabled, 'older enabled without a level');
  $('#logs-download').click();
  $('#logs-older')?.click();
  const chosen = r.pick(EVENTS);
  await chooseEvent(chosen);
  await search('kept', r.bool());
  await toggleAuto();
  await toggleAuto();
  await advance(5000);
  check(api.calls.length === count, 'interaction without a level sent a read');
  for (const call of api.pending()) {
    await reply(call, body(items(90, 91), { oldest_seq: 1 }));
  }
  for (const release of api.sessions.splice(0)) release();
  await advance(5000);
  check(api.calls.length === count && !rows().includes(90), 'aborted read was applied after levels were cleared');
  check(same(rows(), before), 'list changed while no level selected');

  const restored = r.pick(LEVELS);
  await level(restored);
  for (const release of api.sessions.splice(0)) release();
  await settle();
  check(api.calls.length === count + 1, `restoring a level must send one read, sent ${api.calls.length - count}`);
  const fresh = api.last();
  check(!fresh.poll && !fresh.params.has('after') && !fresh.params.has('before'), 'restored read is not a fresh user read');
  check(fresh.params.get('level') === restored && fresh.params.get('event') === chosen && fresh.params.get('q') === 'kept', `restored filters wrong: ${fresh.params}`);
  await reply(fresh, body(items(100, 101), { oldest_seq: 1 }));
  check(same(rows(), [101, 100]), 'restored result not shown');
  await advance(1000);
  check(api.calls.length === count + 2 && api.last().poll && api.last().params.get('after') === '101', 'polling did not resume after restore');
  hit(['session', 'initial', 'poll', 'refresh', 'older'].includes(phase) ? '307 307/B1' : '307');
}

// ---------- FV-308: search applies on submit, over 256 scalars keeps the filter ----------
const SCALARS = ['a', 'Z', '0', ' ', '"', '&', '%', '+', '#', '=', 'é', '한', '😀', '\u0301', '\uFF21'];
const word = (r, length) => Array.from({ length }, () => r.pick(SCALARS)).join('');

async function case308(r, hit) {
  const api = fakeApi({ auto: () => body(items(1, 2)) });
  const s = await open(api, { lang: r.pick(['ko', 'en']) });
  let applied = '';
  for (let step = 0; step < 10; step += 1) {
    const length = r.pick([0, 1, 2, 255, 256, 257, 258, r.int(0, 300), 512]);
    const value = word(r, length);
    let count = api.calls.length;
    for (const part of [value.slice(0, 1), value, word(r, 3), value]) type(part);
    await advance(0);
    check(api.calls.length === count, 'typing sent a request');
    await search(value, r.bool());
    if (length <= 256) {
      applied = value;
      check(api.calls.length === count + 1, `${length} scalars must send one read`);
      check(api.last().params.get('q') === (value === '' ? null : value), `q differs for ${length} scalars`);
      check(!$('#logs-q').hasAttribute('aria-invalid') && !text().includes(s.t.searchLengthError), 'stale length error');
    } else {
      check(api.calls.length === count, `${length} scalars sent a read`);
      check($('#logs-q').getAttribute('aria-invalid') === 'true' && text().includes(s.t.searchLengthError), 'length error not shown');
      check($('#logs-q').value === value, 'rejected input was altered');
    }
    count = api.calls.length;
    const next = r.pick(['poll', 'refresh', 'event']);
    if (next === 'poll') await advance(1000);
    else if (next === 'refresh') await click('#logs-refresh');
    else await chooseEvent(r.pick(EVENTS));
    check(api.calls.length === count + 1, `${next} did not read`);
    check(api.last().params.get('q') === (applied === '' ? null : applied), `applied search changed after ${next}`);
    hit('308');
  }
  // Boundary: 256 applied, 257 rejected, empty clears.
  const longest = word(r, 256);
  await search(longest, r.bool());
  check(api.last().params.get('q') === longest, '256 scalars not applied');
  const count = api.calls.length;
  await search(`${longest}x`, r.bool());
  check(api.calls.length === count, '257 scalars applied');
  await advance(1000);
  check(api.last().params.get('q') === longest, 'filter replaced by rejected input');
  await search('', r.bool());
  check(!api.last().params.has('q'), 'empty search kept q');
  await advance(1000);
  check(!api.last().params.has('q'), 'cleared search came back');
  hit('308 308/B1');
}

// ---------- FV-309: invalid session filter reads nothing; clearing keeps the other filters ----------
const ID_CHARS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-';
const BAD_CHARS = [' ', '/', '.', '%', '=', '&', '#', '?', ':', '+', 'é', '한', '\uFFFD', '\n', '\u0000', '😀'];
const identifier = (r, length) => Array.from({ length }, () => ID_CHARS[r.int(0, ID_CHARS.length - 1)]).join('');

async function case309Invalid(r, hit, index) {
  let id;
  if (index === 0) id = '';
  else if (index % 4 === 1) id = identifier(r, r.pick([65, 66, 128, 300]));
  else {
    const base = identifier(r, r.int(0, 40));
    const at = r.int(0, base.length);
    id = base.slice(0, at) + r.pick(BAD_CHARS) + base.slice(at);
  }
  const api = fakeApi({ auto: () => body(items(1, 2)) });
  const stubbed = index % 2 === 0;
  const replaced = [];
  const original = history.replaceState;
  if (stubbed) history.replaceState = (state, title, url) => replaced.push(url);
  try {
    const s = await open(api, { sessionId: id, lang: r.pick(['ko', 'en']), ownReplaceUrl: !stubbed });
    check(text().includes(s.t.invalidSessionId) && $('#logs-session-clear'), `invalid id ${JSON.stringify(id)} not reported`);
    check(!$('#logs-download') && $('#logs-refresh').disabled && $('#logs-auto-refresh').disabled, 'invalid session offers reads');
    const filter = defaultFilter();
    if (r.bool()) {
      filter.levels.warn = false;
      await level('warn');
    }
    if (r.bool()) {
      filter.event = r.pick(EVENTS);
      await chooseEvent(filter.event);
    }
    if (r.bool()) {
      filter.q = 'value';
      await search(filter.q, r.bool());
    }
    $('#logs-refresh').click();
    await advance(20_000);
    check(api.calls.length === 0, `invalid id ${JSON.stringify(id)} was queried`);
    await click('#logs-session-clear');
    check(api.calls.length === 1 && same(filterOf(api.last().params), expectedFilter(filter)), `clearing changed other filters: ${api.last()?.params}`);
    check(same(stubbed ? replaced : s.urls, ['/#/logs']), 'address not reduced to the log screen');
    check(!$('#logs-session-clear') && !text().includes(s.t.invalidSessionId) && same(rows(), [2, 1]), 'invalid state remained after clearing');
    hit('309 309/B1');
  } finally {
    history.replaceState = original;
  }
}

async function case309Valid(r, hit) {
  const id = identifier(r, r.pick([1, 2, 63, 64, r.int(1, 64)]));
  const api = fakeApi({ auto: () => body(items(1, 2)) });
  const s = await open(api, { sessionId: id });
  check(api.calls.length === 1 && api.last().params.get('session_id') === id, `valid id ${id} not queried`);
  const filter = await randomFilter(r);
  filter.session = id;
  await advance(1000);
  check(same(filterOf(api.last().params), expectedFilter(filter)), 'session filter lost on poll');
  await click('#logs-session-clear');
  filter.session = null;
  check(same(filterOf(api.last().params), expectedFilter(filter)) && !api.last().params.has('after'), `clearing changed other filters: ${api.last().params}`);
  check(same(s.urls, ['/#/logs']), 'address not reduced to the log screen');
  hit('309');
}

// ---------- FV-310: paused screen starts no automatic read ----------
const PHASES_310 = ['idle', 'initial', 'older', 'download', 'pages', 'retry', 'failure', 'restart'];
async function case310(r, hit, phase) {
  const api = fakeApi();
  await open(api, { lang: r.pick(['ko', 'en']) });
  if (phase !== 'initial') {
    await reply(api.last(), phase === 'retry' ? 500 : body(items(5, 6), { oldest_seq: 3, latest_seq: 6, has_more: true }));
  }
  let seq = 6;
  let pages = 0;
  if (['pages', 'retry', 'failure', 'restart'].includes(phase)) await advance(1000);
  if (phase === 'older') await click('#logs-older');
  if (phase === 'download') await click('#logs-download');
  if (phase === 'pages' || (phase === 'restart' && r.bool())) {
    for (pages = r.int(phase === 'pages' ? 0 : 1, 4); pages > 0; pages -= 1) {
      seq += 1;
      await reply(api.last(), body(items(seq), { oldest_seq: 3, latest_seq: 100, has_more: true }));
    }
  }
  await toggleAuto();
  check($('#logs-auto-refresh').getAttribute('aria-checked') === 'false', 'toggle did not pause');
  const mark = api.calls.length;
  const pending = api.pending();
  for (const call of pending) {
    if (phase === 'failure') await reply(call, 500);
    else if (phase === 'restart') await reply(call, body(items(1), { oldest_seq: 1, latest_seq: 1 }));
    else if (phase === 'older') await reply(call, body(items(3, 4), { oldest_seq: 3, latest_seq: 6 }));
    else if (phase === 'download') await reply(call, body(items(5), { oldest_seq: 3, latest_seq: 6 }));
    else if (phase === 'pages') await reply(call, body(items(seq + 1), { oldest_seq: 3, latest_seq: 100, has_more: true }));
    else await reply(call, body(items(5, 6), { oldest_seq: 3, latest_seq: 6 }));
  }
  await advance(20_000);
  check(api.polls(mark) === 0, `${api.polls(mark)} automatic read(s) started after pause in phase ${phase}`);
  check(api.calls.length === mark, 'a read started by itself after pause');
  if (phase === 'pages') check(rows()[0] === seq + 1, 'pages read before the pause were dropped');
  if ($('#logs-refresh').disabled === false) {
    await click('#logs-refresh');
    check(api.calls.length === mark + 1 && !api.last().poll, 'manual refresh while paused');
    await reply(api.last(), body(items(200), { oldest_seq: 3, latest_seq: 200 }));
    await advance(20_000);
    check(api.calls.length === mark + 1, 'manual refresh restarted polling');
    await toggleAuto();
    await advance(1000);
    check(api.polls(mark) === 1 && api.last().params.get('after') === '200', 'resume did not poll');
  }
  hit(phase === 'pages' ? '310 310/B1' : '310');
}

// ---------- FV-311: every finished read or download schedules the next poll ----------
const FAILURES = [500, 'network', '{not json', '{"as_of":1}', 'timeout'];
const PHASES_311 = ['initial', 'poll', 'older', 'refresh', 'download', 'pages', 'restart'];
async function case311(r, hit, phase, outcome) {
  const pollSecs = r.pick([1, 2, 5, 30]);
  const timeoutSecs = 60;
  // A timed-out request is rejected by the browser; the fixture must do the same.
  const api = fakeApi({ pollSecs, timeoutSecs, honorAbort: outcome === 'timeout' });
  await open(api);
  const P = pollSecs * 1000;
  if (phase !== 'initial') await reply(api.last(), body(items(5, 6), { oldest_seq: 3, latest_seq: 6, has_more: true }));
  if (['poll', 'pages', 'restart'].includes(phase)) await advance(P);
  if (phase === 'older') await click('#logs-older');
  if (phase === 'refresh') await click('#logs-refresh');
  if (phase === 'download') {
    await click('#logs-download');
    for (let page = r.int(0, 3); page > 0; page -= 1) {
      await reply(api.last(), body(items(6 - page), { oldest_seq: 1, latest_seq: 6, has_more: true }));
    }
  }
  if (phase === 'pages') await reply(api.last(), body(items(7), { oldest_seq: 3, latest_seq: 9, has_more: true }));
  const running = api.last();
  const mark = api.calls.length;
  if (r.bool()) {
    await toggleAuto();
    await toggleAuto();
  }
  if (outcome !== 'timeout') {
    // Longer than several periods, shorter than the query timeout: nothing may overlap the running request.
    await advance(Math.min(3 * P, 50_000));
    check(api.calls.length === mark, `a second read overlapped a running ${phase}`);
  }
  if (outcome === 'timeout') await advance(timeoutSecs * 1000);
  else if (outcome !== 'ok') await reply(running, outcome);
  else if (phase === 'restart') {
    await reply(running, body(items(1), { oldest_seq: 1, latest_seq: 1 }));
    await reply(api.last(), body(items(1), { oldest_seq: 1, latest_seq: 1 }));
  } else if (phase === 'older' || phase === 'download') await reply(running, body(items(1, 2), { oldest_seq: 1, latest_seq: 6 }));
  else if (phase === 'pages') await reply(running, body(items(8, 9), { oldest_seq: 3, latest_seq: 9 }));
  else await reply(running, body(items(8, 9), { oldest_seq: 3, latest_seq: 9 }));
  const done = api.calls.length;
  check(api.pending().length === 0 || outcome === 'timeout', 'read left pending');
  await advance(P - 1);
  check(api.calls.length === done, `polled before the period after ${phase}/${outcome}`);
  await advance(1);
  check(api.calls.length === done + 1 && api.last().poll, `no single poll after ${phase}/${outcome} (${api.calls.length - done})`);
  hit(phase === 'download' && outcome !== 'ok' ? '311 311/B1' : '311');
}

// ---------- FV-312: retention off or a rejected read stops automatic reads ----------
const PHASES_312 = ['initial', 'poll', 'older', 'refresh', 'pages', 'retry'];
async function case312(r, hit, phase, cause) {
  const api = fakeApi();
  await open(api, { lang: r.pick(['ko', 'en']) });
  const t = screen.t;
  const off = body([], { max_entries: 0, oldest_seq: null, latest_seq: null });
  if (phase !== 'initial') {
    // Retention can only turn off with a restart; the empty prior buffer keeps the cursor at zero.
    const prior = cause === 'off' ? body([], { oldest_seq: null, latest_seq: null })
      : body(items(5, 6), { oldest_seq: 3, latest_seq: 6, has_more: true });
    await reply(api.last(), phase === 'retry' ? 500 : prior);
  }
  if (['poll', 'pages', 'retry'].includes(phase)) await advance(1000);
  if (phase === 'older') await click('#logs-older');
  if (phase === 'refresh') await click('#logs-refresh');
  if (phase === 'pages') await reply(api.last(), body(items(7), { oldest_seq: 3, latest_seq: 9, has_more: true }));
  await reply(api.last(), cause === 'off' ? off : cause);
  // Retention off seen after a confirmed cursor is a restart: the screen reads the new process once.
  if (cause === 'off') while (api.pending().length) await reply(api.last(), off);
  const mark = api.calls.length;
  await advance(60_000);
  check(api.calls.length === mark, `automatic read after ${cause} in ${phase}`);
  if (cause === 'off') {
    check(text().includes(t.logsDisabled) && $('#logs-auto-refresh').disabled && $('#logs-auto-refresh').getAttribute('aria-checked') === 'false', 'retention off not shown');
    check($('#logs-download').disabled && !$('#logs-older'), 'retention off still offers reads');
  } else {
    check(failureAlert() === (cause === 400 ? t.logsInvalidRequest : t.logsMethodNotAllowed), 'rejection message');
    await toggleAuto();
    await toggleAuto();
    await language(screen.lang === 'ko' ? 'en' : 'ko');
    await advance(60_000);
    check(api.calls.length === mark, `rejected request repeated after toggling in ${phase}`);
  }
  await click('#logs-refresh');
  check(api.calls.length === mark + 1 && !api.last().poll, 'explicit refresh unavailable');
  await reply(api.last(), cause === 'off' ? off : body(items(50), { oldest_seq: 3, latest_seq: 50 }));
  await advance(10_000);
  if (cause === 'off') check(api.calls.length === mark + 1, 'polling restarted while retention off');
  else check(api.polls(mark) === 1, 'successful explicit read did not restore polling');
  hit('312 312/B1');
}

// ---------- FV-313: incremental pages are read in turn and merged newest first ----------
async function case313(r, hit, growing, cap, overlap) {
  const relay = new Relay({ count: r.int(1, cap), cap });
  const api = fakeApi();
  await open(api);
  await reply(api.last(), relay.page(api.last().params));
  const shown = new Set(rows());
  relay.add(r.int(1, cap * 4));
  await advance(1000);
  let after = Math.max(...shown);
  let horizon = null;
  let pages = 0;
  while (api.pending().length) {
    check(api.pending().length === 1, 'pages read concurrently');
    const call = api.last();
    check(call.poll && call.params.get('after') === String(after) && !call.params.has('before'), `page ${pages} cursor ${call.params}, expected after=${after}`);
    const page = relay.page(call.params);
    horizon ??= page.latest_seq;
    for (const item of page.items) shown.add(item.seq);
    after = page.items.at(-1)?.seq ?? after;
    if (overlap && pages > 0) page.items.unshift(relay.entries.find((item) => item.seq === Number(call.params.get('after'))));
    // Events keep arriving while the pages are read.
    relay.add(growing ? r.int(cap, cap * 2) : 0);
    pages += 1;
    check(pages <= Math.ceil((horizon - 0) / cap) + 1, 'the collection does not end while events keep arriving');
    await reply(call, page);
  }
  check(after >= horizon, 'first-page horizon not reached');
  check(same(rows(), [...shown].sort((a, b) => b - a)), 'merged list is not the unique union, newest first');
  // Later polls continue from the cursor and nothing is lost.
  for (let poll = 0; poll < 200 && !same(rows()[0], relay.entries.at(-1).seq); poll += 1) {
    await advance(1000);
    while (api.pending().length) await reply(api.last(), relay.page(api.last().params));
  }
  check(same(rows(), relay.entries.map((item) => item.seq).reverse()), 'entries lost or duplicated across polls');
  hit(growing ? '313 313/B1' : '313');
}

// ---------- FV-314: only real retention loss after the confirmed seq is reported ----------
async function case314(r, hit, delta, mode) {
  const api = fakeApi();
  const s = await open(api, { lang: r.pick(['ko', 'en']) });
  const empty = mode === 'empty-start';
  let cursor = empty ? 0 : r.int(5, 50);
  await reply(api.last(), empty
    ? body([], { oldest_seq: null, latest_seq: null })
    : body(items(cursor), { oldest_seq: 1, latest_seq: cursor }));
  await advance(1000);
  check(api.last().params.get('after') === String(cursor), 'confirmed cursor');
  let lost = false;
  if (mode === 'second-page') {
    cursor += r.int(1, 5);
    await reply(api.last(), body(items(cursor), { oldest_seq: 1, latest_seq: cursor + 60, has_more: true }));
    check(api.last().params.get('after') === String(cursor), 'page cursor');
  }
  const oldest = Math.max(1, cursor + delta);
  lost = oldest > cursor + 1;
  const latest = Math.max(cursor, oldest) + r.int(0, 5);
  const matching = mode !== 'filtered' && latest > cursor;
  await reply(api.last(), body(matching ? items(latest) : [], { oldest_seq: oldest, latest_seq: latest }));
  check(text().includes(s.t.logsGapNotice) === lost, `oldest=${oldest} cursor=${cursor}: gap notice ${!lost}`);
  // Loss stays reported; a mismatching interval never reports one.
  let confirmed = latest;
  for (let poll = 0; poll < 3; poll += 1) {
    await advance(1000);
    check(api.last().params.get('after') === String(confirmed), 'cursor after the previous poll');
    const bound = confirmed + 1;
    confirmed += r.int(1, 8);
    await reply(api.last(), body([], { oldest_seq: Math.max(oldest, mode === 'filtered' ? bound : oldest), latest_seq: confirmed }));
    check(text().includes(s.t.logsGapNotice) === lost, lost ? 'loss notice vanished' : 'filter mismatch reported as loss');
  }
  await click('#logs-refresh');
  await reply(api.last(), body(items(confirmed), { oldest_seq: confirmed, latest_seq: confirmed }));
  check(!text().includes(s.t.logsGapNotice), 'fresh snapshot kept the loss notice');
  hit(delta === 1 || delta === 2 || mode === 'filtered' ? '314 314/B1' : '314');
}

// ---------- FV-315: a sequence that goes back drops the list and cursor ----------
async function case315(r, hit, kind, onLaterPage) {
  const api = fakeApi();
  await open(api);
  const oldest = r.int(5, 20);
  const latest = oldest + r.int(2, 10);
  await reply(api.last(), body(items(...range(oldest, latest)), { oldest_seq: oldest, latest_seq: latest }));
  await detail(latest);
  await detail(oldest);
  await advance(1000);
  let after = latest;
  if (onLaterPage) {
    after += r.int(1, 3);
    await reply(api.last(), body(items(after), { oldest_seq: oldest, latest_seq: after + 10, has_more: true }));
  }
  let restart;
  let next;
  if (kind === 'back') {
    const end = r.int(1, after - 1);
    restart = body(end > 1 ? items(end) : [], { oldest_seq: 1, latest_seq: end });
    next = range(1, end);
  } else if (kind === 'empty') {
    restart = body([], { oldest_seq: null, latest_seq: null });
    next = [];
  } else if (kind === 'caught-up') {
    const end = after + r.int(0, 3);
    restart = body(end > after ? items(end) : [], { oldest_seq: r.int(1, oldest - 1), latest_seq: end });
    next = range(Math.max(1, end - 3), end);
  } else {
    await reply(api.last(), body([], { oldest_seq: oldest, latest_seq: after }));
    check(rows().includes(oldest) && !api.pending().length, 'unchanged sequence treated as restart');
    check(same(expanded(), [latest, oldest]), 'unchanged sequence lost the list state');
    hit('315');
    return;
  }
  const mark = api.calls.length;
  await reply(api.last(), restart);
  check(api.calls.length === mark + 1, 'no read after the restart was seen');
  let fresh = api.last();
  check(fresh.poll && !fresh.params.has('after') && !fresh.params.has('before'), `restart read kept the cursor: ${fresh.params}`);
  check(rows().length === 0, 'old list kept after restart');
  if (r.bool()) {
    await reply(fresh, 500);
    check(rows().length === 0, 'old list returned after a failed restart read');
    await advance(1000);
    fresh = api.last();
    check(fresh.poll && !fresh.params.has('after') && !fresh.params.has('before'), 'retry reused the old cursor');
  }
  const end = next.at(-1) ?? null;
  await reply(fresh, body(items(...next), { oldest_seq: next[0] ?? null, latest_seq: end }));
  check(same(rows(), [...next].reverse()), 'restart result mixed with the old list');
  check(expanded().length === 0, 'expanded state of the old process applied to new entries');
  await advance(1000);
  check(api.last().params.get('after') === String(end ?? 0), `new cursor ${api.last().params.get('after')}, expected ${end ?? 0}`);
  hit(kind === 'caught-up' ? '315' : '315 315/B1');
}

// ---------- FV-316: older pages use the smallest shown seq and end ----------
async function case316(r, hit, cap) {
  const relay = new Relay({ count: r.int(cap + 1, cap * 5), cap });
  const api = fakeApi();
  await open(api);
  const filter = await randomFilter(r);
  for (const call of api.pending()) await reply(call, relay.page(call.params));
  const shown = new Set(rows());
  let more = Boolean($('#logs-older'));
  let older = 0;
  let failed = false;
  while ($('#logs-older') && older < 40) {
    check(more, 'older offered after the last page');
    if (r() < 0.3) {
      relay.add(r.int(1, 3));
      await advance(1000);
      while (api.pending().length) {
        const page = relay.page(api.last().params);
        for (const item of page.items) shown.add(item.seq);
        await reply(api.last(), page);
      }
      check(Boolean($('#logs-older')) === more, 'a forward poll changed the older offer');
    }
    const smallest = Math.min(...rows());
    const mark = api.calls.length;
    await click('#logs-older');
    $('#logs-older')?.click();
    await settle();
    check(api.calls.length === mark + 1, 'older read duplicated');
    const call = api.last();
    check(!call.poll && call.params.get('before') === String(smallest) && !call.params.has('after'), `older cursor ${call.params}, smallest shown ${smallest}`);
    check(same(filterOf(call.params), expectedFilter(filter)), 'older read changed filters');
    if (!failed && r() < 0.2) {
      failed = true;
      await reply(call, 500);
      check($('#logs-older') && same(rows(), [...shown].sort((a, b) => b - a)), 'failed older read lost the offer or rows');
      continue;
    }
    const page = relay.page(call.params);
    for (const item of page.items) shown.add(item.seq);
    more = page.has_more;
    await reply(call, page);
    older += 1;
    check(same(rows(), [...shown].sort((a, b) => b - a)), 'older entries not merged below without duplicates');
  }
  check(!$('#logs-older'), 'older never ended');
  hit(older > 0 ? '316 316/B1' : '316');
}

// ---------- FV-317: a rerender keeps expanded rows and keyboard focus ----------
const TARGETS = {
  detail: (s) => $(`#log-r-${s.row} .act button`),
  search: () => $('#logs-q'),
  event: () => $('#logs-event'),
  level: () => $('#logs-level-warn'),
  'search-button': () => $('#logs-search'),
  auto: () => $('#logs-auto-refresh'),
  language: () => $('#logs-language'),
  'settings-link': () => $('.navbar-item[href="/#/settings"]'),
  'help-link': () => $('.help-link'),
  logout: () => $('#logs-logout'),
  'session-clear': () => $('#logs-session-clear'),
  refresh: () => $('#logs-refresh'),
  download: () => $('#logs-download'),
  older: () => $('#logs-older'),
  'retry-button': () => $('.alert[data-tone="destructive"] button'),
};

async function case317(r, hit, target, trigger) {
  const api = fakeApi();
  await open(api, { sessionId: SESSION, lang: r.pick(['ko', 'en']) });
  let top = 10;
  await reply(api.last(), body(items(...range(5, top)), { oldest_seq: 1, latest_seq: top, has_more: true }));
  if (target === 'retry-button') {
    await advance(1000);
    await reply(api.last(), 500);
  }
  const wanted = range(5, top).filter(() => r() < 0.4);
  const state = { row: r.int(5, top) };
  if (!wanted.includes(state.row)) wanted.push(state.row);
  for (const seq of wanted) await detail(seq);
  wanted.sort((a, b) => b - a);
  type('unsubmitted draft');
  const node = TARGETS[target](state);
  check(node, `missing target ${target}`);
  node.focus();
  if (target === 'search') node.setSelectionRange(2, 6);
  check(document.activeElement === node, `target ${target} not focusable`);
  const kept = (when, expected = target) => {
    check(document.activeElement === TARGETS[expected](state), `expected focus on ${expected} ${when}`);
    check(same(expanded(), wanted), `expanded rows changed ${when}`);
    check($('#logs-q').value === 'unsubmitted draft', `draft lost ${when}`);
    if (target === 'search') check($('#logs-q').selectionStart === 2 && $('#logs-q').selectionEnd === 6, `selection lost ${when}`);
  };
  if (trigger === 'language') {
    await language(screen.lang === 'ko' ? 'en' : 'ko');
    kept('after language change');
    hit('317 317/B1');
    return;
  }
  await advance(1000);
  check(api.last().poll && api.pending().length === 1, 'no automatic poll');
  kept('when an automatic poll started');
  if (trigger === 'slow') {
    await advance(1500);
    kept('while a slow poll showed its busy state');
  }
  if (trigger === 'fail') {
    await reply(api.last(), 500);
  } else {
    const added = trigger === 'idle' ? [] : range(top + 1, top + r.int(1, 4));
    top = added.at(-1) ?? top;
    await reply(api.last(), body(items(...added), { oldest_seq: 1, latest_seq: top }));
    check(rows().length === top - 4, 'new entries not prepended');
  }
  // DASH-061 removes the error on recovery. Its retry action no longer exists.
  const recovered = target === 'retry-button' && trigger !== 'fail';
  if (recovered) check(!TARGETS['retry-button'](), 'retry button still present after recovery');
  kept(`after the ${trigger} poll`, recovered ? 'refresh' : target);
  hit(trigger === 'prepend' || trigger === 'slow' ? '317 317/B1' : '317');
}

// ---------- FV-318: a download keeps the filters it started with ----------
async function case318(r, hit) {
  const relay = new Relay({ count: r.int(30, 80), cap: r.int(2, 6) });
  const api = fakeApi({ auto: (call) => (call.params.has('limit') ? undefined : relay.page(call.params)) });
  const withSession = r() < 0.7;
  const s = await open(api, { sessionId: withSession ? SESSION : null, lang: r.pick(['ko', 'en']) });
  const filter = defaultFilter();
  filter.session = withSession ? SESSION : null;
  if (r.bool()) {
    filter.levels[r.pick(LEVELS)] = false;
    await level(LEVELS.find((name) => !filter.levels[name]));
  }
  if (r.bool()) {
    filter.q = 'value';
    await search(filter.q);
  }
  const mark = api.calls.length;
  const files = saved.length;
  await click('#logs-download');
  const expected = relay.entries.filter((item) => matches(item.entry, new URLSearchParams(Object.entries(expectedFilter(filter)).filter(([, v]) => v !== null))));
  let before = null;
  while (api.pending().length) {
    check(api.pending().length === 1, 'download overlapped');
    const call = api.last();
    check(same(filterOf(call.params), expectedFilter(filter)) && call.params.get('limit') === '1000', `download changed filters: ${call.params}`);
    check(call.params.get('before') === before && !call.params.has('after'), 'download cursor');
    check([...host.querySelectorAll('.filter-body input, .filter-body select, #logs-search')].every((node) => node.disabled), 'filter controls enabled while downloading');
    if (withSession) check($('#logs-session-clear').disabled, 'session filter clearable while downloading');
    // Every way a user can try to change the filters while the download runs.
    for (const selector of ['#logs-session-clear', '#logs-level-info', '#logs-level-warn', '#logs-level-error', '#logs-search', '#logs-refresh', '#logs-download']) $(selector)?.click();
    if (r.bool()) await toggleAuto();
    if (r.bool()) await language(r.pick(['ko', 'en']));
    await advance(3000);
    check(api.calls.length === mark + 1 + (before === null ? 0 : api.calls.slice(mark).filter((c) => c.params.has('before')).length), 'another read during download');
    const page = relay.page(call.params);
    before = String(page.items[0]?.seq ?? before);
    await reply(call, page);
  }
  check(saved.length === files + 1, 'download not saved');
  const lines = (await fileText(saved.at(-1))).split('\n').slice(0, -1);
  check(same(lines, expected.map((item) => JSON.stringify(item.entry))), 'file does not match the starting filters');
  check(s.urls.length === 0 && (!withSession || $('#logs-session-clear')), 'session filter removed during download');
  hit(withSession ? '318 318/B1' : '318');
}

// ---------- FV-319: the file ends at the first page and collects all earlier pages ----------
async function case319(r, hit, count, evict) {
  const max = evict ? count : 10000;
  const relay = new Relay({ count, cap: 1000, max });
  const api = fakeApi({ auto: (call) => (call.params.has('limit') ? undefined : relay.page(call.params)) });
  const s = await open(api, { lang: r.pick(['ko', 'en']) });
  const filter = defaultFilter();
  if (count && !evict && r.bool()) {
    filter.levels.warn = false;
    await level('warn');
  }
  const files = saved.length;
  const snapshot = relay.entries.filter((item) => matches(item.entry, new URLSearchParams(filter.levels.warn ? {} : { level: 'info,error' })));
  const started = new Date();
  const mark = api.calls.length;
  await click('#logs-download');
  if (!count) {
    check($('#logs-download'), 'download button missing');
  }
  let pages = 0;
  let before = null;
  let added = 0;
  while (api.pending().length) {
    const call = api.last();
    check(call.params.get('limit') === '1000' && !call.params.has('after') && call.params.get('before') === before && !call.poll, `download request ${call.params}`);
    const page = relay.page(call.params);
    before = String(page.items[0]?.seq);
    pages += 1;
    const extra = r.int(1, 1200);
    relay.add(extra);
    added += extra;
    // Time passes between pages; the file name keeps the start time.
    await advance(7000);
    await reply(call, page);
    check(pages <= 20, 'download does not end');
  }
  check(api.calls.length === mark + pages, 'extra reads');
  check(saved.length === files + 1, 'download not saved');
  const file = saved.at(-1);
  const content = await fileText(file);
  check(content === '' || content.endsWith('\n'), 'last line not terminated by LF');
  check(!content.includes('\r'), 'CR in file');
  const lines = content.split('\n').slice(0, -1);
  if (evict) {
    // Entries removed during collection may be missing, never replaced by newer ones.
    const known = snapshot.map((item) => JSON.stringify(item.entry));
    let position = -1;
    for (const line of lines) {
      const index = known.indexOf(line);
      check(index > position, 'file holds a newer, duplicated or unordered entry');
      position = index;
    }
    if (pages > 1) check(text().includes(s.t.logsGapNotice), 'eviction during download not reported');
  } else {
    check(same(lines, snapshot.map((item) => JSON.stringify(item.entry))), `file has ${lines.length} of ${snapshot.length} entries`);
    check(pages === Math.max(1, Math.ceil(snapshot.length / 1000)), 'page count');
  }
  const stamp = started.toISOString().replace(/\.\d{3}Z$/, 'Z').replace(/[-:]/g, '');
  check(file.name === `vnc-relay-logs-${stamp}.jsonl`, `file name ${file.name}, expected start ${stamp}`);
  hit(snapshot.length > 1000 && added > 0 ? '319 319/B1' : '319');
}

// ---------- FV-320: a failed or abandoned collection saves nothing ----------
const ENDINGS = [500, 400, 405, 401, 'network', '{not json', '{"as_of":1}', 'timeout', 'dispose', 'sign-out'];
async function case320(r, hit, ending, failingPage) {
  const api = fakeApi({ timeoutSecs: 5, honorAbort: ending === 'timeout' || r.bool(), auto: (call) => (call.params.has('limit') ? undefined : body(items(7, 8), { oldest_seq: 1 })) });
  const s = await open(api, { lang: r.pick(['ko', 'en']) });
  const files = saved.length;
  await click('#logs-download');
  for (let page = 1; page < failingPage; page += 1) {
    await reply(api.last(), body(items(20 - page), { oldest_seq: 1, latest_seq: 20, has_more: true }));
  }
  const running = api.last();
  check(!running.done, 'download not collecting');
  const leave = ending === 'dispose' || ending === 'sign-out';
  if (leave) {
    if (ending === 'dispose') s.handle.dispose();
    else await click('#logs-logout');
    check(running.signal.aborted, 'download request not aborted on leave');
    // A final page arriving afterwards would complete the collection.
    if (!running.done) await reply(running, body(items(1), { oldest_seq: 1, latest_seq: 20 }));
  } else if (ending === 'timeout') {
    await advance(5000);
    if (!running.done) await reply(running, body(items(1), { oldest_seq: 1, latest_seq: 20 }));
  } else await reply(running, ending);
  await advance(10);
  check(saved.length === files, `partial file saved after ${ending} on page ${failingPage}`);
  if (ending === 401 || ending === 'sign-out') {
    check(same(s.navigations, ['/login/']) && host.childElementCount === 0, 'protected screen kept');
  } else if (ending === 'dispose') {
    check(host.childElementCount === 0 && api.pending().length === 0, 'disposed screen kept running');
  } else {
    check(titles().includes(s.t.downloadFailed) && !$('#logs-download').disabled, 'failure not reported');
    // The next download holds only its own collection.
    await click('#logs-download');
    await reply(api.last(), body(items(3, 4), { oldest_seq: 3, latest_seq: 4 }));
    check(saved.length === files + 1, 'retry not saved');
    const content = await fileText(saved.at(-1));
    check(content === items(3, 4).map((item) => `${JSON.stringify(item.entry)}\n`).join(''), 'retry file holds entries of the failed collection');
  }
  hit((ending === 401 && failingPage === 2) || leave ? '320 320/B1' : '320');
}

// ---------- FV-356: before the first success is not "empty"; details keep every field ----------
const PRE_SUCCESS = ['session', 'first', 'failed', 'auto-retry', 'refresh-retry', 'filter-retry'];
async function case356Loading(r, hit, stage) {
  const api = fakeApi({ holdSession: stage === 'session' });
  const s = await open(api, { lang: r.pick(['ko', 'en']) });
  const failure = r.pick([500, 'network', '{not json']);
  if (!['session', 'first'].includes(stage)) await reply(api.last(), failure);
  if (stage === 'auto-retry') await advance(1000);
  if (stage === 'refresh-retry') await click('#logs-refresh');
  if (stage === 'filter-retry') await chooseEvent(r.pick(EVENTS));
  check(!text().includes(s.t.logsEmpty), `empty-result text shown before the first success (${stage})`);
  check(!$('.log-meta').textContent.includes('1,000') && rows().length === 0, 'retention counts shown before the first success');
  if (stage === 'session' || stage === 'first') {
    check($('.log-meta .badge')?.textContent === s.t.loading && $('td.empty').textContent === s.t.loading, 'loading state missing');
  }
  for (const release of api.sessions.splice(0)) release();
  await settle();
  if (api.pending().length === 0) {
    await click('#logs-refresh');
  }
  await reply(api.last(), body([], { oldest_seq: null, latest_seq: null }));
  check($('td.empty').textContent === s.t.logsEmpty, 'successful empty result not shown as empty');
  hit('356');
}

const KEYS = ['reason', 'detail', 'listeners', '__proto__', 'constructor', 'toString', '<b>', '키 key', 'a.b', '0', 'conn_id', 'n'];
// The summary column fields are scalars in the ops-info contract; the others may nest.
const SCALAR_KEYS = ['reason', 'detail', 'conn_id'];
function jsonValue(r, depth) {
  const kind = r.int(0, depth > 2 ? 4 : 6);
  if (kind === 0) return r.pick(['', 'MiXeD', '<img src=x onerror=alert(1)>', ' padded ', '한글 😀', 'line\nbreak\ttab', '"quoted"', 'null', '0']);
  if (kind === 1) return r.pick([0, 1, -1, 1.5, 65536, 9007199254740991, 1e21, -2.5e-7]);
  if (kind === 2) return r.bool();
  if (kind === 3) return null;
  if (kind === 4) return word(r, r.int(0, 40));
  if (kind === 5) return Array.from({ length: r.int(0, 3) }, () => jsonValue(r, depth + 1));
  return Object.fromEntries(Array.from({ length: r.int(0, 3) }, () => [r.pick(KEYS), jsonValue(r, depth + 1)]));
}

async function case356Details(r, hit) {
  const entries = range(1, r.int(1, 4)).map((seq) => {
    const extra = Array.from({ length: r.int(0, 8) }, () => {
      const key = r.pick(KEYS);
      return [key, jsonValue(r, SCALAR_KEYS.includes(key) ? 3 : 0)];
    });
    const pairs = [['ts', TS], ['level', r.pick([...LEVELS, 'debug'])], ['event', r.pick([...EVENTS, 'unknown_event'])], ...extra];
    // Through JSON text, as the relay sends it: "__proto__" stays an own field.
    const source = `{${[...new Map(pairs)].map(([k, v]) => `${JSON.stringify(k)}:${JSON.stringify(v)}`).join(',')}}`;
    return { seq, source };
  });
  const api = fakeApi();
  await open(api, { lang: r.pick(['ko', 'en']) });
  await reply(api.last(), `{"as_of":"${TS}","max_entries":10,"oldest_seq":1,"latest_seq":${entries.length},"has_more":false,"items":[${entries.map((e) => `{"seq":${e.seq},"entry":${e.source}}`).join(',')}]}`);
  check(same(rows(), entries.map((e) => e.seq).reverse()), `entries not listed newest first: ${entries.map((e) => e.source)}`);
  for (const { seq, source } of entries) {
    await detail(seq);
    const entry = JSON.parse(source);
    const fields = [...$(`#log-d-${seq} .log-detail`).children];
    check(same(fields.map((f) => f.querySelector('dt').textContent), Object.keys(entry)), `detail fields differ for ${source}`);
    Object.keys(entry).forEach((key, index) => {
      const value = Object.getOwnPropertyDescriptor(entry, key).value;
      const shown = fields[index].querySelector('dd');
      if (value !== null && typeof value === 'object') {
        check(JSON.stringify(JSON.parse(shown.textContent)) === JSON.stringify(value), `nested value of ${key} differs: ${shown.textContent}`);
      } else {
        check(shown.textContent === String(value), `value of ${key} differs: ${JSON.stringify(shown.textContent)}`);
      }
    });
    check(!$('.log-detail img, .log-detail script, .log-detail b'), 'log value became markup');
  }
  hit('356');
}

export async function run({ hit, assert, extended }) {
  host = document.getElementById('host');
  const violations = [];
  const scale = extended ? 2 : 1;
  const originalCreate = URL.createObjectURL;
  const originalRevoke = URL.revokeObjectURL;
  const originalClick = HTMLAnchorElement.prototype.click;
  let blob = null;
  URL.createObjectURL = (value) => { blob = value; return 'blob:fixture'; };
  URL.revokeObjectURL = () => {};
  HTMLAnchorElement.prototype.click = function () {
    if (this.download) saved.push({ name: this.download, blob });
    else originalClick.call(this);
  };
  installClock();

  async function judge(label, seed, body_) {
    try {
      await body_(rng(seed), hit);
    } catch (error) {
      violations.push(`${label} [seed ${seed}]: ${error.message}`);
    } finally {
      screen?.handle.dispose();
      screen = null;
      timers.clear();
    }
  }

  try {
    let seed = 1000;
    for (let i = 0; i < 25 * scale; i += 1) await judge('FV-306 sequence', ++seed, (r) => case306Sequence(r, hit));
    for (let i = 0; i < 16 * scale; i += 1) await judge('FV-306/B1', ++seed, (r) => case306LatePoll(r, hit));
    for (const phase of [...PHASES_307, ...PHASES_307]) await judge(`FV-307 ${phase}`, ++seed, (r) => case307(r, hit, phase));
    for (let i = 0; i < 4 * scale; i += 1) await judge('FV-308', ++seed, (r) => case308(r, hit));
    for (let i = 0; i < 16; i += 1) await judge('FV-309 invalid', ++seed, (r) => case309Invalid(r, hit, i));
    for (let i = 0; i < 10 * scale; i += 1) await judge('FV-309 valid', ++seed, (r) => case309Valid(r, hit));
    for (const phase of PHASES_310) {
      for (let i = 0; i < (phase === 'pages' ? 6 : 2); i += 1) await judge(`FV-310 ${phase}`, ++seed, (r) => case310(r, hit, phase));
    }
    for (const phase of PHASES_311) {
      for (const outcome of ['ok', ...FAILURES]) await judge(`FV-311 ${phase}/${outcome}`, ++seed, (r) => case311(r, hit, phase, outcome));
    }
    for (const phase of PHASES_312) {
      // An older read cannot meet a retention-off process: a restart ends the management session.
      const causes = phase === 'older' ? [400, 405] : ['off', 400, 405];
      for (const cause of causes) await judge(`FV-312 ${phase}/${cause}`, ++seed, (r) => case312(r, hit, phase, cause));
    }
    for (const growing of [false, true]) {
      for (let i = 0; i < 8; i += 1) await judge('FV-313', ++seed, (r) => case313(r, hit, growing, r.int(1, 4), i % 4 === 3));
      await judge('FV-313 full pages', ++seed, (r) => case313(r, hit, growing, 200, false));
    }
    for (const delta of [-3, 0, 1, 2, 3, 40]) {
      for (const mode of ['matching', 'filtered', 'second-page', 'empty-start']) await judge(`FV-314 ${mode} ${delta}`, ++seed, (r) => case314(r, hit, delta, mode));
    }
    for (const kind of ['back', 'empty', 'caught-up', 'unchanged']) {
      for (const later of [false, true]) {
        for (let i = 0; i < 2; i += 1) await judge(`FV-315 ${kind}${later ? ' later page' : ''}`, ++seed, (r) => case315(r, hit, kind, later));
      }
    }
    for (let i = 0; i < 12 * scale; i += 1) await judge('FV-316', ++seed, (r) => case316(r, hit, r.int(2, 6)));
    await judge('FV-316 full pages', ++seed, (r) => case316(r, hit, 200));
    for (const target of Object.keys(TARGETS)) {
      const triggers = ['prepend', 'idle', 'fail', 'slow'];
      if (target === 'language') triggers.push('language');
      for (const trigger of triggers) await judge(`FV-317 ${target}/${trigger}`, ++seed, (r) => case317(r, hit, target, trigger));
    }
    for (let i = 0; i < 14 * scale; i += 1) await judge('FV-318', ++seed, (r) => case318(r, hit));
    for (const count of [0, 1, 999, 1000, 1001, 2000, 2001, 3200]) await judge(`FV-319 n=${count}`, ++seed, (r) => case319(r, hit, count, false));
    for (const count of [1500, 2600]) await judge(`FV-319 eviction n=${count}`, ++seed, (r) => case319(r, hit, count, true));
    for (const ending of ENDINGS) {
      for (const page of [1, 2, 4]) await judge(`FV-320 ${ending} page ${page}`, ++seed, (r) => case320(r, hit, ending, page));
    }
    for (const stage of PRE_SUCCESS) await judge(`FV-356 ${stage}`, ++seed, (r) => case356Loading(r, hit, stage));
    for (let i = 0; i < 40 * scale; i += 1) await judge('FV-356 details', ++seed, (r) => case356Details(r, hit));
  } finally {
    restoreClock();
    URL.createObjectURL = originalCreate;
    URL.revokeObjectURL = originalRevoke;
    HTMLAnchorElement.prototype.click = originalClick;
  }
  // One line per failing scenario kind, with its first reproducing seed.
  const first = new Map();
  for (const violation of violations) {
    const kind = violation.replace(/ \[seed \d+\]/, '');
    if (!first.has(kind)) first.set(kind, violation);
  }
  assert(violations.length === 0, `${violations.length} violating cases\n${[...first.values()].join('\n')}`);
}
