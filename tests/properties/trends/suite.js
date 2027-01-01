// Properties of the SCR-007 metrics screen and its model (FV-321..325, 357..360) and of the component preview
// verdict (FV-364). Real modules run against a controlled fake management API, a manual timer clock, and real
// preview.js pages in iframes. Expected values come from dashboard.md, not from the product code.
import { mountMetrics } from '../../../web/dashboard/app/metrics.js';
import {
  HISTORY_WINDOWS, buildCharts, causeRows, CAUSE_TABLES, distributionItems, keyIndicators, mergeHistory, parseMetrics,
} from '../../../web/dashboard/app/metrics-model.js';
import { COPY } from '../../../web/dashboard/app/copy.js';
import { LOGIN_URL } from '../../../web/dashboard/app/shell.js';
import {
  fill, formatBytesRate, formatBytesValue, formatCount, formatDuration, formatPercent, formatShortSeconds,
} from '../../../web/dashboard/app/format.js';
import {
  DURATION_BOUNDS, T0, buckets, defaultMetrics, histogram, iso, metricsBody, points as pointsOf, scalar,
} from '../../../web/dashboard/tests/metrics-fixture.js';

const SEED = 0x7e2d5;
const NAMES_SESSION = 'vnc_relay.session.count';
const POLL_SECS = 5;
const POLL_MS = POLL_SECS * 1000;
const TIMEOUT_SECS = 600;

function rngOf(seed) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  return {
    int: (min, max) => min + Math.floor(next() * (max - min + 1)),
    chance: (p) => next() < p,
    pick: (list) => list[Math.floor(next() * list.length)],
  };
}

const RealSetTimeout = globalThis.setTimeout;
const RealClearTimeout = globalThis.clearTimeout;
const RealDate = globalThis.Date;

function macrotask() {
  return new Promise((resolve) => {
    const channel = new MessageChannel();
    channel.port1.onmessage = () => {
      channel.port1.close();
      resolve();
    };
    channel.port2.postMessage(0);
  });
}
const flush = async () => {
  await macrotask();
  await macrotask();
};

// Manual timers and wall clock: the screen reads setTimeout, clearTimeout, and Date from the global object.
function installClock() {
  const clock = { now: RealDate.parse('2026-11-19T12:00:00.000Z') };
  const timers = new Map();
  let ids = 0;
  globalThis.setTimeout = (fn, ms = 0) => {
    ids += 1;
    timers.set(ids, { at: clock.now + ms, fn });
    return ids;
  };
  globalThis.clearTimeout = (id) => { timers.delete(id); };
  globalThis.Date = class extends RealDate {
    constructor(...args) {
      if (args.length === 0) super(clock.now);
      else super(...args);
    }

    static now() { return clock.now; }
  };
  clock.advance = async (ms) => {
    const until = clock.now + ms;
    for (;;) {
      let next = null;
      for (const [id, timer] of timers) {
        if (timer.at <= until && (next === null || timer.at < next[1].at)) next = [id, timer];
      }
      if (next === null) break;
      timers.delete(next[0]);
      clock.now = Math.max(clock.now, next[1].at);
      next[1].fn();
      await flush();
    }
    clock.now = until;
    await flush();
  };
  clock.restore = () => {
    globalThis.setTimeout = RealSetTimeout;
    globalThis.clearTimeout = RealClearTimeout;
    globalThis.Date = RealDate;
  };
  return clock;
}

const response = (status, body) => ({
  status,
  ok: status >= 200 && status < 300,
  text: async () => (typeof body === 'string' ? body : JSON.stringify(body)),
});

// One mounted screen with a fake API. Every metrics request stays open until the test answers it.
async function rig(clock, host, { lang = 'ko', sessionStatus = 200 } = {}) {
  const requests = [];
  const navigations = [];
  let sessionCalls = 0;
  const request = (path, init) => {
    const url = new URL(path, location.origin);
    if (url.pathname === '/api/v1/session') {
      sessionCalls += 1;
      return Promise.resolve(response(sessionStatus, {
        csrf_token: 'fixture-csrf',
        dashboard: { poll_secs: POLL_SECS, query_timeout_secs: TIMEOUT_SECS, terminate_timeout_secs: 1 },
      }));
    }
    const record = {
      path,
      query: url.searchParams,
      poll: init.headers?.['X-Relay-Poll'] === '1',
      signal: init.signal,
      open: true,
    };
    requests.push(record);
    return new Promise((resolve, reject) => {
      record.reply = (status, body) => {
        record.open = false;
        resolve(response(status, body));
      };
      record.drop = () => {
        record.open = false;
        reject(new TypeError('network'));
      };
      init.signal.addEventListener('abort', () => {
        record.open = false;
        reject(new DOMException('aborted', 'AbortError'));
      });
    });
  };
  const handle = mountMetrics(host, {
    request,
    storage: { getItem: () => lang, setItem() {} },
    preferredLanguages: [lang],
    navigate: (url) => navigations.push(url),
  });
  await flush();
  const screen = {
    handle,
    requests,
    navigations,
    host,
    t: () => COPY[screen.lang],
    lang,
    sessions: () => sessionCalls,
    open: () => requests.filter((item) => item.open),
    last: () => requests[requests.length - 1],
    query: (selector) => host.querySelector(selector),
    text: (selector) => host.querySelector(selector)?.textContent.trim() ?? null,
    badge: () => screen.text('#metrics-status'),
    time: () => screen.text('#metrics-time'),
    body: () => screen.query('.metrics-body')?.innerHTML ?? null,
    alert: () => screen.text('.metrics-alerts'),
    marker: () => screen.text('[data-kpi="active"] .metric'),
    trendsTitle: () => [...host.querySelectorAll('.metrics-section > h2')][1]?.textContent ?? null,
    choose(period) {
      const select = screen.query('#metrics-period');
      select.value = period;
      select.dispatchEvent(new Event('change'));
      return flush();
    },
    async refresh(useAlert = false) {
      (useAlert && screen.query('#metrics-alert-refresh') || screen.query('#metrics-refresh')).click();
      await flush();
    },
    async reply(status, body) {
      screen.last().reply(status, body);
      await flush();
    },
  };
  return screen;
}

// A response body of one window. Its active session count is `marker`, so the screen tells which response it shows.
function bodyFor(period, marker, retained, latestSeq) {
  const body = metricsBody({
    period,
    points: retained,
    metrics: defaultMetrics({ [NAMES_SESSION]: scalar(NAMES_SESSION, 'updowncounter', '{session}', [[{}, marker]]) }),
  });
  if (latestSeq !== undefined) body.history.latest_seq = latestSeq;
  return body;
}

const windowPoints = (period, from, to) => pointsOf(from, to, {}, HISTORY_WINDOWS[period].intervalSecs);

// Distinct plotted times of the sessions chart's first series, one per retained point.
function plottedXs(screen, assert, label) {
  const xs = [];
  for (const path of screen.host.querySelectorAll('[data-chart-card="sessions"] .chart-plot path.s1')) {
    const coords = [...path.getAttribute('d').matchAll(/[ML](-?[\d.]+) -?[\d.]+/g)].map((match) => Number(match[1]));
    if (path.classList.contains('chart-dot')) xs.push(coords[0]);
    else xs.push(...coords);
  }
  assert(xs.every((x, index) => index === 0 || x > xs[index - 1]), `${label}: plotted times strictly increase`);
  return xs;
}

const expectRequest = (assert, record, { day, after = null, poll }, label) => {
  assert(record.query.get('history_window') === (day ? '24h' : null), `${label}: history_window ${record.path}`);
  assert(record.query.get('history_after') === (after === null ? null : String(after)), `${label}: history_after ${record.path} expected ${after}`);
  assert(record.poll === poll, `${label}: X-Relay-Poll ${record.poll}`);
};

// ---- FV-321: period changes ----

async function periodProperty(clock, host, hit, assert, extended) {
  const rng = rngOf(SEED ^ 321);
  const sequences = extended ? 100 : 40;
  for (let run = 0; run < sequences; run += 1) {
    const label = `321 seed ${SEED} run ${run}`;
    const screen = await rig(clock, host);
    let selected = '1h';
    let selections = 0;
    let shown = null;
    let sentAt = 0;
    let known = 0;
    let marker = 0;
    let lastMarker = null;
    for (let step = 0; step < 16; step += 1) {
      const open = screen.open();
      assert(open.length <= 1, `${label}: ${open.length} metrics requests overlap`);
      if (screen.requests.length > known) {
        known = screen.requests.length;
        sentAt = selections;
      }
      const action = rng.pick(open.length === 0 ? ['choose', 'choose', 'tick'] : ['choose', 'ok', 'ok', 'fail']);
      const before = screen.requests.length;
      if (action === 'choose') {
        const next = rng.pick(['1h', '24h']);
        const changed = next !== selected;
        if (changed) {
          selected = next;
          selections += 1;
        }
        await screen.choose(next);
        if (open.length === 0 && changed) {
          assert(screen.requests.length === before + 1, `${label}: idle change asks at once`);
          expectRequest(assert, screen.last(), { day: selected === '24h', poll: false }, label);
        } else {
          assert(screen.requests.length === before, `${label}: no second request while one runs`);
        }
      } else if (action === 'tick') {
        await clock.advance(POLL_MS);
      } else {
        const request = screen.last();
        const period = request.query.get('history_window') === '24h' ? '24h' : '1h';
        const snapshot = [screen.marker(), screen.trendsTitle(), screen.time(), screen.body()];
        marker += 1;
        const dropped = sentAt !== selections;
        if (action === 'ok') await screen.reply(200, bodyFor(period, marker, windowPoints(period, 1, 3)));
        else await screen.reply(500, {});
        if (dropped) {
          // Sent before a selection change (even back to the same window): nothing changes and the chosen window follows.
          // Before the first success the skeleton may follow the chosen window, so only data-bearing screens compare markup.
          assert(screen.marker() === snapshot[0] && screen.time() === snapshot[2]
            && (snapshot[0] === null || (screen.trendsTitle() === snapshot[1] && screen.body() === snapshot[3])),
          `${label}: a response sent before a period change changed the screen`);
          assert(screen.requests.length === before + 1, `${label}: the chosen window is asked at once`);
          expectRequest(assert, screen.last(), { day: selected === '24h', poll: false }, label);
        } else if (action === 'ok') {
          shown = period;
          lastMarker = marker;
          assert(period === selected, `${label}: current request used the chosen window`);
          assert(screen.marker() === formatCount(marker), `${label}: newest response is shown`);
        } else {
          assert(screen.marker() === (lastMarker === null ? null : formatCount(lastMarker)), `${label}: failure keeps data`);
        }
      }
      if (shown !== null) {
        assert(screen.trendsTitle() === (shown === '24h' ? COPY.ko.trendsTitle24h : COPY.ko.trendsTitle), `${label}: shown window title`);
      }
      assert(screen.query('#metrics-period').value === selected, `${label}: select keeps the chosen window`);
    }
    // Drain: answering every request ends on the chosen window.
    for (let round = 0; round < 4; round += 1) {
      if (screen.open().length === 0) await clock.advance(POLL_MS);
      if (screen.open().length === 0) continue;
      marker += 1;
      const period = screen.last().query.get('history_window') === '24h' ? '24h' : '1h';
      await screen.reply(200, bodyFor(period, marker, windowPoints(period, 1, 3)));
    }
    assert(screen.trendsTitle() === (selected === '24h' ? COPY.ko.trendsTitle24h : COPY.ko.trendsTitle), `${label}: ends on the chosen window`);
    screen.handle.dispose();
    hit('321');
  }
  // B1: the first 1h request is open, the user picks 24h and then 1h again.
  for (let run = 0; run < 8; run += 1) {
    const label = `321/B1 run ${run}`;
    const screen = await rig(clock, host);
    await screen.choose('24h');
    for (let extra = 0; extra < run % 3; extra += 1) {
      await screen.choose('1h');
      await screen.choose('24h');
    }
    await screen.choose('1h');
    assert(screen.requests.length === 1, `${label}: no overlapping request`);
    if (run % 2 === 0) await screen.reply(200, bodyFor('1h', 77, windowPoints('1h', 1, 4)));
    else await screen.reply(500, {});
    assert(screen.marker() === null && screen.alert() === '', `${label}: the first response is dropped`);
    assert(screen.requests.length === 2, `${label}: the last choice is asked`);
    expectRequest(assert, screen.last(), { day: false, poll: false }, label);
    await screen.reply(200, bodyFor('1h', 78, windowPoints('1h', 1, 4)));
    assert(screen.marker() === '78', `${label}: only the second response is shown`);
    screen.handle.dispose();
    hit('321 321/B1');
  }
}

// ---- Outcomes of one metrics request ----

const TEMPORARY = ['500', '403', 'network', 'timeout', 'invalid-json', 'invalid-shape', 'other-window'];

async function answer(clock, screen, outcome, marker, period) {
  const request = screen.last();
  if (outcome === 'ok') await screen.reply(200, bodyFor(period, marker, windowPoints(period, 1, 3)));
  else if (outcome === 'network') {
    request.drop();
    await flush();
  } else if (outcome === 'timeout') await clock.advance(TIMEOUT_SECS * 1000);
  else if (outcome === 'invalid-json') await screen.reply(200, 'not json');
  else if (outcome === 'invalid-shape') await screen.reply(200, {});
  else if (outcome === 'other-window') await screen.reply(200, bodyFor(period === '1h' ? '24h' : '1h', marker, []));
  else await screen.reply(Number(outcome), { error: { code: 'invalid_request' } });
}

// ---- FV-322: 400 and 405 stop automatic polls ----

async function rejectionProperty(clock, host, hit, assert, extended) {
  const rng = rngOf(SEED ^ 322);
  const sequences = extended ? 90 : 36;
  for (let run = 0; run < sequences; run += 1) {
    const label = `322 seed ${SEED} run ${run}`;
    const screen = await rig(clock, host);
    let stopped = false;
    let selected = '1h';
    let afterRejection = false;
    let marker = 0;
    for (let step = 0; step < 12; step += 1) {
      if (screen.open().length === 1) {
        const outcome = rng.pick(['ok', 'ok', '400', '405', ...TEMPORARY]);
        const period = screen.last().query.get('history_window') === '24h' ? '24h' : '1h';
        const manualAfterRejection = stopped && !screen.last().poll;
        marker += 1;
        await answer(clock, screen, outcome, marker, period);
        if (outcome === 'ok') stopped = false;
        else if (outcome === '400' || outcome === '405') {
          stopped = true;
          assert(screen.badge() === COPY.ko.failed && screen.alert().includes(COPY.ko.metricsRejected), `${label}: ${outcome} shows the rejection`);
        }
        if (manualAfterRejection && outcome !== 'ok' && outcome !== '400' && outcome !== '405') afterRejection = true;
        const count = screen.requests.length;
        await clock.advance(POLL_MS - 1);
        assert(screen.requests.length === count, `${label}: no poll before P`);
        await clock.advance(1);
        if (stopped) {
          await clock.advance(POLL_MS * 40);
          assert(screen.requests.length === count, `${label}: automatic polls stay stopped after ${outcome}`);
        } else {
          assert(screen.requests.length === count + 1 && screen.last().poll, `${label}: polling continues after ${outcome}`);
        }
      } else {
        const count = screen.requests.length;
        if (rng.chance(0.5)) await screen.refresh(rng.chance(0.5));
        else {
          selected = selected === '1h' ? '24h' : '1h';
          await screen.choose(selected);
        }
        assert(screen.requests.length === count + 1 && !screen.last().poll && screen.last().query.get('history_after') === null,
          `${label}: a user request still runs after rejection`);
      }
    }
    screen.handle.dispose();
    hit('322');
    if (afterRejection) hit('322 322/B1');
  }
  for (const rejected of ['400', '405']) {
    for (const second of TEMPORARY) {
      const label = `322/B1 ${rejected} then ${second}`;
      const screen = await rig(clock, host);
      await screen.reply(200, bodyFor('1h', 1, windowPoints('1h', 1, 3)));
      await clock.advance(POLL_MS);
      await answer(clock, screen, rejected, 2, '1h');
      await screen.refresh(rejected === '400');
      expectRequest(assert, screen.last(), { day: false, poll: false }, label);
      await answer(clock, screen, second, 3, '1h');
      const count = screen.requests.length;
      await clock.advance(POLL_MS * 40);
      assert(screen.requests.length === count, `${label}: stays stopped`);
      await screen.refresh();
      await answer(clock, screen, 'ok', 4, '1h');
      await clock.advance(POLL_MS);
      assert(screen.requests.length === count + 2 && screen.last().poll, `${label}: success restarts polling`);
      screen.handle.dispose();
      hit('322 322/B1');
    }
  }
}

// ---- FV-323: failures keep the last success ----

async function failureProperty(clock, host, hit, assert, extended) {
  const rng = rngOf(SEED ^ 323);
  const sequences = extended ? 50 : 20;
  for (let run = 0; run < sequences; run += 1) {
    const label = `323 seed ${SEED} run ${run}`;
    const screen = await rig(clock, host);
    const top = rng.int(2, 30);
    await screen.reply(200, bodyFor('1h', 40 + run, windowPoints('1h', 1, top)));
    const kept = [screen.body(), screen.time(), screen.trendsTitle()];
    assert(screen.marker() === String(40 + run), `${label}: success shown`);
    const failures = rng.int(1, 4);
    for (let n = 0; n < failures; n += 1) {
      const manual = rng.chance(0.3);
      clock.now += rng.int(1000, 100000);
      if (manual) await screen.refresh(rng.chance(0.5));
      else await clock.advance(POLL_MS);
      assert(screen.open().length === 1, `${label}: request after failure ${n}`);
      const outcome = rng.pick(TEMPORARY);
      await answer(clock, screen, outcome, 500, '1h');
      assert(screen.body() === kept[0] && screen.time() === kept[1] && screen.trendsTitle() === kept[2],
        `${label}: ${outcome} changed retained values, chart, or success time`);
      assert(screen.badge() === COPY.ko.stale && screen.alert().includes(COPY.ko.staleMessage), `${label}: ${outcome} shows stale data`);
    }
    clock.now += 61000;
    await clock.advance(POLL_MS);
    assert(screen.open().length === 1 && screen.last().poll, `${label}: polling continues`);
    await screen.reply(200, bodyFor('1h', 900, windowPoints('1h', top + 1, top + 1), top + 1));
    assert(screen.marker() === '900' && screen.time() !== kept[1] && screen.alert() === '', `${label}: success recovers`);
    screen.handle.dispose();
    hit('323');
  }
  // B1: a failed period change keeps the previous window's data, and the next poll asks the chosen window in full.
  for (let run = 0; run < (extended ? 28 : 14); run += 1) {
    const label = `323/B1 run ${run}`;
    const from = run % 2 === 0 ? '1h' : '24h';
    const to = from === '1h' ? '24h' : '1h';
    const screen = await rig(clock, host);
    if (from === '24h') {
      await screen.choose('24h');
      await screen.reply(200, bodyFor('1h', 1, windowPoints('1h', 1, 3)));
    }
    await screen.reply(200, bodyFor(from, 12, windowPoints(from, 1, 3 + run)));
    const kept = [screen.body(), screen.time(), screen.trendsTitle()];
    const outcome = TEMPORARY[run % TEMPORARY.length];
    clock.now += 5000;
    await screen.choose(to);
    await answer(clock, screen, outcome, 33, to);
    assert(screen.body() === kept[0] && screen.time() === kept[1] && screen.trendsTitle() === kept[2],
      `${label}: ${outcome} replaced the previous window`);
    assert(screen.alert().includes(COPY.ko.staleMessage) && screen.query('#metrics-period').value === to, `${label}: stale with the choice kept`);
    await clock.advance(POLL_MS);
    expectRequest(assert, screen.last(), { day: to === '24h', poll: true }, label);
    await screen.reply(200, bodyFor(to, 34, windowPoints(to, 5, 8)));
    assert(screen.marker() === '34' && plottedXs(screen, assert, label).length === 4, `${label}: chosen window replaces the kept one`);
    screen.handle.dispose();
    hit('323 323/B1');
  }
}

// ---- FV-324: cursor, duplicates, capacity ----

function expectedKept(kept, incoming, replace, capacity) {
  const seqs = new Set(replace ? [] : kept);
  let largest = replace || kept.length === 0 ? -Infinity : Math.max(...kept);
  for (const seq of incoming) {
    if (seq > largest) seqs.add(seq);
  }
  const top = Math.max(...seqs);
  return [...seqs].filter((seq) => top - seq < capacity).sort((a, b) => a - b);
}

// Ascending seqs: `overlap` already-known ones, then new ones with occasional gaps.
function incomingSeqs(rng, largest, overlap, added, gap) {
  const seqs = [];
  for (let seq = Math.max(0, largest - overlap + 1); seq <= largest; seq += 1) seqs.push(seq);
  let seq = largest;
  for (let n = 0; n < added; n += 1) {
    seq += rng.chance(0.15) ? rng.int(2, gap) : 1;
    seqs.push(seq);
  }
  return seqs;
}

function mergeModelProperty(hit, assert, extended) {
  const rng = rngOf(SEED ^ 3240);
  for (let run = 0; run < (extended ? 3000 : 500); run += 1) {
    const capacity = rng.pick([3, 8, 360, 1440]);
    const first = rng.int(0, 100);
    const keptSeqs = rng.chance(0.1) ? [] : incomingSeqs(rng, first, 0, rng.int(1, capacity + 3), 5);
    const largest = keptSeqs.length > 0 ? keptSeqs[keptSeqs.length - 1] : -1;
    const replace = rng.chance(0.2);
    const incoming = incomingSeqs(rng, Math.max(largest, 0), rng.int(0, 4), rng.int(0, 6), rng.chance(0.1) ? capacity * 2 : 4);
    const point = (seq) => ({ seq });
    const merged = mergeHistory(keptSeqs.map(point), incoming.map(point), replace, capacity).map((item) => item.seq);
    const expected = (replace ? incoming : [...keptSeqs, ...incoming]).length === 0 ? [] : expectedKept(keptSeqs, incoming, replace, capacity);
    assert(JSON.stringify(merged) === JSON.stringify(expected), `324 model seed ${SEED} run ${run}: capacity ${capacity} replace ${replace}`);
    hit('324');
  }
}

async function cursorProperty(clock, host, hit, assert, extended) {
  const rng = rngOf(SEED ^ 324);
  const cases = [];
  for (let run = 0; run < (extended ? 40 : 10); run += 1) {
    const period = rng.pick(['1h', '24h']);
    cases.push({ period, size: rng.int(2, 40), polls: rng.int(2, 6), full: false });
  }
  cases.push({ period: '1h', size: 360, polls: 4, full: true });
  for (let run = 0; run < (extended ? 6 : 2); run += 1) cases.push({ period: '24h', size: 1440, polls: 4, full: true, boundary: true });
  for (const [index, spec] of cases.entries()) {
    const label = `324 seed ${SEED} case ${index} ${spec.period} size ${spec.size}`;
    const { capacity } = HISTORY_WINDOWS[spec.period];
    const screen = await rig(clock, host);
    if (spec.period === '24h') {
      await screen.choose('24h');
      await screen.reply(200, bodyFor('1h', 1, windowPoints('1h', 1, 3)));
      expectRequest(assert, screen.last(), { day: true, poll: false }, label);
    }
    let kept = Array.from({ length: spec.size }, (_, at) => at + 1);
    await screen.reply(200, bodyFor(spec.period, 1, windowPoints(spec.period, 1, spec.size)));
    assert(plottedXs(screen, assert, label).length === kept.length, `${label}: first points`);
    for (let poll = 0; poll < spec.polls; poll += 1) {
      const largest = kept[kept.length - 1];
      await clock.advance(POLL_MS);
      expectRequest(assert, screen.last(), { day: spec.period === '24h', after: largest, poll: true }, label);
      const incoming = incomingSeqs(rng, largest, rng.int(0, 3), poll === 1 && !spec.full ? 0 : rng.int(1, 3), spec.full ? 4 : 10);
      const retained = incoming.map((seq) => windowPoints(spec.period, seq, seq)[0]);
      await screen.reply(200, bodyFor(spec.period, poll + 2, retained, incoming.length > 0 ? incoming[incoming.length - 1] : largest));
      kept = expectedKept(kept, incoming, false, capacity);
      assert(plottedXs(screen, assert, label).length === kept.length, `${label}: poll ${poll} kept ${kept.length} distinct points`);
    }
    // A user refresh carries no cursor and replaces the kept points.
    await screen.refresh();
    expectRequest(assert, screen.last(), { day: spec.period === '24h', poll: false }, label);
    await screen.reply(200, bodyFor(spec.period, 99, windowPoints(spec.period, 5, 8)));
    assert(plottedXs(screen, assert, label).length === 4, `${label}: refresh replaces`);
    await clock.advance(POLL_MS);
    expectRequest(assert, screen.last(), { day: spec.period === '24h', after: 8, poll: true }, label);
    screen.handle.dispose();
    hit(spec.boundary ? '324 324/B1' : '324');
  }
}

// ---- FV-325: process restart ----

async function restartProperty(clock, host, hit, assert, extended) {
  const rng = rngOf(SEED ^ 325);
  const kinds = ['null', 'behind', 'uptime', 'same-instant', 'old-uptime', 'equal-cursor', 'no-uptime'];
  for (let run = 0; run < (extended ? 84 : 42); run += 1) {
    const kind = kinds[run % kinds.length];
    const label = `325 seed ${SEED} run ${run} ${kind}`;
    const screen = await rig(clock, host);
    const size = rng.int(3, 25);
    const max = size;
    const previousAsOf = T0 + 3600000;
    await screen.reply(200, bodyFor('1h', 111, windowPoints('1h', 1, size)));
    await clock.advance(POLL_MS);
    expectRequest(assert, screen.last(), { day: false, after: max, poll: true }, label);
    const ahead = 10000 * rng.int(1, 100);
    const asOf = previousAsOf + ahead;
    const overlap = kind === 'behind' || kind === 'null' ? [] : windowPoints('1h', max + 1, max + rng.int(1, 3));
    let retained = overlap;
    let latest = overlap.length > 0 ? overlap[overlap.length - 1].seq : null;
    if (kind === 'behind') {
      retained = windowPoints('1h', 0, rng.int(0, max - 2));
      latest = retained[retained.length - 1].seq;
    }
    if (kind === 'equal-cursor') {
      retained = [];
      latest = max;
    }
    // Process start = as_of - uptime. Restarted processes start after the previous response was made.
    let uptimeSecs = 93784 + ahead / 1000;
    if (kind === 'uptime') uptimeSecs = rng.int(0, ahead / 1000 - 1);
    if (kind === 'same-instant') uptimeSecs = ahead / 1000;
    const metrics = defaultMetrics({
      [NAMES_SESSION]: scalar(NAMES_SESSION, 'updowncounter', '{session}', [[{}, 222]]),
      'process.uptime': kind === 'no-uptime' ? null : scalar('process.uptime', 'gauge', 's', [[{}, uptimeSecs]]),
    });
    const body = metricsBody({ metrics, points: retained });
    body.as_of = iso(asOf);
    body.history.latest_seq = latest;
    const before = screen.requests.length;
    await screen.reply(200, body);
    const restarted = kind === 'null' || kind === 'behind' || kind === 'uptime';
    if (restarted) {
      assert(screen.marker() === null && screen.query('[data-chart-card] figure') === null, `${label}: old values are gone`);
      assert(screen.time().includes(COPY.ko.unavailable), `${label}: no success time of the old process`);
      assert(screen.requests.length === before + 1, `${label}: asks the new process at once`);
      expectRequest(assert, screen.last(), { day: false, poll: true }, label);
      if (run % 2 === 0) {
        await screen.reply(500, {});
        assert(screen.marker() === null && screen.query('[data-chart-card] figure') === null, `${label}: failure does not restore old values`);
        await clock.advance(POLL_MS);
        expectRequest(assert, screen.last(), { day: false, poll: true }, label);
      }
      const fresh = rng.int(2, 6);
      await screen.reply(200, bodyFor('1h', 333, windowPoints('1h', 0, fresh - 1)));
      assert(screen.marker() === '333' && plottedXs(screen, assert, label).length === fresh, `${label}: only new process points`);
      await clock.advance(POLL_MS);
      expectRequest(assert, screen.last(), { day: false, after: fresh - 1, poll: true }, label);
    } else {
      const kept = max + retained.length;
      assert(screen.marker() === '222' && plottedXs(screen, assert, label).length === kept, `${label}: same process keeps ${kept} points`);
      assert(screen.requests.length === before, `${label}: no extra request`);
    }
    screen.handle.dispose();
    hit(kind === 'uptime' ? '325 325/B1' : '325');
  }
}

// ---- FV-357: key indicators ----

const SERIES = [
  'session_count', 'waiting_count', 'connection_accepted', 'connection_rejected', 'connection_aborted',
  'session_io_viewer_to_target', 'session_io_target_to_viewer', 'process_cpu_time', 'process_memory_usage',
];

// Retained points with seq gaps, nulls, and irregular `at` steps (sometimes zero or backwards).
function randomHistory(rng, count, { gap = 0.2, nulls = 0.1, irregular = true, interval = 10000 } = {}) {
  const retained = [];
  let seq = rng.int(0, 50);
  let at = T0;
  const totals = Object.fromEntries(SERIES.map((key) => [key, 0]));
  for (let index = 0; index < count; index += 1) {
    if (index > 0) {
      seq += rng.chance(gap) ? rng.int(2, 4) : 1;
      if (!irregular) at = T0 + seq * interval;
      else at += rng.chance(0.08) ? rng.pick([0, -rng.int(1, 5000)]) : rng.int(500, interval * 3);
    } else if (!irregular) at = T0 + seq * interval;
    const values = {};
    for (const key of SERIES) {
      totals[key] += rng.int(0, 5000);
      const direct = key === 'session_count' || key === 'waiting_count' || key === 'process_memory_usage';
      values[key] = rng.chance(nulls) ? null : direct ? rng.int(0, 90000) : key === 'process_cpu_time' ? totals[key] / 1000 : totals[key];
    }
    retained.push({ seq, at: iso(at), values });
  }
  return retained;
}

function expectedKpi(body) {
  const byName = new Map(body.metrics.map((metric) => [metric.name, metric]));
  const usable = (name) => (byName.get(name)?.available ? byName.get(name) : null);
  const total = (name) => (usable(name) ? usable(name).points.reduce((sum, point) => sum + point.value, 0) : null);
  const single = (name) => usable(name)?.points[0]?.value ?? null;
  const usage = (kind) => {
    const limit = single(`vnc_relay.${kind}_connection.limit`);
    return { current: single(`vnc_relay.${kind}_connection.usage`), limit: limit !== null && limit >= 1 ? limit : null };
  };
  const points = body.history.points;
  let pair = null;
  for (let index = points.length - 1; index > 0 && pair === null; index -= 1) {
    if (points[index].seq === points[index - 1].seq + 1) pair = [points[index - 1], points[index]];
  }
  const rate = (key, scale) => {
    if (pair[0].values[key] === null || pair[1].values[key] === null) return null;
    const millis = Date.parse(pair[1].at) - Date.parse(pair[0].at);
    return millis > 0 ? (((pair[1].values[key] - pair[0].values[key]) * 1000) / millis) * scale : null;
  };
  let throughput = { state: 'collecting' };
  let cpu = { state: 'collecting' };
  if (pair) {
    const viewer = rate('session_io_viewer_to_target', 1);
    const target = rate('session_io_target_to_viewer', 1);
    throughput = viewer === null || target === null ? { state: 'unavailable' } : { state: 'value', viewerToTarget: viewer, targetToViewer: target };
    const percent = rate('process_cpu_time', 100);
    cpu = percent === null ? { state: 'unavailable' } : { state: 'value', percent };
  }
  return {
    active: total(NAMES_SESSION),
    waiting: total('vnc_relay.waiting.count'),
    rejected: total('vnc_relay.connection.rejected'),
    memory: single('process.memory.usage'),
    relay: usage('relay'),
    admin: usage('admin'),
    throughput,
    cpu,
  };
}

function randomScalar(rng, name, rows, max = 9999) {
  if (rng.chance(0.1)) return null;
  const count = rows === 1 ? rng.pick([1, 1, 1, 0]) : rng.int(0, rows);
  return scalar(name, 'counter', '1', Array.from({ length: count }, (_, index) => [{ n: String(index) }, rng.int(0, max)]), !rng.chance(0.1));
}

const close = (a, b) => (a === null || b === null ? a === b : Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a), Math.abs(b)));

async function indicatorProperty(clock, host, hit, assert, extended) {
  const rng = rngOf(SEED ^ 357);
  const runs = extended ? 1500 : 300;
  const screen = await rig(clock, host);
  for (let run = 0; run < runs; run += 1) {
    const label = `357 seed ${SEED} run ${run}`;
    const overrides = {};
    for (const [name, rows, max] of [
      [NAMES_SESSION, 4], ['vnc_relay.waiting.count', 3], ['vnc_relay.connection.rejected', 4],
      ['vnc_relay.relay_connection.usage', 1], ['vnc_relay.relay_connection.limit', 1, 3],
      ['vnc_relay.admin_connection.usage', 1], ['vnc_relay.admin_connection.limit', 1, 3], ['process.memory.usage', 1],
    ]) overrides[name] = randomScalar(rng, name, rows, max);
    const retained = randomHistory(rng, rng.int(0, 8), { gap: 0.35, nulls: rng.chance(0.3) ? 0.3 : 0 });
    const body = metricsBody({ metrics: defaultMetrics(overrides), points: retained });
    const parsed = parseMetrics(body, '1h');
    const actual = keyIndicators(parsed, parsed.points);
    const expected = expectedKpi(body);
    for (const key of ['active', 'waiting', 'rejected', 'memory']) assert(actual[key] === expected[key], `${label}: ${key}`);
    for (const key of ['relay', 'admin']) {
      assert(actual[key].current === expected[key].current && actual[key].limit === expected[key].limit, `${label}: ${key} usage`);
    }
    assert(actual.throughput.state === expected.throughput.state && actual.cpu.state === expected.cpu.state, `${label}: rate state`);
    if (expected.throughput.state === 'value') {
      assert(close(actual.throughput.viewerToTarget, expected.throughput.viewerToTarget)
        && close(actual.throughput.targetToViewer, expected.throughput.targetToViewer), `${label}: throughput by real time difference`);
    }
    if (expected.cpu.state === 'value') assert(close(actual.cpu.percent, expected.cpu.percent), `${label}: cpu percent`);
    if (run % 12 === 0) {
      await (screen.open().length === 1 ? Promise.resolve() : screen.refresh());
      await screen.reply(200, body);
      const t = COPY.ko;
      const card = (key) => screen.query(`[data-kpi="${key}"]`);
      for (const [key, format] of [['active', formatCount], ['waiting', formatCount], ['rejected', formatCount], ['memory', formatBytesValue]]) {
        const value = card(key).querySelector('.metric')?.textContent ?? null;
        assert(value === (expected[key] === null ? null : format(expected[key])), `${label}: shown ${key} ${value}`);
        if (expected[key] === null) assert(card(key).textContent.includes(t.unavailable), `${label}: ${key} unavailable`);
      }
      const lines = [...card('throughput').querySelectorAll('dd .metric')].map((node) => node.textContent);
      const state = expected.throughput.state;
      assert(state === 'value'
        ? lines.join('|') === [expected.throughput.viewerToTarget, expected.throughput.targetToViewer]
          .map((value) => fill(t.perSecond, { value: formatBytesRate(value) })).join('|')
        : lines.length === 0 && card('throughput').textContent.includes(state === 'collecting' ? t.collecting : t.unavailable),
      `${label}: shown throughput ${state}`);
      assert((card('cpu').querySelector('.metric')?.textContent ?? null) === (expected.cpu.state === 'value' ? formatPercent(expected.cpu.percent) : null),
        `${label}: shown cpu`);
    }
    hit('357');
  }
  screen.handle.dispose();
}

// ---- FV-358: chart lines ----

function expectedCharts(points, period) {
  const step = period === '1h' ? 6 : 1;
  const millis = (point) => Date.parse(point.at);
  const bySeq = new Map(points.map((point) => [point.seq, point]));
  const latest = points[points.length - 1];
  const direct = (key) => points.map((point) => ({ seq: point.seq, at: millis(point), value: point.values[key] }));
  const rate = (key, scale) => points.slice(1).map((point, index) => {
    const earlier = points[index];
    const span = millis(point) - millis(earlier);
    const usable = point.seq === earlier.seq + 1 && earlier.values[key] !== null && point.values[key] !== null && span > 0;
    return { seq: point.seq, at: millis(point), value: usable ? (((point.values[key] - earlier.values[key]) * 1000) / span) * scale : null };
  });
  const grouped = (key) => {
    const entries = [];
    for (let end = latest.seq; end - step >= points[0].seq; end -= step) {
      const members = Array.from({ length: step + 1 }, (_, offset) => bySeq.get(end - step + offset));
      let value = null;
      if (members.every((member) => member !== undefined && member.values[key] !== null)) {
        const span = millis(members[step]) - millis(members[0]);
        if (span > 0) value = (((members[step].values[key] - members[0].values[key]) * 1000) / span) * 60;
      }
      entries.unshift({ seq: end, at: bySeq.has(end) ? millis(bySeq.get(end)) : null, value });
    }
    return entries;
  };
  const from = millis(latest) - (period === '1h' ? 3600000 : 86400000);
  const shape = (entries, stride) => {
    const visible = entries.filter((entry) => entry.at !== null && entry.at >= from && entry.at <= millis(latest));
    const runs = [];
    let previous = null;
    for (const entry of visible) {
      if (entry.value === null) {
        previous = null;
        continue;
      }
      if (previous === null || entry.seq - previous !== stride) runs.push([]);
      runs[runs.length - 1].push(entry);
      previous = entry.seq;
    }
    const values = visible.filter((entry) => entry.value !== null).map((entry) => entry.value);
    return { runs, current: entries.length > 0 ? entries[entries.length - 1].value : null, max: values.length > 0 ? Math.max(...values) : null };
  };
  return {
    sessions: { min: 2, series: () => [direct('session_count'), direct('waiting_count')].map((list) => shape(list, 1)) },
    connections: {
      min: step * 2 + 1,
      series: () => ['connection_accepted', 'connection_rejected', 'connection_aborted'].map((key) => shape(grouped(key), step)),
    },
    throughput: { min: 3, series: () => ['session_io_viewer_to_target', 'session_io_target_to_viewer'].map((key) => shape(rate(key, 1), 1)) },
    cpu: { min: 3, series: () => [shape(rate('process_cpu_time', 100), 1)] },
    memory: { min: 2, series: () => [shape(direct('process_memory_usage'), 1)] },
  };
}

async function chartProperty(clock, host, hit, assert, extended) {
  const rng = rngOf(SEED ^ 358);
  const boundaries = [0, 1, 2, 3, 6, 7, 11, 12, 13, 14];
  const runs = extended ? 1200 : 260;
  const screen = await rig(clock, host);
  let shownPeriod = '1h';
  for (let run = 0; run < runs; run += 1) {
    const period = run % 2 === 0 ? '1h' : '24h';
    const interval = HISTORY_WINDOWS[period].intervalSecs * 1000;
    const count = run < boundaries.length * 2 ? boundaries[Math.floor(run / 2)] : rng.int(0, 45);
    const clean = run % 5 === 0;
    const retained = randomHistory(rng, count, {
      gap: clean ? 0 : 0.1, nulls: clean ? 0 : rng.pick([0.03, 0.1, 1]), irregular: run % 3 !== 0, interval,
    });
    // Ordinary clocks: keep `at` non-decreasing so every point sits inside the window.
    for (let index = 1; index < retained.length; index += 1) {
      if (Date.parse(retained[index].at) < Date.parse(retained[index - 1].at)) retained[index].at = retained[index - 1].at;
    }
    const label = `358 seed ${SEED} run ${run} ${period} n ${count}`;
    const parsed = retained.map((point) => ({ seq: point.seq, atMs: Date.parse(point.at), values: point.values }));
    const charts = buildCharts(parsed, period);
    const expected = count > 0 ? expectedCharts(retained, period) : null;
    const mins = { sessions: 2, connections: period === '1h' ? 13 : 3, throughput: 3, cpu: 3, memory: 2 };
    assert(charts.map((chart) => chart.id).join() === Object.keys(mins).join(), `${label}: five charts`);
    for (const chart of charts) {
      const enough = count >= mins[chart.id];
      assert(chart.enough === enough, `${label}: ${chart.id} enough ${chart.enough}`);
      if (!enough) {
        assert(chart.series.length === 0 && chart.axis === null, `${label}: ${chart.id} makes no values`);
        continue;
      }
      expected[chart.id].series().forEach((want, index) => {
        const got = chart.series[index];
        assert(got.runs.length === want.runs.length, `${label}: ${chart.id}[${index}] lines ${got.runs.length} expected ${want.runs.length}`);
        want.runs.forEach((line, at) => {
          assert(got.runs[at].length === line.length && line.every((entry, i) => got.runs[at][i].seq === entry.seq
            && got.runs[at][i].atMs === entry.at && close(got.runs[at][i].value, entry.value)), `${label}: ${chart.id}[${index}] line ${at}`);
        });
        assert(close(got.current, want.current) && close(got.max, want.max), `${label}: ${chart.id}[${index}] current or max`);
      });
    }
    if (run < 40 || run % 17 === 0) {
      if (period !== shownPeriod) {
        if (screen.open().length === 1) {
          await screen.reply(200, bodyFor(shownPeriod, 1, windowPoints(shownPeriod, 1, 3)));
        }
        await screen.choose(period);
        shownPeriod = period;
      } else if (screen.open().length === 0) await screen.refresh();
      const body = metricsBody({ period, points: retained });
      await screen.reply(200, body);
      const t = COPY.ko;
      for (const chart of charts) {
        const card = screen.query(`[data-chart-card="${chart.id}"]`);
        if (!chart.enough) {
          assert(card.querySelector('figure') === null && card.querySelector('.chart-empty').textContent === (period === '1h' ? t.chartEmpty : t.chartEmpty24h),
            `${label}: ${chart.id} placeholder`);
          continue;
        }
        const want = expected[chart.id].series();
        const paths = [...card.querySelectorAll('.chart-plot path.chart-line')];
        const lines = want.flatMap((series) => series.runs);
        assert(paths.length === lines.length, `${label}: ${chart.id} drawn lines ${paths.length} expected ${lines.length}`);
        paths.forEach((path, index) => {
          const drawn = [...path.getAttribute('d').matchAll(/[ML]/g)].length;
          assert(drawn === Math.max(2, lines[index].length), `${label}: ${chart.id} path ${index} points`);
        });
        const legends = [...card.querySelectorAll('.chart-legend .muted')].map((node) => node.textContent);
        want.forEach((series, index) => {
          if (series.current === null) assert(legends[index].includes(t.unavailable), `${label}: ${chart.id} null current is unavailable`);
        });
      }
    }
    hit('358');
  }
  screen.handle.dispose();
}

// ---- FV-359: distribution, cause tables, process ----

function expectedP95(counts, total) {
  if (total === 0) return null;
  const need = Math.floor((total * 95 + 99) / 100);
  let running = 0;
  for (let index = 0; index < counts.length; index += 1) {
    running += counts[index];
    if (running >= need) return index;
  }
  return null;
}

// Bucket counts with `total` records; `edge` puts exactly 95% at or below one bucket.
function bucketCase(rng, size, edge) {
  const counts = Array.from({ length: size }, () => 0);
  if (edge) {
    const unit = rng.int(1, 50);
    const at = rng.int(0, size - 2);
    counts[at] = unit * 19;
    counts[rng.int(at + 1, size - 1)] += unit;
    return counts;
  }
  for (let n = rng.int(0, 6); n > 0; n -= 1) counts[rng.int(0, size - 1)] += rng.int(1, 40);
  if (rng.chance(0.2)) counts[size - 1] += rng.int(100, 1000);
  return counts;
}

const ATTRIBUTE_VALUES = ['ws', 'tcp', 'ticket_invalid', '한글 값', 'a<b>&"c', 'peer_eof', 'Future_Value', '', ' spaced '];
const KNOWN_CAUSES = ['peer_eof', 'connection_error', 'admin_terminated', 'dead_connection', 'close_timeout', 'server_shutdown', 'internal_error'];
const HISTOGRAMS = [
  'vnc_relay.handshake.duration', 'vnc_relay.waiting.duration', 'vnc_relay.session.duration', 'vnc_relay.target_connect.duration',
];
const CAUSE_SPEC = {
  rejected: { sources: ['vnc_relay.connection.rejected'], item: false, cells: ['listener', 'stage', 'reason'] },
  aborted: { sources: ['vnc_relay.connection.aborted'], item: false, cells: ['listener', 'stage', 'reason'] },
  closed: { sources: ['vnc_relay.session.closed'], item: false, cells: ['mode', 'close_cause'] },
  admin: { sources: ['vnc_relay.admin.logins', 'vnc_relay.admin.lockouts', 'vnc_relay.admin.terminations'], item: true, cells: ['result|scope'] },
  config: { sources: ['vnc_relay.config.reloads', 'vnc_relay.config.edits'], item: true, cells: ['result', 'trigger|reason'] },
  websocket: { sources: ['vnc_relay.websocket.ping_timeouts', 'vnc_relay.ticket.accepted'], item: true, cells: ['listener', 'role'] },
};

function randomAttributes(rng, cells) {
  const attributes = {};
  for (const cell of cells) {
    if (rng.chance(0.2)) continue;
    const name = rng.pick(cell.split('|'));
    attributes[name] = name === 'close_cause' ? rng.pick([...KNOWN_CAUSES, 'relay_reset', 'Future_Value']) : rng.pick(ATTRIBUTE_VALUES);
  }
  return attributes;
}

function shuffled(rng, list) {
  const copy = [...list];
  for (let index = copy.length - 1; index > 0; index -= 1) {
    const other = rng.int(0, index);
    [copy[index], copy[other]] = [copy[other], copy[index]];
  }
  return copy;
}

function expectedCauseRows(body, id) {
  const spec = CAUSE_SPEC[id];
  const rows = [];
  for (const metric of body.metrics) {
    const itemIndex = spec.sources.indexOf(metric.name);
    if (itemIndex < 0 || !metric.available) continue;
    for (const point of metric.points) {
      const cells = spec.cells.map((cell) => {
        const name = cell.split('|').find((candidate) => Object.hasOwn(point.attributes, candidate));
        return name === undefined ? null : { name, value: point.attributes[name] };
      });
      rows.push({ itemIndex: spec.item ? itemIndex : null, cells, count: point.value });
    }
  }
  return rows.map((row, order) => ({ row, order })).sort((a, b) => b.row.count - a.row.count || a.order - b.order).map(({ row }) => row);
}

async function tableProperty(clock, host, hit, assert, extended) {
  const rng = rngOf(SEED ^ 359);
  const runs = extended ? 600 : 120;
  for (const lang of ['ko', 'en']) {
    const t = COPY[lang];
    const screen = await rig(clock, host, { lang });
    for (let run = 0; run < runs; run += 1) {
      const label = `359 seed ${SEED} ${lang} run ${run}`;
      const histograms = HISTOGRAMS.map((name) => {
        const rows = Array.from({ length: rng.pick([0, 1, 1, 2, 3]) }, () => {
          const counts = bucketCase(rng, DURATION_BOUNDS.length + 1, rng.chance(0.4));
          const total = counts.reduce((sum, value) => sum + value, 0);
          return [{ listener: rng.pick(ATTRIBUTE_VALUES), mode: rng.pick(ATTRIBUTE_VALUES) }, total, total * rng.int(1, 90) / 10, counts];
        });
        return histogram(name, DURATION_BOUNDS, rows, !rng.chance(0.1));
      });
      const causes = Object.values(CAUSE_SPEC).flatMap((spec) => spec.sources.map((name) => scalar(name, 'counter', '1',
        Array.from({ length: rng.int(0, 4) }, () => [randomAttributes(rng, spec.cells), rng.pick([0, 1, 1, 7, 7, rng.int(0, 5000)])]),
        !rng.chance(0.1))));
      const present = (name, type, unit, rows) => (rng.chance(0.3) ? null : scalar(name, type, unit, rows, !rng.chance(0.2)));
      const process = {
        uptime: present('process.uptime', 'gauge', 's', [[{}, rng.int(0, 900000)]]),
        cpu: present('process.cpu.time', 'counter', 's', [[{ 'cpu.mode': 'user' }, rng.int(0, 900) / 10], [{ 'cpu.mode': 'system' }, rng.int(0, 900) / 10]]),
        memory: present('process.memory.usage', 'updowncounter', 'By', [[{}, rng.int(0, 1e9)]]),
        virtual: present('process.memory.virtual', 'updowncounter', 'By', [[{}, rng.int(0, 1e9)]]),
        threads: present('process.thread.count', 'updowncounter', '1', [[{}, rng.int(1, 9000)]]),
        handles: present('process.windows.handle.count', 'updowncounter', '1', [[{}, rng.int(1, 9000)]]),
        descriptors: present('process.unix.file_descriptor.count', 'updowncounter', '1', [[{}, rng.int(1, 9000)]]),
      };
      const metrics = shuffled(rng, [...histograms, ...causes, ...Object.values(process).filter(Boolean)]);
      const body = metricsBody({ metrics, points: [] });
      const version = rng.chance(0.2) ? null : `v${run}<x>`;
      body.resource = version === null ? {} : { 'service.version': version };
      const parsed = parseMetrics(body, '1h');

      const items = distributionItems(parsed.metrics);
      HISTOGRAMS.forEach((name, at) => {
        const metric = histograms[at];
        const rows = metric.available ? metric.points : [];
        assert(items[at].rows.length === rows.length, `${label}: ${name} rows`);
        rows.forEach((point, index) => {
          const got = items[at].rows[index];
          const bucket = expectedP95(point.bucket_counts, point.count);
          const over = bucket === DURATION_BOUNDS.length;
          assert(bucket === null ? got.p95 === null
            : got.p95.over === over && got.p95.bound === DURATION_BOUNDS[over ? bucket - 1 : bucket],
          `${label}: ${name} p95 ${JSON.stringify(got.p95)} for ${point.bucket_counts}`);
          assert(JSON.stringify(got.attributes) === JSON.stringify(Object.entries(point.attributes)), `${label}: ${name} attributes as received`);
        });
      });
      for (const table of CAUSE_TABLES) {
        const want = expectedCauseRows(body, table.id);
        const got = causeRows(parsed.metrics, table).map(({ itemIndex, cells, count }) => ({ itemIndex, cells, count }));
        assert(JSON.stringify(got) === JSON.stringify(want), `${label}: ${table.id} order and cells`);
      }

      if (run % 6 === 0) {
        if (screen.open().length === 0) await screen.refresh();
        await screen.reply(200, body);
        const table = screen.query('[data-metrics-card="distribution"] tbody');
        const domRows = [...table.rows];
        const want = [];
        HISTOGRAMS.forEach((name, at) => {
          const rows = histograms[at].available ? histograms[at].points : [];
          if (rows.length === 0) want.push(null);
          else want.push(...rows);
        });
        assert(domRows.length === want.length, `${label}: distribution table rows`);
        want.forEach((point, index) => {
          const cells = [...domRows[index].cells].map((cell) => cell.textContent);
          if (point === null) {
            assert(cells.length === 2 && cells[1] === t.noRecords, `${label}: empty item says no records`);
            return;
          }
          const bucket = expectedP95(point.bucket_counts, point.count);
          const over = bucket === DURATION_BOUNDS.length;
          assert(cells[1] === Object.entries(point.attributes).map(([name, value]) => `${name}=${value}`).join(', '), `${label}: untranslated attributes`);
          assert(cells[4] === (bucket === null ? t.unavailable
            : fill(over ? t.p95Gt : t.p95Le, { value: formatShortSeconds(DURATION_BOUNDS[over ? bucket - 1 : bucket], t) })),
          `${label}: p95 cell ${cells[4]}`);
        });
        for (const [id] of Object.entries(CAUSE_SPEC)) {
          const rows = expectedCauseRows(body, id);
          const shown = [...screen.query(`[data-cause="${id}"]`).querySelectorAll('tbody tr')];
          if (rows.length === 0) {
            assert(screen.query(`[data-cause="${id}"]`).textContent.includes(t.noRecords), `${label}: ${id} empty`);
            continue;
          }
          assert(shown.length === rows.length, `${label}: ${id} row count`);
          rows.forEach((row, index) => {
            const cells = [...shown[index].cells].map((cell) => cell.textContent);
            const offset = row.itemIndex === null ? 0 : 1;
            row.cells.forEach((cell, at) => {
              let text = cell === null ? '' : cell.value;
              if (cell?.name === 'close_cause' && KNOWN_CAUSES.includes(cell.value)) text = t.closeCause[cell.value];
              assert(cells[offset + at] === text, `${label}: ${id} cell ${cells[offset + at]} expected ${text}`);
            });
            assert(cells[cells.length - 1] === formatCount(row.count), `${label}: ${id} count order`);
          });
        }
        const usable = (metric) => (metric && metric.available ? metric.points[0].value : null);
        const cpuText = process.cpu?.available
          ? process.cpu.points.map((point) => formatShortSeconds(point.value, t)).join(' / ') : t.unavailable;
        const processWant = [
          [t.uptime, usable(process.uptime) === null ? t.unavailable : formatDuration(usable(process.uptime) * 1000, t.dayUnit)],
          [t.cpuTime, cpuText],
          [t.memoryUsage, usable(process.memory) === null ? t.unavailable : formatBytesValue(usable(process.memory))],
          [t.virtualMemory, usable(process.virtual) === null ? t.unavailable : formatBytesValue(usable(process.virtual))],
          [t.threadCount, usable(process.threads) === null ? t.unavailable : formatCount(usable(process.threads))],
          ...(process.handles ? [[t.handleCount, usable(process.handles) === null ? t.unavailable : formatCount(usable(process.handles))]] : []),
          ...(process.descriptors ? [[t.descriptorCount, usable(process.descriptors) === null ? t.unavailable : formatCount(usable(process.descriptors))]] : []),
          [t.version, version ?? t.unavailable],
        ];
        const list = screen.query('[data-metrics-card="process"] dl');
        const processGot = [...list.querySelectorAll('dt')].map((term) => [term.textContent, term.nextElementSibling.textContent.trim()]);
        assert(JSON.stringify(processGot) === JSON.stringify(processWant), `${label}: process rows ${JSON.stringify(processGot)}`);
      }
      hit('359');
    }
    screen.handle.dispose();
  }
}

// ---- FV-360: 401 ----

async function unauthorizedProperty(clock, host, hit, assert, extended) {
  const rng = rngOf(SEED ^ 360);
  const paths = ['session', 'first', 'poll', 'refresh', 'period', 'stale', 'dropped', 'rejected'];
  for (let run = 0; run < (extended ? 96 : 32); run += 1) {
    const path = paths[run % paths.length];
    const label = `360 seed ${SEED} run ${run} ${path}`;
    const screen = await rig(clock, host, { sessionStatus: path === 'session' ? 401 : 200 });
    if (path === 'first') await screen.reply(401, {});
    else if (path !== 'session') {
      await screen.reply(200, bodyFor('1h', 5, windowPoints('1h', 1, rng.int(2, 30))));
      for (let n = rng.int(0, 3); n > 0; n -= 1) {
        await clock.advance(POLL_MS);
        await screen.reply(200, bodyFor('1h', 6, [], screen.last().query.get('history_after') === null ? 0 : Number(screen.last().query.get('history_after'))));
      }
      assert(screen.marker() !== null, `${label}: protected values shown first`);
      if (path === 'refresh') await screen.refresh();
      else if (path === 'period') await screen.choose('24h');
      else {
        await clock.advance(POLL_MS);
        if (path === 'stale') {
          await screen.reply(500, {});
          await clock.advance(POLL_MS);
        } else if (path === 'dropped') await screen.choose('24h');
        else if (path === 'rejected') {
          await screen.reply(400, {});
          await screen.refresh();
        }
      }
      await screen.reply(401, {});
    }
    assert(screen.navigations.join() === LOGIN_URL, `${label}: moves to login once (${screen.navigations})`);
    assert(screen.host.childElementCount === 0, `${label}: protected values removed`);
    assert(screen.open().length === 0, `${label}: no request left open`);
    const count = screen.requests.length;
    const sessions = screen.sessions();
    await clock.advance(POLL_MS * 30);
    assert(screen.requests.length === count && screen.sessions() === sessions && screen.navigations.length === 1
      && screen.host.childElementCount === 0, `${label}: nothing runs after leaving`);
    screen.handle.dispose();
    hit('360');
  }
}

// ---- FV-364: preview verdict ----

async function preview({ width = 1280, lang = 'ko', fault = '', head = '' } = {}) {
  const frame = document.createElement('iframe');
  frame.style.cssText = `width:${width}px;height:600px;border:0`;
  const loaded = new Promise((resolve) => frame.addEventListener('load', resolve, { once: true }));
  if (!fault && !head) frame.src = `/web/dashboard/preview/index.html?lang=${lang}`;
  else {
    const source = await (await fetch('/web/dashboard/preview/index.html')).text();
    const stub = lang === 'ko' ? '' : `window.URLSearchParams = class { get() { return '${lang}'; } };`;
    frame.srcdoc = source
      .replace('<head>', `<head><base href="${location.origin}/web/dashboard/preview/">${head}`)
      .replace('<script type="module"', `<script>${stub}${fault}</script><script type="module"`);
  }
  document.body.append(frame);
  await loaded;
  // Queued events (CSP violations) run before the verdict is read, as a later reader of the page would see it.
  await new Promise((resolve) => RealSetTimeout(resolve, 30));
  const doc = frame.contentDocument;
  const main = doc.getElementById('result');
  const verdict = {
    result: main.dataset.result,
    failures: (main.dataset.failures ?? '').split(' ').filter(Boolean),
    violations: main.dataset.cspViolations,
    samples: [...doc.querySelectorAll('section[data-sample]')].map((node) => node.dataset.sample),
    elements: Number(doc.documentElement.dataset.created ?? 0),
    clientWidth: doc.documentElement.clientWidth,
  };
  frame.remove();
  return verdict;
}

// Each preview page is an independent document, so several load at once.
async function pooled(items, work) {
  const queue = [...items];
  await Promise.all(Array.from({ length: 8 }, async () => {
    while (queue.length > 0) await work(queue.shift());
  }));
}

// Calls `body` on the n-th element the page creates (1-based), and records how many it created.
const onCreate = (n, body) => `
  { const create = document.createElement.bind(document); let seen = 0;
    document.createElement = (...args) => { seen += 1; document.documentElement.dataset.created = seen;
      if (seen === ${n}) { ${body} } return create(...args); }; }`;

async function previewProperty(hit, assert, extended) {
  const rng = rngOf(SEED ^ 364);
  const clean = [];
  await pooled([[1280, 'ko'], [1280, 'en'], [390, 'ko'], [390, 'en']], async ([width, lang]) => {
    const verdict = await preview({ width, lang });
    assert(verdict.result === 'pass' && verdict.failures.length === 0, `364: clean ${lang} ${width} is ${verdict.result} ${verdict.failures}`);
    clean.push(verdict);
    hit('364');
  });
  const ids = clean[0].samples;
  const counted = await preview({ fault: onCreate(0, '') });
  assert(counted.result === 'pass' && counted.elements > 0, '364: the fault harness alone keeps a clean page passing');

  // Missing sample: one rendered sample never reaches the page.
  const omitted = extended ? ids : [ids[0], ids[ids.length - 1], ...Array.from({ length: 8 }, () => rng.pick(ids))];
  await pooled(omitted.map((id) => [id, rng.pick(['ko', 'en'])]), async ([id, lang]) => {
    const fault = `{ const append = Element.prototype.append; Element.prototype.append = function (...nodes) {
      return append.apply(this, nodes.filter((node) => node?.dataset?.sample !== '${id}')); }; }`;
    const verdict = await preview({ fault, lang });
    assert(verdict.result === 'fail' && verdict.failures.includes('missing-sample'), `364: missing ${id} gave ${verdict.result} ${verdict.failures}`);
    hit('364');
  });
  // Render errors at generated points of the build.
  const points = Array.from({ length: extended ? 40 : 10 }, (_, run) => (run === 0 ? 1 : run === 1 ? counted.elements : rng.int(1, counted.elements)));
  await pooled(points, async (at) => {
    const verdict = await preview({ fault: onCreate(at, "throw new Error('fixture render fault');") });
    assert(verdict.result !== 'pass', `364: render error at element ${at} passed`);
    if (verdict.result === 'fail') assert(verdict.failures.includes('render-error'), `364: element ${at} failures ${verdict.failures}`);
    hit('364');
  });
  // Horizontal overflow: the page fits exactly at delta 0 and overflows from delta 1.
  const scroll = '<style>html{overflow-y:scroll}</style>';
  const deltas = [-1, 0, 1, rng.int(2, 3000), rng.int(2, 3000), -rng.int(2, 300)];
  await pooled([1280, 390].flatMap((width) => deltas.map((delta) => [width, delta])), async ([width, delta]) => {
    const fault = `{ const probe = document.createElement('div');
      probe.style.cssText = 'position:absolute;left:0;top:0;height:1px';
      probe.style.width = (document.documentElement.clientWidth + ${delta}) + 'px';
      document.body.append(probe); }`;
    const verdict = await preview({ width, fault, head: scroll });
    if (delta > 0) {
      assert(verdict.result === 'fail' && verdict.failures.includes('overflow-x'), `364: overflow by ${delta} at ${width} gave ${verdict.result}`);
    } else assert(verdict.result === 'pass', `364: width ${delta} at ${width} gave ${verdict.result} ${verdict.failures}`);
    hit('364');
  });
  // A violation already counted when the verdict is written.
  await pooled(Array.from({ length: extended ? 12 : 4 }, () => rng.int(1, counted.elements)), async (at) => {
    const verdict = await preview({ fault: onCreate(at, "document.dispatchEvent(new Event('securitypolicyviolation'));") });
    assert(verdict.result === 'fail' && verdict.failures.includes('csp-violation'), `364: counted violation at ${at} gave ${verdict.result}`);
    hit('364');
  });
  // Real violations of a real policy: a blocked inline style written while the page renders.
  const policy = `<meta http-equiv="Content-Security-Policy" content="style-src 'self'">`;
  for (let run = 0; run < (extended ? 6 : 2); run += 1) {
    const at = run === 0 ? 1 : rng.int(1, counted.elements);
    const verdict = await preview({
      head: policy,
      fault: onCreate(at, "document.getElementById('page-intro').setAttribute('style', 'color:red');"),
    });
    assert(verdict.result !== 'pass',
      `364: a real CSP violation raised while rendering (element ${at}) still passes with data-csp-violations=${verdict.violations}`);
    hit('364');
  }
}

export async function run({ hit, assert, extended: large }) {
  const extended = typeof large === 'function' ? large() : Boolean(large);
  const host = document.getElementById('host');
  const clock = installClock();
  try {
    await periodProperty(clock, host, hit, assert, extended);
    await rejectionProperty(clock, host, hit, assert, extended);
    await failureProperty(clock, host, hit, assert, extended);
    mergeModelProperty(hit, assert, extended);
    await cursorProperty(clock, host, hit, assert, extended);
    await restartProperty(clock, host, hit, assert, extended);
    await indicatorProperty(clock, host, hit, assert, extended);
    await chartProperty(clock, host, hit, assert, extended);
    await tableProperty(clock, host, hit, assert, extended);
    await unauthorizedProperty(clock, host, hit, assert, extended);
  } finally {
    clock.restore();
    host.replaceChildren();
  }
  // Last: it needs real timers, and a product defect found here must not hide the rules above.
  await previewProperty(hit, assert, extended);
}
