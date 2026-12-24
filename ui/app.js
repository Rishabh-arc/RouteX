'use strict';

// RouteX window: one place to see live network status, manage lines and
// routing, choose app behavior, review traffic history, run connection tests,
// and change settings. It talks to the local Control service with a session
// token and keeps the view live.

const SVG_NS = 'http://www.w3.org/2000/svg';
const KB = 1024;
const MB = 1024 * KB;
const GB = 1024 * MB;
const SPEED_SAMPLES = 60;
const THEME_CACHE_KEY = 'routex.themeCache';
const MINIMIZE_KEY = 'routex.minimizeAfterStart';
const TAB_KEY = 'routexTab';

let token = readToken();
let webViewFallback = null;
let state = null;
let verify = null;
let verifyAt = 0;
let busy = false;
let errorMsg = '';
let pollTimer = null;
let activeTab = 'overview';
let minimizePending = false;
let routingSeen = false;
let minimizeAfterStart = readMinimizeSetting();

const speedSamples = [];

// History and its aggregated totals.
let history = { days: {} };
let historyAvailable = false;
let historyLoaded = false;
let historyAt = 0;
let usage = emptyUsage();
let historySignature = '';

// Installed app picker.
let installedApps = [];
let installedAt = 0;
let selectedInstalled = null;

// Theme: 'system', 'light', or 'dark' as saved in settings.
const systemTheme = window.matchMedia('(prefers-color-scheme: dark)');
let settingTheme = readThemeCache();
let appliedTheme = '';
let probeDirty = false;
let lastCheckResult = null;

// UI state.
let selectedAppKey = null;
let lineDialogId = null;
let confirmAction = null;
let toastTimer = null;
let settingsNoteTimer = null;
let updateNoteTimer = null;
let probeNoteTimer = null;
let appsSearch = '';
let appsFilter = 'all';
let appDialogLinesSig = '';
let appDialogPlaceLinesSig = '';
let lineDialogError = null;

const els = {
  routingBox: document.getElementById('routing-box'),
  routingState: document.getElementById('routing-state'),
  routingDetail: document.getElementById('routing-detail'),
  toggle: document.getElementById('toggle'),
  restart: document.getElementById('restart'),
  combine: document.getElementById('combine'),
  combineMode: document.getElementById('combine-mode'),
  combineState: document.getElementById('combine-state'),
  combineHint: document.getElementById('combine-hint'),
  shareEditor: document.getElementById('share-editor'),
  notice: document.getElementById('notice'),
  loading: document.getElementById('loading'),
  candidates: document.getElementById('candidates'),
  lines: document.getElementById('lines'),
  setupCard: document.getElementById('setup-card'),
  setupActions: document.getElementById('setup-actions'),
  speedChart: document.getElementById('speed-chart'),
  liveDown: document.getElementById('live-down'),
  liveUp: document.getElementById('live-up'),
  overviewMark: document.getElementById('overview-mark'),
  statusTitle: document.getElementById('status-title'),
  statusText: document.getElementById('status-text'),
  statusBadge: document.getElementById('status-badge'),
  overviewStats: document.getElementById('overview-stats'),
  overviewLines: document.getElementById('overview-lines'),
  events: document.getElementById('events'),
  overviewApps: document.getElementById('overview-apps'),
  apps: document.getElementById('apps'),
  appsEmpty: document.getElementById('apps-empty'),
  appsCount: document.getElementById('apps-count'),
  appsSearch: document.getElementById('apps-search'),
  appsFilters: document.getElementById('apps-filters'),
  addApp: document.getElementById('add-app'),
  verify: document.getElementById('verify'),
  verifyEmpty: document.getElementById('verify-empty'),
  verifyBadge: document.getElementById('verify-badge'),
  verifyRefresh: document.getElementById('verify-refresh'),
  adapterDetails: document.getElementById('adapter-details'),
  diagEvents: document.getElementById('diag-events'),
  diagState: document.getElementById('diag-state'),
  setAutostart: document.getElementById('set-autostart'),
  autostartHint: document.getElementById('autostart-hint'),
  setStartRouting: document.getElementById('set-start-routing'),
  setMinimize: document.getElementById('set-minimize'),
  setUpdates: document.getElementById('set-updates'),
  settingsNote: document.getElementById('settings-note'),
  updateNote: document.getElementById('update-note'),
  updateOffer: document.getElementById('update-offer'),
  updateStatus: document.getElementById('update-status'),
  updateCheck: document.getElementById('update-check'),
  probeTargets: document.getElementById('probe-targets'),
  probeSave: document.getElementById('probe-save'),
  probeNote: document.getElementById('probe-note'),
  themeOptions: document.getElementById('theme-options'),
  version: document.getElementById('version'),
  quit: document.getElementById('quit'),
  windowButtons: document.getElementById('window-buttons'),
  windowMaximize: document.getElementById('window-maximize'),
  historyEmpty: document.getElementById('history-empty'),
  historyBody: document.getElementById('history-body'),
  historyRefresh: document.getElementById('history-refresh'),
  sumToday: document.getElementById('sum-today'),
  sumTodaySplit: document.getElementById('sum-today-split'),
  sumMonth: document.getElementById('sum-month'),
  sumMonthSplit: document.getElementById('sum-month-split'),
  sumLines: document.getElementById('sum-lines'),
  historyDays: document.getElementById('history-days'),
  historyApps: document.getElementById('history-apps'),
  addAppDialog: document.getElementById('add-app-dialog'),
  addAppClose: document.getElementById('add-app-close'),
  addAppCancel: document.getElementById('add-app-cancel'),
  addAppSubmit: document.getElementById('add-app-submit'),
  addAppSearch: document.getElementById('add-app-search'),
  addAppPath: document.getElementById('add-app-path'),
  addAppLine: document.getElementById('add-app-line'),
  addAppList: document.getElementById('add-app-list'),
  addAppError: document.getElementById('add-app-error'),
  addAppBlock: document.getElementById('add-app-block'),
  appDialog: document.getElementById('app-dialog'),
  appDialogClose: document.getElementById('app-dialog-close'),
  appDialogTitle: document.getElementById('app-dialog-title'),
  appDialogPath: document.getElementById('app-dialog-path'),
  appDialogAvatar: document.getElementById('app-dialog-avatar'),
  appDialogBadges: document.getElementById('app-dialog-badges'),
  appDialogSummary: document.getElementById('app-dialog-summary'),
  appDialogUsage: document.getElementById('app-dialog-usage'),
  appLineSelect: document.getElementById('app-line-select'),
  appLineHint: document.getElementById('app-line-hint'),
  appBlockBtn: document.getElementById('app-block-btn'),
  appBlockHint: document.getElementById('app-block-hint'),
  appLimitDown: document.getElementById('app-limit-down'),
  appLimitUp: document.getElementById('app-limit-up'),
  appLimitSave: document.getElementById('app-limit-save'),
  appLimitRemove: document.getElementById('app-limit-remove'),
  appLimitToggleRow: document.getElementById('app-limit-toggle-row'),
  appLimitToggle: document.getElementById('app-limit-toggle'),
  appLimitError: document.getElementById('app-limit-error'),
  appPlaces: document.getElementById('app-places'),
  placeSite: document.getElementById('place-site'),
  placePort: document.getElementById('place-port'),
  placeLine: document.getElementById('place-line'),
  placeAdd: document.getElementById('place-add'),
  placeError: document.getElementById('place-error'),
  appReconnect: document.getElementById('app-reconnect'),
  appReconnectHint: document.getElementById('app-reconnect-hint'),
  appDialogError: document.getElementById('app-dialog-error'),
  lineDialog: document.getElementById('line-dialog'),
  confirmDialog: document.getElementById('confirm-dialog'),
  confirmTitle: document.getElementById('confirm-title'),
  confirmText: document.getElementById('confirm-text'),
  confirmClose: document.getElementById('confirm-close'),
  confirmCancel: document.getElementById('confirm-cancel'),
  confirmOk: document.getElementById('confirm-ok'),
  toast: document.getElementById('toast'),
};

const lineRows = new Map();
let linesSignature = '';
const overviewLineRows = new Map();
let overviewLinesSignature = '';
const appRows = new Map();
let appsSignature = '';
let appsCountText = '';
let overviewAppsSig = '';
const overviewAppsMap = new Map();
let eventsSig = '';
let diagEventsSig = '';
let combineShareRows = new Map();
let combineSharesSig = '';
let updateOfferSig = '';
let themeButtonsReady = false;

// ------------------------------------------------------------ small helpers

function readMinimizeSetting() {
  try { return localStorage.getItem(MINIMIZE_KEY) === '1'; } catch { return false; }
}

function readThemeCache() {
  try {
    const saved = localStorage.getItem(THEME_CACHE_KEY);
    if (saved === 'light' || saved === 'dark' || saved === 'system') return saved;
  } catch { /* private */ }
  return 'system';
}

function cacheThemeSetting(value) {
  try { localStorage.setItem(THEME_CACHE_KEY, value); } catch { /* private */ }
}

function readToken() {
  const fromAddress = new URLSearchParams(location.hash.slice(1)).get('token');
  if (fromAddress) {
    sessionStorage.setItem('token', fromAddress);
    window.history.replaceState(null, '', location.pathname + location.search);
    return fromAddress;
  }
  return sessionStorage.getItem('token');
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

function s(tag, attrs = {}, ...children) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [key, value] of Object.entries(attrs)) {
    if (value === undefined || value === null || value === false) continue;
    if (key === 'text') node.textContent = value;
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
    if (window.chrome?.webview) {
      window.chrome.webview.postMessage(JSON.stringify({ type: 'routex-refresh-token' }));
    }
    throw new Error('Open RouteX from its shortcut.');
  }
  if (!response.ok) {
    const error = new Error(data.error || 'Something went wrong. Try again.');
    error.status = response.status;
    error.field = data.field || null;
    throw error;
  }
  return data;
}

function fmtRate(bytesPerSecond) {
  const n = Number(bytesPerSecond) || 0;
  if (n < 1024) return '0 KB/s';
  if (n < MB) return `${Math.round(n / KB)} KB/s`;
  return `${(n / MB).toFixed(1)} MB/s`;
}

function fmtMbps(bytesPerSecond) {
  const mbps = (Number(bytesPerSecond) || 0) * 8 / 1e6;
  if (mbps >= 100) return `${Math.round(mbps)} Mbps`;
  return `${mbps.toFixed(1)} Mbps`;
}

function fmtBytes(bytes) {
  const n = Number(bytes) || 0;
  if (n < KB) return `${Math.max(0, Math.round(n))} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let value = n / KB;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) { value /= 1024; index++; }
  return `${value >= 100 ? Math.round(value) : value.toFixed(1)} ${units[index]}`;
}

function fmtPing(ms) {
  if (ms === null || ms === undefined) return '—';
  return `${Math.round(Number(ms))} ms`;
}

function fmtLimitRate(bytesPerSecond) {
  const n = Number(bytesPerSecond) || 0;
  if (n <= 0) return '';
  const megabytes = Math.round((n * 100) / MB) / 100;
  if (n >= 1000 * KB && Math.round(megabytes * MB) === n) return `${megabytes} MB/s`;
  return `${Math.round((n * 10) / KB) / 10} KB/s`;
}

function limitLabel(limit) {
  if (!limit || !limit.on) return '';
  const parts = [];
  if (limit.down > 0) parts.push(`${fmtLimitRate(limit.down)} down`);
  if (limit.up > 0) parts.push(`${fmtLimitRate(limit.up)} up`);
  return parts.length ? `Limited to ${parts.join(' · ')}` : 'Limited';
}

function fmtInputNumber(value) {
  const rounded = Math.round(value * 100) / 100;
  return String(rounded);
}

function fmtWhen(at) {
  if (at === null || at === undefined || at === '') return '';
  const ms = typeof at === 'number' ? at : Date.parse(at);
  if (!Number.isFinite(ms)) return '';
  const diff = Math.max(0, Date.now() - ms);
  if (diff < 60000) return 'Just now';
  if (diff < 3600000) return `${Math.floor(diff / 60000)} min ago`;
  if (diff < 86400000) return `${Math.floor(diff / 3600000)} h ago`;
  if (diff < 7 * 86400000) return `${Math.floor(diff / 86400000)} d ago`;
  return new Date(ms).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

function kindLabel(kind) {
  switch (kind) {
    case 'wifi': return 'Wi-Fi';
    case 'phone': return 'Phone tethering';
    case 'wired': return 'Ethernet';
    case 'vpn': return 'VPN';
    case 'proxy': return 'Proxy';
    default: return kind ? String(kind) : 'Connection';
  }
}

function upperFirst(value) {
  const text = String(value || '');
  return text ? text.charAt(0).toUpperCase() + text.slice(1) : '';
}

function initialOf(name) {
  const text = String(name || '?').trim();
  return text ? text.charAt(0).toUpperCase() : '?';
}

function localDateKey(date = new Date()) {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, '0');
  const d = String(date.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

function dateFromKey(key) {
  const [y, m, d] = key.split('-').map(Number);
  return new Date(y, (m || 1) - 1, d || 1);
}

function formatDay(key) {
  const now = new Date();
  const today = localDateKey(now);
  const yesterdayDate = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (key === today) return 'Today';
  if (key === localDateKey(yesterdayDate)) return 'Yesterday';
  return dateFromKey(key).toLocaleDateString(undefined, { weekday: 'short', month: 'short', day: 'numeric' });
}

function lineById(id) {
  return state?.lines?.find((l) => l.id === id) ?? null;
}

function lineName(id) {
  const line = lineById(id);
  return line ? (line.label || line.alias || id) : id;
}

function lineColor(id) {
  const lines = state?.lines ?? [];
  const index = lines.findIndex((l) => l.id === id);
  return String((index < 0 ? 0 : index) % 6);
}

function lineDisplayName(line, index = 0) {
  return line.label || line.alias || `Line ${index + 1}`;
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

function baseName(value) {
  const text = String(value || '');
  const part = text.split(/[\\/]/).filter(Boolean).pop() || text;
  return part.replace(/\.exe$/i, '');
}

function isVirtualLine(line) {
  return Boolean(line && (line.vpn || line.proxy));
}

function lineKindLabel(line) {
  if (line?.vpn) return 'VPN';
  if (line?.proxy) return 'Proxy';
  return kindLabel(line?.kind);
}

// ------------------------------------------------------------ theme

function effectiveTheme() {
  if (settingTheme === 'light' || settingTheme === 'dark') return settingTheme;
  return systemTheme.matches ? 'dark' : 'light';
}

function applyTheme() {
  const next = effectiveTheme();
  if (next === appliedTheme) return;
  appliedTheme = next;
  document.documentElement.dataset.theme = next;
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute('content', next === 'dark' ? '#111315' : '#f7f6f3');
  try {
    window.chrome?.webview?.postMessage(JSON.stringify({ type: 'routex-theme', theme: next }));
  } catch { /* browser */ }
}

function syncThemeFromState() {
  const saved = state?.settings?.theme;
  const next = saved === 'dark' || saved === 'light' ? saved : 'system';
  if (next !== settingTheme) {
    settingTheme = next;
    cacheThemeSetting(next);
  }
  applyTheme();
  renderThemeButtons();
}

function renderThemeButtons() {
  if (!els.themeOptions) return;
  for (const button of els.themeOptions.querySelectorAll('[data-theme-option]')) {
    button.setAttribute('aria-pressed', String(button.dataset.themeOption === settingTheme));
    button.disabled = busy || !state;
  }
  themeButtonsReady = true;
}

systemTheme.addEventListener('change', () => {
  if (settingTheme === 'system') applyTheme();
});

// ------------------------------------------------------------ toast and dialogs

function toast(text) {
  if (!els.toast) return;
  els.toast.textContent = text || '';
  els.toast.hidden = !text;
  clearTimeout(toastTimer);
  if (text) toastTimer = setTimeout(() => { els.toast.hidden = true; }, 3200);
}

function showInline(el, text, tone = 'good', timerRef = null) {
  if (!el) return;
  el.textContent = text || '';
  el.dataset.tone = tone;
  el.hidden = !text;
  if (timerRef?.set) {
    timerRef.clear();
    if (text) timerRef.set(setTimeout(() => { el.hidden = true; }, 5000));
  }
}

function makeTimer() {
  let id = null;
  return {
    set(fn, ms) { id = setTimeout(fn, ms); },
    clear() { if (id) clearTimeout(id); id = null; },
  };
}

const settingsNoteTimerRef = makeTimer();
const updateNoteTimerRef = makeTimer();
const probeNoteTimerRef = makeTimer();

function showSettingsNote(text, tone = 'good') {
  showInline(els.settingsNote, text, tone, settingsNoteTimerRef);
}
function showUpdateNote(text, tone = 'good') {
  showInline(els.updateNote, text, tone, updateNoteTimerRef);
}
function showProbeNote(text, tone = 'good') {
  showInline(els.probeNote, text, tone, probeNoteTimerRef);
}

function openConfirm({ title, text, okLabel = 'Confirm', tone = 'danger', onConfirm }) {
  if (!els.confirmDialog) return;
  els.confirmTitle.textContent = title || 'Confirm';
  els.confirmText.textContent = text || '';
  els.confirmOk.textContent = okLabel;
  els.confirmOk.className = tone === 'danger' ? 'btn btn-danger' : 'btn btn-primary';
  els.confirmOk.disabled = false;
  confirmAction = onConfirm || null;
  els.confirmDialog.showModal();
  els.confirmOk.focus();
}

function closeConfirm() {
  confirmAction = null;
  if (els.confirmDialog?.open) els.confirmDialog.close();
}

async function runConfirm() {
  const fn = confirmAction;
  if (!fn || busy) return;
  els.confirmOk.disabled = true;
  const ok = await fn();
  els.confirmOk.disabled = false;
  if (ok !== false) closeConfirm();
}

// ------------------------------------------------------------ state actions

async function act(task, opts = {}) {
  if (busy) return false;
  busy = true;
  errorMsg = '';
  renderStatus();
  syncDisabled();
  try {
    await task();
    if (opts.success) toast(opts.success);
    return true;
  } catch (error) {
    const message = error?.message || String(error);
    if (opts.errorEl) {
      opts.errorEl.textContent = message;
      opts.errorEl.dataset.tone = 'bad';
      opts.errorEl.hidden = false;
    } else {
      errorMsg = message;
    }
    return false;
  } finally {
    busy = false;
    render();
    pollVerify(true);
  }
}

function noteRoutingState() {
  if (!state) return;
  const routing = state.routing ?? {};
  const status = routing.status;
  if (!routingSeen) {
    routingSeen = true;
    if (routing.wanted && status === 'starting') minimizePending = true;
    return;
  }
  if (!routing.wanted) {
    minimizePending = false;
    return;
  }
  if (status === 'on' && minimizePending) {
    minimizePending = false;
    if (minimizeAfterStart) minimizeWindow();
  }
}

function minimizeWindow() {
  try {
    if (window.chrome?.webview) {
      window.chrome.webview.postMessage(JSON.stringify({ type: 'routex-window', action: 'minimize' }));
    }
  } catch { /* browser */ }
}

async function toggleRouting() {
  const on = !(state?.routing?.wanted ?? state?.routing?.status === 'on');
  if (on) minimizePending = true;
  const ok = await act(async () => {
    state = await api('/api/routing', { on });
    linesSignature = '';
    appsSignature = '';
  }, { success: on ? 'Routing is starting.' : 'Routing is off.' });
  if (!ok) minimizePending = false;
  noteRoutingState();
}

async function restartRouting() {
  await act(async () => {
    state = await api('/api/routing/restart', {});
    linesSignature = '';
    appsSignature = '';
  }, { success: 'Routing restarted.' });
}

async function toggleCombine() {
  const on = !(state?.combine?.on === true);
  await act(async () => {
    state = await api('/api/combine', { on });
  }, { success: on ? 'Combining is on.' : 'Combining is off.' });
}

async function setCombineMode(mode) {
  if (!state?.combine?.on) return;
  await act(async () => {
    state = await api('/api/combine', { mode });
  }, { success: mode === 'manual' ? 'Manual shares enabled.' : 'Auto sharing enabled.' });
}

async function saveShares() {
  const weights = {};
  let any = false;
  for (const [id, row] of combineShareRows) {
    const value = Number(row.number.value);
    if (!Number.isFinite(value) || value < 0 || value > 1000) {
      toast('Enter a share from 0 to 100 for each line.');
      return;
    }
    weights[id] = value;
    any = true;
  }
  if (!any) return;
  await act(async () => {
    state = await api('/api/combine', { weights });
  }, { success: 'Shares saved.' });
}

async function addLine(alias) {
  await act(async () => {
    state = await api('/api/lines/add', { alias });
    linesSignature = '';
    appsSignature = '';
  }, { success: 'Line added. Routing restarted.' });
}

async function makeMain(id) {
  const ids = (state?.lines ?? []).map((l) => l.id);
  const name = lineName(id);
  const next = [id, ...ids.filter((x) => x !== id)];
  await act(async () => {
    state = await api('/api/lines/order', { ids: next });
    linesSignature = '';
    appsSignature = '';
  }, { success: `${name} is now the main line.` });
}

function removeLineFlow(id) {
  const line = lineById(id);
  if (!line) return;
  const name = lineDisplayName(line);
  openConfirm({
    title: 'Remove line?',
    text: `Remove ${name}? Apps on this line go back to the main line, or Shared while combining. Routing restarts for a moment.`,
    okLabel: 'Remove line',
    onConfirm: async () => {
      if (els.lineDialog.open) els.lineDialog.close();
      return act(async () => {
        state = await api('/api/lines/remove', { id });
        linesSignature = '';
        appsSignature = '';
      }, { success: `${name} removed.` });
    },
  });
}

async function assignAppLine(target, line, errorEl = null) {
  const ok = await act(async () => {
    state = await api('/api/app-line', { path: target, line: line ?? null });
    appsSignature = '';
  }, errorEl ? { errorEl } : {});
  if (ok && errorEl) showInline(errorEl, '', 'good');
  return ok;
}

async function chooseLine(app, value, errorEl = null) {
  if (busy) return;
  await assignAppLine(pinTarget(app), value || null, errorEl);
}

async function setAppBlocked(app, on, errorEl = null) {
  const ok = await act(async () => {
    state = await api('/api/app-line', { path: pinTarget(app), block: on });
  }, errorEl ? { errorEl } : { success: on ? 'Internet access cut off.' : 'Internet access allowed.' });
  if (ok && errorEl) showInline(errorEl, '', 'good');
  return ok;
}

async function saveAppLimit(app, errorEl = null) {
  const downText = els.appLimitDown.value.trim();
  const upText = els.appLimitUp.value.trim();
  const parse = (text) => (text === '' ? null : Number(text) * KB);
  const down = parse(downText);
  const up = parse(upText);
  if (down !== null && !(down >= 10 * KB)) {
    showInline(errorEl, 'Use 10 KB/s or more.', 'bad');
    return false;
  }
  if (up !== null && !(up >= 10 * KB)) {
    showInline(errorEl, 'Use 10 KB/s or more.', 'bad');
    return false;
  }
  if (down === null && up === null) {
    return removeAppLimit(app, errorEl);
  }
  const ok = await act(async () => {
    state = await api('/api/app-limit', { path: pinTarget(app), down, up });
  }, errorEl ? { errorEl } : { success: 'Speed limit saved.' });
  if (ok) {
    const fresh = currentApp(appKey(app));
    syncLimitInputs(fresh);
    showInline(errorEl, '', 'good');
  }
  return ok;
}

async function removeAppLimit(app, errorEl = null) {
  const ok = await act(async () => {
    state = await api('/api/app-limit', { path: pinTarget(app), down: null, up: null });
  }, errorEl ? { errorEl } : { success: 'Speed limit removed.' });
  if (ok) {
    const fresh = currentApp(appKey(app));
    syncLimitInputs(fresh);
    showInline(errorEl, '', 'good');
  }
  return ok;
}

async function toggleAppLimit(app, on, errorEl = null) {
  const ok = await act(async () => {
    state = await api('/api/app-limit', { path: pinTarget(app), on });
  }, errorEl ? { errorEl } : {});
  if (ok) showInline(errorEl, '', 'good');
  return ok;
}

async function addPlace(app, errorEl = null) {
  const site = els.placeSite.value.trim();
  const port = els.placePort.value.trim();
  const line = els.placeLine.value;
  if (!line) {
    showInline(errorEl, 'Choose a line for this place.', 'bad');
    return false;
  }
  if (!site && !port) {
    showInline(errorEl, 'Enter a site, address, or port.', 'bad');
    return false;
  }
  const ok = await act(async () => {
    state = await api('/api/app-places', { path: pinTarget(app), site, port, line });
  }, errorEl ? { errorEl } : {});
  if (ok) {
    els.placeSite.value = '';
    els.placePort.value = '';
    showInline(errorEl, '', 'good');
  }
  return ok;
}

async function removePlace(app, place, errorEl = null) {
  const ok = await act(async () => {
    state = await api('/api/app-places', { path: pinTarget(app), site: place.site || '', port: place.port || '', remove: true });
  }, errorEl ? { errorEl } : {});
  if (ok) showInline(errorEl, '', 'good');
  return ok;
}

async function reconnectApp(app, errorEl = null) {
  let result = null;
  const ok = await act(async () => {
    result = await api('/api/reconnect', { key: app.key });
    if (result?.state) state = result.state;
  }, errorEl ? { errorEl } : {});
  if (ok) {
    const closed = Number(result?.closed) || 0;
    const failed = Number(result?.failed) || 0;
    if (errorEl) showInline(errorEl, '', 'good');
    if (failed > 0) toast(`Closed ${closed} connection${closed === 1 ? '' : 's'}, ${failed} failed.`);
    else toast(`Closed ${closed} connection${closed === 1 ? '' : 's'}. The app will reconnect.`);
  }
  return ok;
}

async function changeSetting(key, value, okText, errorEl = els.settingsNote) {
  const ok = await act(async () => {
    state = await api('/api/settings', { [key]: value });
  }, errorEl ? { errorEl } : {});
  if (ok && okText) showSettingsNote(okText, 'good');
  return ok;
}

async function checkUpdatesNow() {
  lastCheckResult = null;
  const ok = await act(async () => {
    const result = await api('/api/update/check', {});
    if (result && result.lines) {
      lastCheckResult = result.check || null;
      state = result;
    }
  }, { errorEl: null });
  if (!ok) {
    showUpdateNote(errorMsg || 'Could not check for updates. Try again later.', 'bad');
    return;
  }
  const check = lastCheckResult;
  if (check?.result === 'available') {
    showUpdateNote(check.version ? `Version ${check.version} is available.` : 'An update is available.', 'good');
  } else if (check?.result === 'latest') {
    showUpdateNote('RouteX is up to date.', 'good');
  } else if (check?.result === 'off') {
    showUpdateNote('Update checks are off.', 'warn');
  } else {
    showUpdateNote('Could not check for updates. Try again later.', 'bad');
  }
}

async function applyUpdate(version) {
  await act(async () => {
    state = await api('/api/update/apply', { version });
  }, { success: 'Update started.' });
}

async function dismissUpdateOffer(version) {
  await act(async () => {
    state = await api('/api/update/dismiss', { version });
  }, { success: 'This version will not be offered again.' });
}

async function dismissUpdateStatus(operation) {
  await act(async () => {
    state = await api('/api/update/status-dismiss', { operation });
  });
}

async function saveProbeTargets() {
  const raw = els.probeTargets.value.trim();
  const list = raw ? raw.split(/[\s,;]+/).filter(Boolean) : [];
  if (list.length === 0) {
    showProbeNote('Enter at least one test site as address:port, like 1.1.1.1:443.', 'bad');
    return;
  }
  if (list.length > 4) {
    showProbeNote('Enter up to four test sites.', 'bad');
    return;
  }
  const ok = await act(async () => {
    state = await api('/api/settings', { probeTargets: list });
  }, { errorEl: els.probeNote });
  if (ok) {
    probeDirty = false;
    if (document.activeElement === els.probeTargets) els.probeTargets.blur();
    renderProbeTargets(true);
    showProbeNote('Test sites saved.', 'good');
  }
}

async function runSetupAction(path, success) {
  await act(async () => {
    state = await api(path, {});
  }, { success });
}

async function quitRouteX() {
  const ok = await act(async () => {
    await api('/api/quit', {});
  });
  if (ok) {
    errorMsg = '';
    renderStatus();
    showSettingsNote('RouteX is closing and routing is turning off.', 'good');
    toast('RouteX is closing.');
  }
}

// ------------------------------------------------------------ usage helpers

function emptyUsage() {
  return {
    lineToday: {},
    lineMonth: {},
    appToday: {},
    appMonth: {},
    totalToday: { up: 0, down: 0 },
    totalMonth: { up: 0, down: 0 },
    lineIds: new Set(),
  };
}

function addBytes(target, up, down) {
  target.up += Number(up) || 0;
  target.down += Number(down) || 0;
}

function rebuildUsage() {
  const next = emptyUsage();
  const today = localDateKey();
  const days = history && typeof history.days === 'object' ? history.days : {};
  for (const [key, day] of Object.entries(days)) {
    if (!day || typeof day !== 'object') continue;
    let dayLineUp = 0;
    let dayLineDown = 0;
    let dayAppUp = 0;
    let dayAppDown = 0;
    for (const [id, value] of Object.entries(day.lines || {})) {
      const up = Number(value?.up) || 0;
      const down = Number(value?.down) || 0;
      if (up === 0 && down === 0) continue;
      next.lineIds.add(id);
      next.lineMonth[id] ??= { up: 0, down: 0 };
      addBytes(next.lineMonth[id], up, down);
      if (key === today) {
        next.lineToday[id] ??= { up: 0, down: 0 };
        addBytes(next.lineToday[id], up, down);
      }
      dayLineUp += up;
      dayLineDown += down;
    }
    for (const [id, value] of Object.entries(day.apps || {})) {
      const up = Number(value?.up) || 0;
      const down = Number(value?.down) || 0;
      if (up === 0 && down === 0) continue;
      const mapKey = String(id).toLowerCase();
      const entry = next.appMonth[mapKey] ?? {
        id, name: value?.name || '', path: value?.path || id, up: 0, down: 0, todayUp: 0, todayDown: 0,
      };
      if (!entry.name && value?.name) entry.name = value.name;
      if ((!entry.path || entry.path === entry.id) && value?.path) entry.path = value.path;
      entry.up += up;
      entry.down += down;
      if (key === today) {
        entry.todayUp += up;
        entry.todayDown += down;
        next.appToday[mapKey] = { up: entry.todayUp, down: entry.todayDown };
      }
      next.appMonth[mapKey] = entry;
      dayAppUp += up;
      dayAppDown += down;
    }
    addBytes(next.totalMonth, dayLineUp || dayAppUp, dayLineDown || dayAppDown);
    if (key === today) addBytes(next.totalToday, dayLineUp || dayAppUp, dayLineDown || dayAppDown);
  }
  usage = next;
}

function usageForLine(id) {
  return { today: usage.lineToday[id], month: usage.lineMonth[id] };
}

function usageForApp(app) {
  const keys = new Set();
  for (const value of [appKey(app), app.key, app.path, app.identity]) {
    if (!value) continue;
    const text = String(value).toLowerCase();
    keys.add(text);
    keys.add(text.replace(/\\/g, '/'));
    keys.add(text.replace(/\//g, '\\'));
  }
  let month = null;
  for (const key of keys) {
    if (usage.appMonth[key]) { month = usage.appMonth[key]; break; }
  }
  let today = null;
  for (const key of keys) {
    if (usage.appToday[key]) { today = usage.appToday[key]; break; }
  }
  return { today, month };
}

function appUsageText(app) {
  if (!historyLoaded) return 'Usage loading…';
  if (!historyAvailable) return 'Usage history is available in the installed RouteX app.';
  const { today, month } = usageForApp(app);
  const todayTotal = today ? today.up + today.down : 0;
  const monthTotal = month ? month.up + month.down : 0;
  return `Today ${fmtBytes(todayTotal)} · 31 days ${fmtBytes(monthTotal)}`;
}

function appUsageShort(app) {
  if (!historyLoaded) return 'Loading usage…';
  if (!historyAvailable) return 'History needs the installed app';
  const { today, month } = usageForApp(app);
  const todayTotal = today ? today.up + today.down : 0;
  const monthTotal = month ? month.up + month.down : 0;
  return `Today ${fmtBytes(todayTotal)} · 31 days ${fmtBytes(monthTotal)}`;
}

async function fetchHistory(force = false) {
  if (!token) return;
  const now = Date.now();
  if (!force && now - historyAt < 15000) return;
  historyAt = now;
  try {
    const data = await api('/api/history');
    history = data && typeof data.days === 'object' && data.days ? data : { days: {} };
    historyAvailable = true;
    historyLoaded = true;
    rebuildUsage();
  } catch (error) {
    if (error && error.status === 404) {
      history = { days: {} };
      historyAvailable = false;
      historyLoaded = true;
      rebuildUsage();
    }
  }
  if (activeTab === 'traffic') renderHistory();
}

// ------------------------------------------------------------ status and chart

function routingStateView() {
  const routing = state?.routing ?? {};
  const on = routing.status === 'on';
  const wanted = routing.wanted === true;
  let label = 'Routing is off';
  if (routing.status === 'on') label = 'Routing is on';
  else if (routing.status === 'starting' || (wanted && routing.status !== 'on')) label = 'Routing is starting…';
  else if (routing.status === 'stopping') label = 'Routing is stopping…';
  else if (routing.status === 'error') label = 'Routing error';
  const busyState = label.includes('starting') || label.includes('stopping');
  return { on, wanted, label, busyState, routing };
}

function renderStatus() {
  if (!els.routingState) return;
  const view = routingStateView();
  const routing = view.routing;
  const lines = state?.lines ?? [];
  const apps = state?.apps ?? [];

  els.routingBox.dataset.state = !state ? 'off' : routing.status === 'error' ? 'error' : view.on ? 'on' : view.busyState ? 'busy' : 'off';
  els.routingState.textContent = state ? view.label : 'Connecting…';

  let detail = 'Reading network state';
  if (state) {
    if (view.on) {
      const online = lines.filter((l) => l.connected === true && !l.problem).length;
      detail = `${online} of ${lines.length} line${lines.length === 1 ? '' : 's'} online · ${apps.length} app${apps.length === 1 ? '' : 's'}`;
      if (state.combine?.active) detail += ' · shared';
    } else if (view.busyState) {
      detail = 'Preparing lines for your apps';
    } else if (routing.status === 'error') {
      detail = routing.error || 'Routing could not start';
    } else {
      detail = 'Apps use Windows’ normal connection';
    }
  }
  els.routingDetail.textContent = detail;

  els.toggle.hidden = !state;
  els.toggle.disabled = busy;
  els.toggle.textContent = view.wanted || view.on ? 'Turn off' : 'Turn on';
  els.toggle.dataset.on = String(view.wanted || view.on);

  const canRestart = Boolean(state) && (view.on || view.wanted);
  els.restart.hidden = !canRestart;
  els.restart.disabled = busy;

  let notice = '';
  if (errorMsg) notice = errorMsg;
  else if (state && routing.error) notice = routing.error;
  else if (state && routing.status === 'error' && view.wanted) notice = 'Routing could not start. RouteX retries by itself.';
  if (els.notice.textContent !== notice) els.notice.textContent = notice;
  els.notice.hidden = !notice;
}

function updateLoading() {
  document.body.dataset.ready = state ? 'true' : 'false';
}

function syncDisabled() {
  renderThemeButtons();
  if (state) {
    if (els.appsFilters) {
      for (const chip of els.appsFilters.querySelectorAll('.chip')) chip.disabled = false;
    }
  }
}

function renderOverviewStatus() {
  if (!els.statusTitle) return;
  const view = routingStateView();
  const routing = view.routing;
  const on = view.on;
  const lines = state?.lines ?? [];
  const apps = state?.apps ?? [];
  const online = lines.filter((l) => l.connected === true && !l.problem).length;
  const connections = lines.reduce((sum, l) => sum + (Number(l.connections) || 0), 0);
  const combining = state?.combine?.on === true;
  const combiningActive = state?.combine?.active === true;

  const card = els.statusTitle.closest('.status-card');
  card.dataset.state = routing.status === 'error' ? 'error' : on ? 'on' : view.busyState ? 'busy' : 'off';

  if (on) {
    els.statusTitle.textContent = combiningActive ? 'Routing is on with lines combined' : 'Routing is on';
    els.statusText.textContent = combiningActive
      ? `New connections from shared apps are spread across ${online} working lines.`
      : 'Apps use the line you chose for them. Shared apps use the main line.';
    els.statusBadge.textContent = 'On';
    els.statusBadge.dataset.tone = 'good';
  } else if (view.busyState) {
    els.statusTitle.textContent = view.label;
    els.statusText.textContent = 'RouteX is applying your line settings and preparing the engine.';
    els.statusBadge.textContent = 'Starting';
    els.statusBadge.dataset.tone = 'warn';
  } else if (routing.status === 'error') {
    els.statusTitle.textContent = 'Routing needs attention';
    els.statusText.textContent = routing.error || 'Routing could not start. RouteX retries by itself.';
    els.statusBadge.textContent = 'Error';
    els.statusBadge.dataset.tone = 'bad';
  } else {
    els.statusTitle.textContent = 'Routing is off';
    els.statusText.textContent = 'Turn routing on to send apps through the lines you set up. Until then, apps use Windows’ normal connection.';
    els.statusBadge.textContent = 'Off';
    els.statusBadge.dataset.tone = '';
  }

  const modeValue = state?.mode === 'proxy'
    ? 'Proxy'
    : combiningActive ? 'Combined' : combining ? 'Combined (idle)' : 'Separate';
  const stats = [
    { label: 'Lines online', value: `${online}`, sub: ` of ${lines.length}` },
    { label: 'Apps', value: String(apps.length), sub: apps.length === 1 ? ' app' : ' apps' },
    { label: 'Connections', value: on || view.busyState ? String(connections) : '—', sub: '' },
    { label: 'Traffic mode', value: modeValue, sub: '' },
  ];
  const nodes = stats.map((stat) => h('div', {},
    h('dt', { text: stat.label }),
    h('dd', { class: 'num' }, stat.value, stat.sub ? h('small', { text: stat.sub }) : null),
  ));
  els.overviewStats.replaceChildren(...nodes);
}

function sampleSpeed() {
  let down = 0;
  let up = 0;
  for (const line of state?.lines ?? []) {
    down += Number(line.rate?.down) || 0;
    up += Number(line.rate?.up) || 0;
  }
  speedSamples.push({ down, up });
  if (speedSamples.length > SPEED_SAMPLES) speedSamples.shift();
  setReadout(els.liveDown, down);
  setReadout(els.liveUp, up);
}

function setReadout(el, bytesPerSecond) {
  if (!el) return;
  const [value, unit] = fmtMbps(bytesPerSecond).split(' ');
  el.replaceChildren(document.createTextNode(value), h('span', { class: 'readout-unit', text: unit || 'Mbps' }));
}

function niceMaximum(value) {
  const raw = Math.max(1, value);
  const power = Math.pow(10, Math.floor(Math.log10(raw)));
  const fraction = raw / power;
  const nice = fraction <= 1 ? 1 : fraction <= 2 ? 2 : fraction <= 5 ? 5 : 10;
  return nice * power;
}

function renderChart() {
  const box = els.speedChart;
  if (!box || !state) return;
  const W = Math.max(280, Math.round(box.clientWidth || 760));
  const H = Math.max(150, Math.round(box.clientHeight || 188));
  const left = 42;
  const right = 14;
  const top = 14;
  const bottom = 12;
  const plotW = W - left - right;
  const plotH = H - top - bottom;
  const baseY = top + plotH;
  const downMbps = speedSamples.map((p) => p.down * 8 / 1e6);
  const upMbps = speedSamples.map((p) => p.up * 8 / 1e6);
  const max = niceMaximum(Math.max(0, ...downMbps, ...upMbps));
  const yAt = (mbps) => baseY - (mbps / max) * plotH;
  const xAt = (index) => left + ((SPEED_SAMPLES - speedSamples.length + index) / (SPEED_SAMPLES - 1)) * plotW;
  const clampY = (y) => Math.max(top, Math.min(baseY, y));
  const smooth = (points) => {
    if (points.length === 0) return '';
    if (points.length === 1) return `M ${points[0][0].toFixed(2)} ${points[0][1].toFixed(2)}`;
    let d = `M ${points[0][0].toFixed(2)} ${points[0][1].toFixed(2)}`;
    for (let i = 0; i < points.length - 1; i++) {
      const p0 = points[Math.max(0, i - 1)];
      const p1 = points[i];
      const p2 = points[i + 1];
      const p3 = points[Math.min(points.length - 1, i + 2)];
      const c1x = p1[0] + (p2[0] - p0[0]) / 6;
      const c1y = clampY(p1[1] + (p2[1] - p0[1]) / 6);
      const c2x = p2[0] - (p3[0] - p1[0]) / 6;
      const c2y = clampY(p2[1] - (p3[1] - p1[1]) / 6);
      d += ` C ${c1x.toFixed(2)} ${c1y.toFixed(2)}, ${c2x.toFixed(2)} ${c2y.toFixed(2)}, ${p2[0].toFixed(2)} ${p2[1].toFixed(2)}`;
    }
    return d;
  };

  const children = [
    s('defs', {},
      s('linearGradient', { id: 'down-fill', x1: '0', y1: '0', x2: '0', y2: '1' },
        s('stop', { class: 'chart-stop-top', offset: '0%' }),
        s('stop', { class: 'chart-stop-bottom', offset: '100%' }),
      ),
    ),
    s('rect', { class: 'chart-bg', x: left, y: top, width: plotW, height: plotH }),
  ];
  for (const fraction of [0, 0.5, 1]) {
    const value = max * fraction;
    const y = yAt(value);
    children.push(s('line', { class: 'chart-grid', x1: left, y1: y, x2: left + plotW, y2: y }));
    const label = value >= 10 ? String(Math.round(value)) : String(Number(value.toFixed(1)));
    children.push(s('text', { class: 'chart-axis-text', x: left - 8, y: y + 3, 'text-anchor': 'end', text: label }));
  }
  if (speedSamples.length === 0) {
    children.push(s('text', { class: 'chart-wait', x: left + plotW / 2, y: top + plotH / 2, 'text-anchor': 'middle', text: 'Collecting speed readings…' }));
  } else {
    const downPts = downMbps.map((v, i) => [xAt(i), yAt(v)]);
    const upPts = upMbps.map((v, i) => [xAt(i), yAt(v)]);
    if (speedSamples.length > 1) {
      const area = `${smooth(downPts)} L ${downPts.at(-1)[0].toFixed(2)} ${baseY.toFixed(2)} L ${downPts[0][0].toFixed(2)} ${baseY.toFixed(2)} Z`;
      children.push(s('path', { class: 'chart-area-down', d: area }));
      children.push(s('path', { class: 'chart-line down', d: smooth(downPts) }));
      children.push(s('path', { class: 'chart-line up', d: smooth(upPts) }));
    }
    const last = speedSamples.length - 1;
    children.push(s('circle', { class: 'chart-dot-halo', cx: downPts[last][0].toFixed(2), cy: downPts[last][1].toFixed(2), r: 7 }));
    children.push(s('circle', { class: 'chart-dot down', cx: downPts[last][0].toFixed(2), cy: downPts[last][1].toFixed(2), r: 3.2 }));
    children.push(s('circle', { class: 'chart-dot up', cx: upPts[last][0].toFixed(2), cy: upPts[last][1].toFixed(2), r: 2.8 }));
  }
  const current = speedSamples.at(-1) || { down: 0, up: 0 };
  box.setAttribute('aria-label', `Live speed graph: download ${fmtMbps(current.down)}, upload ${fmtMbps(current.up)} over the last minute.`);
  box.replaceChildren(s('svg', { viewBox: `0 0 ${W} ${H}`, preserveAspectRatio: 'xMidYMid meet', 'aria-hidden': 'true' }, ...children));
}

// ------------------------------------------------------------ overview

function lineNote(line) {
  if (!state || state.routing?.status !== 'on') return '';
  const id = line.id;
  if (line.target && line.target !== id) {
    const standIn = lineName(line.target);
    if (line.exhausted) return `Its apps use ${standIn} until the cap resets.`;
    return `Its apps use ${standIn} until this line is back.`;
  }
  if (line.exhausted) {
    if (line.blocked) return 'Its apps are paused until the cap resets.';
    if (line.main) return 'Still in use: no other line can take over.';
    return 'Data cap reached. Its apps use another line until the cap resets.';
  }
  if (line.blocked) return 'Paused until the cap resets.';
  return '';
}

function lineSubtitle(line) {
  const parts = [line.alias];
  if (line.proxy?.server) parts.push(line.proxy.server);
  else if (line.kind === 'wifi' && line.ssid) parts.push(line.ssid);
  return parts.filter(Boolean).join(' · ');
}

function renderOverview() {
  if (!state) return;
  renderOverviewStatus();
  renderOverviewLines();
  renderOverviewEvents();
  renderOverviewApps();
}

function renderOverviewLines() {
  const lines = state?.lines ?? [];
  const signature = JSON.stringify(lines.map((l) => [l.id, l.main, l.label, l.alias, l.kind]));
  if (signature !== overviewLinesSignature) {
    overviewLinesSignature = signature;
    overviewLineRows.clear();
    els.overviewLines.replaceChildren();
    lines.forEach((line, index) => {
      const swatch = h('span', { class: 'line-swatch' });
      const name = h('strong');
      const tag = h('span', { class: 'tag' });
      const sub = h('span');
      const health = h('span', { class: 'ov-line-health' }, h('i'));
      const healthText = h('span');
      health.append(healthText);
      const down = h('strong', { class: 'num' });
      const up = h('span', { class: 'num' });
      const btn = h('button', {
        class: 'ov-line', type: 'button', 'data-color': String(index % 6),
        title: 'Open routing settings',
        onclick: () => selectTab('routing'),
      },
      h('span', { class: 'ov-line-main' }, swatch,
        h('span', { class: 'ov-line-name' }, h('span', { class: 'ov-line-title' }, name, tag), sub),
      ),
      health,
      h('span', { class: 'ov-line-rate' }, down, up));
      overviewLineRows.set(line.id, { btn, name, tag, sub, health, healthText, down, up, index });
      els.overviewLines.append(btn);
    });
    if (lines.length === 0) {
      els.overviewLines.append(h('p', { class: 'list-empty', text: 'No lines are set up yet.' }));
    }
  }
  for (const line of lines) {
    const entry = overviewLineRows.get(line.id);
    if (!entry) continue;
    const connected = line.connected === true && !line.problem;
    entry.name.textContent = lineDisplayName(line, entry.index);
    entry.tag.textContent = line.main ? 'Main' : lineKindLabel(line);
    entry.tag.dataset.kind = line.main ? 'main' : '';
    entry.sub.textContent = lineSubtitle(line);
    entry.health.dataset.up = String(connected);
    entry.healthText.textContent = connected
      ? (line.ping !== null && line.ping !== undefined ? fmtPing(line.ping) : 'Online')
      : upperFirst(line.problem || 'Not connected');
    entry.down.textContent = `↓ ${fmtRate(line.rate?.down)}`;
    entry.up.textContent = `↑ ${fmtRate(line.rate?.up)}`;
  }
}

function buildEventList(listEl, events, limit) {
  const sorted = [...events].reverse().slice(0, limit);
  if (sorted.length === 0) {
    listEl.replaceChildren(h('li', { class: 'list-empty', text: 'No line or routing changes yet.' }));
    return;
  }
  listEl.replaceChildren(...sorted.map((ev) => h('li', { class: 'event' },
    h('span', { class: 'event-dot', 'data-kind': ev.kind || 'info' }),
    h('div', {},
      h('p', { class: 'event-text', text: ev.text || '' }),
      h('span', { class: 'event-time', text: fmtWhen(ev.at) }),
    ),
  )));
}

function renderOverviewEvents() {
  const events = state?.events ?? [];
  const signature = JSON.stringify(events.slice(-6).map((ev) => [ev.at, ev.text]));
  if (signature === eventsSig) return;
  eventsSig = signature;
  buildEventList(els.events, events, 6);
}

function renderOverviewApps() {
  const apps = [...(state?.apps ?? [])].sort((a, b) => {
    const sa = Number(a.sortScore) || ((Number(a.rate?.down) || 0) + (Number(a.rate?.up) || 0));
    const sb = Number(b.sortScore) || ((Number(b.rate?.down) || 0) + (Number(b.rate?.up) || 0));
    return sb - sa || String(a.name || '').localeCompare(String(b.name || ''));
  }).slice(0, 5);
  const signature = apps.map((a) => appKey(a)).join('|');
  if (signature !== overviewAppsSig) {
    overviewAppsSig = signature;
    overviewAppsMap.clear();
    els.overviewApps.replaceChildren();
    if (apps.length === 0) {
      els.overviewApps.append(h('li', { class: 'list-empty', text: 'No apps are using the internet right now.' }));
      return;
    }
    for (const app of apps) {
      const avatar = h('span', { class: 'app-avatar', text: initialOf(app.name) });
      const name = h('strong');
      const sub = h('span');
      const rate = h('span', { class: 'top-app-rate num' });
      const btn = h('button', {
        class: 'top-app', type: 'button',
        onclick: () => openAppDialog(appKey(app)),
      }, avatar, h('span', { class: 'top-app-text' }, name, sub), rate);
      overviewAppsMap.set(appKey(app), { btn, avatar, name, sub, rate });
      els.overviewApps.append(btn);
    }
  }
  const combining = state?.combine?.on === true;
  for (const app of apps) {
    const entry = overviewAppsMap.get(appKey(app));
    if (!entry) continue;
    const conns = Object.values(app.connections ?? {}).reduce((a, b) => a + (Number(b) || 0), 0);
    const down = Number(app.rate?.down) || 0;
    const up = Number(app.rate?.up) || 0;
    entry.name.textContent = app.name || 'Unknown app';
    let placement = 'Shared';
    if (app.blocked) placement = 'Blocked';
    else if (app.line && lineById(app.line)) placement = lineName(app.line);
    else if (!combining) placement = mainLine() ? `Main line (${lineDisplayName(mainLine())})` : 'Main line';
    entry.sub.textContent = `${placement} · ${conns} connection${conns === 1 ? '' : 's'}`;
    entry.rate.textContent = down + up > 0 ? fmtRate(down) : 'Idle';
  }
}

// ------------------------------------------------------------ routing page

function renderCandidates() {
  const candidates = state?.candidates ?? [];
  const signature = JSON.stringify(candidates.map((c) => [c.alias, c.label, c.ssid]));
  if (els.candidates.dataset.sig === signature) {
    for (const btn of els.candidates.querySelectorAll('button')) btn.disabled = busy;
    return;
  }
  els.candidates.dataset.sig = signature;
  const buttons = candidates.map((c) => {
    const label = c.ssid ? `${c.label || c.alias} (${c.ssid})` : (c.label || c.alias);
    return h('button', {
      class: 'btn btn-secondary btn-small', type: 'button', text: `+ Add ${label}`,
      disabled: busy,
      onclick: () => addLine(c.alias),
    });
  });
  els.candidates.replaceChildren(...buttons);
}

function buildLineRows() {
  const lines = state?.lines ?? [];
  linesSignature = JSON.stringify(lines.map((l) => [l.id, l.main, l.label, l.alias, l.kind]));
  lineRows.clear();
  els.lines.replaceChildren();
  if (lines.length === 0) {
    els.lines.append(h('p', { class: 'list-empty', text: 'No lines are set up yet. Add a connection when one is available.' }));
    return;
  }
  lines.forEach((line, index) => {
    const swatch = h('span', { class: 'line-swatch' });
    const title = h('div', { class: 'line-title' });
    const name = h('strong');
    const tags = h('span', { class: 'line-tags' });
    const sub = h('span', { class: 'line-sub' });
    const note = h('span', { class: 'line-note', hidden: true });
    const healthDot = h('i');
    const healthText = h('span');
    const healthPing = h('small');
    const health = h('span', { class: 'line-health' }, healthDot, healthText, healthPing);
    const down = h('strong', { class: 'num' });
    const up = h('span', { class: 'num' });
    const usageText = h('span');
    const usageProgress = h('div', { class: 'mini-progress', hidden: true });
    const usage = h('div', { class: 'line-usage' }, usageText, usageProgress);
    const settingsBtn = h('button', {
      class: 'btn btn-secondary btn-small', type: 'button', text: 'Settings',
      onclick: () => openLineDialog(line.id),
    });
    const mainBtn = line.main ? null : h('button', {
      class: 'btn btn-secondary btn-small', type: 'button', text: 'Make main',
      onclick: () => makeMain(line.id),
    });
    const actions = h('div', { class: 'line-actions' }, mainBtn, settingsBtn);
    const row = h('div', { class: 'line-row', 'data-color': String(index % 6) },
      h('div', { class: 'line-cell-main' }, swatch, h('div', {}, title, sub, note)),
      health,
      h('div', { class: 'line-rate' }, down, up),
      usage,
      actions,
    );
    title.append(name, tags);
    lineRows.set(line.id, {
      row, name, tags, sub, note, health, healthDot, healthText, healthPing, down, up,
      usageText, usageProgress, usage, settingsBtn, index,
    });
    els.lines.append(row);
  });
}

function miniBar(percent, tone = '') {
  const width = Math.max(0, Math.min(100, percent));
  const svg = s('svg', { width: '100%', height: 5, viewBox: '0 0 100 5', preserveAspectRatio: 'none', 'aria-hidden': 'true' },
    s('rect', { class: 'bar', x: 0, y: 0, width: width.toFixed(2), height: 5, rx: 2.5 }),
  );
  return { svg, tone };
}

function renderLineRows() {
  const lines = state?.lines ?? [];
  const signature = JSON.stringify(lines.map((l) => [l.id, l.main, l.label, l.alias, l.kind]));
  if (signature !== linesSignature) buildLineRows();
  for (const line of lines) {
    const entry = lineRows.get(line.id);
    if (!entry) continue;
    const connected = line.connected === true && !line.problem;
    entry.row.dataset.up = String(connected);
    entry.name.textContent = lineDisplayName(line, entry.index);
    const tags = [];
    if (line.main) tags.push(['Main', 'main']);
    if (line.metered) tags.push(['Metered', '']);
    if (line.strict && !isVirtualLine(line)) tags.push(['Chosen apps', '']);
    if (isVirtualLine(line)) tags.push([lineKindLabel(line), '']);
    if (line.vpn && line.fallback) tags.push(['Fallback on', '']);
    if (line.proxy && line.fallback) tags.push(['Fallback on', '']);
    if (line.exhausted) tags.push(['Cap reached', 'bad']);
    entry.tags.replaceChildren(...tags.map(([text, tone]) => h('span', { class: 'tag', 'data-tone': tone, text })));
    entry.sub.textContent = lineSubtitle(line);
    const note = lineNote(line);
    entry.note.hidden = !note;
    entry.note.textContent = note;
    entry.health.dataset.up = String(connected);
    entry.healthText.textContent = connected ? 'Connected' : upperFirst(line.problem || 'Not connected');
    const ping = connected && line.ping !== null && line.ping !== undefined ? `${fmtPing(line.ping)} · ${Number(line.connections) || 0} conn` : '';
    entry.healthPing.textContent = ping;
    entry.healthPing.hidden = !ping;
    entry.down.textContent = `↓ ${fmtRate(line.rate?.down)}`;
    entry.up.textContent = `↑ ${fmtRate(line.rate?.up)}`;

    const used = line.usage?.bytes !== null && line.usage?.bytes !== undefined ? Number(line.usage.bytes) : null;
    if (line.cap?.bytes) {
      const cap = Number(line.cap.bytes);
      const pct = cap > 0 && used !== null ? (used / cap) * 100 : 0;
      const period = line.cap.period === 'day' ? 'today' : 'this month';
      entry.usageText.replaceChildren(
        document.createTextNode(used !== null ? `${fmtBytes(used)} of ${fmtBytes(cap)} ${period}` : `Cap ${fmtBytes(cap)}`),
      );
      entry.usageProgress.hidden = false;
      const bar = miniBar(pct, line.exhausted ? 'bad' : pct >= 80 ? 'warn' : '');
      entry.usageProgress.dataset.tone = line.exhausted ? 'bad' : '';
      entry.usageProgress.replaceChildren(bar.svg);
      entry.usage.dataset.tone = line.exhausted ? 'bad' : '';
    } else {
      const today = historyAvailable ? usageForLine(line.id).today : null;
      const todayTotal = today ? (today.up + today.down) : 0;
      entry.usageText.replaceChildren(
        h('strong', { text: used !== null ? fmtBytes(used) : '—' }),
        document.createTextNode(used !== null ? ' used' : ''),
        today ? document.createTextNode(` · ${fmtBytes(todayTotal)} today`) : null,
      );
      entry.usageProgress.hidden = true;
      entry.usage.dataset.tone = '';
    }
    entry.settingsBtn.disabled = busy;
  }
}

function renderCombineSection() {
  const combine = state?.combine ?? {};
  const lines = state?.lines ?? [];
  const enough = lines.length >= 2;
  const on = combine.on === true;
  const mode = combine.mode === 'manual' ? 'manual' : 'auto';

  els.combine.hidden = !state || !enough;
  els.combine.disabled = busy || !enough;
  els.combine.textContent = on ? 'Turn off' : 'Turn on';
  els.combine.title = enough ? '' : 'Add a second line before combining connections.';

  for (const btn of els.combineMode.querySelectorAll('[data-mode]')) {
    btn.setAttribute('aria-pressed', String(btn.dataset.mode === mode));
    btn.disabled = busy || !enough || !on;
  }

  els.combineState.replaceChildren();
  if (!enough) {
    els.combineState.append('Combining needs at least two lines. Add another connection on this page.');
  } else if (on) {
    const active = combine.active === true;
    els.combineState.append(
      h('strong', { text: active ? 'Combining is on.' : 'Combining is on, waiting for lines.' }),
      document.createTextNode(active
        ? ' New connections from shared apps use every sharing line.'
        : ' Shared apps use the main line until two sharing lines can take traffic.'),
    );
  } else {
    els.combineState.append(
      h('strong', { text: 'Combining is off.' }),
      document.createTextNode(' Apps use the line you choose for them, or the main line by default.'),
    );
  }

  const showShares = on && enough && mode === 'manual';
  els.shareEditor.hidden = !showShares;
  if (!showShares) {
    combineSharesSig = '';
    combineShareRows = new Map();
    els.shareEditor.replaceChildren();
    return;
  }

  const sharing = lines.filter((l) => !l.strict && !l.exhausted);
  const signature = JSON.stringify(sharing.map((l) => [l.id, l.label || l.alias]));
  if (signature !== combineSharesSig) {
    combineSharesSig = signature;
    combineShareRows = new Map();
    els.shareEditor.replaceChildren();
    if (sharing.length < 2) {
      els.shareEditor.append(h('p', { class: 'hint', text: 'Add another sharing line, or let one take any app, to set manual shares.' }));
      return;
    }
    for (const line of sharing) {
      const name = h('span', { text: lineDisplayName(line) });
      const range = h('input', { type: 'range', min: '0', max: '100', step: '1', 'aria-label': `Share for ${line.label || line.alias}` });
      const number = h('input', { type: 'number', min: '0', max: '100', step: '1', 'aria-label': `Share percent for ${line.label || line.alias}` });
      const pct = h('span', { class: 'share-pct', text: '%' });
      range.addEventListener('input', () => { number.value = range.value; });
      number.addEventListener('input', () => { range.value = number.value; });
      const row = h('div', { class: 'share-row' },
        h('label', {}, h('span', { class: 'line-swatch' }), name),
        range,
        number,
        pct,
      );
      combineShareRows.set(line.id, { range, number, row, line });
      els.shareEditor.append(row);
    }
    els.shareEditor.append(h('div', { class: 'share-actions' },
      h('button', { class: 'btn btn-secondary btn-small', type: 'button', text: 'Save shares', onclick: saveShares }),
    ));
  }
  for (const [id, entry] of combineShareRows) {
    const line = lineById(id) || entry.line;
    const weight = Number(line?.weight);
    const value = Number.isFinite(weight) ? Math.max(0, Math.min(100, Math.round(weight))) : 0;
    if (document.activeElement !== entry.number) entry.number.value = String(value);
    if (document.activeElement !== entry.range) entry.range.value = String(value);
    entry.number.disabled = busy;
    entry.range.disabled = busy;
  }
  for (const btn of els.shareEditor.querySelectorAll('button')) btn.disabled = busy;
}

function renderSetup() {
  const setup = state?.setup ?? {};
  const changed = setup.changed ?? {};
  const main = mainLine();
  const items = [];
  if (setup.cableNotDefault && main) {
    items.push({
      text: `Make ${lineDisplayName(main)} the default connection. This gives other lines lower priority when RouteX is off.`,
      label: 'Make default', path: '/api/setup/cable-default', success: 'Windows now prefers the main line.',
    });
  }
  if (setup.wifiBlocked) {
    items.push({
      text: 'Windows blocks Wi-Fi while a cable is connected. Allow Wi-Fi to stay connected so both lines can work.',
      label: 'Allow Wi-Fi with the cable', path: '/api/setup/keep-both', success: 'Wi-Fi can stay connected with the cable.',
    });
  } else if (setup.keepBothConnected && !changed.keepBoth) {
    items.push({
      text: 'Keep Wi-Fi connected while a cable is plugged in, so Windows does not drop the Wi-Fi adapter.',
      label: 'Keep both connected', path: '/api/setup/keep-both', success: 'Wi-Fi stays connected with the cable.',
    });
  }
  if (changed.cableDefault || changed.keepBoth) {
    const what = [changed.cableDefault ? 'line priority' : '', changed.keepBoth ? 'Wi-Fi with cable' : ''].filter(Boolean).join(' and ');
    items.push({
      text: `RouteX changed Windows settings (${what}). Undo puts them back the way they were.`,
      label: 'Undo changes', path: '/api/setup/undo', success: 'Windows settings restored.',
    });
  }
  els.setupCard.hidden = items.length === 0;
  if (items.length === 0) return;
  els.setupActions.replaceChildren(...items.map((item) => h('div', { class: 'setup-item' },
    h('p', { text: item.text }),
    h('button', {
      class: 'btn btn-secondary btn-small', type: 'button', text: item.label,
      disabled: busy,
      onclick: () => runSetupAction(item.path, item.success),
    }),
  )));
}

function renderRoutingPage() {
  if (!state) return;
  renderCandidates();
  renderLineRows();
  renderCombineSection();
  renderSetup();
}

// ------------------------------------------------------------ line dialog

function openLineDialog(id) {
  const line = lineById(id);
  if (!line) return;
  const lines = state?.lines ?? [];
  const virtual = isVirtualLine(line);
  const isMain = line.main === true || (lines.length > 1 && lines[0]?.id === line.id);
  const usageBytes = line.usage?.bytes !== null && line.usage?.bytes !== undefined ? Number(line.usage.bytes) : null;
  const capBytes = line.cap?.bytes ? Number(line.cap.bytes) : null;

  const errorEl = h('p', { class: 'form-error', role: 'alert', hidden: true });
  lineDialogError = errorEl;

  const nameInput = h('input', { type: 'text', maxlength: '40', value: line.label || line.alias || '', autocomplete: 'off', spellcheck: 'false' });
  const metered = h('input', { type: 'checkbox' });
  metered.checked = line.metered === true;

  let strict = null;
  if (!virtual && !isMain) {
    strict = h('input', { type: 'checkbox' });
    strict.checked = line.strict === true;
  }
  let onlyChosen = null;
  let fallback = null;
  if (virtual) {
    onlyChosen = h('input', { type: 'checkbox' });
    onlyChosen.checked = line.onlyChosen !== false;
    fallback = h('input', { type: 'checkbox' });
    fallback.checked = line.fallback === true;
  }

  const capOn = h('input', { type: 'checkbox' });
  capOn.checked = capBytes !== null;
  const capAmount = h('input', { type: 'number', min: '0.1', step: '0.5', inputmode: 'decimal', value: capBytes ? fmtInputNumber(capBytes / GB) : '' });
  const capPeriod = h('select', {},
    h('option', { value: 'day', text: 'Per day' }),
    h('option', { value: 'month', text: 'Per month' }),
  );
  capPeriod.value = line.cap?.period === 'day' ? 'day' : 'month';
  const capFields = h('div', { class: 'cap-grid' },
    h('label', { class: 'field' }, h('span', { text: 'Cap size (GB)' }), capAmount),
    h('label', { class: 'field' }, h('span', { text: 'Period' }), capPeriod),
  );
  capFields.hidden = !capOn.checked;
  capOn.addEventListener('change', () => { capFields.hidden = !capOn.checked; });

  const saveBtn = h('button', { class: 'btn btn-primary', type: 'button', text: 'Save changes' });
  const cancelBtn = h('button', { class: 'btn btn-secondary', type: 'button', text: 'Cancel' });
  const removeBtn = lines.length > 1
    ? h('button', { class: 'btn btn-danger', type: 'button', text: 'Remove line' })
    : null;

  const heading = h('div', {},
    h('h3', { id: 'line-dialog-title', text: `${lineDisplayName(line)} settings` }),
    h('p', { class: 'hint', text: `${lineKindLabel(line)} · ${line.alias}` }),
  );

  const head = h('div', { class: 'dialog-head' },
    heading,
    h('button', { class: 'btn btn-ghost btn-small', type: 'button', text: 'Close', onclick: () => els.lineDialog.close() }),
  );

  const body = h('div', { class: 'dialog-body' },
    h('section', { class: 'dialog-section' },
      h('h4', { text: 'Name' }),
      h('label', { class: 'field' }, h('span', { text: 'Line name' }), nameInput),
    ),
    h('section', { class: 'dialog-section' },
      h('h4', { text: 'Connection settings' }),
      h('label', { class: 'check-row' }, metered, h('span', { text: 'Metered connection' })),
      h('p', { class: 'hint', text: 'Marks a line that costs data, like a phone plan. RouteX counts what it sends and receives.' }),
      strict ? h('label', { class: 'check-row' }, strict, h('span', { text: 'Only apps I choose' })) : null,
      strict ? h('p', { class: 'hint', text: 'Keeps this line for apps you put on it. It will not carry other apps or take part in combining.' }) : null,
      onlyChosen ? h('label', { class: 'check-row' }, onlyChosen, h('span', { text: 'Only apps I choose' })) : null,
      onlyChosen ? h('p', { class: 'hint', text: 'This VPN or proxy line carries only the apps you put on it.' }) : null,
      fallback ? h('label', { class: 'check-row' }, fallback, h('span', { text: 'Let apps use other lines when this one is down' })) : null,
    ),
    h('section', { class: 'dialog-section' },
      h('h4', { text: 'Data cap' }),
      h('label', { class: 'check-row' }, capOn, h('span', { text: 'Limit this line to an amount of data' })),
      capFields,
      h('p', { class: 'hint', text: capBytes
        ? `${usageBytes !== null ? fmtBytes(usageBytes) : '—'} of ${fmtBytes(capBytes)} used. Once the cap is reached, its apps use another line until the next period.`
        : 'Once the cap is reached, its apps use another line until the next period.' }),
    ),
    errorEl,
  );

  const actions = h('div', { class: 'dialog-actions' },
    removeBtn,
    cancelBtn,
    saveBtn,
  );

  saveBtn.addEventListener('click', async () => {
    const label = nameInput.value.trim();
    if (!label) {
      showInline(errorEl, 'Give the line a name of up to 40 characters.', 'bad');
      return;
    }
    if (label.length > 40) {
      showInline(errorEl, 'Give the line a name of up to 40 characters.', 'bad');
      return;
    }
    let cap = null;
    if (capOn.checked) {
      const amount = Number(capAmount.value);
      if (!Number.isFinite(amount) || amount <= 0) {
        showInline(errorEl, 'Enter a data cap above 0 GB, per day or per month.', 'bad');
        return;
      }
      cap = { bytes: Math.round(amount * GB), period: capPeriod.value === 'day' ? 'day' : 'month' };
    }
    const payload = { id: line.id, label, metered: metered.checked, cap };
    if (strict) payload.strict = strict.checked;
    if (onlyChosen) payload.onlyChosen = onlyChosen.checked;
    if (fallback) payload.fallback = fallback.checked;
    saveBtn.disabled = true;
    const ok = await act(async () => {
      state = await api('/api/lines/update', payload);
      linesSignature = '';
      appsSignature = '';
    }, { errorEl });
    saveBtn.disabled = false;
    if (ok) {
      els.lineDialog.close();
      toast('Line settings saved.');
    }
  });
  cancelBtn.addEventListener('click', () => els.lineDialog.close());
  removeBtn?.addEventListener('click', () => removeLineFlow(line.id));

  els.lineDialog.replaceChildren(head, body, actions);
  els.lineDialog.showModal();
  nameInput.focus();
  nameInput.select();
}

// ------------------------------------------------------------ apps page

function lineOptions(select) {
  const lines = state?.lines ?? [];
  const combining = state?.combine?.on === true;
  const options = [];
  if (lines.length >= 2) {
    options.push(h('option', {
      value: '',
      text: combining ? 'Shared (all lines)' : 'Main line (default)',
    }));
  }
  for (const line of lines) {
    options.push(h('option', { value: line.id, text: lineDisplayName(line) }));
  }
  select.replaceChildren(...options);
}

function lineSelectSignature() {
  const lines = state?.lines ?? [];
  return JSON.stringify([lines.map((l) => [l.id, l.label || l.alias]), state?.combine?.on === true]);
}

function selectedLineValue(app) {
  const lines = state?.lines ?? [];
  const combining = state?.combine?.on === true;
  const main = mainLine();
  if (app.line && lineById(app.line)) return app.line;
  if (combining && lines.length >= 2) return '';
  return main?.id ?? lines[0]?.id ?? '';
}

function buildApps() {
  const apps = state?.apps ?? [];
  const lines = state?.lines ?? [];
  appRows.clear();
  appsSignature = JSON.stringify({
    keys: apps.map((a) => appKey(a)),
    lines: lines.map((l) => [l.id, l.label || l.alias]),
    combine: state?.combine?.on === true,
    features: state?.features ?? {},
  });
  els.apps.replaceChildren();
  for (const app of apps) {
    const key = appKey(app);
    const avatar = h('span', { class: 'app-avatar', text: initialOf(app.name) });
    const nameBtn = h('button', {
      class: 'app-open', type: 'button', text: app.name || 'Unknown app',
      title: 'Open app settings',
      onclick: () => openAppDialog(key),
    });
    const path = h('span', { class: 'app-sub', text: app.path || '' });
    const tags = h('span', { class: 'app-tags' });
    const rateLine = h('span', { class: 'app-rate' });
    const subLine = h('span', { class: 'app-subline' });
    const usage = h('div', { class: 'app-usage' });
    const select = h('select', {
      class: 'app-line-select',
      'aria-label': `Connection for ${app.name || 'app'}`,
      onchange: (event) => {
        const value = event.target.value;
        event.target.blur();
        chooseLine(app, value);
      },
    });
    lineOptions(select);
    const manage = h('button', {
      class: 'btn btn-secondary btn-small', type: 'button', text: 'Details',
      onclick: () => openAppDialog(key),
    });
    const row = h('li', { class: 'app-row' },
      h('div', { class: 'app-id' }, avatar, h('div', { class: 'app-name' }, nameBtn, path, tags)),
      h('div', { class: 'app-stats' }, rateLine, subLine),
      usage,
      select,
      h('div', { class: 'app-actions' }, manage),
    );
    appRows.set(key, { row, avatar, nameBtn, path, tags, tagSig: '', rateLine, subLine, usage, usageText: '', select, manage, app });
    els.apps.append(row);
  }
}

function appMatchesFilter(app) {
  const search = appsSearch.trim().toLowerCase();
  if (search) {
    const hay = `${app.name || ''} ${app.path || ''}`.toLowerCase();
    if (!hay.includes(search)) return false;
  }
  switch (appsFilter) {
    case 'routed': return Boolean(app.line && lineById(app.line));
    case 'shared': return !app.line;
    case 'limited': return app.limit?.on === true;
    case 'blocked': return app.blocked === true;
    default: return true;
  }
}

function appTags(app) {
  const tags = [];
  if (app.blocked) tags.push(['Blocked', 'bad']);
  const limit = limitLabel(app.limit);
  if (limit) tags.push([limit, 'warn']);
  if (app.places?.length) tags.push([`${app.places.length} place${app.places.length === 1 ? '' : 's'}`, 'accent']);
  if (app.pinNeedsReselection) tags.push(['Pick this app again', 'warn']);
  return tags;
}

function renderApps() {
  if (!state) return;
  const apps = state?.apps ?? [];
  const signature = JSON.stringify({
    keys: apps.map((a) => appKey(a)),
    lines: (state?.lines ?? []).map((l) => [l.id, l.label || l.alias]),
    combine: state?.combine?.on === true,
    features: state?.features ?? {},
  });
  if (signature !== appsSignature) buildApps();
  const combining = state?.combine?.on === true;
  let visible = 0;
  for (const app of apps) {
    const entry = appRows.get(appKey(app));
    if (!entry) continue;
    const key = appKey(app);
    entry.app = app;
    const show = appMatchesFilter(app);
    entry.row.hidden = !show;
    if (show) visible += 1;
    entry.nameBtn.textContent = app.name || 'Unknown app';
    entry.path.textContent = app.path || '';
    const tags = appTags(app);
    const tagSig = JSON.stringify(tags);
    if (tagSig !== entry.tagSig) {
      entry.tagSig = tagSig;
      entry.tags.replaceChildren(...tags.map(([text, tone]) => h('span', { class: 'tag', 'data-tone': tone, text })));
    }
    const conns = Object.values(app.connections ?? {}).reduce((a, b) => a + (Number(b) || 0), 0);
    const down = Number(app.rate?.down) || 0;
    const up = Number(app.rate?.up) || 0;
    const measuring = state.routing?.status === 'on' || state.routing?.measuring === true;
    entry.rateLine.textContent = app.blocked
      ? 'Blocked'
      : `↓ ${fmtRate(measuring ? down : 0)} · ↑ ${fmtRate(measuring ? up : 0)}`;
    entry.subLine.textContent = app.blocked
      ? 'Internet access cut off'
      : `${conns} connection${conns === 1 ? '' : 's'}`;
    const usageText = appUsageShort(app);
    if (usageText !== entry.usageText) {
      entry.usageText = usageText;
      entry.usage.textContent = usageText;
    }
    const focused = document.activeElement === entry.select;
    if (!focused) {
      const wanted = selectedLineValue(app);
      if (entry.select.value !== wanted) entry.select.value = wanted;
    }
    entry.select.disabled = busy || app.switchable === false;
    entry.manage.disabled = false;
    entry.row.dataset.blocked = String(app.blocked === true);
  }
  const total = apps.length;
  els.appsCount.hidden = total === 0;
  const filtering = appsFilter !== 'all' || appsSearch.trim() !== '';
  const countText = filtering ? `${visible} of ${total}` : String(total);
  if (countText !== appsCountText) {
    appsCountText = countText;
    els.appsCount.textContent = countText;
  }
  if (total === 0) {
    els.appsEmpty.hidden = false;
    els.appsEmpty.textContent = state?.routing?.status === 'on'
      ? 'No apps are using the internet right now. Add an app to choose its line before it opens.'
      : 'Turn routing on to see apps. Apps you set stay listed here, or add an app now.';
  } else if (visible === 0) {
    els.appsEmpty.hidden = false;
    els.appsEmpty.textContent = 'No apps match your search or filter.';
  } else {
    els.appsEmpty.hidden = true;
  }
  for (const chip of els.appsFilters.querySelectorAll('.chip')) {
    const active = chip.dataset.filter === appsFilter;
    chip.classList.toggle('is-active', active);
    chip.setAttribute('aria-pressed', String(active));
  }
}

// ------------------------------------------------------------ app dialog

function currentApp(key) {
  return (state?.apps ?? []).find((app) => appKey(app) === key) ?? null;
}

function syncLimitInputs(app) {
  const limit = app?.limit;
  const down = limit?.down > 0 ? fmtInputNumber(limit.down / KB) : '';
  const up = limit?.up > 0 ? fmtInputNumber(limit.up / KB) : '';
  els.appLimitDown.value = down;
  els.appLimitUp.value = up;
  showInline(els.appLimitError, '', 'good');
}

function openAppDialog(key) {
  selectedAppKey = key;
  const app = currentApp(key);
  if (!app) return;
  appDialogLinesSig = '';
  appDialogPlaceLinesSig = '';
  els.appLimitError.hidden = true;
  els.placeError.hidden = true;
  els.appDialogError.hidden = true;
  els.placeSite.value = '';
  els.placePort.value = '';
  els.appDialogTitle.textContent = app.name || 'Unknown app';
  els.appDialogPath.textContent = app.path || '';
  els.appDialogAvatar.textContent = initialOf(app.name);
  syncLimitInputs(app);
  renderAppDialog();
  if (!els.appDialog.open) els.appDialog.showModal();
}

function renderAppDialog() {
  if (!els.appDialog.open || !selectedAppKey) return;
  const app = currentApp(selectedAppKey);
  if (!app) {
    els.appDialog.close();
    selectedAppKey = null;
    return;
  }
  const lines = state?.lines ?? [];
  const combining = state?.combine?.on === true;
  els.appDialogTitle.textContent = app.name || 'Unknown app';
  els.appDialogPath.textContent = app.path || '';
  els.appDialogAvatar.textContent = initialOf(app.name);

  const badges = appTags(app);
  els.appDialogBadges.replaceChildren(...badges.map(([text, tone]) => h('span', { class: 'badge', 'data-tone': tone, text })));

  const conns = Object.values(app.connections ?? {}).reduce((a, b) => a + (Number(b) || 0), 0);
  const measuring = state.routing?.status === 'on' || state.routing?.measuring === true;
  const down = Number(app.rate?.down) || 0;
  const up = Number(app.rate?.up) || 0;
  const placement = app.line && lineById(app.line) ? lineName(app.line) : (combining && lines.length >= 2 ? 'Shared' : 'Main line');
  els.appDialogSummary.textContent = app.blocked
    ? `Internet access is cut off. It has ${conns} open connection${conns === 1 ? '' : 's'}.`
    : `${conns} connection${conns === 1 ? '' : 's'} on ${placement} · ↓ ${fmtRate(measuring ? down : 0)} · ↑ ${fmtRate(measuring ? up : 0)}`;
  els.appDialogUsage.textContent = appUsageText(app);

  // Line select.
  const linesSig = lineSelectSignature();
  if (linesSig !== appDialogLinesSig) {
    appDialogLinesSig = linesSig;
    lineOptions(els.appLineSelect);
  }
  els.appLineSelect.value = selectedLineValue(app);
  els.appLineSelect.disabled = busy || app.switchable === false;
  els.appLineHint.textContent = combining && lines.length >= 2
    ? 'Shared spreads new connections across your sharing lines. Choosing one line keeps the app on it.'
    : 'Apps without their own line use the main line. Choosing a line keeps the app on it.';

  // Block / allow.
  const canBlock = app.switchable !== false && app.reconnectable !== false;
  els.appBlockBtn.textContent = app.blocked ? 'Allow internet' : 'Cut off internet';
  els.appBlockBtn.disabled = busy || !canBlock;
  els.appBlockBtn.dataset.blocked = String(app.blocked === true);
  els.appBlockHint.textContent = app.reconnectable === false
    ? 'Other programs share this app’s connections, so RouteX can’t cut it off.'
    : app.blocked
      ? 'New connections are refused and open ones were closed while routing is on. Choose a line to allow it again.'
      : 'Closes this app’s connections and refuses new ones while routing is on.';

  // Speed limit.
  const limit = app.limit;
  els.appLimitToggleRow.hidden = !limit;
  els.appLimitToggle.checked = limit?.on === true;
  els.appLimitToggle.disabled = busy;
  els.appLimitRemove.hidden = !limit;
  els.appLimitRemove.disabled = busy;
  els.appLimitSave.disabled = busy || app.switchable === false;
  els.appLimitDown.disabled = busy || app.switchable === false;
  els.appLimitUp.disabled = busy || app.switchable === false;

  // Place line select.
  const placeLinesSig = JSON.stringify(lines.map((l) => [l.id, l.label || l.alias]));
  if (placeLinesSig !== appDialogPlaceLinesSig) {
    appDialogPlaceLinesSig = placeLinesSig;
    const previous = els.placeLine.value;
    els.placeLine.replaceChildren(...lines.map((l) => h('option', { value: l.id, text: lineDisplayName(l) })));
    if (previous && lines.some((l) => l.id === previous)) els.placeLine.value = previous;
  }
  els.placeLine.disabled = busy || lines.length === 0;
  els.placeSite.disabled = busy || app.switchable === false;
  els.placePort.disabled = busy || app.switchable === false;
  els.placeAdd.disabled = busy || app.switchable === false || lines.length === 0;

  // Places list.
  const places = app.places ?? [];
  if (places.length === 0) {
    els.appPlaces.replaceChildren();
  } else {
    els.appPlaces.replaceChildren(...places.map((place) => h('div', { class: 'place-row' },
      h('span', { class: 'place-where' },
        h('strong', { text: place.site || 'Any site' }),
        place.port ? h('span', { text: ` port ${place.port}` }) : null,
        h('span', { text: ` → ${lineName(place.line)}` }),
      ),
      h('button', {
        class: 'place-remove', type: 'button', text: 'Remove',
        disabled: busy || app.switchable === false,
        onclick: () => removePlace(currentApp(selectedAppKey), place, els.placeError),
      }),
    )));
  }

  // Reconnect.
  const canReconnect = state?.features?.reconnect !== false;
  els.appReconnect.hidden = !canReconnect;
  els.appReconnect.disabled = busy || app.reconnectable === false || state?.routing?.status !== 'on';
  els.appReconnectHint.textContent = app.reconnectable === false
    ? 'Windows services share their connections, so they can’t be reconnected.'
    : state?.routing?.status !== 'on'
      ? 'Turn routing on to reconnect an app.'
      : 'Closes open connections on the wrong line so the app opens them where they now go.';
}

// ------------------------------------------------------------ history

function historyBar(widthPercent) {
  const width = Math.max(0, Math.min(100, widthPercent));
  return s('svg', { width: '100%', height: 6, viewBox: '0 0 100 6', preserveAspectRatio: 'none', 'aria-hidden': 'true' },
    s('rect', { class: 'day-bar', x: 0, y: 0, width: width.toFixed(2), height: 6, rx: 3 }),
  );
}

function usageAppName(id, entry) {
  const live = (state?.apps ?? []).find((app) => {
    const keys = [appKey(app), app.key, app.path, app.identity].filter(Boolean).map((v) => String(v).toLowerCase());
    return keys.includes(String(id).toLowerCase()) || (entry.path && keys.includes(String(entry.path).toLowerCase()));
  });
  if (live?.name) return live.name;
  if (entry.name) return entry.name;
  if (entry.path) return baseName(entry.path);
  return baseName(id);
}

function renderHistory() {
  if (!state) return;
  const available = historyAvailable;
  const days = history && typeof history.days === 'object' ? history.days : {};
  const keys = Object.keys(days).filter((key) => days[key]).sort().reverse();
  if (!available) {
    els.historyEmpty.hidden = false;
    els.historyEmpty.textContent = historyLoaded
      ? 'Traffic history is available in the installed RouteX app. This window is connected to a server without history.'
      : 'Loading traffic history…';
    els.historyBody.hidden = true;
    return;
  }
  const empty = keys.length === 0;
  els.historyEmpty.hidden = !empty;
  els.historyEmpty.textContent = 'No traffic has been recorded yet. RouteX adds totals while it runs.';
  els.historyBody.hidden = empty;
  if (empty) return;

  els.sumToday.textContent = fmtBytes(usage.totalToday.up + usage.totalToday.down);
  els.sumTodaySplit.textContent = `↓ ${fmtBytes(usage.totalToday.down)} · ↑ ${fmtBytes(usage.totalToday.up)}`;
  els.sumMonth.textContent = fmtBytes(usage.totalMonth.up + usage.totalMonth.down);
  els.sumMonthSplit.textContent = `↓ ${fmtBytes(usage.totalMonth.down)} · ↑ ${fmtBytes(usage.totalMonth.up)}`;
  els.sumLines.textContent = String(usage.lineIds.size);

  const signature = JSON.stringify([state?.lines?.map((l) => [l.id, l.label]), Object.keys(usage.appMonth).length, keys.length]);
  if (signature === historySignature) {
    // Values still refresh below; only day rows are rebuilt on structure changes.
  }
  historySignature = signature;

  const dayNodes = keys.map((key) => {
    const day = days[key];
    const lines = state?.lines ?? [];
    const entries = Object.entries(day.lines || {});
    const ordered = [];
    for (const line of lines) {
      if (day.lines?.[line.id]) ordered.push([line.id, day.lines[line.id]]);
    }
    for (const [id, value] of entries) {
      if (!lines.some((line) => line.id === id)) ordered.push([id, value]);
    }
    let up = 0;
    let down = 0;
    let maxLine = 0;
    for (const [, value] of ordered) {
      up += Number(value?.up) || 0;
      down += Number(value?.down) || 0;
      maxLine = Math.max(maxLine, (Number(value?.up) || 0) + (Number(value?.down) || 0));
    }
    const bars = ordered.map(([id, value]) => {
      const lineUp = Number(value?.up) || 0;
      const lineDown = Number(value?.down) || 0;
      const total = lineUp + lineDown;
      const pct = maxLine > 0 ? (total / maxLine) * 100 : 0;
      return h('div', { class: 'day-line', 'data-color': lineColor(id) },
        h('span', { class: 'day-line-name', text: lineName(id) }),
        h('div', { class: 'day-track' }, historyBar(pct)),
        h('span', { class: 'day-line-total', text: `${fmtBytes(total)} · ↓ ${fmtBytes(lineDown)} ↑ ${fmtBytes(lineUp)}` }),
      );
    });
    if (bars.length === 0) {
      bars.push(h('div', { class: 'day-line' }, h('span', { class: 'day-line-name', text: 'No line data' }), h('div', { class: 'day-track' }), h('span', { class: 'day-line-total', text: '0 B' })));
    }
    return h('div', { class: 'history-day' },
      h('div', { class: 'day-head' },
        h('strong', { text: formatDay(key) }),
        h('span', { text: `${fmtBytes(up + down)} · ↓ ${fmtBytes(down)} ↑ ${fmtBytes(up)}` }),
      ),
      h('div', { class: 'day-bars' }, ...bars),
    );
  });
  els.historyDays.replaceChildren(...dayNodes);

  const monthApps = Object.entries(usage.appMonth);
  const seen = new Set(monthApps.map(([id]) => String(id).toLowerCase()));
  for (const app of state?.apps ?? []) {
    const key = appKey(app).toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    monthApps.push([key, {
      id: appKey(app), name: app.name || '', path: app.path || '', up: 0, down: 0, todayUp: 0, todayDown: 0,
    }]);
  }
  monthApps.sort((a, b) => ((b[1].down + b[1].up) - (a[1].down + a[1].up)) || usageAppName(a[0], a[1]).localeCompare(usageAppName(b[0], b[1])));
  const maxMonth = Math.max(0, ...monthApps.map(([, entry]) => entry.down + entry.up));
  const appNodes = monthApps.slice(0, 80).map(([id, entry]) => {
    const total = entry.down + entry.up;
    const pct = maxMonth > 0 ? (total / maxMonth) * 100 : 0;
    return h('div', { class: 'history-app' },
      h('div', { class: 'history-app-name' },
        h('strong', { text: usageAppName(id, entry) }),
        h('span', { text: entry.path || id }),
      ),
      h('div', { class: 'history-app-total', text: fmtBytes(total) }),
      h('div', { class: 'history-app-split', text: `Today ${fmtBytes(entry.todayUp + entry.todayDown)} · ↓ ${fmtBytes(entry.down)} ↑ ${fmtBytes(entry.up)}` }),
      h('div', { class: 'history-app-track' }, historyBar(pct)),
    );
  });
  if (appNodes.length === 0) appNodes.push(h('div', { class: 'empty', text: 'No app usage recorded yet.' }));
  els.historyApps.replaceChildren(...appNodes);
}

// ------------------------------------------------------------ diagnostics

function renderVerify() {
  if (!els.verify) return;
  const routingOn = state?.routing?.status === 'on';
  els.verifyEmpty.hidden = routingOn && Boolean(verify);
  if (!routingOn) {
    els.verifyEmpty.hidden = false;
    els.verifyEmpty.textContent = 'Turn routing on to check open connections.';
    els.verify.replaceChildren();
    els.verifyBadge.hidden = true;
    return;
  }
  if (!verify) {
    els.verifyEmpty.hidden = false;
    els.verifyEmpty.textContent = 'Checking open connections…';
    els.verify.replaceChildren();
    els.verifyBadge.hidden = true;
    return;
  }
  const apps = verify.apps ?? [];
  if (apps.length === 0) {
    els.verifyEmpty.hidden = false;
    els.verifyEmpty.textContent = 'No routed connections are open right now. Start a game or a browser to see proof here.';
    els.verify.replaceChildren();
    els.verifyBadge.hidden = true;
    return;
  }
  els.verifyEmpty.hidden = true;

  let confirmed = 0;
  let mismatched = 0;
  for (const app of apps) {
    if ((Number(app.matched) || 0) > 0 && (Number(app.mismatched) || 0) === 0) confirmed += 1;
    if ((Number(app.mismatched) || 0) > 0) mismatched += 1;
  }
  els.verifyBadge.hidden = false;
  if (mismatched > 0) {
    els.verifyBadge.textContent = `${mismatched} app${mismatched === 1 ? '' : 's'} on the wrong interface`;
    els.verifyBadge.dataset.tone = 'bad';
  } else if (confirmed > 0) {
    els.verifyBadge.textContent = `${confirmed} app${confirmed === 1 ? '' : 's'} confirmed`;
    els.verifyBadge.dataset.tone = 'good';
  } else {
    els.verifyBadge.textContent = 'No source data yet';
    els.verifyBadge.dataset.tone = '';
  }

  els.verify.replaceChildren(...apps.map((app) => {
    let badgeText = 'No traffic';
    let badgeTone = '';
    if (app.mismatched > 0) { badgeText = `${app.mismatched} on wrong interface`; badgeTone = 'bad'; }
    else if (app.matched > 0) { badgeText = `${app.matched} confirmed on ${app.assigned}`; badgeTone = 'good'; }
    else if (app.unknown > 0) { badgeText = 'No source data'; badgeTone = ''; }
    const children = [
      h('div', { class: 'v-head' },
        h('strong', { text: app.name || 'Unknown app' }),
        h('span', { class: 'v-assign', text: `Assigned: ${app.assigned || 'default'}` }),
        h('span', { class: 'badge', 'data-tone': badgeTone, text: badgeText }),
      ),
    ];
    if (app.bypass > 0) {
      const linesText = Object.entries(app.bypassLines ?? {}).map(([name, n]) => `${n} on ${name || 'Windows default'}`).join(', ');
      children.push(h('p', { class: 'hint', text: `Bypass: ${app.bypass} connection(s) outside routing (${linesText}).` }));
    }
    const rows = (app.connections ?? []).slice(0, 10).map((c) =>
      h('li', { 'data-match': c.unknown ? 'unknown' : String(c.match === true) },
        h('span', { class: 'proto', text: c.protocol || 'flow' }),
        h('span', { text: c.source || '?' }),
        h('span', { class: 'arrow', text: '→' }),
        h('span', { text: c.destination || '?' }),
        h('span', { text: c.adapter ? `via ${c.adapter}` : 'unknown adapter' }),
        h('span', { text: c.unknown ? 'no source' : (c.match ? '✓ matches' : '✗ wrong line') }),
      ),
    );
    if ((app.connections ?? []).length > 10) {
      rows.push(h('li', { class: 'more', text: `+${app.connections.length - 10} more connections` }));
    }
    if (rows.length) children.push(h('ul', { class: 'v-conns' }, ...rows));
    return h('div', { class: 'v-app' }, ...children);
  }));
}

function renderAdapterDetails() {
  if (!els.adapterDetails) return;
  const lines = state?.lines ?? [];
  if (lines.length === 0) {
    els.adapterDetails.replaceChildren(h('p', { class: 'list-empty', text: 'No lines are set up.' }));
    return;
  }
  const adapters = verify?.adapters ?? [];
  els.adapterDetails.replaceChildren(...lines.map((line, index) => {
    const info = adapters.find((a) => a.alias === line.alias);
    const connected = line.connected === true && !line.problem;
    const rows = [];
    const add = (label, value) => rows.push(h('div', {}, h('dt', { text: label }), h('dd', { text: value })));
    add('Adapter', line.alias || '—');
    add('Type', lineKindLabel(line));
    add('IPv4 address', info?.ipv4s?.length ? info.ipv4s.join(', ') : '—');
    add('Gateway', info?.gateway || '—');
    add('Status', connected ? (line.ping !== null && line.ping !== undefined ? `Connected · ${fmtPing(line.ping)}` : 'Connected') : upperFirst(line.problem || 'Not connected'));
    if (line.ssid) add('Wi-Fi network', line.ssid);
    if (line.proxy?.server) add('Proxy server', `${line.proxy.server}${line.proxy.protocol ? ` (${String(line.proxy.protocol).toUpperCase()})` : ''}`);
    if (line.vpn) add('VPN line', line.onlyChosen !== false ? 'Only chosen apps' : 'All apps');
    if (line.unsupportedUdp > 0) add('UDP warning', `${line.unsupportedUdp} UDP flow(s) could not be routed`);
    if (info?.description) add('Description', info.description);
    if (line.usage?.bytes !== null && line.usage?.bytes !== undefined) add('Data used', fmtBytes(line.usage.bytes));
    return h('div', { class: 'adapter-card' },
      h('div', { class: 'adapter-head' },
        h('strong', { text: lineDisplayName(line, index) }),
        h('span', { class: 'adapter-kind', text: lineSubtitle(line) }),
        h('span', { class: 'badge', 'data-tone': connected ? 'good' : 'bad', text: connected ? 'Connected' : upperFirst(line.problem || 'Offline') }),
        line.main ? h('span', { class: 'tag', 'data-kind': 'main', text: 'Main' }) : null,
      ),
      h('dl', { class: 'adapter-kv' }, ...rows),
    );
  }));
}

function renderDiagEvents() {
  const events = state?.events ?? [];
  const signature = JSON.stringify(events.map((ev) => [ev.at, ev.text]));
  if (signature === diagEventsSig) return;
  diagEventsSig = signature;
  buildEventList(els.diagEvents, events, 20);
}

function renderDiagnostics() {
  if (!state) return;
  renderVerify();
  renderAdapterDetails();
  renderDiagEvents();
  const routing = state.routing ?? {};
  const rows = [];
  const add = (label, value) => rows.push(h('div', {}, h('dt', { text: label }), h('dd', { text: value })));
  add('Status', routingStateView().label);
  add('Routing wanted', routing.wanted ? 'Yes' : 'No');
  add('Mode', state.mode === 'proxy' ? 'Proxy test mode' : 'Tunnel mode (TUN)');
  add('Service access', state.elevated ? 'Elevated' : 'Standard user');
  add('Routing IPv6', routing.status === 'on' ? (routing.ipv6 ? 'On' : 'Off') : '—');
  if (routing.proxyPort !== null && routing.proxyPort !== undefined) add('Proxy port', String(routing.proxyPort));
  add('Measuring lines', routing.status === 'on' ? (routing.measuring ? 'Yes' : 'Paused') : '—');
  if (routing.retryAt) add('Next retry', new Date(routing.retryAt).toLocaleTimeString());
  add('Version', state.version || '—');
  add('Update checks', state.settings?.checkForUpdates === false ? 'Off' : 'On');
  if (state.updateStatus?.phase && !isTerminalPhase(state.updateStatus.phase)) {
    add('Update', updatePhaseLabel(state.updateStatus.phase));
  }
  els.diagState.replaceChildren(...rows);
}

// ------------------------------------------------------------ settings / updates

const BUSY_UPDATE_PHASES = new Set(['downloading', 'verifying', 'ready', 'preparing', 'snapshotted', 'applying', 'checking', 'rolling-back']);
const TERMINAL_UPDATE_PHASES = new Set(['complete', 'reboot-required', 'rolled-back', 'failed', 'download-error', 'signature-error']);

function isTerminalPhase(phase) {
  return TERMINAL_UPDATE_PHASES.has(phase);
}

function updatePhaseLabel(phase) {
  switch (phase) {
    case 'downloading': return 'Downloading update…';
    case 'verifying': return 'Checking the update signature…';
    case 'ready': return 'Update ready to install…';
    case 'preparing': return 'Preparing update…';
    case 'snapshotted': return 'Saving your settings…';
    case 'applying': return 'Installing update…';
    case 'checking': return 'Checking the new version…';
    case 'rolling-back': return 'Restoring the previous version…';
    case 'complete': return 'Update installed';
    case 'reboot-required': return 'Restart Windows to finish';
    case 'rolled-back': return 'Update rolled back';
    case 'failed': return 'Update failed';
    case 'download-error': return 'Download failed';
    case 'signature-error': return 'Signature check failed';
    default: return 'Update status';
  }
}

function updateStatusText(status) {
  const phase = status?.phase;
  if (!phase) return '';
  const error = status.error ? ` ${status.error}` : '';
  switch (phase) {
    case 'downloading':
      return status.size > 0
        ? `${fmtBytes(status.downloaded || 0)} of ${fmtBytes(status.size)} downloaded.`
        : 'Downloading the signed installer.';
    case 'verifying': return 'The installer downloaded. Checking its signature before use.';
    case 'ready': return 'The update is ready. RouteX will install it now.';
    case 'preparing': return 'Saving the current version so it can be restored if needed.';
    case 'snapshotted': return 'Current version saved. Routing will reconnect during installation.';
    case 'applying': return 'Installing the new version. RouteX reopens when this finishes.';
    case 'checking': return 'The installer finished. Checking that the new version starts.';
    case 'rolling-back': return 'Installation failed. Restoring the previous version and your settings.';
    case 'complete': return status.version ? `RouteX ${status.version} is installed.` : 'The update is installed.';
    case 'reboot-required': return 'The update is installed. Restart Windows when it is convenient.';
    case 'rolled-back': return `RouteX restored ${status.previousVersion ? `version ${status.previousVersion}` : 'the previous version'}.${error}`;
    case 'failed': return status.error || 'RouteX could not install the update.';
    case 'download-error': return status.error || 'RouteX could not download the update. Check your connection and try again.';
    case 'signature-error': return status.error || 'The installer failed its signature check, so RouteX did not run it.';
    default: return '';
  }
}

function updateStatusTone(status) {
  const phase = status?.phase;
  if (phase === 'complete' || phase === 'reboot-required') return 'good';
  if (phase === 'failed' || phase === 'rolled-back' || phase === 'download-error' || phase === 'signature-error') return 'bad';
  return '';
}

function renderUpdates() {
  const offer = state?.update;
  const status = state?.updateStatus;
  const busyPhase = status && BUSY_UPDATE_PHASES.has(status.phase);
  const canCheck = state && state.mode !== 'proxy';
  els.updateCheck.disabled = busy || !canCheck;
  els.updateCheck.title = state?.mode === 'proxy' ? 'Test mode doesn’t check for updates.' : '';

  // Offer
  const offerSig = offer
    ? JSON.stringify([offer.version, offer.packageManager === true, offer.page || '', busyPhase, status?.phase || '', status?.version || ''])
    : '';
  if (offerSig !== updateOfferSig) {
    updateOfferSig = offerSig;
    if (!offer) {
      els.updateOffer.hidden = true;
      els.updateOffer.replaceChildren();
    } else {
      const retry = status && status.version === offer.version && ['rolled-back', 'download-error', 'signature-error', 'failed'].includes(status.phase);
      const actions = [];
      if (offer.packageManager) {
        if (offer.page) actions.push(h('a', { class: 'btn btn-secondary btn-small', href: offer.page, target: '_blank', rel: 'noopener', text: 'Open release page' }));
      } else {
        actions.push(h('button', {
          class: 'btn btn-primary btn-small', type: 'button',
          text: busyPhase ? 'Updating…' : (retry ? 'Retry update' : 'Update now'),
          disabled: busy || Boolean(busyPhase),
          onclick: () => applyUpdate(offer.version),
        }));
      }
      if (!offer.packageManager) {
        actions.push(h('button', {
          class: 'btn btn-secondary btn-small', type: 'button', text: 'Not now',
          disabled: busy || Boolean(busyPhase),
          onclick: () => dismissUpdateOffer(offer.version),
        }));
      }
      if (offer.page) actions.push(h('a', { class: 'btn btn-ghost btn-small', href: offer.page, target: '_blank', rel: 'noopener', text: 'What’s new' }));
      els.updateOffer.replaceChildren(
        h('div', { class: 'update-panel-head' },
          h('strong', { text: `Version ${offer.version} is available` }),
          h('p', { class: 'hint', text: offer.packageManager
            ? 'Update RouteX with your package manager.'
            : 'RouteX downloads, checks, and installs the signed installer. Routing reconnects during installation.' }),
        ),
        h('div', { class: 'update-panel-actions' }, ...actions),
      );
      els.updateOffer.hidden = false;
    }
  }

  // Status
  if (!status) {
    els.updateStatus.hidden = true;
    els.updateStatus.replaceChildren();
    els.updateStatus.dataset.tone = '';
    return;
  }
  const phase = status.phase || '';
  const tone = updateStatusTone(status);
  const children = [
    h('div', { class: 'update-status-head' },
      h('strong', { text: updatePhaseLabel(phase) }),
      h('span', { class: 'badge', 'data-tone': tone || (busyPhase ? 'accent' : ''), text: status.version ? `Version ${status.version}` : 'Update' }),
    ),
  ];
  if (phase === 'downloading' && status.size > 0) {
    const progress = h('progress', { max: String(status.size), value: String(Math.max(0, Math.min(Number(status.downloaded) || 0, Number(status.size)))) });
    children.push(progress);
  }
  const text = updateStatusText(status);
  if (text) children.push(h('p', { text }));
  if (!busyPhase && status.operation && isTerminalPhase(phase)) {
    children.push(h('div', { class: 'update-actions-row' },
      h('button', {
        class: 'btn btn-secondary btn-small', type: 'button', text: 'Dismiss',
        disabled: busy,
        onclick: () => dismissUpdateStatus(status.operation),
      }),
    ));
  }
  els.updateStatus.dataset.tone = tone;
  els.updateStatus.replaceChildren(...children);
  els.updateStatus.hidden = false;
}

function renderProbeTargets(force = false) {
  const targets = state?.settings?.probeTargets ?? [];
  if (force || (!probeDirty && document.activeElement !== els.probeTargets)) {
    els.probeTargets.value = targets.join(', ');
  }
  els.probeSave.disabled = busy || !state;
}

function renderSettings() {
  if (!state) return;
  const settings = state.settings ?? {};

  renderThemeButtons();

  if (typeof settings.autostart === 'boolean') {
    els.setAutostart.disabled = busy;
    els.setAutostart.checked = settings.autostart;
    els.setAutostart.title = '';
    els.autostartHint.textContent = 'RouteX opens by itself after you sign in to Windows.';
  } else {
    els.setAutostart.disabled = true;
    els.setAutostart.checked = false;
    els.setAutostart.title = 'This works when RouteX is installed with its installer.';
    els.autostartHint.textContent = 'Available when RouteX is installed with its installer.';
  }
  els.setStartRouting.disabled = busy || !state;
  els.setStartRouting.checked = settings.startRouting !== false;
  els.setMinimize.disabled = !state;
  els.setMinimize.checked = minimizeAfterStart;
  els.setUpdates.disabled = busy || typeof settings.checkForUpdates !== 'boolean';
  els.setUpdates.checked = settings.checkForUpdates !== false;

  renderUpdates();
  renderProbeTargets();
  if (state.version) els.version.textContent = `Version ${state.version}`;
  els.quit.disabled = busy;
}

// ------------------------------------------------------------ master render

function render() {
  renderStatus();
  syncDisabled();
  updateLoading();
  if (!state) return;
  syncThemeFromState();
  renderChart();
  if (activeTab === 'overview') renderOverview();
  else if (activeTab === 'routing') renderRoutingPage();
  else if (activeTab === 'apps') renderApps();
  else if (activeTab === 'traffic') renderHistory();
  else if (activeTab === 'diagnostics') renderDiagnostics();
  else if (activeTab === 'settings') renderSettings();
  if (els.appDialog?.open) renderAppDialog();
  if (els.lineDialog?.open) {
    // Refresh dialog buttons only when the line still exists.
    if (!lineById(lineDialogId)) els.lineDialog.close();
  }
}

async function pollVerify(force = false) {
  if (!token || !state || state.routing?.status !== 'on') return;
  const now = Date.now();
  if (!force && now - verifyAt < 2500) return;
  verifyAt = now;
  try {
    verify = await api('/api/verify');
  } catch {
    verify = null;
  }
  if (activeTab === 'diagnostics') renderDiagnostics();
  else if (activeTab === 'overview') renderOverviewLines();
}

async function poll() {
  clearTimeout(pollTimer);
  if (!token) {
    els.routingState.textContent = 'Open RouteX from its shortcut.';
    els.routingDetail.textContent = 'Use the RouteX shortcut or tray icon.';
    return;
  }
  try {
    const next = await api('/api/state');
    state = next;
    if (errorMsg === 'RouteX isn’t responding.') errorMsg = '';
    noteRoutingState();
    sampleSpeed();
    await fetchHistory();
    render();
    await pollVerify();
  } catch (error) {
    if (error.message === 'Open RouteX from its shortcut.') {
      els.routingState.textContent = error.message;
      els.routingDetail.textContent = 'Use the RouteX shortcut or tray icon.';
    } else {
      errorMsg = error.message;
      renderStatus();
    }
  } finally {
    if (token) pollTimer = setTimeout(poll, 1000);
  }
}

// ------------------------------------------------------------ add an app

function normalizeInstalled(data) {
  const list = Array.isArray(data) ? data : (data && Array.isArray(data.apps) ? data.apps : []);
  return list
    .map((item) => ({
      name: item.name || baseName(item.path || item.identity || ''),
      path: item.path || item.identity || '',
      identity: item.identity || '',
    }))
    .filter((item) => item.path || item.identity)
    .sort((a, b) => a.name.localeCompare(b.name));
}

function rebuildAddAppLines() {
  const previous = els.addAppLine.value;
  lineOptions(els.addAppLine);
  if (previous && [...els.addAppLine.options].some((option) => option.value === previous)) {
    els.addAppLine.value = previous;
  } else {
    const main = mainLine();
    const lines = state?.lines ?? [];
    els.addAppLine.value = lines.length >= 2 ? '' : (main?.id ?? lines[0]?.id ?? '');
  }
}

function addAppTarget() {
  const typed = els.addAppPath.value.trim();
  if (typed) return typed;
  if (selectedInstalled) return selectedInstalled.identity || selectedInstalled.path;
  return '';
}

function updateAddAppButton() {
  if (!els.addAppSubmit) return;
  els.addAppSubmit.disabled = busy || !addAppTarget();
  els.addAppSubmit.textContent = els.addAppBlock.checked ? 'Add and cut off' : 'Add app';
}

function showAddAppError(text) {
  els.addAppError.textContent = text || '';
  els.addAppError.hidden = !text;
}

function renderInstalledList() {
  const search = els.addAppSearch.value.trim().toLowerCase();
  const matches = installedApps.filter((item) => !search || item.name.toLowerCase().includes(search) || item.path.toLowerCase().includes(search));
  if (matches.length === 0) {
    els.addAppList.replaceChildren(h('div', {
      class: 'installed-message',
      text: installedApps.length === 0 ? 'No installed apps were found. Enter the app path below.' : 'No installed apps match that search.',
    }));
    return;
  }
  els.addAppList.replaceChildren(...matches.map((item) => {
    const chosen = selectedInstalled === item;
    return h('button', {
      class: 'installed-item', type: 'button', role: 'option', 'aria-selected': String(chosen),
      onclick: () => {
        selectedInstalled = chosen ? null : item;
        els.addAppPath.value = '';
        showAddAppError('');
        renderInstalledList();
        updateAddAppButton();
      },
    },
    h('span', {}, h('strong', { text: item.name }), h('span', { text: item.path || item.identity })),
    h('span', { class: 'pick', text: chosen ? 'Selected' : 'Select' }),
    );
  }));
}

function fallbackInstalledMessage() {
  if (!els.addAppDialog.open) return;
  els.addAppList.replaceChildren(h('div', { class: 'installed-message', text: 'Installed apps could not be listed. Enter the app path below.' }));
}

async function loadInstalledApps() {
  els.addAppList.replaceChildren(h('div', { class: 'installed-message', text: 'Loading installed apps…' }));
  try {
    const data = await api('/api/installed-apps');
    installedApps = normalizeInstalled(data);
    installedAt = Date.now();
    renderInstalledList();
  } catch {
    installedApps = [];
    fallbackInstalledMessage();
  }
  updateAddAppButton();
}

function openAddApp() {
  if (!els.addAppDialog) return;
  selectedInstalled = null;
  els.addAppBlock.checked = false;
  showAddAppError('');
  els.addAppSearch.value = '';
  els.addAppPath.value = '';
  rebuildAddAppLines();
  renderInstalledList();
  updateAddAppButton();
  els.addAppDialog.showModal();
  els.addAppSearch.focus();
  if (installedApps.length === 0 || Date.now() - installedAt > 60000) {
    loadInstalledApps();
  } else {
    renderInstalledList();
  }
}

async function submitAddApp() {
  const target = addAppTarget();
  if (!target) {
    showAddAppError('Choose an app or enter its path, then try again.');
    return;
  }
  const line = els.addAppLine.value || null;
  const block = els.addAppBlock.checked;
  els.addAppSubmit.disabled = true;
  showAddAppError('');
  const ok = await act(async () => {
    state = await api('/api/app-line', { path: target, line });
    if (block) state = await api('/api/app-line', { path: target, block: true });
    appsSignature = '';
  }, { errorEl: els.addAppError });
  updateAddAppButton();
  if (ok) {
    els.addAppDialog.close();
    toast(block ? 'App added and cut off from the internet.' : 'App added.');
  }
}

// ------------------------------------------------------------ tabs and window frame

const TAB_ALIASES = { history: 'traffic' };

function selectTab(name, remember = true) {
  if (name === 'history') name = 'traffic';
  if (!document.getElementById(`tab-${name}`)) name = 'overview';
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
    window.scrollTo({ top: 0, left: 0, behavior: 'auto' });
    try { localStorage.setItem(TAB_KEY, name); } catch { /* private */ }
  }
  if (!state) return;
  if (name === 'overview') { renderChart(); renderOverview(); pollVerify(true); }
  else if (name === 'routing') renderRoutingPage();
  else if (name === 'apps') renderApps();
  else if (name === 'traffic') {
    renderHistory();
    fetchHistory(true).then(() => renderHistory());
  } else if (name === 'diagnostics') {
    renderDiagnostics();
    pollVerify(true).then(() => renderDiagnostics());
  } else if (name === 'settings') {
    syncThemeFromState();
    renderSettings();
  }
}

function initTabs() {
  let saved = 'overview';
  try { saved = localStorage.getItem(TAB_KEY) || 'overview'; } catch { /* private */ }
  saved = TAB_ALIASES[saved] || saved;
  selectTab(saved, false);
  for (const button of document.querySelectorAll('.tab[data-tab]')) {
    button.addEventListener('click', () => selectTab(button.dataset.tab));
    button.addEventListener('keydown', (event) => {
      if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) return;
      const all = [...document.querySelectorAll('.tab[data-tab]')];
      let index = all.indexOf(button);
      if (event.key === 'ArrowRight' || event.key === 'ArrowDown') index = (index + 1) % all.length;
      else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') index = (index - 1 + all.length) % all.length;
      else if (event.key === 'Home') index = 0;
      else index = all.length - 1;
      event.preventDefault();
      all[index].focus();
      selectTab(all[index].dataset.tab);
    });
  }
}

// Inside RouteX's own window the top bar is the title bar, with the window
// buttons at its end. Windows learns where the maximize button is from here,
// to offer its snap layouts there; the mouse over that button belongs to the
// window, which says when it hovers or presses it (frame_windows.go).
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
  buttons.addEventListener('mousedown', (event) => event.preventDefault());
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) return;
    buttons.dataset.left = '';
    window.addEventListener('pointermove', () => delete buttons.dataset.left, { once: true });
  });

  let reported = '';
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
    if (msg.token === token) return;
    token = msg.token;
    errorMsg = '';
    clearTimeout(pollTimer);
    poll();
  });
  return true;
}

// ------------------------------------------------------------ listeners

if (els.toggle) els.toggle.addEventListener('click', toggleRouting);
if (els.restart) els.restart.addEventListener('click', restartRouting);
if (els.combine) els.combine.addEventListener('click', toggleCombine);
if (els.combineMode) {
  els.combineMode.addEventListener('click', (event) => {
    const btn = event.target.closest('[data-mode]');
    if (!btn || btn.disabled) return;
    setCombineMode(btn.dataset.mode);
  });
}
if (els.themeOptions) {
  els.themeOptions.addEventListener('click', async (event) => {
    const btn = event.target.closest('[data-theme-option]');
    if (!btn || btn.disabled || busy) return;
    const value = btn.dataset.themeOption;
    if (value === settingTheme) return;
    await changeSetting('theme', value, value === 'system'
      ? 'RouteX follows your Windows theme.'
      : `RouteX now uses the ${value} theme.`);
  });
}

document.addEventListener('click', (event) => {
  const goto = event.target.closest('[data-goto]');
  if (goto) selectTab(goto.dataset.goto);
});

els.historyRefresh.addEventListener('click', async () => {
  await fetchHistory(true);
  renderHistory();
});
els.verifyRefresh.addEventListener('click', async () => {
  if (state?.routing?.status === 'on') {
    verifyAt = 0;
    await pollVerify(true);
  }
  renderDiagnostics();
});

els.setAutostart.addEventListener('change', async (event) => {
  const want = event.target.checked;
  const ok = await act(async () => {
    state = await api('/api/settings', { autostart: want });
  }, { errorEl: els.settingsNote });
  if (ok) {
    if (state?.settings?.autostart !== want) showSettingsNote('Windows did not accept the change. Try again.', 'bad');
    else showSettingsNote(want ? 'RouteX will open by itself when you sign in to Windows.' : 'RouteX will not open by itself at sign in.', 'good');
  }
});
els.setStartRouting.addEventListener('change', async (event) => {
  const want = event.target.checked;
  const ok = await act(async () => {
    state = await api('/api/settings', { startRouting: want });
  }, { errorEl: els.settingsNote });
  if (ok) {
    if ((state?.settings?.startRouting !== false) !== want) showSettingsNote('RouteX did not save the change. Try again.', 'bad');
    else showSettingsNote(want ? 'Routing will start when RouteX opens.' : 'Routing will stay off when RouteX opens.', 'good');
  }
});
els.setMinimize.addEventListener('change', (event) => {
  minimizeAfterStart = event.target.checked;
  try { localStorage.setItem(MINIMIZE_KEY, minimizeAfterStart ? '1' : '0'); } catch { /* private */ }
  showSettingsNote(minimizeAfterStart ? 'The window will minimize after routing starts.' : 'RouteX will stay open after routing starts.', 'good');
});
els.setUpdates.addEventListener('change', async (event) => {
  const want = event.target.checked;
  const ok = await act(async () => {
    state = await api('/api/settings', { checkForUpdates: want });
  }, { errorEl: els.settingsNote });
  if (ok) {
    if ((state?.settings?.checkForUpdates !== false) !== want) showSettingsNote('RouteX did not save the change. Try again.', 'bad');
    else showSettingsNote(want ? 'RouteX will check for updates automatically.' : 'RouteX will not check for updates automatically.', 'good');
  }
});
els.updateCheck.addEventListener('click', checkUpdatesNow);
els.probeTargets.addEventListener('input', () => {
  probeDirty = true;
  showProbeNote('', 'good');
});
els.probeSave.addEventListener('click', saveProbeTargets);
els.quit.addEventListener('click', () => {
  openConfirm({
    title: 'Quit RouteX?',
    text: 'This turns routing off, lets every app use Windows’ normal connection, and closes RouteX.',
    okLabel: 'Quit RouteX',
    onConfirm: async () => {
      await quitRouteX();
      return true;
    },
  });
});

// Add app dialog.
els.addApp.addEventListener('click', openAddApp);
els.addAppClose.addEventListener('click', () => els.addAppDialog.close());
els.addAppCancel.addEventListener('click', () => els.addAppDialog.close());
els.addAppSubmit.addEventListener('click', submitAddApp);
els.addAppSearch.addEventListener('input', renderInstalledList);
els.addAppPath.addEventListener('input', () => {
  if (els.addAppPath.value.trim()) selectedInstalled = null;
  showAddAppError('');
  renderInstalledList();
  updateAddAppButton();
});
els.addAppBlock.addEventListener('change', updateAddAppButton);
els.addAppDialog.addEventListener('click', (event) => {
  if (event.target === els.addAppDialog) els.addAppDialog.close();
});

// App dialog.
els.appDialogClose.addEventListener('click', () => els.appDialog.close());
els.appDialog.addEventListener('click', (event) => {
  if (event.target === els.appDialog) els.appDialog.close();
});
els.appDialog.addEventListener('close', () => {
  selectedAppKey = null;
  appDialogLinesSig = '';
  appDialogPlaceLinesSig = '';
});
els.appDialog.addEventListener('cancel', () => {
  selectedAppKey = null;
});
els.appLineSelect.addEventListener('change', (event) => {
  const app = currentApp(selectedAppKey);
  if (!app) return;
  const value = event.target.value;
  chooseLine(app, value, els.appDialogError);
});
els.appBlockBtn.addEventListener('click', () => {
  const app = currentApp(selectedAppKey);
  if (!app) return;
  setAppBlocked(app, !app.blocked, els.appDialogError);
});
els.appLimitSave.addEventListener('click', () => {
  const app = currentApp(selectedAppKey);
  if (!app) return;
  saveAppLimit(app, els.appLimitError);
});
els.appLimitRemove.addEventListener('click', () => {
  const app = currentApp(selectedAppKey);
  if (!app) return;
  removeAppLimit(app, els.appLimitError);
});
els.appLimitToggle.addEventListener('change', (event) => {
  const app = currentApp(selectedAppKey);
  if (!app) return;
  toggleAppLimit(app, event.target.checked, els.appLimitError);
});
els.placeAdd.addEventListener('click', () => {
  const app = currentApp(selectedAppKey);
  if (!app) return;
  addPlace(app, els.placeError);
});
els.appReconnect.addEventListener('click', () => {
  const app = currentApp(selectedAppKey);
  if (!app) return;
  reconnectApp(app, els.appDialogError);
});

// Confirm dialog.
els.confirmOk.addEventListener('click', runConfirm);
els.confirmClose.addEventListener('click', closeConfirm);
els.confirmCancel.addEventListener('click', closeConfirm);
els.confirmDialog.addEventListener('click', (event) => {
  if (event.target === els.confirmDialog) closeConfirm();
});
els.confirmDialog.addEventListener('cancel', () => { confirmAction = null; });

// Apps search and filters.
els.appsSearch.addEventListener('input', () => {
  appsSearch = els.appsSearch.value;
  renderApps();
});
els.appsFilters.addEventListener('click', (event) => {
  const chip = event.target.closest('.chip');
  if (!chip) return;
  appsFilter = chip.dataset.filter || 'all';
  renderApps();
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

// ------------------------------------------------------------ start

let chartResizeFrame = 0;
const speedChartObserver = new ResizeObserver(() => {
  cancelAnimationFrame(chartResizeFrame);
  chartResizeFrame = requestAnimationFrame(() => {
    if (state) renderChart();
  });
});
if (els.speedChart) speedChartObserver.observe(els.speedChart);

applyTheme();
initTabs();
startWindowFrame();

const inWebView = initWebViewSession();
if (inWebView) {
  try { window.chrome.webview.postMessage(JSON.stringify({ type: 'routex-ready' })); } catch { /* not available */ }
  try { window.chrome.webview.postMessage(JSON.stringify({ type: 'routex-theme', theme: appliedTheme })); } catch { /* not available */ }
  if (!token) {
    webViewFallback = setTimeout(() => {
      if (!token) {
        els.routingState.textContent = 'Open RouteX from its shortcut.';
        els.routingDetail.textContent = 'Use the RouteX shortcut or tray icon.';
      }
    }, 3000);
  }
} else if (!token) {
  webViewFallback = setTimeout(() => {
    els.routingState.textContent = 'Open RouteX from its shortcut.';
    els.routingDetail.textContent = 'Use the RouteX shortcut or tray icon.';
  }, 1500);
}
if (token) poll();
else renderStatus();
