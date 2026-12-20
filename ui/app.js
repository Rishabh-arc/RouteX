'use strict';

// RouteX window: Connections, Apps, Test and Settings tabs. It talks to the
// local Control service with a session token and keeps the view live.

let token = readToken();
let webViewFallback = null;
let state = null;
let verify = null;
let busy = false;
let errorMsg = '';
let pollTimer = null;
let verifyAt = 0;
let lastAppsSignature = '';
let linesSignature = '';
let pendingKey = null;
let refreshSent = false;
let activeTab = 'connections';
let noticeTimer = null;

const els = {
  status: document.getElementById('status'),
  toggle: document.getElementById('toggle'),
  restart: document.getElementById('restart'),
  combine: document.getElementById('combine'),
  notice: document.getElementById('notice'),
  candidates: document.getElementById('candidates'),
  lines: document.getElementById('lines'),
  apps: document.getElementById('apps'),
  appsEmpty: document.getElementById('apps-empty'),
  appsCount: document.getElementById('apps-count'),
  verify: document.getElementById('verify'),
  verifyEmpty: document.getElementById('verify-empty'),
  setAutostart: document.getElementById('set-autostart'),
  setStartRouting: document.getElementById('set-start-routing'),
  settingsNote: document.getElementById('settings-note'),
  version: document.getElementById('version'),
  windowButtons: document.getElementById('window-buttons'),
  windowMaximize: document.getElementById('window-maximize'),
};

const lineCards = new Map();

function readToken() {
  const fromAddress = new URLSearchParams(location.hash.slice(1)).get('token');
  if (fromAddress) {
    sessionStorage.setItem('token', fromAddress);
    history.replaceState(null, '', location.pathname + location.search);
    return fromAddress;
  }
  return sessionStorage.getItem('token');
}

function initWebViewSession() {
  const wv = window.chrome && window.chrome.webview;
  if (!wv || window.__routexWebViewBound) return Boolean(wv);
  window.__routexWebViewBound = true;
  wv.addEventListener('message', (event) => {
    let msg = event && event.data;
    if (typeof msg === 'string') {
      try { msg = JSON.parse(msg); } catch { return; }
    }
    if (!msg || msg.type !== 'routex-session' || typeof msg.token !== 'string' || !msg.token) return;
    if (webViewFallback) { clearTimeout(webViewFallback); webViewFallback = null; }
    sessionStorage.setItem('token', msg.token);
    refreshSent = false;
    if (msg.token === token) return;
    token = msg.token;
    errorMsg = '';
    clearTimeout(pollTimer);
    poll();
  });
  // Keep the window frame in the dark theme.
  try { wv.postMessage(JSON.stringify({ type: 'routex-theme', theme: 'dark' })); } catch { /* browser */ }
  return true;
}

function h(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key === 'class') node.className = value;
    else if (key === 'text') node.textContent = value;
    else if (key.startsWith('on')) node.addEventListener(key.slice(2), value);
    else node.setAttribute(key, value === true ? '' : value);
  }
  for (const child of children.flat()) {
    if (child !== null && child !== undefined && child !== false) {
      node.append(child instanceof Node ? child : document.createTextNode(String(child)));
    }
  }
  return node;
}

async function api(path, body, timeoutMs = 25000) {
  if (!token) throw new Error('Open RouteX from its shortcut.');
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  let response;
  try {
    response = await fetch(path, {
      credentials: 'omit',
      method: body ? 'POST' : 'GET',
      headers: { 'X-Token': token, ...(body ? { 'Content-Type': 'application/json' } : {}) },
      body: body ? JSON.stringify(body) : undefined,
      signal: controller.signal,
    });
  } catch (error) {
    if (error && error.name === 'AbortError') throw new Error('RouteX didn’t answer in time. Try again.');
    throw new Error('RouteX isn’t responding.');
  } finally {
    clearTimeout(timer);
  }
  const data = await response.json().catch(() => ({}));
  if (response.status === 401) {
    // The service restarted: ask the window for a fresh key once.
    if (window.chrome?.webview && !refreshSent) {
      refreshSent = true;
      window.chrome.webview.postMessage(JSON.stringify({ type: 'routex-refresh-token' }));
    }
    throw new Error('Open RouteX from its shortcut.');
  }
  if (!response.ok) throw new Error(data.error || 'Something went wrong. Try again.');
  return data;
}

function fmtRate(bytesPerSecond) {
  const n = Number(bytesPerSecond) || 0;
  if (n < 1024) return '0 KB/s';
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB/s`;
  return `${(n / 1024 / 1024).toFixed(1)} MB/s`;
}

function rates(rate) {
  if (!rate) return '0 KB/s';
  return `${fmtRate(rate.down)} ↓  ${fmtRate(rate.up)} ↑`;
}

function fmtPing(ms) {
  if (ms === null || ms === undefined) return '—';
  return `${Math.round(Number(ms))} ms`;
}

function lineById(id) {
  return state?.lines?.find((l) => l.id === id) ?? null;
}

function mainLine() {
  return state?.lines?.find((l) => l.main) ?? state?.lines?.[0] ?? null;
}

function appKey(app) {
  return app.key ?? app.path ?? '';
}

function pinTarget(app) {
  return app.identity ?? app.path;
}

async function run(task) {
  if (busy) return false;
  busy = true;
  errorMsg = '';
  renderStatus();
  try {
    const result = await task();
    if (result && result.lines) state = result;
    return true;
  } catch (error) {
    errorMsg = error.message || String(error);
    return false;
  } finally {
    busy = false;
    render();
    pollVerify(true);
  }
}

async function toggleRouting() {
  const on = !(state?.routing?.wanted ?? state?.routing?.status === 'on');
  await run(async () => {
    state = await api('/api/routing', { on });
    lastAppsSignature = '';
    linesSignature = '';
  });
}

async function restartRouting() {
  await run(async () => {
    state = await api('/api/routing/restart', {});
    lastAppsSignature = '';
    linesSignature = '';
  });
}

async function toggleCombine() {
  const on = !(state?.combine?.on === true);
  await run(async () => {
    state = await api('/api/combine', { on });
    // Spread running apps over every line again when combining is turned on.
    if (state.routing?.wanted) state = await api('/api/routing/restart', {});
    lastAppsSignature = '';
    linesSignature = '';
  });
}

async function chooseLine(app, value) {
  if (pendingKey) return;
  pendingKey = appKey(app);
  // An empty choice means Combine: both lines. Otherwise the app uses only
  // the line picked.
  const line = value || null;
  const wasOn = state?.routing?.status === 'on' || state?.routing?.wanted === true;
  busy = true;
  errorMsg = '';
  renderStatus();
  try {
    if (line === null && state?.combine?.on !== true) {
      state = await api('/api/combine', { on: true });
    }
    state = await api('/api/app-line', { path: pinTarget(app), line });
    // A line choice restarts routing so the new line bindings take effect.
    if (wasOn || state.routing?.wanted) {
      state = await api('/api/routing/restart', {});
    } else {
      state = await api('/api/routing', { on: true });
    }
    lastAppsSignature = '';
    linesSignature = '';
  } catch (error) {
    errorMsg = error.message || String(error);
  } finally {
    busy = false;
    pendingKey = null;
    render();
    pollVerify(true);
  }
}

async function addLine(alias) {
  await run(async () => {
    state = await api('/api/lines/add', { alias });
    lastAppsSignature = '';
    linesSignature = '';
  });
}

async function removeLine(id) {
  await run(async () => {
    state = await api('/api/lines/remove', { id });
    lastAppsSignature = '';
    linesSignature = '';
  });
}

async function makeMain(id) {
  const ids = (state?.lines ?? []).map((l) => l.id);
  const next = [id, ...ids.filter((x) => x !== id)];
  await run(async () => {
    state = await api('/api/lines/order', { ids: next });
    if (state.routing?.wanted) state = await api('/api/routing/restart', {});
    lastAppsSignature = '';
    linesSignature = '';
  });
}

async function changeSetting(key, value) {
  await run(async () => {
    state = await api('/api/settings', { [key]: value });
  });
}

function showNote(text) {
  if (!els.settingsNote) return;
  els.settingsNote.textContent = text || '';
  els.settingsNote.hidden = !text;
  clearTimeout(noticeTimer);
  if (text) noticeTimer = setTimeout(() => { els.settingsNote.hidden = true; }, 5000);
}

function renderStatus() {
  const routing = state?.routing ?? {};
  const on = routing.status === 'on';
  const wanted = routing.wanted === true;
  let text = 'Routing is off';
  if (routing.status === 'on') text = 'Routing is on';
  else if (routing.status === 'starting' || (wanted && routing.status !== 'on')) text = 'Routing is starting…';
  else if (routing.status === 'stopping') text = 'Routing is stopping…';
  else if (routing.status === 'error') text = 'Routing error';
  els.status.textContent = text;
  els.status.dataset.state = routing.status === 'error' ? 'error' : on ? 'on' : 'off';

  els.toggle.hidden = !state;
  els.toggle.disabled = busy;
  els.toggle.textContent = wanted || on ? 'Turn off' : 'Turn on';
  els.toggle.dataset.on = String(wanted || on);

  els.restart.hidden = !state;
  els.restart.disabled = busy;

  const c = state?.combine ?? {};
  const lineCount = state?.lines?.length ?? 0;
  els.combine.hidden = !state || lineCount < 2;
  els.combine.disabled = busy || lineCount < 2;
  els.combine.textContent = c.on ? 'Combine\nOn' : 'Combine\nOff';
  els.combine.dataset.on = String(c.on === true);
  els.combine.title = lineCount < 2
    ? 'Add a second line first, for example Phone.'
    : 'New connections use both lines. One connection still uses one line.';

  let notice = '';
  if (errorMsg) notice = errorMsg;
  else if (!state) notice = 'Connecting to RouteX…';
  else if (routing.error) notice = routing.error;
  else if (routing.status === 'error' && wanted) notice = 'Routing could not start. RouteX retries by itself.';
  els.notice.hidden = !notice;
  els.notice.textContent = notice;
}

function renderLines() {
  const lines = state?.lines ?? [];
  const candidates = state?.candidates ?? [];
  const signature = JSON.stringify({
    ids: lines.map((l) => l.id),
    main: lines.find((l) => l.main)?.id ?? '',
    candidates: candidates.map((c) => c.alias),
  });
  if (signature !== linesSignature) {
    linesSignature = signature;
    lineCards.clear();
    for (const old of [...els.lines.querySelectorAll('.card')]) old.remove();
    const built = [];
    for (const line of lines) {
      const name = h('strong', { text: '' });
      const tag = h('span', { class: 'tag' });
      const adapter = h('span', { text: '' });
      const address = h('span', { text: '' });
      const ping = h('span', { text: '' });
      const stateText = h('span', { text: '' });
      const speed = h('span', { class: 'speed', text: '' });
      const foot = h('div', { class: 'card-foot' }, speed);
      const mainBtn = h('button', {
        class: 'btn btn-small', type: 'button', text: 'Make main',
        onclick: () => makeMain(line.id),
      });
      const removeBtn = h('button', {
        class: 'btn btn-small', type: 'button', text: 'Remove',
        onclick: () => removeLine(line.id),
      });
      foot.append(mainBtn, removeBtn);
      const card = h(
        'div',
        { class: 'card' },
        h('div', { class: 'card-top' }, name, tag),
        h('div', { class: 'card-meta' },
          h('span', { text: 'Adapter' }), adapter,
          h('span', { text: 'Address' }), address,
          h('span', { text: 'Ping' }), ping,
          h('span', { text: 'State' }), stateText),
        foot,
      );
      lineCards.set(line.id, { card, name, tag, adapter, address, ping, stateText, speed, mainBtn, removeBtn });
      built.push(card);
    }
    // The Combine button sits between the lines, in the middle of the row.
    if (built.length > 0) {
      els.lines.append(built[0]);
      els.lines.append(els.combine);
      for (const card of built.slice(1)) els.lines.append(card);
    }
    els.candidates.replaceChildren(
      ...candidates.map((c) =>
        h('button', {
          class: 'btn btn-small', type: 'button', disabled: busy,
          text: `+ Add ${c.label || c.alias}`,
          onclick: () => addLine(c.alias),
        }),
      ),
    );
  }
  for (const line of lines) {
    const card = lineCards.get(line.id);
    if (!card) continue;
    const up = line.connected === true;
    const info = (verify?.adapters ?? []).find((a) => a.alias === line.alias);
    card.card.dataset.up = String(up);
    card.name.textContent = line.label || line.alias;
    card.tag.textContent = line.main ? 'Main' : (line.kind || 'line');
    card.tag.dataset.kind = line.main ? 'main' : (line.kind || 'line');
    card.tag.dataset.up = String(up);
    card.adapter.textContent = line.alias || '—';
    card.address.textContent = info?.ipv4s?.length ? info.ipv4s.join(', ') : '—';
    card.ping.textContent = up ? fmtPing(line.ping) : (line.problem || 'Down');
    card.stateText.textContent = up ? 'Connected' : (line.problem || 'Not connected');
    card.speed.textContent = rates(line.rate);
    card.mainBtn.hidden = Boolean(line.main);
    card.mainBtn.disabled = busy;
    card.removeBtn.hidden = lines.length <= 1;
    card.removeBtn.disabled = busy;
  }
  const buttons = els.candidates.querySelectorAll('button');
  for (const button of buttons) button.disabled = busy;
}

function appSignature() {
  if (!state) return '';
  return JSON.stringify({
    lines: state.lines?.map((l) => [l.id, l.label, l.main]),
    combine: state.combine?.on === true,
    busy,
    pendingKey,
    routing: state.routing?.status === 'on',
    apps: state.apps?.map((a) => [a.key, a.name, a.line, a.connections, a.rate, a.lineDown]),
  });
}

function renderApps() {
  const apps = state?.apps ?? [];
  els.appsCount.hidden = apps.length === 0;
  els.appsCount.textContent = apps.length ? String(apps.length) : '';
  els.appsEmpty.hidden = apps.length > 0;
  els.appsEmpty.textContent = state?.routing?.status === 'on'
    ? 'No apps are using the internet right now.'
    : 'Turn routing on to see apps. Apps you set stay listed here.';
  const options = state?.lines ?? [];
  const main = mainLine();
  const combining = state?.combine?.on === true;
  els.apps.replaceChildren(
    ...apps.map((app) => {
      const conns = Object.values(app.connections ?? {}).reduce((a, b) => a + (Number(b) || 0), 0);
      const pinned = app.line && lineById(app.line) ? app.line : null;
      const selected = pinned ?? (combining ? '' : (main?.id ?? ''));
      const select = h('select', {
        'aria-label': `Connection for ${app.name}`,
        disabled: busy || pendingKey === appKey(app),
        onchange: (event) => {
          const value = event.target.value;
          event.target.blur();
          chooseLine(app, value);
        },
      });
      select.append(h('option', { value: '', text: 'Combine (both lines)' }));
      for (const l of options) select.append(h('option', { value: l.id, text: l.label }));
      select.value = selected;
      return h(
        'li',
        { class: 'app-row' },
        h(
          'div',
          { class: 'app-name' },
          h('strong', { text: app.name || 'Unknown app' }),
          h('span', { text: app.path || '' }),
        ),
        h('div', { class: 'app-stats' }, `${conns} conn · ${rates(app.rate)}`),
        h('div', { class: 'app-line' }, select),
      );
    }),
  );
}

function renderVerify() {
  const routingOn = state?.routing?.status === 'on';
  els.verifyEmpty.hidden = routingOn;
  els.verifyEmpty.textContent = routingOn ? '' : 'Turn routing on to check open connections.';
  if (!routingOn || !verify) {
    els.verify.replaceChildren();
    return;
  }
  const apps = verify.apps ?? [];
  if (apps.length === 0) {
    els.verify.replaceChildren(h('div', { class: 'empty', text: 'No routed connections are open right now. Start a game or a browser to see proof here.' }));
    return;
  }
  els.verify.replaceChildren(
    ...apps.map((app) => {
      let badgeText = 'No traffic';
      let badgeLook = 'none';
      if (app.mismatched > 0) { badgeText = `${app.mismatched} on wrong interface`; badgeLook = 'false'; }
      else if (app.matched > 0) { badgeText = `${app.matched} confirmed on ${app.assigned}`; badgeLook = 'true'; }
      else if (app.unknown > 0) { badgeText = 'No source data'; badgeLook = 'none'; }
      const head = h(
        'div',
        { class: 'v-head' },
        h('strong', { text: app.name || 'Unknown app' }),
        h('span', { class: 'v-assign', text: `Assigned: ${app.assigned || 'default'}` }),
        h('span', { class: 'badge', 'data-ok': badgeLook, text: badgeText }),
      );
      const children = [head];
      if (app.bypass > 0) {
        const lines = Object.entries(app.bypassLines ?? {}).map(([name, n]) => `${n} on ${name || 'Windows default'}`).join(', ');
        children.push(h('div', { class: 'v-assign', text: `Bypass: ${app.bypass} connection(s) outside routing (${lines}).` }));
      }
      const rows = (app.connections ?? []).slice(0, 10).map((c) =>
        h(
          'li',
          { 'data-match': c.unknown ? 'unknown' : String(c.match === true) },
          h('span', { class: 'proto', text: c.protocol || 'flow' }),
          h('span', { text: c.source || '?' }),
          h('span', { class: 'arrow', text: '→' }),
          h('span', { text: c.destination || '?' }),
          h('span', { class: 'iface', text: c.adapter ? `via ${c.adapter}` : 'unknown adapter' }),
          h('span', { text: c.unknown ? 'no source' : (c.match ? '✓ matches' : '✗ wrong') }),
        ),
      );
      if ((app.connections ?? []).length > 10) {
        rows.push(h('li', { class: 'more', text: `+${app.connections.length - 10} more connections` }));
      }
      if (rows.length) children.push(h('ul', { class: 'v-conns' }, ...rows));
      return h('div', { class: 'v-app' }, ...children);
    }),
  );
}

function renderSettings() {
  const settings = state?.settings ?? {};
  if (typeof settings.autostart === 'boolean') {
    els.setAutostart.disabled = busy;
    els.setAutostart.checked = settings.autostart;
    els.setAutostart.title = '';
  } else if (state) {
    els.setAutostart.disabled = true;
    els.setAutostart.checked = false;
    els.setAutostart.title = 'This works when RouteX is installed with its installer.';
  } else {
    els.setAutostart.disabled = true;
  }
  if (state) {
    els.setStartRouting.disabled = busy;
    els.setStartRouting.checked = settings.startRouting !== false;
  } else {
    els.setStartRouting.disabled = true;
  }
  if (state?.version) els.version.textContent = `Version ${state.version}`;
}

function render() {
  renderStatus();
  if (!state) return;
  renderLines();
  renderSettings();
  const focused = document.activeElement;
  const appSelectFocused = Boolean(focused && focused.tagName === 'SELECT' && els.apps.contains(focused));
  if (!appSelectFocused) {
    const next = appSignature();
    if (next !== lastAppsSignature) {
      lastAppsSignature = next;
      renderApps();
    }
  }
  renderVerify();
}

async function pollVerify(force = false) {
  if (!token || !state || state.routing?.status !== 'on') return;
  const now = Date.now();
  if (!force && now - verifyAt < 1800) return;
  verifyAt = now;
  try {
    verify = await api('/api/verify');
    renderLines();
    if (activeTab === 'settings') renderVerify();
  } catch {
    verify = null;
  }
}

async function poll() {
  clearTimeout(pollTimer);
  if (!token) {
    els.status.textContent = 'Open RouteX from its shortcut.';
    return;
  }
  try {
    const next = await api('/api/state');
    state = next;
    if (errorMsg === 'RouteX isn’t responding.') errorMsg = '';
    render();
    await pollVerify();
  } catch (error) {
    if (error.message === 'Open RouteX from its shortcut.') {
      els.status.textContent = error.message;
    } else {
      errorMsg = error.message;
      renderStatus();
    }
  } finally {
    if (token) pollTimer = setTimeout(poll, 1000);
  }
}

function selectTab(name, remember = true) {
  if (!document.getElementById(`tab-${name}`)) name = 'connections';
  activeTab = name;
  for (const button of document.querySelectorAll('.tab[data-tab]')) {
    const on = button.dataset.tab === name;
    button.setAttribute('aria-selected', String(on));
    button.tabIndex = on ? 0 : -1;
  }
  for (const panel of document.querySelectorAll('.tab-panel')) {
    panel.hidden = panel.id !== `tab-${name}`;
  }
  if (remember) {
    try { localStorage.setItem('routextab', name); } catch { /* private */ }
  }
  if (name === 'connections') { render(); pollVerify(true); }
  if (name === 'settings') { renderSettings(); renderVerify(); pollVerify(true); }
}

function initTabs() {
  let saved = 'connections';
  try { saved = localStorage.getItem('routextab') || 'connections'; } catch { /* private */ }
  selectTab(saved, false);
  for (const button of document.querySelectorAll('.tab[data-tab]')) {
    button.addEventListener('click', () => selectTab(button.dataset.tab));
    button.addEventListener('keydown', (event) => {
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
      const all = [...document.querySelectorAll('.tab[data-tab]')];
      const step = event.key === 'ArrowRight' ? 1 : -1;
      const next = all[(all.indexOf(button) + step + all.length) % all.length];
      next.focus();
      selectTab(next.dataset.tab);
    });
  }
}

// ------------------------------------------------------------ the window's own title bar

// Inside RouteX's own window the top bar is the title bar, with the window
// buttons at its end. Windows learns where the maximize button is from here,
// to offer its snap layouts there; the mouse over that button belongs to the
// window, which says when it hovers or presses it (frame_windows.go). In a
// browser, and when the window keeps Windows' own caption, none of this shows.
function startWindowFrame() {
  const wv = window.chrome && window.chrome.webview;
  const buttons = els.windowButtons;
  const maximize = els.windowMaximize;
  if (!wv || !buttons || !maximize) return;
  const send = (message) => wv.postMessage(JSON.stringify(message));
  document.body.dataset.frame = 'custom';
  buttons.hidden = false;
  buttons.addEventListener('click', (event) => {
    const button = event.target.closest('[data-window]');
    if (button) send({ type: 'routex-window', action: button.dataset.window });
  });
  // Like Windows' own, they leave the keyboard where it was.
  buttons.addEventListener('mousedown', (event) => event.preventDefault());
  // Minimizing takes the window from under the pointer without the page
  // hearing that it left, so the button would still be lit when it comes back.
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) return;
    buttons.dataset.left = '';
    window.addEventListener('pointermove', () => delete buttons.dataset.left, { once: true });
  });

  let reported = '';
  // Physical pixels from the window's top left, each edge rounded by the window.
  const reportMaximize = () => {
    const scale = devicePixelRatio;
    const box = maximize.getBoundingClientRect();
    const rect = buttons.hidden || box.width === 0
      ? { x: 0, y: 0, width: 0, height: 0 }
      : { x: box.left * scale, y: box.top * scale, width: box.width * scale, height: box.height * scale };
    const key = JSON.stringify(rect);
    if (key === reported) return;
    reported = key;
    send({ type: 'routex-window', action: 'max-button', rect });
  };
  new ResizeObserver(reportMaximize).observe(maximize);
  window.addEventListener('resize', reportMaximize);
  // Moving to a screen with another scale changes the pixels without a resize.
  const watchScale = () => {
    matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener('change', () => {
      reportMaximize();
      watchScale();
    }, { once: true });
  };
  watchScale();

  wv.addEventListener('message', (event) => {
    let message = event.data;
    if (typeof message === 'string') {
      try { message = JSON.parse(message); } catch { return; }
    }
    if (!message || message.type !== 'routex-window') return;
    const native = message.frame === 'native';
    document.body.dataset.frame = native ? 'native' : 'custom';
    buttons.hidden = native;
    document.body.toggleAttribute('data-maximized', Boolean(message.maximized));
    maximize.setAttribute('aria-label', message.maximized ? 'Restore' : 'Maximize');
    maximize.classList.toggle('is-hover', Boolean(message.maxHover));
    maximize.classList.toggle('is-pressed', Boolean(message.maxPressed));
    reportMaximize();
  });
  send({ type: 'routex-window', action: 'ready' });
  reportMaximize();
}

els.combine.addEventListener('click', toggleCombine);
els.toggle.addEventListener('click', toggleRouting);
els.restart.addEventListener('click', restartRouting);
els.setAutostart.addEventListener('change', async (event) => {
  const want = event.target.checked;
  await changeSetting('autostart', want);
  if (state?.settings?.autostart !== want) {
    showNote(want ? 'Windows did not accept the change. Try again.' : 'Windows did not accept the change. Try again.');
  } else {
    showNote(want ? 'RouteX will open by itself when you sign in to Windows.' : 'RouteX will not open by itself at sign in.');
  }
});
els.setStartRouting.addEventListener('change', async (event) => {
  const want = event.target.checked;
  await changeSetting('startRouting', want);
  if (state?.settings?.startRouting !== want) {
    showNote('RouteX did not save the change. Try again.');
  } else {
    showNote(want ? 'Routing will start when RouteX opens.' : 'Routing will stay off when RouteX opens.');
  }
});

// Get fresh apps and state as soon as the window comes back.
document.addEventListener('visibilitychange', () => {
  if (document.hidden || !token) return;
  pollVerify(true);
  poll();
});
window.addEventListener('focus', () => {
  if (!token) return;
  poll();
});
window.addEventListener('hashchange', () => {
  const next = readToken();
  if (!next || next === token) return;
  token = next;
  errorMsg = '';
  poll();
});

initTabs();
startWindowFrame();

const inWebView = initWebViewSession();
if (inWebView) {
  // Ask the window for the session key. It answers with routex-session.
  try { window.chrome.webview.postMessage(JSON.stringify({ type: 'routex-ready' })); } catch { /* not available */ }
  if (!token) {
    webViewFallback = setTimeout(() => {
      if (!token) els.status.textContent = 'Open RouteX from its shortcut.';
    }, 3000);
  }
} else if (!token) {
  // A browser opens with a one-time token in the address.
  webViewFallback = setTimeout(() => {
    els.status.textContent = 'Open RouteX from its shortcut.';
  }, 1500);
}
if (token) poll();
else renderStatus();
