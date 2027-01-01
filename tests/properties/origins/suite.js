// Properties of the sources screen (SCR-008), FV-326..335, the sources half of FV-360, and FV-361..363.
// The real screen (mountSources) runs against a controlled management API: every request stays open until the property
// answers it, and timers run on a virtual clock. Inputs and operation orders come from fixed seeds; a failure message
// names the property, the seed, and the step. Expected values come from dashboard.md SCR-008, 4.1, 5.5 and DASH-083..090.

import { mountSources } from '../../../web/dashboard/app/sources.js';
import { COPY } from '../../../web/dashboard/app/copy.js';
import { STORAGE_KEY } from '../../../web/dashboard/app/language.js';
import { sourcesBody } from '../../../web/dashboard/tests/sources-fixture.js';

const DENY_KEY = 'relay.deny.sources';
const POLL_MS = 30000;
const TIMEOUT_MS = 5000;
const LOGIN = '/login/';

// ---- deterministic randomness ----

function generator(seed) {
  let a = seed >>> 0;
  const next = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const int = (n) => Math.floor(next() * n);
  return {
    int,
    bool: (p = 0.5) => next() < p,
    pick: (list) => list[int(list.length)],
    shuffle(list) {
      const copy = [...list];
      for (let i = copy.length - 1; i > 0; i -= 1) {
        const j = int(i + 1);
        [copy[i], copy[j]] = [copy[j], copy[i]];
      }
      return copy;
    },
  };
}

// ---- virtual clock ----

const clock = { now: 0, seq: 0, timers: new Map() };
const channel = new MessageChannel();
let wake = null;
channel.port1.onmessage = () => wake?.();
// One macrotask: every pending microtask of the screen has run when it resolves.
const tick = () => new Promise((resolve) => {
  wake = resolve;
  channel.port2.postMessage(null);
});

function fire(id) {
  const timer = clock.timers.get(id);
  clock.timers.delete(id);
  clock.now = Math.max(clock.now, timer.at);
  timer.fn();
}

async function advance(ms) {
  const end = clock.now + ms;
  for (;;) {
    let due = null;
    for (const [id, timer] of clock.timers) {
      if (timer.at <= end && (due === null || timer.at < clock.timers.get(due).at)) due = id;
    }
    if (due === null) break;
    fire(due);
    await tick();
  }
  clock.now = end;
  await tick();
}

const pollTimers = () => [...clock.timers].filter(([, timer]) => timer.ms === POLL_MS).map(([id]) => id);

// ---- controlled management API ----

const reply = (status, body) => ({
  status,
  ok: status >= 200 && status < 300,
  text: () => Promise.resolve(typeof body === 'string' ? body : JSON.stringify(body)),
});
const errorBody = (code, details = {}) => ({ error: { code, message: `${code} message`, ...details } });

function row(ip, extra = {}) {
  return {
    ip, local: false, country: 'KR', asn: 64496, as_name: 'Example Org', attempts: 4, rejected: 1, aborted: 0,
    sessions: 1, last_seen_at: '2026-11-20T09:59:00.000Z', ...extra,
  };
}

// The server side of the fixture. `covers` lists, for each deny entry, the row addresses the entry covers.
function newServer(rows, { deny = [], covers = new Map(), denyEditable = true } = {}) {
  const server = {
    rows, deny: [...deny], covers, denyEditable, editEnabled: true, fileState: 'in_effect', pendingKeys: [],
    keyEditable: true, revision: 1, serial: 0,
  };
  server.cover = (entry, ips) => server.covers.set(entry, new Set(ips));
  server.entriesFor = (ip) => server.deny.filter((entry) => entry === ip || server.covers.get(entry)?.has(ip));
  // Another administrator replaces the list; the file revision moves.
  server.replace = (list) => {
    server.deny = [...list];
    server.revision += 1;
  };
  server.sources = (window) => {
    server.serial += 1;
    return sourcesBody({
      window,
      denyEditable: server.denyEditable,
      totals: { attempts: server.serial, rejected: 0, aborted: 0, sessions: 0 },
      addresses: {
        total: server.rows.length,
        items: server.rows.map((item) => ({ ...item, deny_entries: server.entriesFor(item.ip) })),
      },
      countries: { total: 0, items: [] },
      asns: { total: 0, items: [] },
    });
  };
  server.config = () => ({
    as_of: '2026-11-20T10:00:00.000Z',
    edit_enabled: server.editEnabled,
    revision: server.fileState === 'unreadable' ? null : `rev-${server.revision}`,
    file: { state: server.fileState, config_keys: [...server.pendingKeys], diagnostics: [] },
    items: [
      { key: 'limits.relay_connections', reload: 'dynamic', editable: true, value: 10 },
      { key: DENY_KEY, reload: 'dynamic', editable: server.keyEditable, value: [...server.deny] },
    ],
  });
  return server;
}

function createFixture(host, server, { lang = 'ko', sessionStatus = 200 } = {}) {
  clock.timers.clear();
  const fx = { server, lang, calls: [], navigations: [], host };
  fx.request = (path, init) => {
    const url = new URL(path, location.origin);
    const method = init.method ?? 'GET';
    if (url.pathname === '/api/v1/session') {
      return Promise.resolve(sessionStatus === 200
        ? reply(200, { csrf_token: 'fx-csrf', dashboard: { poll_secs: POLL_MS / 1000, query_timeout_secs: TIMEOUT_MS / 1000, terminate_timeout_secs: 5 } })
        : reply(sessionStatus, errorBody('unauthenticated')));
    }
    let kind;
    if (url.pathname === '/api/v1/sources') kind = 'sources';
    else if (url.pathname === '/api/v1/config') kind = method;
    else throw new Error(`unexpected request ${path}`);
    const call = {
      kind,
      path,
      window: url.searchParams.get('window'),
      poll: init.headers?.['X-Relay-Poll'] === '1',
      csrf: init.headers?.['X-CSRF-Token'] ?? null,
      body: init.body ? JSON.parse(init.body) : null,
      signal: init.signal,
      done: false,
    };
    // The answer a server that read its state when the request arrived would give.
    if (kind === 'sources') call.snapshot = server.sources(call.window);
    const promise = new Promise((resolve, reject) => {
      call.reply = (status, body) => {
        call.done = true;
        resolve(reply(status, body));
        return tick();
      };
      call.lose = () => {
        call.done = true;
        reject(new TypeError('network'));
        return tick();
      };
      init.signal.addEventListener('abort', () => {
        call.done = true;
        reject(new DOMException('aborted', 'AbortError'));
      });
    });
    fx.calls.push(call);
    return promise;
  };
  const storage = { getItem: (key) => (key === STORAGE_KEY ? lang : null), setItem: () => {} };
  fx.handle = mountSources(host, {
    request: fx.request, storage, preferredLanguages: [lang], navigate: (url) => fx.navigations.push(url),
  });
  fx.pending = (kind) => fx.calls.filter((call) => call.kind === kind && !call.done);
  fx.of = (kind) => fx.calls.filter((call) => call.kind === kind);
  return fx;
}

// Answers the first sources request, so the screen shows rows.
async function ready(fx) {
  await tick();
  const [call] = fx.pending('sources');
  await call.reply(200, call.snapshot);
}

// Answers every open sources request with the current server state until none is open.
async function drain(fx) {
  await tick();
  for (let i = 0; i < 10 && fx.pending('sources').length > 0; i += 1) {
    const [call] = fx.pending('sources');
    await call.reply(200, fx.server.sources(call.window));
  }
}

// The PATCH as the contract describes it: CSRF and revision are checked, then the whole list is replaced.
function serverPatch(fx, call) {
  const { server } = fx;
  if (call.csrf !== 'fx-csrf') return call.reply(403, errorBody('csrf_invalid'));
  if (call.body.revision !== `rev-${server.revision}`) return call.reply(409, errorBody('config_conflict'));
  server.replace(call.body.changes[DENY_KEY]);
  return call.reply(200, { as_of: '2026-11-20T10:00:00.000Z', result: 'applied', applied: [DENY_KEY] });
}

// ---- reading the screen ----

const q = (fx, selector) => fx.host.querySelector(selector);
const qa = (fx, selector) => [...fx.host.querySelectorAll(selector)];
const textOf = (node) => node?.textContent.trim() ?? null;
const shownSerial = (fx) => textOf(q(fx, '[data-kpi="attempts"] .metric'));
const timeText = (fx) => textOf(q(fx, '#sources-time'));
const alertTitle = (fx) => textOf(q(fx, '.sources-alerts .alert-title'));
const noticeText = (fx) => textOf(q(fx, '.sources-result .alert-title'));
const cardRows = (fx, card) => qa(fx, `[data-sources-card="${card}"] tbody tr:not(.data-table-empty)`);
const rowButtons = (fx) => qa(fx, '[data-deny-action]');
const buttonFor = (fx, action, ip) => rowButtons(fx).find((b) => b.dataset.denyAction === action && b.dataset.denyAddress === ip) ?? null;
const dialogParts = (fx) => {
  const dialog = q(fx, 'dialog');
  if (!dialog) return null;
  const [cancel, confirm] = dialog.querySelectorAll('.dialog-actions button');
  return { dialog, cancel, confirm };
};
const refresh = (fx) => q(fx, '#sources-refresh').click();
function choosePeriod(fx, value) {
  const select = q(fx, '#sources-period');
  select.value = value;
  select.dispatchEvent(new Event('change'));
}
const sentence = (fx, key, address) => COPY[fx.lang][key].replace('{address}', address ?? '');

// Opens the dialog of one row and confirms it. The config read is then open.
async function startChange(fx, assert, action, ip, context) {
  const button = buttonFor(fx, action, ip);
  assert(button !== null && !button.disabled, `${context}: no ${action} button for ${ip}`);
  button.click();
  dialogParts(fx).confirm.click();
  await tick();
}

async function readConfig(fx) {
  const [get] = fx.pending('GET');
  await get.reply(200, fx.server.config());
}

function languageOf(random) {
  return random.pick(['ko', 'en']);
}

// Three blockable rows with distinct addresses.
function plainRows(random, count = 3) {
  const hosts = random.shuffle(Array.from({ length: 40 }, (_, i) => i + 1)).slice(0, count);
  return hosts.map((n) => row(random.bool(0.7) ? `203.0.113.${n}` : `2001:db8::${n.toString(16)}`));
}

// ---- FV-326: period changes, late answers, single request ----

async function periods({ hit, assert }, host, rounds) {
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3260 + seed);
    const fx = createFixture(host, newServer(plainRows(random, 2)), { lang: languageOf(random) });
    await ready(fx);
    let selected = '1h';
    let selections = 0;
    let seen = 0;
    const issued = new Map();
    // Every request sent since the last look must ask for the selected period, and only one may be open.
    const observe = (context) => {
      const fresh = fx.of('sources').slice(seen);
      seen = fx.of('sources').length;
      for (const call of fresh) {
        assert(call.window === selected, `${context}: request for ${call.window}, selected ${selected}`);
        issued.set(call, selections);
      }
      assert(fx.pending('sources').length <= 1, `${context}: overlapping sources requests`);
      return fresh;
    };
    observe(`periods ${seed} entry`);
    for (let step = 0; step < 30; step += 1) {
      const context = `periods seed ${seed} step ${step}`;
      const [open] = fx.pending('sources');
      const op = random.pick(open ? ['ok', 'ok', 'fail', 'period', 'period', 'refresh'] : ['poll', 'poll', 'period', 'refresh']);
      if (op === 'period') {
        const next = random.pick(['1h', '24h']);
        const changed = next !== selected;
        if (changed) {
          selected = next;
          selections += 1;
        }
        choosePeriod(fx, next);
        await tick();
        const fresh = observe(context);
        if (changed && !open) assert(fresh.length === 1 && !fresh[0].poll, `${context}: period change sent no user request`);
        else assert(fresh.length === 0, `${context}: a request went out while one was open`);
      } else if (op === 'refresh') {
        refresh(fx);
        await tick();
        assert(observe(context).length === (open ? 0 : 1), `${context}: refresh request count`);
      } else if (op === 'poll') {
        const [timer] = pollTimers();
        if (timer === undefined) continue;
        fire(timer);
        await tick();
        const fresh = observe(context);
        assert(fresh.length === 1 && fresh[0].poll, `${context}: poll request`);
      } else {
        const stale = issued.get(open) !== selections;
        const before = [shownSerial(fx), timeText(fx), alertTitle(fx)];
        if (op === 'ok') await open.reply(200, open.snapshot);
        else if (random.bool()) await open.reply(500, errorBody('internal'));
        else await open.lose();
        const fresh = observe(context);
        if (stale) {
          assert(shownSerial(fx) === before[0] && timeText(fx) === before[1] && alertTitle(fx) === before[2],
            `${context}: answer of an earlier selection was applied`);
          assert(fresh.length === 1 && !fresh[0].poll, `${context}: selected period not asked for after the dropped answer`);
          hit(op === 'fail' && open.poll ? '326 326/B1' : '326');
        } else {
          assert(fresh.length === 0, `${context}: extra request`);
          if (op === 'ok') {
            assert(shownSerial(fx) === String(open.snapshot.totals.attempts), `${context}: current answer not shown`);
            assert(alertTitle(fx) === null, `${context}: alert left after success`);
          } else assert(shownSerial(fx) === before[0], `${context}: failure changed the values`);
          hit('326');
        }
      }
    }
    fx.handle.dispose();
  }
}

// ---- FV-327: polling after failures and rejections ----

async function polling({ hit, assert }, host, rounds) {
  const failures = ['500', '503', 'lost', 'timeout', 'invalid', '400', '405'];
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3270 + seed);
    const fx = createFixture(host, newServer(plainRows(random, 2)), { lang: languageOf(random) });
    await tick();
    const copy = COPY[fx.lang];
    let stopped = false;
    let hasData = false;
    for (let step = 0; step < 14; step += 1) {
      const context = `polling seed ${seed} step ${step}`;
      let [open] = fx.pending('sources');
      if (!open) {
        if (stopped || random.bool(0.25)) {
          const count = fx.of('sources').length;
          if (random.bool()) refresh(fx);
          else choosePeriod(fx, q(fx, '#sources-period').value === '1h' ? '24h' : '1h');
          await tick();
          assert(fx.of('sources').length === count + 1, `${context}: user query not sent`);
        } else await advance(POLL_MS);
        [open] = fx.pending('sources');
        assert(open !== undefined, `${context}: no request`);
      }
      const before = [shownSerial(fx), timeText(fx), cardRows(fx, 'addresses').map(textOf).join('|')];
      const outcome = random.bool(0.3) ? 'ok' : random.pick(failures);
      if (outcome === 'ok') await open.reply(200, open.snapshot);
      else if (outcome === 'lost') await open.lose();
      else if (outcome === 'timeout') await advance(TIMEOUT_MS);
      else if (outcome === 'invalid') await open.reply(200, '{"window":');
      else await open.reply(Number(outcome), errorBody(outcome === '500' ? 'internal' : 'invalid_request'));
      assert(open.done, `${context}: request still open`);

      if (outcome === 'ok') {
        stopped = false;
        hasData = true;
        assert(alertTitle(fx) === null, `${context}: alert after success`);
      } else {
        const rejected = outcome === '400' || outcome === '405';
        if (rejected) stopped = true;
        let expected = hasData ? copy.staleMessage : copy.failedMessage;
        if (rejected) expected = copy.sourcesRejected;
        assert(alertTitle(fx) === expected, `${context}: ${outcome} alert "${alertTitle(fx)}"`);
        assert(shownSerial(fx) === before[0] && timeText(fx) === before[1]
          && cardRows(fx, 'addresses').map(textOf).join('|') === before[2], `${context}: failure changed rows or success time`);
      }

      const count = fx.of('sources').length;
      await advance(stopped ? POLL_MS * 5 : POLL_MS - 1);
      assert(fx.of('sources').length === count, `${context}: request before the period ended or after a rejection`);
      if (!stopped) {
        await advance(1);
        const fresh = fx.of('sources').slice(count);
        assert(fresh.length === 1 && fresh[0].poll, `${context}: automatic poll did not continue after ${outcome}`);
      }
      if (outcome !== 'ok') hit(open.poll ? '327 327/B1' : '327');
    }
    fx.handle.dispose();
  }
}

// ---- FV-328: which rows offer which action ----

async function eligibility({ hit, assert }, host, rounds) {
  const kinds = ['none', 'single', 'spelled', 'cidr', 'host-cidr', 'range', 'mixed'];
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3280 + seed);
    const covers = new Map();
    const deny = [];
    const block = (entry, ip) => {
      deny.push(entry);
      covers.set(entry, new Set([...(covers.get(entry) ?? []), ip]));
    };
    const specs = random.shuffle(Array.from({ length: 30 }, (_, i) => i + 1)).slice(0, 6).map((n, index) => {
      const local = random.bool(0.3);
      const v6 = random.bool(0.4);
      let ip = v6 ? `2001:db8:${index}::${n.toString(16)}` : `198.51.100.${n}`;
      if (local) ip = v6 ? `fe80::${n.toString(16)}` : random.pick([`10.0.${index}.${n}`, `127.0.0.${n}`]);
      const kind = random.pick(kinds);
      const cidr = v6 ? '2001:db8::/32' : '198.51.100.0/24';
      const own = `${ip}/${v6 ? 128 : 32}`;
      if (kind === 'single') block(ip, ip);
      if (kind === 'spelled') block(ip.toUpperCase() === ip ? `0:${ip}` : ip.toUpperCase(), ip);
      if (kind === 'cidr') block(cidr, ip);
      if (kind === 'host-cidr') block(own, ip);
      if (kind === 'range') block(`${ip}-${ip}`, ip);
      if (kind === 'mixed') {
        const parts = random.shuffle([ip, random.pick([cidr, own, `${ip}-${ip}`])]);
        for (const part of parts) block(part, ip);
      }
      return { ip, local, kind };
    });
    const denyEditable = random.bool(0.75);
    const server = newServer(specs.map(({ ip, local }) => row(ip, { local })), { deny: [...new Set(deny)], covers, denyEditable });
    const fx = createFixture(host, server, { lang: languageOf(random) });
    await ready(fx);
    const copy = COPY[fx.lang];
    const rows = cardRows(fx, 'addresses');
    assert(rows.length === specs.length, `eligibility ${seed}: row count`);
    for (const [index, { ip, local, kind }] of specs.entries()) {
      const context = `eligibility seed ${seed} row ${ip} ${kind} local=${local} editable=${denyEditable}`;
      const cell = rows[index].lastElementChild;
      const blocked = kind !== 'none';
      const rangeCovered = ['cidr', 'host-cidr', 'range', 'mixed'].includes(kind);
      let action = null;
      if (denyEditable && !local && !rangeCovered) action = blocked ? 'unblock' : 'block';
      const buttons = [...cell.querySelectorAll('button')];
      assert(buttons.length === (action === null ? 0 : 1), `${context}: ${buttons.length} buttons`);
      if (action !== null) assert(buttons[0].dataset.denyAction === action, `${context}: action ${buttons[0].dataset.denyAction}`);
      assert((cell.querySelector('.badge') !== null) === blocked, `${context}: blocked badge`);
      assert(textOf(cell).includes(copy.denyRangeNote) === (denyEditable && !local && rangeCovered), `${context}: range note`);
      if (action !== null) {
        buttons[0].click();
        const parts = dialogParts(fx);
        assert(parts !== null && parts.dialog.open, `${context}: no dialog`);
        const title = action === 'block' ? copy.denyBlockTitle : copy.denyUnblockTitle;
        assert(textOf(parts.dialog.querySelector('h2')) === title && textOf(parts.dialog.querySelector('.mono')) === ip,
          `${context}: dialog subject`);
        assert(document.activeElement === parts.cancel, `${context}: focus not on cancel`);
        parts.cancel.click();
        await tick();
        assert(dialogParts(fx) === null || !dialogParts(fx).dialog.open, `${context}: dialog stays`);
        assert(fx.of('GET').length === 0 && fx.of('PATCH').length === 0, `${context}: opening or cancelling sent a request`);
      }
      hit(local || kind === 'mixed' ? '328 328/B1' : '328');
    }
    fx.handle.dispose();
  }
}

// ---- FV-329: no second change while one runs ----

async function busy({ hit, assert }, host, rounds) {
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3290 + seed);
    const rows = plainRows(random, 3);
    const unblocked = rows.filter(() => random.bool(0.4)).map((item) => item.ip);
    const fx = createFixture(host, newServer(rows, { deny: unblocked }), { lang: languageOf(random) });
    await ready(fx);
    const copy = COPY[fx.lang];
    const target = random.pick(rows).ip;
    const action = unblocked.includes(target) ? 'unblock' : 'block';
    await startChange(fx, assert, action, target, `busy ${seed}`);
    const label = action === 'block' ? copy.denyBlocking : copy.denyUnblocking;
    for (const phase of ['GET', 'PATCH']) {
      for (let step = 0; step < 6; step += 1) {
        const context = `busy seed ${seed} ${phase} step ${step}`;
        const op = random.pick(['confirm', 'cancel', 'row', 'row', 'rerender', 'language']);
        const parts = dialogParts(fx);
        if (op === 'confirm') parts.confirm.click();
        else if (op === 'cancel') parts.cancel.click();
        else if (op === 'row') random.pick(rowButtons(fx)).click();
        else if (op === 'language') {
          // A change of the screen language builds the rows and the dialog again.
          const select = q(fx, '#sources-language');
          select.value = fx.lang;
          select.dispatchEvent(new Event('change'));
        } else {
          refresh(fx);
          await drain(fx);
        }
        await tick();
        const now = dialogParts(fx);
        assert(now !== null && now.dialog.open, `${context}: dialog closed while the request runs`);
        assert(now.confirm.disabled && now.cancel.disabled, `${context}: dialog buttons enabled`);
        assert(textOf(now.confirm) === label, `${context}: confirm label ${textOf(now.confirm)}`);
        assert(rowButtons(fx).length === rows.length && rowButtons(fx).every((b) => b.disabled), `${context}: row button enabled`);
        assert(fx.of('GET').length === 1 && fx.of('PATCH').length === (phase === 'GET' ? 0 : 1), `${context}: extra change request`);
        hit('329 329/B1');
      }
      if (phase === 'GET') await readConfig(fx);
    }
    const [patch] = fx.pending('PATCH');
    await serverPatch(fx, patch);
    await drain(fx);
    assert(fx.of('GET').length === 1 && fx.of('PATCH').length === 1, `busy ${seed}: request count after the change`);
    assert(rowButtons(fx).every((b) => !b.disabled) && dialogParts(fx) === null, `busy ${seed}: still busy after the change`);
    hit('329');
    fx.handle.dispose();
  }
}

// ---- FV-330: entries of other administrators survive ----

async function concurrent({ hit, assert }, host, rounds) {
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3300 + seed);
    const context = `concurrent seed ${seed}`;
    const rows = plainRows(random, 3);
    const target = rows[0].ip;
    const action = random.pick(['block', 'unblock']);
    const initial = random.shuffle([
      ...(action === 'unblock' ? [target] : []),
      ...Array.from({ length: random.int(3) }, (_, i) => `192.0.2.${i + 1}`),
    ]);
    const fx = createFixture(host, newServer(rows, { deny: initial }), { lang: languageOf(random) });
    await ready(fx);
    const added = Array.from({ length: 1 + random.int(3) }, (_, i) => random.pick([`198.18.0.${i}`, `198.18.${i}.0/24`]));
    const when = random.pick(['after-rows', 'during-read', 'after-read']);
    const add = () => fx.server.replace(random.bool() ? [...fx.server.deny, ...added] : [...added, ...fx.server.deny]);
    if (when === 'after-rows') add();
    await startChange(fx, assert, action, target, context);
    if (when === 'during-read') add();
    const readRevision = `rev-${fx.server.revision}`;
    const readList = [...fx.server.deny];
    await readConfig(fx);
    if (when === 'after-read') add();
    const [patch] = fx.pending('PATCH');
    assert(patch !== undefined, `${context}: no PATCH`);
    assert(patch.body.revision === readRevision, `${context}: PATCH revision is not the one that was read`);
    const wanted = action === 'block' ? [...readList, target] : readList.filter((entry) => entry !== target);
    assert(JSON.stringify(patch.body.changes) === JSON.stringify({ [DENY_KEY]: wanted }), `${context}: PATCH list`);
    const stored = [...fx.server.deny];
    await serverPatch(fx, patch);
    await advance(TIMEOUT_MS * 3);
    assert(fx.of('PATCH').length === 1, `${context}: PATCH resent`);
    assert(added.every((entry) => fx.server.deny.includes(entry)), `${context}: another administrator's entry was lost`);
    if (when === 'after-read') {
      assert(JSON.stringify(fx.server.deny) === JSON.stringify(stored), `${context}: conflicting PATCH changed the list`);
      assert(noticeText(fx) === COPY[fx.lang].denyConflict, `${context}: notice ${noticeText(fx)}`);
    } else {
      assert(noticeText(fx) === sentence(fx, action === 'block' ? 'denyBlockDone' : 'denyUnblockDone', target), `${context}: notice`);
    }
    hit(when === 'after-read' ? '330 330/B1' : '330');
    fx.handle.dispose();
  }
}

// ---- FV-331: the file state gates the PATCH ----

async function gate({ hit, assert }, host, rounds) {
  const others = ['limits.relay_connections', 'timeouts.handshake_secs', 'relay.tcp_viewer.allow'];
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3310 + seed);
    const rows = plainRows(random, 2);
    const action = random.pick(['block', 'unblock']);
    const target = rows[0].ip;
    const fx = createFixture(host, newServer(rows, { deny: action === 'unblock' ? [target] : [] }), { lang: languageOf(random) });
    await ready(fx);
    const { server } = fx;
    server.fileState = random.pick(['pending', 'pending', 'pending', 'in_effect', 'restart_required', 'invalid', 'unreadable']);
    if (server.fileState !== 'in_effect') {
      server.pendingKeys = others.filter(() => random.bool());
      if (random.bool()) server.pendingKeys.splice(random.int(server.pendingKeys.length + 1), 0, DENY_KEY);
    }
    server.keyEditable = random.bool(0.85);
    const context = `gate seed ${seed} state ${server.fileState} keys ${server.pendingKeys} editable ${server.keyEditable}`;
    await startChange(fx, assert, action, target, context);
    await readConfig(fx);
    const allowed = (server.fileState === 'in_effect' || server.fileState === 'pending')
      && !server.pendingKeys.includes(DENY_KEY) && server.keyEditable;
    assert(fx.of('PATCH').length === (allowed ? 1 : 0), `${context}: PATCH count ${fx.of('PATCH').length}`);
    if (allowed) await serverPatch(fx, fx.of('PATCH')[0]);
    else assert(noticeText(fx) === COPY[fx.lang].denyFileState, `${context}: notice ${noticeText(fx)}`);
    await drain(fx);
    const otherOnly = server.fileState === 'pending' && server.pendingKeys.length > 0 && !server.pendingKeys.includes(DENY_KEY);
    hit(otherOnly && server.keyEditable ? '331 331/B1' : '331');
    fx.handle.dispose();
  }
}

// ---- FV-332: nothing to change ----

async function nothingToDo({ hit, assert }, host, rounds) {
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3320 + seed);
    const context = `no-op seed ${seed}`;
    const octet = 1 + random.int(200);
    const target = `203.0.113.${octet}`;
    const rows = [row(target), row('198.51.100.7')];
    const action = random.pick(['block', 'unblock']);
    const unrelated = Array.from({ length: random.int(3) }, (_, i) => `192.0.2.${i + 1}`);
    const fx = createFixture(host, newServer(rows, { deny: action === 'unblock' ? [...unrelated, target] : unrelated }),
      { lang: languageOf(random) });
    await ready(fx);
    const { server } = fx;
    let covering = null;
    if (action === 'block') {
      server.replace(random.shuffle([...unrelated, target]));
    } else {
      if (random.bool()) {
        covering = random.pick(['203.0.113.0/24', `${target}/32`, `${target}-203.0.113.254`]);
        server.cover(covering, [target]);
      }
      server.replace(covering === null ? unrelated : [...unrelated, covering]);
    }
    const stored = [...server.deny];
    await startChange(fx, assert, action, target, context);
    const sources = fx.of('sources').length;
    await readConfig(fx);
    assert(fx.of('PATCH').length === 0, `${context}: PATCH without a change`);
    assert(JSON.stringify(server.deny) === JSON.stringify(stored), `${context}: list changed`);
    const expected = action === 'block' ? sentence(fx, 'denyBlockDone', target) : COPY[fx.lang].denyNothingToRemove;
    assert(noticeText(fx) === expected, `${context}: notice ${noticeText(fx)}`);
    const fresh = fx.of('sources').slice(sources);
    assert(fresh.length === 1 && !fresh[0].poll && !fresh[0].done, `${context}: rows not asked for again`);
    await drain(fx);
    assert(fx.of('sources').length === sources + 1, `${context}: more than one query`);
    const cell = cardRows(fx, 'addresses')[0].lastElementChild;
    if (action === 'block' || covering !== null) assert(cell.querySelector('.badge') !== null, `${context}: row not blocked`);
    if (covering !== null) {
      assert(cell.querySelector('button') === null && textOf(cell).includes(COPY[fx.lang].denyRangeNote),
        `${context}: covered row offers an action`);
    } else {
      assert(cell.querySelector('button')?.dataset.denyAction === (action === 'block' ? 'unblock' : 'block'), `${context}: row action`);
    }
    hit(covering === null ? '332 334 334/B1' : '332 332/B1');
    fx.handle.dispose();
  }
}

// ---- FV-333: results of the PATCH ----

const OUTCOMES = [
  { name: 'applied-then-lost', key: 'denyUnknown', requery: true, applied: true, send: (call) => call.lose() },
  { name: 'lost', key: 'denyUnknown', requery: true, send: (call) => call.lose() },
  { name: 'timeout', key: 'denyUnknown', requery: true, send: () => advance(TIMEOUT_MS) },
  { name: '500', key: 'denyUnknown', requery: true, send: (call) => call.reply(500, errorBody('internal')) },
  { name: '502', key: 'denyUnknown', requery: true, send: (call) => call.reply(502, 'bad gateway') },
  { name: 'bad-body', key: 'denyUnknown', requery: true, send: (call) => call.reply(200, '{"result":') },
  { name: 'odd-result', key: 'denyUnknown', requery: true, send: (call) => call.reply(200, { result: 'queued' }) },
  { name: 'conflict', key: 'denyConflict', requery: false, send: (call) => call.reply(409, errorBody('config_conflict')) },
  { name: 'file-invalid', key: 'denyFileState', requery: false, send: (call) => call.reply(409, errorBody('config_file_invalid')) },
  { name: 'restart', key: 'denyFileState', requery: false, send: (call) => call.reply(409, errorBody('config_restart_pending')) },
  { name: 'invalid-request', key: 'denyRequestFailed', requery: false, send: (call) => call.reply(400, errorBody('invalid_request')) },
  { name: 'csrf', key: 'denyRequestFailed', requery: false, send: (call) => call.reply(403, errorBody('csrf_invalid')) },
  { name: 'edit-off', key: 'configEditDisabled', requery: true, send: (call) => call.reply(403, errorBody('config_edit_disabled')) },
  {
    name: 'config-invalid', key: 'denyInvalid', requery: false,
    send: (call) => call.reply(400, errorBody('config_invalid', { diagnostics: [{ code: 'fv_unlisted', message: 'fv reason' }] })),
  },
];

async function patchResults({ hit, assert }, host, rounds) {
  for (let seed = 0; seed < rounds * OUTCOMES.length; seed += 1) {
    const random = generator(3330 + seed);
    const outcome = OUTCOMES[seed % OUTCOMES.length];
    const action = random.pick(['block', 'unblock']);
    const rows = plainRows(random, 2);
    const target = rows[0].ip;
    const context = `patch results seed ${seed} ${outcome.name} ${action}`;
    const fx = createFixture(host, newServer(rows, { deny: action === 'unblock' ? [target] : [] }), { lang: languageOf(random) });
    await ready(fx);
    await startChange(fx, assert, action, target, context);
    await readConfig(fx);
    const [patch] = fx.pending('PATCH');
    const sources = fx.of('sources').length;
    if (outcome.applied) fx.server.replace(patch.body.changes[DENY_KEY]);
    await outcome.send(patch);
    let expected = COPY[fx.lang][outcome.key];
    if (outcome.key === 'denyInvalid') expected = expected.replace('{diagnostic}', 'fv reason (fv_unlisted)');
    assert(noticeText(fx) === expected, `${context}: notice ${noticeText(fx)}`);
    assert(dialogParts(fx) === null, `${context}: dialog left open`);
    const fresh = fx.of('sources').slice(sources);
    assert(fresh.length === (outcome.requery ? 1 : 0) && fresh.every((call) => !call.poll), `${context}: ${fresh.length} queries`);
    await drain(fx);
    await advance(POLL_MS);
    await drain(fx);
    await advance(POLL_MS);
    await drain(fx);
    assert(fx.of('PATCH').length === 1 && fx.of('GET').length === 1, `${context}: change request resent`);
    assert(noticeText(fx) === expected, `${context}: notice replaced later`);
    hit('333 333/B1');
    fx.handle.dispose();
  }
}

// ---- FV-334: the query after a change is never dropped ----

async function requeryKept({ hit, assert }, host, rounds) {
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3340 + seed);
    const context = `requery seed ${seed}`;
    const rows = plainRows(random, 2);
    const action = random.pick(['block', 'unblock']);
    const target = rows[0].ip;
    const fx = createFixture(host, newServer(rows, { deny: action === 'unblock' ? [target] : [] }), { lang: languageOf(random) });
    await ready(fx);
    await startChange(fx, assert, action, target, context);
    // What runs when the change ends: nothing, an automatic poll, or a user query.
    const running = random.pick(['none', 'poll', 'poll', 'refresh']);
    if (running === 'poll') {
      fire(pollTimers()[0]);
      await tick();
    } else if (running === 'refresh') {
      refresh(fx);
      await tick();
    }
    const [open] = fx.pending('sources');
    await readConfig(fx);
    const count = fx.of('sources').length;
    await serverPatch(fx, fx.pending('PATCH')[0]);
    let periodChanged = false;
    if (running === 'none') {
      assert(fx.of('sources').length === count + 1 && fx.pending('sources').length === 1, `${context}: no query after the change`);
    } else {
      assert(fx.of('sources').length === count && fx.pending('sources').length === 1, `${context}: query overlaps the running one`);
      periodChanged = random.bool(0.3);
      if (periodChanged) choosePeriod(fx, '24h');
      const end = random.pick(['ok', '500', 'lost', '400']);
      // The running request was read before the change.
      if (end === 'ok') await open.reply(200, open.snapshot);
      else if (end === 'lost') await open.lose();
      else await open.reply(Number(end), errorBody(end === '500' ? 'internal' : 'invalid_request'));
    }
    const later = fx.of('sources').slice(count);
    assert(later.length === 1 && !later[0].poll && fx.pending('sources').length === 1, `${context}: waiting query not sent`);
    assert(later[0].window === (periodChanged ? '24h' : '1h'), `${context}: window ${later[0].window}`);
    // A failure of a waiting query must not remove the next one either; answer until none is left.
    await drain(fx);
    assert(fx.pending('sources').length === 0, `${context}: queries never end`);
    const last = fx.of('sources').at(-1);
    assert(!last.poll, `${context}: last query is a poll`);
    assert(cardRows(fx, 'addresses')[0].lastElementChild.querySelector('button')?.dataset.denyAction
      === (action === 'block' ? 'unblock' : 'block'), `${context}: rows show the state before the change`);
    hit(running === 'poll' ? '334 334/B1' : '334');
    fx.handle.dispose();
  }
}

// ---- FV-335: an earlier query does not consume the focus target of a later change ----

async function focusTarget({ hit, assert }, host, rounds) {
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3350 + seed);
    const context = `focus seed ${seed}`;
    const rows = plainRows(random, 3);
    const [first, second] = [rows[0].ip, rows[1].ip];
    const firstAction = random.pick(['block', 'unblock']);
    const secondAction = random.pick(['block', 'unblock']);
    const deny = [...(firstAction === 'unblock' ? [first] : []), ...(secondAction === 'unblock' ? [second] : [])];
    const fx = createFixture(host, newServer(rows, { deny }), { lang: languageOf(random) });
    await ready(fx);
    const change = async (action, ip, result) => {
      await startChange(fx, assert, action, ip, context);
      await readConfig(fx);
      const [patch] = fx.pending('PATCH');
      if (result === 'applied') await serverPatch(fx, patch);
      else {
        if (result === 'applied-then-lost') fx.server.replace(patch.body.changes[DENY_KEY]);
        await patch.lose();
      }
    };
    await change(firstAction, first, 'applied');
    const [earlier] = fx.pending('sources');
    assert(earlier !== undefined, `${context}: first change asked for no rows`);
    const result = random.pick(['applied', 'applied', 'applied-then-lost', 'lost']);
    await change(secondAction, second, result);
    assert(fx.pending('sources').length === 1 && fx.pending('sources')[0] === earlier, `${context}: overlapping queries`);
    assert(document.activeElement === buttonFor(fx, secondAction, second), `${context}: focus not back on the caller`);
    const answer = random.pick(['fresh', 'fresh', 'old', 'fail']);
    if (answer === 'fresh') await earlier.reply(200, fx.server.sources(earlier.window));
    else if (answer === 'old') await earlier.reply(200, earlier.snapshot);
    else await earlier.reply(500, errorBody('internal'));
    const [later] = fx.pending('sources');
    assert(later !== undefined && later !== earlier, `${context}: second query missing`);
    const removedByEarlier = answer === 'fresh' && buttonFor(fx, secondAction, second) === null;
    await later.reply(200, fx.server.sources(later.window));
    const caller = buttonFor(fx, secondAction, second);
    assert((caller === null) === (result !== 'lost'), `${context}: rows after the second change`);
    const expected = caller ?? q(fx, '.sources-result');
    assert(document.activeElement === expected,
      `${context} ${firstAction}/${secondAction}/${result}/${answer}: focus on ${document.activeElement?.tagName}.${document.activeElement?.className}`);
    hit(removedByEarlier && secondAction === 'block' ? '335 335/B1' : '335');
    fx.handle.dispose();
  }
}

// ---- FV-360 (sources half): 401 clears values and requests ----

async function unauthorized({ hit, assert }, host, rounds) {
  const stages = ['session', 'entry', 'poll', 'refresh', 'period', 'config', 'patch', 'poll-during-config', 'config-during-poll'];
  for (let seed = 0; seed < rounds * stages.length; seed += 1) {
    const random = generator(3600 + seed);
    const stage = stages[seed % stages.length];
    const context = `unauthorized seed ${seed} ${stage}`;
    const rows = plainRows(random, 2);
    const fx = createFixture(host, newServer(rows), { lang: languageOf(random), sessionStatus: stage === 'session' ? 401 : 200 });
    const deny = async (call) => call.reply(401, errorBody('unauthenticated'));
    if (stage === 'entry') {
      await tick();
      await deny(fx.pending('sources')[0]);
    } else if (stage === 'session') {
      await tick();
    } else {
      await ready(fx);
      if (stage === 'poll') {
        await advance(POLL_MS);
        await deny(fx.pending('sources')[0]);
      } else if (stage === 'refresh') {
        refresh(fx);
        await tick();
        await deny(fx.pending('sources')[0]);
      } else if (stage === 'period') {
        choosePeriod(fx, '24h');
        await tick();
        // The answer of an earlier selection ends the management session as well.
        if (random.bool()) choosePeriod(fx, '1h');
        await deny(fx.pending('sources')[0]);
      } else {
        await startChange(fx, assert, 'block', rows[0].ip, context);
        if (stage === 'poll-during-config' || stage === 'config-during-poll') {
          fire(pollTimers()[0]);
          await tick();
        }
        if (stage === 'patch') {
          await readConfig(fx);
          await deny(fx.pending('PATCH')[0]);
        } else await deny(fx.pending(stage === 'poll-during-config' ? 'sources' : 'GET')[0]);
      }
    }
    assert(fx.navigations.length === 1 && fx.navigations[0] === LOGIN, `${context}: navigation ${fx.navigations}`);
    assert(host.childNodes.length === 0, `${context}: protected values left on the page`);
    assert(fx.calls.every((call) => call.done || call.signal.aborted), `${context}: request still running`);
    assert(clock.timers.size === 0, `${context}: ${clock.timers.size} timers left`);
    const count = fx.calls.length;
    await advance(POLL_MS * 3);
    assert(fx.calls.length === count && host.childNodes.length === 0 && fx.navigations.length === 1, `${context}: activity after leaving`);
    hit('360');
    fx.handle.dispose();
  }
}

// ---- FV-361: values and order as received, replaced by every response ----

function randomSources(random, window) {
  const number = () => random.pick([0, 1, random.int(1000), 1000000 + random.int(9000000)]);
  const counts = () => ({ attempts: number(), rejected: number(), aborted: number(), sessions: number() });
  const size = () => random.pick([0, 1, 2, 3 + random.int(8)]);
  const addresses = random.shuffle(Array.from({ length: 50 }, (_, i) => i)).slice(0, size())
    .map((n) => ({ ...row(`198.51.100.${n}`), ...counts(), deny_entries: [] }));
  const countries = random.shuffle(['KR', 'US', 'JP', 'DE', 'GB', 'FR', 'BR', 'IN', 'AU', 'CA', null]).slice(0, size())
    .map((country) => ({ country, addresses: number(), ...counts() }));
  const asns = random.shuffle(Array.from({ length: 50 }, (_, i) => 64496 + i)).slice(0, size())
    .map((asn) => ({ asn, as_name: `Org ${asn}`, addresses: number(), ...counts() }));
  const part = (items) => ({ total: items.length + (items.length > 0 && random.bool() ? 1 + random.int(5000) : 0), items });
  return sourcesBody({
    window,
    totals: counts(),
    addresses: part(addresses),
    countries: part(countries),
    asns: part(asns),
  });
}

async function replacement({ hit, assert }, host, rounds) {
  const digits = (node) => node.textContent.replace(/\D/g, '');
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3610 + seed);
    const fx = createFixture(host, newServer([]), { lang: languageOf(random) });
    await tick();
    for (let step = 0; step < 4; step += 1) {
      const context = `replacement seed ${seed} step ${step}`;
      if (step > 0) await advance(POLL_MS);
      const [call] = fx.pending('sources');
      const body = randomSources(random, call.window);
      await call.reply(200, body);
      const totals = [body.totals.attempts, body.totals.rejected, body.totals.aborted, body.totals.sessions,
        body.addresses.total, body.countries.total, body.asns.total];
      const shown = qa(fx, '[data-kpi] .metric').map(digits);
      assert(JSON.stringify(shown) === JSON.stringify(totals.map(String)), `${context}: summary ${shown} for ${totals}`);
      const tables = {
        addresses: body.addresses.items.map((i) => [i.ip, i.attempts, i.rejected, i.aborted, i.sessions]),
        countries: body.countries.items.map((i) => [i.country, i.addresses, i.attempts, i.rejected, i.aborted, i.sessions]),
        asns: body.asns.items.map((i) => [`AS${i.asn}`, i.as_name, i.addresses, i.attempts, i.rejected, i.aborted, i.sessions]),
      };
      for (const [name, expected] of Object.entries(tables)) {
        const got = cardRows(fx, name).map((tr, index) => {
          const cells = [...tr.children];
          const item = expected[index] ?? [];
          if (name === 'addresses') return [textOf(cells[0]), ...cells.slice(3, 7).map((c) => Number(digits(c)))];
          if (name === 'countries') {
            const label = textOf(cells[0]);
            const code = item[0] === null ? (label === COPY[fx.lang].unknownValue ? null : label) : (label.includes(item[0]) ? item[0] : label);
            return [code, ...cells.slice(1).map((c) => Number(digits(c)))];
          }
          return [textOf(cells[0]), textOf(cells[1]), ...cells.slice(2).map((c) => Number(digits(c)))];
        });
        assert(JSON.stringify(got) === JSON.stringify(expected), `${context}: ${name} rows ${JSON.stringify(got)}`);
        const badge = q(fx, `[data-sources-card="${name}"] .card-title .badge`);
        const { total, items } = body[name];
        const numbers = total > items.length ? [total, items.length] : [total];
        const found = (badge.textContent.match(/\d[\d,. ]*\d|\d/g) ?? []).map((t) => Number(t.replace(/\D/g, '')));
        assert(JSON.stringify(found.sort((a, b) => a - b)) === JSON.stringify(numbers.sort((a, b) => a - b)),
          `${context}: ${name} count "${badge.textContent}" for ${total}/${items.length}`);
      }
      hit('361');
    }
    fx.handle.dispose();
  }
}

// ---- FV-362: lookup links ----

async function links({ hit, assert }, host, rounds) {
  const names = {
    ko: (value) => `ipinfo.io에서 ${value} 조회 (새 탭에서 열림)`,
    en: (value) => `Look up ${value} on ipinfo.io (opens in a new tab)`,
  };
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3620 + seed);
    const items = random.shuffle(Array.from({ length: 40 }, (_, i) => i + 1)).slice(0, 5).map((n) => {
      const local = random.bool(0.35);
      let ip = random.bool() ? `203.0.113.${n}` : `2001:db8::${n.toString(16)}`;
      if (local) ip = random.pick([`10.1.2.${n}`, `127.0.0.${n}`, `fe80::${n.toString(16)}`, `100.64.0.${n}`]);
      const asn = random.bool(0.6) ? 64496 + n : null;
      return row(ip, { local, asn, as_name: asn !== null && random.bool() ? `Org ${n}` : null, country: local ? null : 'US' });
    });
    const server = newServer(items);
    const fx = createFixture(host, server, { lang: languageOf(random) });
    await tick();
    const [call] = fx.pending('sources');
    const asns = items.map(({ asn }) => ({ asn, as_name: null, addresses: 1, attempts: 1, rejected: 0, aborted: 0, sessions: 0 }));
    await call.reply(200, { ...call.snapshot, asns: { total: asns.length, items: asns } });
    const checkLink = (cell, value, context) => {
      const anchors = [...cell.querySelectorAll('a')];
      assert(anchors.length === 1, `${context}: ${anchors.length} links`);
      const [a] = anchors;
      assert(a.getAttribute('href') === `https://ipinfo.io/${value}`, `${context}: href ${a.getAttribute('href')}`);
      assert(a.target === '_blank' && a.rel === 'noopener noreferrer', `${context}: target/rel`);
      assert(a.getAttribute('aria-label') === names[fx.lang](value), `${context}: name ${a.getAttribute('aria-label')}`);
      assert(textOf(a) === value, `${context}: text`);
    };
    const addressRows = cardRows(fx, 'addresses');
    const asnRows = cardRows(fx, 'asns');
    for (const [index, item] of items.entries()) {
      const context = `links seed ${seed} ${item.ip} local=${item.local} asn=${item.asn}`;
      const cells = addressRows[index].children;
      if (item.local) {
        assert(cells[0].querySelector('a') === null, `${context}: local address is linked`);
        assert(textOf(cells[0].querySelector('.badge')) === COPY[fx.lang].localAddress, `${context}: local badge`);
      } else checkLink(cells[0], item.ip, context);
      for (const cell of [cells[2], asnRows[index].children[0]]) {
        if (item.asn === null) assert(cell.querySelector('a') === null, `${context}: unknown ASN is linked`);
        else checkLink(cell, `AS${item.asn}`, context);
      }
      hit('362');
    }
    assert(qa(fx, 'img[src], script[src], iframe, link[href], source[src]').every((n) => !n.outerHTML.includes('ipinfo.io')),
      `links seed ${seed}: element that loads from ipinfo.io`);
    assert(fx.calls.every((c) => c.path.startsWith('/api/v1/')), `links seed ${seed}: request outside the management API`);
    fx.handle.dispose();
  }
  assert(performance.getEntriesByType('resource').every((entry) => !new URL(entry.name).hostname.endsWith('ipinfo.io')),
    'links: the page requested ipinfo.io');
}

// ---- FV-363: database states, causes, attribution ----

// dashboard.md 9.3.8, CPY-264..278.
const DB_TEXT = {
  ko: {
    states: { not_configured: '설정 안 됨', loaded: '사용 중', stale: '이전 DB 사용 중', unavailable: '읽기 실패' },
    labels: ['종류', '빌드 시각', '읽은 시각'],
    notes: {
      not_configured: (key) => `설정 파일의 ${key}에 DB 파일 경로를 넣고 VNC Relay를 재시작하면 이 정보를 찾습니다.`,
      stale: (reason) => `파일을 다시 읽지 못해 이전 DB를 계속 씁니다. 원인: ${reason}. 파일을 고치면 자동으로 다시 읽습니다.`,
      unavailable: (reason) => `DB 파일을 읽지 못했습니다. 원인: ${reason}. 파일을 고치면 자동으로 다시 읽습니다.`,
    },
    reasons: {
      file_unreadable: '파일이 없거나 읽을 수 없음',
      file_too_large: '파일이 256 MiB보다 큼',
      invalid_format: 'MMDB 파일이 아니거나 검사에 실패함',
      unsupported_data: '이 DB에 필요한 국가 또는 ASN 값이 없음',
    },
  },
  en: {
    states: { not_configured: 'Not configured', loaded: 'In use', stale: 'Using previous file', unavailable: 'Load failed' },
    labels: ['Type', 'Built', 'Loaded'],
    notes: {
      not_configured: (key) => `Set ${key} in the configuration file to a database file path and restart the VNC Relay to look up this information.`,
      stale: (reason) => `The file could not be read again, so the previous database is still in use. Cause: ${reason}. The file is read again automatically after it is fixed.`,
      unavailable: (reason) => `The database file could not be read. Cause: ${reason}. The file is read again automatically after it is fixed.`,
    },
    reasons: {
      file_unreadable: 'File missing or unreadable',
      file_too_large: 'File larger than 256 MiB',
      invalid_format: 'Not a valid MMDB file',
      unsupported_data: 'No country or ASN data for this database',
    },
  },
};
const ATTRIBUTION = {
  dbip: 'IP Geolocation by DB-IP',
  ipinfo: 'IP address data powered by IPinfo',
  maxmind_geolite: 'This product includes GeoLite Data created by MaxMind, available from https://www.maxmind.com.',
};

async function databaseRows({ hit, assert }, host, rounds) {
  const states = ['not_configured', 'loaded', 'stale', 'unavailable', 'fv_new_state'];
  const causes = ['file_unreadable', 'file_too_large', 'invalid_format', 'unsupported_data', 'fv_new_cause'];
  const providers = ['dbip', 'ipinfo', 'maxmind_geolite', 'maxmind', 'unknown', 'fv_new_provider', null];
  for (let seed = 0; seed < rounds; seed += 1) {
    const random = generator(3630 + seed);
    const shared = random.pick(providers);
    const make = (index) => {
      const state = states[(seed + index * 2) % states.length];
      const inUse = state !== 'not_configured' && state !== 'unavailable';
      return {
        state,
        error: state === 'stale' || state === 'unavailable' ? random.pick(causes) : null,
        database_type: inUse ? `Fv-Type-${index}` : null,
        provider: inUse ? (random.bool() ? shared : random.pick(providers)) : null,
        build_time: inUse ? '2026-11-01T00:00:00.000Z' : null,
        loaded_at: inUse ? '2026-11-20T09:00:00.000Z' : null,
      };
    };
    const databases = { country: make(0), asn: make(1) };
    const fx = createFixture(host, newServer(plainRows(random, 1)), { lang: languageOf(random) });
    await tick();
    const [call] = fx.pending('sources');
    await call.reply(200, { ...call.snapshot, databases });
    const text = DB_TEXT[fx.lang];
    for (const [key, configKey] of [['country', 'ip_info.country_db'], ['asn', 'ip_info.asn_db']]) {
      const db = databases[key];
      const context = `databases seed ${seed} ${key} ${db.state} ${db.error}`;
      const wrap = q(fx, `[data-database="${key}"]`);
      assert(textOf(wrap.querySelector('.badge')) === (text.states[db.state] ?? db.state), `${context}: badge`);
      const labels = [...wrap.querySelectorAll('dt')].map(textOf);
      if (db.state === 'loaded' || db.state === 'stale') {
        assert(JSON.stringify(labels) === JSON.stringify(text.labels), `${context}: facts ${labels}`);
        assert(textOf(wrap.querySelector('dd')) === db.database_type, `${context}: database type`);
      } else if (db.state !== 'fv_new_state') assert(labels.length === 0, `${context}: facts of a database not in use`);
      const paragraphs = [...wrap.querySelectorAll('p')].map(textOf);
      const note = text.notes[db.state];
      let expected = [];
      if (note) expected = [note(db.state === 'not_configured' ? configKey : (text.reasons[db.error] ?? db.error))];
      assert(JSON.stringify(paragraphs) === JSON.stringify(expected), `${context}: note ${paragraphs}`);
    }
    const wanted = [...new Set([databases.country.provider, databases.asn.provider])].filter((p) => Object.hasOwn(ATTRIBUTION, p));
    const lines = qa(fx, '[data-sources-card="databases"] [data-provider]');
    assert(JSON.stringify(lines.map((line) => line.dataset.provider)) === JSON.stringify(wanted),
      `databases seed ${seed}: attribution ${lines.map((line) => line.dataset.provider)} for ${wanted}`);
    for (const line of lines) {
      const copy = line.cloneNode(true);
      for (const hidden of copy.querySelectorAll('.sr-only')) hidden.remove();
      assert(textOf(copy) === ATTRIBUTION[line.dataset.provider], `databases seed ${seed}: wording ${textOf(copy)}`);
      const anchors = line.querySelectorAll('a');
      assert(anchors.length === 1 && anchors[0].target === '_blank', `databases seed ${seed}: attribution link`);
    }
    // A successful query shows no state badge, whatever the database states are.
    assert(textOf(q(fx, '#sources-status')) === '', `databases seed ${seed}: screen status follows a database state`);
    hit('363');
    fx.handle.dispose();
  }
}

export async function run({ hit, assert, extended }) {
  const scale = extended ? 5 : 1;
  const host = document.getElementById('host');
  const realSet = window.setTimeout;
  const realClear = window.clearTimeout;
  window.setTimeout = (fn, ms = 0) => {
    clock.seq += 1;
    clock.timers.set(clock.seq, { at: clock.now + ms, ms, fn });
    return clock.seq;
  };
  window.clearTimeout = (id) => clock.timers.delete(id);
  const tools = { hit, assert };
  try {
    await periods(tools, host, 25 * scale);
    await polling(tools, host, 20 * scale);
    await eligibility(tools, host, 30 * scale);
    await busy(tools, host, 15 * scale);
    await concurrent(tools, host, 40 * scale);
    await gate(tools, host, 60 * scale);
    await nothingToDo(tools, host, 40 * scale);
    await patchResults(tools, host, 3 * scale);
    await requeryKept(tools, host, 50 * scale);
    await focusTarget(tools, host, 60 * scale);
    await unauthorized(tools, host, 3 * scale);
    await replacement(tools, host, 20 * scale);
    await links(tools, host, 30 * scale);
    await databaseRows(tools, host, 60 * scale);
  } finally {
    window.setTimeout = realSet;
    window.clearTimeout = realClear;
    clock.timers.clear();
    host.replaceChildren();
  }
}
