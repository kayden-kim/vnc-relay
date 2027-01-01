// Generated checks of web/help/theme/help.js, web/help/site/assets/lang.js and
// scripts/catalog_compare.html (FV-336..346, FV-418). Each page runs in a disposable same-origin
// iframe, with outgoing navigations observed and cancelled through the Navigation API. Help book
// pages are the mdBook build the harness serves at `/books/<language>/`, with its own scripts.

// Interface texts from docs/specs/help-site.md section 9 (the oracle, not help.js).
const HCP = {
  ko: {
    loading: '검색 자료를 불러오는 중입니다.',
    failed: '검색 자료를 불러오지 못했습니다. 검색을 닫았다가 다시 여십시오.',
    results: (n) => `검색 결과 ${n}건`,
    none: (q) => `‘${q}’ 검색 결과가 없습니다.`,
    copied: '복사했습니다.',
    copyFailed: '복사하지 못했습니다. 코드를 직접 선택해 복사하십시오.',
  },
  en: {
    loading: 'Loading search data.',
    failed: 'Could not load search data. Close search and open it again.',
    results: (n) => (n === 1 ? '1 result' : `${n} results`),
    none: (q) => `No results for “${q}”.`,
    copied: 'Copied.',
    copyFailed: 'Could not copy. Select the code and copy it manually.',
  },
};

/** Chapter file names of the built books, in contents order. */
let CHAPTERS;
const other = (lang) => (lang === 'ko' ? 'en' : 'ko');
const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

function random(seed) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const below = (n) => Math.floor(next() * n);
  return { below, pick: (list) => list[below(list.length)], chance: (p) => next() < p };
}

let assert;
let hit;

/** A same-origin iframe with the loaded document of `src`. */
async function open(src, width = 1200) {
  const frame = document.createElement('iframe');
  frame.style.cssText = `display:block;border:0;width:${width}px;height:700px`;
  const loaded = new Promise((resolve) => frame.addEventListener('load', resolve, { once: true }));
  frame.src = src;
  document.getElementById('host').append(frame);
  await loaded;
  const win = frame.contentWindow;
  const doc = frame.contentDocument;
  const errors = [];
  win.addEventListener('error', (e) => errors.push(e.message));
  win.addEventListener('unhandledrejection', (e) => errors.push(String(e.reason)));
  return {
    frame,
    win,
    doc,
    /** Outgoing navigations from now on are recorded and cancelled. */
    watch() {
      const seen = [];
      win.navigation.addEventListener('navigate', (e) => {
        if (e.hashChange) return;
        seen.push({ url: new URL(e.destination.url), type: e.navigationType });
        e.preventDefault();
      });
      return seen;
    },
    script(code) {
      const node = doc.createElement('script');
      node.textContent = code;
      doc.body.append(node);
    },
    close() {
      assert(errors.length === 0, `page errors at ${src}: ${errors.join('; ')}`);
      frame.remove();
    },
  };
}

/** A same-origin iframe whose empty document has the address `url`. */
async function shell(url, width = 1200) {
  const view = await open('/web/help/theme/help.css?shell', width);
  view.win.history.replaceState(null, '', url);
  view.doc.documentElement.innerHTML = '<head></head><body></body>';
  return view;
}

/** A built help book page after its own scripts have run. */
async function book({ lang = 'en', page = 'configure.html', hash = '', width = 1200 } = {}) {
  const view = await open(`/books/${lang}/${page}${hash}`, width);
  assert(view.doc.querySelector('.help-top .help-search-toggle'), `/books/${lang}/${page} is not a built help page`);
  view.navigations = view.watch();
  return view;
}

/** The site root (HLP-002) or not-found page (HLP-003) with the real lang.js. */
async function sitePage(file, tags, fallback = 'fr') {
  const source = new DOMParser().parseFromString(await (await fetch(`/web/help/site/${file}`)).text(), 'text/html');
  const view = await shell('/fv-site/');
  const { win, doc } = view;
  for (const { name, value } of source.documentElement.attributes) doc.documentElement.setAttribute(name, value);
  doc.body.innerHTML = source.body.innerHTML;
  Object.defineProperty(win.navigator, 'languages', { configurable: true, get: () => tags });
  Object.defineProperty(win.navigator, 'language', { configurable: true, get: () => tags[0] ?? fallback });
  view.navigations = view.watch();
  const module = doc.createElement('script');
  module.type = 'module';
  module.src = '/web/help/site/assets/lang.js';
  await new Promise((resolve, reject) => {
    module.addEventListener('load', resolve, { once: true });
    module.addEventListener('error', () => reject(new Error('lang.js did not load')), { once: true });
    doc.body.append(module);
  });
  return view;
}

const TAGS = {
  ko: ['ko', 'ko-KR', 'KO', 'Ko-kr'],
  en: ['en', 'en-US', 'EN-gb', 'en-Latn-IE'],
  // `kok` (Konkani) and `eo` start like a supported language but are not one.
  none: ['fr', 'fr-FR', 'ja', 'de-CH', 'zh-Hans-CN', 'kok', 'kok-IN', 'eo', 'es-419'],
};

function preferences(r, kinds) {
  const chosen = Array.from({ length: r.below(5) }, () => r.pick(kinds));
  const tags = chosen.map((kind) => r.pick(TAGS[kind]));
  return { tags, first: chosen.find((kind) => kind !== 'none') };
}

async function rootDestination(tags, fallback) {
  const view = await sitePage('index.html', tags, fallback);
  const { navigations } = view;
  assert(navigations.length === 1, `root moved ${navigations.length} times for ${JSON.stringify(tags)}`);
  assert(navigations[0].type === 'replace', `root left a history entry: ${navigations[0].type}`);
  const path = navigations[0].url.pathname;
  view.close();
  return path;
}

async function preferenceCases(extended) {
  const rounds = extended ? 120 : 60;
  for (let seed = 0; seed < rounds; seed += 1) {
    const r = random(1000 + seed);
    const onlyUnsupported = seed % 4 === 0;
    const stored = r.pick([null, null, '', 'fr', 'KO', 'en-US']);
    if (stored === null) localStorage.removeItem('vnc-relay.language');
    else localStorage.setItem('vnc-relay.language', stored);
    const { tags, first } = preferences(r, onlyUnsupported ? ['none'] : ['ko', 'en', 'none', 'none']);
    // An empty list leaves only `navigator.language`.
    const fallbackKind = onlyUnsupported ? 'none' : r.pick(['ko', 'en', 'none']);
    const fallback = r.pick(TAGS[fallbackKind]);
    const effective = tags.length ? first : fallbackKind === 'none' ? undefined : fallbackKind;
    const expected = effective ?? 'en';
    const path = await rootDestination(tags, fallback);
    assert(
      path === `/fv-site/${expected}/`,
      `seed ${1000 + seed}: stored ${stored} tags ${tags} fallback ${fallback} went to ${path}, not ${expected}`,
    );
    hit(effective === undefined ? '337 337/B1' : '337');
  }
}

async function choose(r, via) {
  let view;
  let link;
  let language;
  if (via === 'book') {
    const from = r.pick(['ko', 'en']);
    language = other(from);
    view = await book({ lang: from, page: r.pick(CHAPTERS) });
    link = view.doc.querySelector('.help-lang');
  } else {
    language = r.pick(['ko', 'en']);
    view = await sitePage(via === 'root' ? 'index.html' : '404.html', ['fr']);
    link = view.doc.querySelector(`a[data-lang="${language}"]`);
  }
  link.click();
  assert(view.navigations.at(-1)?.url.pathname.includes(language), `${via} link did not open the ${language} book`);
  view.close();
  return language;
}

async function savedChoiceCases(extended) {
  const rounds = extended ? 12 : 8;
  for (let seed = 0; seed < rounds; seed += 1) {
    const r = random(2000 + seed);
    localStorage.removeItem('vnc-relay.language');
    const chosen = [];
    const count = 1 + r.below(3);
    for (let i = 0; i < count; i += 1) {
      chosen.push(await choose(r, r.pick(['root', 'book', 'notfound'])));
    }
    // Every other seed forces two different choices (B1).
    if (seed % 2 === 0) {
      let next;
      do next = await choose(r, r.pick(['root', 'book', 'notfound']));
      while (next === chosen.at(-1) && chosen.push(next) < 12);
      if (next !== chosen.at(-1)) chosen.push(next);
    }
    const last = chosen.at(-1);
    const preferred = seed % 3 === 0 ? last : other(last);
    const tags = [r.pick(TAGS[preferred])];
    const path = await rootDestination(tags);
    assert(path === `/fv-site/${last}/`, `seed ${2000 + seed}: chose ${chosen}, preference ${tags}, went to ${path}`);
    hit(new Set(chosen).size > 1 && preferred !== last ? '336 336/B1' : '336');
  }
  localStorage.removeItem('vnc-relay.language');
}

async function languageLinkCases(extended) {
  const pages = [...CHAPTERS, ''];
  const hashes = ['', '#t', '#source-ip-deny-list', '#%EC%A0%88', '#'];
  // A real page load dominates the run time, so the extended profile adds steps, not pages.
  // Twice the odd page count opens every page in both languages.
  const rounds = pages.length * 2;
  for (let seed = 0; seed < rounds; seed += 1) {
    const r = random(3000 + seed);
    const lang = seed % 2 ? 'ko' : 'en';
    const page = pages[seed % pages.length];
    const hash = r.pick(hashes);
    localStorage.setItem('vnc-relay.language', lang);
    const view = await book({ lang, page, hash });
    view.doc.querySelector('.help-lang').click();
    const label = `seed ${3000 + seed}: ${lang}/${page}${hash}`;
    assert(view.navigations.length === 1, `${label} moved ${view.navigations.length} times`);
    const { url } = view.navigations[0];
    assert(url.pathname === `/books/${other(lang)}/${page || 'index.html'}`, `${label} went to ${url.pathname}`);
    assert(url.hash === '' && !url.href.endsWith('#'), `${label} kept the section: ${url.href}`);
    assert(localStorage.getItem('vnc-relay.language') === other(lang), `${label} did not save the choice`);
    view.close();
    hit(hash.length > 1 ? '338 338/B1' : '338');
  }
  localStorage.removeItem('vnc-relay.language');
}

async function contentsCases(extended) {
  const rounds = 6;
  for (let seed = 0; seed < rounds; seed += 1) {
    const r = random(4000 + seed);
    const initial = [null, 'visible', 'hidden'][seed % 3];
    if (initial === null) localStorage.removeItem('mdbook-sidebar');
    else localStorage.setItem('mdbook-sidebar', initial);
    // The last desktop choice; `undefined` once a narrow page has toggled.
    let choice = initial !== 'hidden';
    for (let visit = 0; visit < 4; visit += 1) {
      const width = visit === 0 ? [390, 1079, 1080, 1280][seed % 4] : r.pick([390, 768, 1079, 1080, 1280]);
      const narrow = width < 1080;
      const view = await book({ width, page: CHAPTERS[visit % CHAPTERS.length] });
      const { doc } = view;
      const button = doc.querySelector('.help-toc-toggle');
      const sidebar = doc.getElementById('mdbook-sidebar');
      const link = sidebar.querySelector('a');
      let visible = narrow ? false : choice;
      const label = `seed ${4000 + seed} visit ${visit} width ${width} initial ${initial}`;
      const check = async (step) => {
        await tick();
        if (visible !== undefined) {
          assert(
            button.getAttribute('aria-expanded') === String(visible),
            `${label} ${step}: button says ${button.getAttribute('aria-expanded')}, contents ${visible}`,
          );
          assert(
            (view.win.getComputedStyle(sidebar).display !== 'none') === visible,
            `${label} ${step}: contents display does not match ${visible}`,
          );
          doc.activeElement.blur?.();
          link.focus();
          assert((doc.activeElement === link) === visible, `${label} ${step}: contents link focus ${visible}`);
        }
      };
      await check('open');
      if (visible !== undefined) hit(narrow ? '339 339/B1' : '339');
      if (visible === undefined) visible = button.getAttribute('aria-expanded') === 'true';
      const clicks = r.below(extended ? 12 : 4);
      for (let i = 0; i < clicks; i += 1) {
        visible = !visible;
        button.focus();
        button.click();
        await tick();
        assert(doc.activeElement === button, `${label}: focus left the contents button`);
        await check(`click ${i}`);
        choice = narrow ? undefined : visible;
        hit('339');
      }
      view.close();
    }
  }
  localStorage.removeItem('mdbook-sidebar');
}

function chapterHtml(index) {
  return (
    `<html><body><div id="mdbook-content"><main><h1 id="h">Title ${index}</h1><p>common alpha${index}z text</p>` +
    '<h2 id="x">Extra</h2><p>other words</p></main></div></body></html>'
  );
}

/** Query and the number of sections of `chapterHtml` pages that hold every word. */
const queries = () => [
  ['', 0],
  ['c', 0],
  [' c ', 0],
  ['c ', 0],
  ['   ', 0],
  ['\u{1F600}', 0],
  ['co', CHAPTERS.length],
  [' co ', CHAPTERS.length],
  ['common', CHAPTERS.length],
  ['COMMON', CHAPTERS.length],
  ['alpha0z', 1],
  ['alpha1z', 1],
  ['common alpha2z', 1],
  ['zzqx', 0],
];

/** The search panel with deferred chapter requests, checked against the load rules. */
async function searchPage(lang, label) {
  const calls = [];
  const view = await book({ lang });
  const { doc, win } = view;
  win.fetch = (url) => new Promise((resolve, reject) => calls.push({ url: String(url), resolve, reject }));
  const toggle = doc.querySelector('.help-search-toggle');
  const texts = HCP[lang];
  const m = { open: false, loading: false, failed: false, loaded: false, rounds: 0, waiting: 0, failures: 0 };
  const panel = () => doc.getElementById('help-search');
  const input = () => doc.getElementById('help-search-input');
  const key = (name, target) =>
    target.dispatchEvent(new win.KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true }));

  function verify(step) {
    const where = `${label} ${step}`;
    assert(calls.length === m.rounds * CHAPTERS.length, `${where}: ${calls.length} requests for ${m.rounds} rounds`);
    assert(toggle.getAttribute('aria-expanded') === String(m.open), `${where}: search button state`);
    if (!panel()) return;
    assert(panel().hidden === !m.open, `${where}: panel visibility`);
    const query = input().value.trim();
    const shown = doc.querySelectorAll('.help-results > li').length;
    const status = doc.getElementById('help-search-status').textContent;
    const short = [...query].length < 2;
    let count = 0;
    let message = '';
    if (m.failed) message = texts.failed;
    else if (short) message = '';
    else if (!m.loaded) message = texts.loading;
    else {
      count = queries().find(([q]) => q.trim() === query)[1];
      message = count ? texts.results(count) : texts.none(query);
    }
    assert(shown === count, `${where}: ${shown} results, expected ${count} for ${JSON.stringify(query)}`);
    assert(status === message, `${where}: status ${JSON.stringify(status)}, expected ${JSON.stringify(message)}`);
  }

  function opened() {
    m.open = true;
    if (m.failed || (!m.loaded && !m.loading)) {
      Object.assign(m, { failed: false, loading: true, rounds: m.rounds + 1, waiting: CHAPTERS.length, failures: 0 });
    }
  }

  const act = {
    async toggle() {
      if (m.open) m.open = false;
      else opened();
      toggle.click();
      await tick();
    },
    async slash() {
      if (!m.open) opened();
      key('/', doc.body);
      await tick();
    },
    async close(how) {
      m.open = false;
      if (how === 'button') panel().querySelector('.help-search-head button').click();
      else if (how === 'escape') key('Escape', input());
      else toggle.click();
      await tick();
    },
    async type(query) {
      input().value = query;
      input().dispatchEvent(new win.Event('input', { bubbles: true }));
      await tick();
    },
    async answer(index, outcome) {
      const call = calls[index];
      call.settled = true;
      const current = m.loading && index >= (m.rounds - 1) * CHAPTERS.length;
      if (current && outcome === 'ok') {
        m.waiting -= 1;
        if (m.waiting === 0) Object.assign(m, { loading: false, loaded: true });
      } else if (current) {
        Object.assign(m, { loading: false, failed: true, failures: m.failures + 1 });
      }
      const chapter = CHAPTERS.indexOf(new URL(call.url).pathname.split('/').pop());
      assert(chapter >= 0, `${label}: unexpected request ${call.url}`);
      if (outcome === 'network') call.reject(new TypeError('offline'));
      else {
        const ok = outcome === 'ok';
        call.resolve({ ok, status: ok ? 200 : 503, text: () => Promise.resolve(ok ? chapterHtml(chapter) : '') });
      }
      await tick();
    },
  };

  const unsettled = () => calls.flatMap((call, i) => (call.settled ? [] : [i]));
  /** The newest round requests every chapter exactly once. */
  const roundIsComplete = () =>
    assert(
      new Set(calls.slice(-CHAPTERS.length).map((c) => c.url)).size === CHAPTERS.length,
      `${label}: a round did not request every chapter once`,
    );
  return { view, m, act, verify, unsettled, roundIsComplete, input, calls };
}

async function searchRetryCases() {
  const failures = [0, CHAPTERS.length >> 1, CHAPTERS.length - 1];
  // Each failing position in both languages, alternating the failure kind and answer order.
  for (let round = 0; round < 6; round += 1) {
    const lang = round < 3 ? 'ko' : 'en';
    const k = round % 3;
    const failing = failures[k];
    const outcome = round % 2 ? 'http' : 'network';
    const othersFirst = round % 4 < 2;
    const s = await searchPage(lang, `retry ${lang} chapter ${failing} ${outcome} othersFirst ${othersFirst}`);
    await s.act.toggle();
    await s.act.type('common');
    s.verify('loading');
    hit('342');
    // Close and reopen during the first collection.
    await s.act.close(['button', 'escape', 'toggle'][k]);
    await s.act.toggle();
    s.verify('reopened while loading');
    hit('340 340/B1');
    const rest = CHAPTERS.map((_, i) => i).filter((i) => i !== failing);
    if (othersFirst) for (const i of rest) await s.act.answer(i, 'ok');
    await s.act.answer(failing, outcome);
    s.verify('one chapter failed');
    hit('342 342/B1');
    if (!othersFirst) for (const i of rest) await s.act.answer(i, 'ok');
    s.verify('late answers of the failed round');
    await s.act.close('button');
    await s.act.toggle();
    s.roundIsComplete();
    s.verify('retry started');
    hit('341');
    for (const i of s.unsettled()) await s.act.answer(i, 'ok');
    s.verify('retry finished');
    hit('341 341/B1');
    await s.act.type('co');
    s.verify('two characters');
    await s.act.type([' c', 'c ', ' c '][k]);
    s.verify('one character with spaces');
    hit('343 343/B1');
    s.view.close();
  }
}

async function searchSequenceCases(extended) {
  const rounds = 6;
  for (let seed = 0; seed < rounds; seed += 1) {
    const r = random(5000 + seed);
    const s = await searchPage(seed % 2 ? 'ko' : 'en', `seed ${5000 + seed}`);
    await s.act.slash();
    s.roundIsComplete();
    s.verify('first open');
    for (let step = 0; step < (extended ? 200 : 70); step += 1) {
      const before = { ...s.m };
      const pending = s.unsettled();
      const had = s.view.doc.querySelectorAll('.help-results > li').length;
      const kinds = s.m.open ? ['type', 'type', 'type', 'close', 'slash'] : ['toggle', 'slash'];
      if (pending.length) kinds.push('answer', 'answer', 'answer', 'drain');
      const kind = r.pick(kinds);
      let query;
      if (kind === 'type') {
        query = r.pick(queries())[0];
        await s.act.type(query);
      } else if (kind === 'close') await s.act.close(r.pick(['button', 'escape', 'toggle']));
      else if (kind === 'answer') await s.act.answer(r.pick(pending), r.pick(['ok', 'ok', 'ok', 'network', 'http']));
      // A round has one request per chapter, so finishing it takes a step of its own.
      else if (kind === 'drain') for (const i of pending) await s.act.answer(i, 'ok');
      else await s.act[kind]();
      if (s.m.rounds > before.rounds) s.roundIsComplete();
      s.verify(`step ${step} ${kind} ${query ?? ''}`);
      const reopened = !before.open && s.m.open;
      if (reopened && before.loading) hit(before.rounds === 1 ? '340 340/B1' : '340');
      if (reopened && before.failed) hit('341');
      const text = s.input()?.value.trim() ?? '';
      if (!s.m.loaded && [...text].length >= 2) hit(s.m.failed && !before.failed ? '342 342/B1' : '342');
      if (s.m.loaded && kind === 'type' && had && [...text].length < 2) hit('343');
    }
    s.view.close();
  }
}

async function searchFocusCases(extended) {
  const starts = ['body', 'main a', '.help-code button', '.help-toc-toggle', '.help-search-toggle', '.help-lang', 'main pre'];
  const rounds = starts.length;
  for (let seed = 0; seed < rounds; seed += 1) {
    const r = random(6000 + seed);
    const view = await book({ lang: seed % 2 ? 'ko' : 'en' });
    const { doc, win, navigations } = view;
    win.fetch = () => new Promise(() => {});
    const press = (key, target = doc.activeElement) =>
      target.dispatchEvent(new win.KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, composed: true }));
    const toggle = doc.querySelector('.help-search-toggle');
    const start = starts[seed % starts.length];
    const origin = doc.querySelector(start);
    if (start !== 'body') origin.focus();
    for (let cycle = 0; cycle < (extended ? 10 : 3); cycle += 1) {
      const label = `seed ${6000 + seed} cycle ${cycle} from ${cycle ? 'toggle' : start}`;
      press('/');
      const input = doc.getElementById('help-search-input');
      const panel = doc.getElementById('help-search');
      assert(!panel.hidden && doc.activeElement === input, `${label}: "/" did not focus the search input`);
      if (r.chance(0.7)) {
        input.value = r.pick(['a', 'ab', 'relay toml']);
        input.dispatchEvent(new win.Event('input', { bubbles: true }));
      }
      const moved = navigations.length;
      for (let i = 1 + r.below(4); i > 0; i -= 1) press(r.pick(['ArrowLeft', 'ArrowRight']), input);
      press('/', input);
      assert(navigations.length === moved, `${label}: an arrow key in the input changed the chapter`);
      assert(doc.activeElement === input && !panel.hidden, `${label}: typing keys moved the focus`);
      const how = r.pick(['escape', 'button', 'toggle']);
      if (how === 'escape') press('Escape', input);
      else if (how === 'button') panel.querySelector('.help-search-head button').click();
      else toggle.click();
      assert(panel.hidden, `${label}: ${how} did not close the search`);
      assert(doc.activeElement === toggle, `${label}: ${how} left focus on ${doc.activeElement?.outerHTML}`);
      // The same keys outside an input do change the chapter, so the check above can fail.
      press('ArrowRight');
      assert(navigations.length === moved + 1, `${label}: arrow key outside the input did not move`);
      hit(how === 'escape' ? '344 344/B1' : '344');
    }
    view.close();
  }
}

async function shortcutCases(extended) {
  const targets = ['.help-toc-toggle', '.help-brand', '.help-search-toggle', '.help-lang', 'main a',
    '.help-code button', 'main pre', '.help-table', '.help-pager-link'];
  const rounds = 5;
  for (let seed = 0; seed < rounds; seed += 1) {
    const r = random(7000 + seed);
    const view = await book({ lang: seed % 2 ? 'ko' : 'en' });
    const { doc, win } = view;
    const container = doc.getElementById('mdbook-help-container');
    const popup = doc.getElementById('mdbook-help-popup');
    const press = (key, target) =>
      target.dispatchEvent(
        new win.KeyboardEvent('keydown', { key, shiftKey: key === '?', bubbles: true, cancelable: true, composed: true }),
      );
    for (let cycle = 0; cycle < (extended ? 18 : 4); cycle += 1) {
      const selector = targets[(seed + cycle * 5) % targets.length];
      const target = doc.querySelector(selector);
      target.focus();
      const label = `seed ${7000 + seed} cycle ${cycle} from ${selector}`;
      assert(doc.activeElement === target, `${label}: fixture target cannot take focus`);
      press('?', target);
      await tick();
      assert(container.style.display === 'flex' && doc.activeElement === popup, `${label}: popup did not take focus`);
      const again = r.below(3);
      for (let i = 0; i < again; i += 1) {
        if (r.chance(0.5)) press('?', popup);
        else container.setAttribute('style', container.getAttribute('style'));
        await tick();
      }
      const how = r.pick(['escape', 'outside']);
      if (how === 'escape') press('Escape', doc.activeElement);
      else container.dispatchEvent(new win.MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0 }));
      await tick();
      assert(container.style.display === 'none', `${label}: ${how} did not close the popup`);
      assert(doc.activeElement === target, `${label}: after ${again} notices focus is ${doc.activeElement?.outerHTML}`);
      hit(again ? '345 345/B1' : '345');
    }
    view.close();
  }
}

async function copyCases(extended) {
  const rounds = 5;
  const pieces = ['[relay.tcp_viewer]', '  allow = ["192.0.2.0/24"]', '\n', '\t', '설정 ', '\u{1F511}', '<&>', ' $ vnc-relay '];
  for (let seed = 0; seed < rounds; seed += 1) {
    const r = random(8000 + seed);
    const lang = seed % 2 ? 'ko' : 'en';
    const sources = Array.from({ length: 1 + r.below(3) }, () =>
      Array.from({ length: 1 + r.below(5) }, () => r.pick(pieces)),
    );
    const escape = (s) => s.replaceAll('&', '&amp;').replaceAll('<', '&lt;');
    const writes = [];
    const view = await book({ lang });
    Object.defineProperty(view.win.navigator, 'clipboard', {
      configurable: true,
      value: { writeText: (text) => new Promise((resolve, reject) => writes.push({ text, resolve, reject })) },
    });
    // The first code blocks of the built page get generated text.
    const boxes = [...view.doc.querySelectorAll('.help-code')].slice(0, sources.length);
    assert(boxes.length === sources.length, `the built page has only ${boxes.length} code blocks`);
    for (const [i, box] of boxes.entries()) {
      box.querySelector('code').innerHTML = sources[i].map((p) => `<span>${escape(p)}</span>`).join('');
    }
    const blocks = boxes.map(() => ({ waiting: 0, outcome: null, succeededBefore: false }));
    const queue = [];
    for (let step = 0; step < (extended ? 160 : 48); step += 1) {
      const settle = queue.length && r.chance(0.55);
      let index;
      if (settle) {
        // Writes finish in the order they were started.
        const next = queue.shift();
        index = next.index;
        const block = blocks[index];
        if (next.ok) next.write.resolve();
        else next.write.reject(new view.win.DOMException('denied', 'NotAllowedError'));
        block.waiting -= 1;
        await tick();
        if (block.waiting) continue;
      } else {
        index = r.below(boxes.length);
        const block = blocks[index];
        const count = writes.length;
        boxes[index].querySelector('button').click();
        assert(writes.length === count + 1, `seed ${8000 + seed}: a copy click did not write`);
        const write = writes.at(-1);
        assert(write.text === sources[index].join(''), `seed ${8000 + seed}: copied ${JSON.stringify(write.text)}`);
        const ok = r.chance(0.5);
        block.succeededBefore = block.outcome === true;
        block.outcome = ok;
        block.waiting += 1;
        queue.push({ index, ok, write });
        assert(
          boxes[index].querySelector('.help-copy-live').textContent === '',
          `seed ${8000 + seed} step ${step}: the earlier copy result stayed`,
        );
      }
      for (const [i, block] of blocks.entries()) {
        if (block.waiting) continue;
        const expected = block.outcome === null ? '' : block.outcome ? HCP[lang].copied : HCP[lang].copyFailed;
        const actual = boxes[i].querySelector('.help-copy-live').textContent;
        assert(actual === expected, `seed ${8000 + seed} step ${step} block ${i}: ${actual} instead of ${expected}`);
      }
      if (settle) {
        const block = blocks[index];
        hit(block.succeededBefore && !block.outcome ? '346 346/B1' : '346');
      }
    }
    view.close();
  }
}

const COMPARE = {
  commit: 'abc1234',
  status: 'Accepted',
  pages: [
    { id: 'intro', name: 'Intro', items: [{ id: 'a', name: 'A' }, { id: 'b b', name: 'B', before: false }] },
    { id: 'forms', name: 'Forms', items: [{ id: 'c', name: 'C' }, { id: 'd', name: 'D', after: false }] },
    { id: 'added', name: 'Added', before: false, items: [] },
  ],
  themes: [{ name: '기본' }, { name: 'Dark' }, { name: 'Extra', before: false }],
  changes: [
    { page: 'forms', id: 'c', kind: '변경', name: 'C' },
    { page: 'intro', id: 'a', kind: '변경', name: 'A', theme: 'Dark' },
  ],
  documentRules: [],
  missingRules: false,
  reviewSource: false,
};

async function compareViewer() {
  let source = await (await fetch('/scripts/catalog_compare.html')).text();
  source = source.split('__CATALOG_STYLES__').join('').split('__COMPARE_DATA__').join(JSON.stringify(COMPARE));
  const parsed = new DOMParser().parseFromString(source, 'text/html');
  const scripts = [...parsed.querySelectorAll('script')];
  const code = scripts.map((script) => script.textContent).join('\n');
  for (const script of scripts) script.remove();
  // The preview addresses `before/…` and `after/…` have no file, so each preview is a 404 page.
  const view = await shell('/tests/properties/help/compare/index.html', 1200);
  view.doc.head.innerHTML = parsed.head.innerHTML;
  view.doc.body.innerHTML = parsed.body.innerHTML;
  view.script(code);
  return view;
}

async function until(condition, message) {
  for (let i = 0; i < 1000; i += 1) {
    if (condition()) return;
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  assert(false, message);
}

async function compareCases(extended) {
  const rounds = 3;
  for (let seed = 0; seed < rounds; seed += 1) {
    const r = random(9000 + seed);
    const view = await compareViewer();
    const { doc, win } = view;
    const byId = (id) => doc.getElementById(id);
    const model = { page: COMPARE.pages[0], item: '', theme: '기본' };
    const frameOf = (side) => byId(`${side}-preview`).querySelector('iframe');
    const loaded = (frame) => {
      try {
        return frame.contentWindow.location.href === frame.src && frame.contentDocument.readyState === 'complete';
      } catch {
        return false;
      }
    };

    async function settle(label) {
      for (const side of ['before', 'after']) {
        const item = model.page.items.find((entry) => entry.id === model.item);
        const theme = COMPARE.themes.find((entry) => entry.name === model.theme);
        const available = model.page[side] !== false && item?.[side] !== false && theme[side] !== false;
        const region = byId(`${side}-preview`);
        const link = byId(`${side}-open`);
        if (!available) {
          await until(() => !frameOf(side) && region.querySelector('.unavailable'), `${label}: ${side} shows a page it lacks`);
          assert(link.hidden && !link.hasAttribute('href'), `${label}: ${side} keeps a link to a missing page`);
          continue;
        }
        const matches = (href, compare) => {
          const url = new URL(href, win.location.href);
          return (
            url.pathname.endsWith(`/compare/${side}/${model.page.id}.html`) &&
            url.searchParams.get('compare') === compare &&
            url.searchParams.get('theme') === (model.theme === '기본' ? null : model.theme) &&
            decodeURIComponent(url.hash.slice(1)) === model.item
          );
        };
        await until(
          () => frameOf(side) && loaded(frameOf(side)) && matches(frameOf(side).contentWindow.location.href, '1'),
          `${label}: ${side} shows ${frameOf(side)?.src}, selection ${model.page.id}/${model.item}/${model.theme}`,
        );
        // Let the load event of the finished document run.
        await tick();
        assert(region.querySelectorAll('iframe').length === 1, `${label}: ${side} has more than one preview`);
        assert(!link.hidden && matches(link.getAttribute('href'), null), `${label}: ${side} link ${link.getAttribute('href')}`);
      }
    }

    async function hashed(action) {
      const before = win.location.hash;
      const changed = new Promise((resolve) => win.addEventListener('hashchange', resolve, { once: true }));
      action();
      if (win.location.hash !== before) await changed;
    }

    function select(kind) {
      if (kind === 'page') {
        model.page = r.pick(COMPARE.pages);
        model.item = '';
        byId('page').value = model.page.id;
      } else if (kind === 'item') {
        model.item = r.pick(['', ...model.page.items.map((entry) => entry.id)]);
        byId('item').value = model.item;
      } else {
        model.theme = r.pick(COMPARE.themes).name;
        byId('theme').value = model.theme;
      }
      return hashed(() => byId(kind).dispatchEvent(new win.Event('change', { bubbles: true })));
    }

    await settle(`seed ${9000 + seed} start`);
    hit('418');
    for (let step = 0; step < (extended ? 36 : 18); step += 1) {
      const live = ['before', 'after'].filter(frameOf);
      const kinds = ['page', 'item', 'theme', 'burst', 'change-link', 'restore'];
      if (live.length) kinds.push('navigate', 'navigate', 'navigate', 'anchor');
      const kind = r.pick(kinds);
      const label = `seed ${9000 + seed} step ${step} ${kind}`;
      if (kind === 'burst') {
        // Several selections before the earlier previews finish loading.
        await select('page');
        await select('theme');
        await select('item');
      } else if (kind === 'change-link') {
        const change = r.pick(COMPARE.changes);
        const links = [...doc.querySelectorAll('.change-link')];
        model.page = COMPARE.pages.find((entry) => entry.id === change.page);
        model.item = change.id;
        model.theme = change.theme ?? model.theme;
        await hashed(() => links[COMPARE.changes.indexOf(change)].click());
      } else if (kind === 'restore') {
        if (!byId('restore-previews').disabled) byId('restore-previews').click();
      } else if (kind === 'navigate' || kind === 'anchor') {
        const side = r.pick(live);
        const old = frameOf(side);
        await until(() => loaded(old), `${label}: preview did not load`);
        await tick();
        if (kind === 'anchor') {
          // A same-document move fires no load; the restore button brings it back.
          old.contentWindow.location.hash = 'elsewhere';
          byId('restore-previews').click();
        } else {
          old.contentWindow.location.assign(
            r.pick(['/web/help/theme/help.css?away', `/tests/properties/help/compare/${side}/away.html`]),
          );
          await until(() => frameOf(side) !== old, `${label}: navigation inside the ${side} preview stayed`);
        }
      } else await select(kind);
      await settle(label);
      hit('418');
    }
    view.close();
  }
}

export async function run(api) {
  ({ assert, hit } = api);
  const keys = ['vnc-relay.language', 'mdbook-sidebar'];
  try {
    const first = await book({ page: 'index.html' });
    CHAPTERS = [
      ...new Set(
        [...first.doc.querySelectorAll('#mdbook-sidebar .chapter a[href]')].map((link) =>
          new URL(link.href).pathname.split('/').pop(),
        ),
      ),
    ];
    first.close();
    assert(CHAPTERS.length >= 3, `the built book lists ${CHAPTERS.length} chapters`);
    await preferenceCases(api.extended);
    await savedChoiceCases(api.extended);
    await languageLinkCases(api.extended);
    await contentsCases(api.extended);
    await searchRetryCases();
    await searchSequenceCases(api.extended);
    await searchFocusCases(api.extended);
    await shortcutCases(api.extended);
    await copyCases(api.extended);
    await compareCases(api.extended);
  } finally {
    for (const key of keys) localStorage.removeItem(key);
  }
}
