import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const ui = (name) => readFileSync(new URL(`../ui/${name}`, import.meta.url), 'utf8');
const html = ui('index.html');
const css = ui('styles.css');
const app = ui('app.js');

function block(source, selector) {
  const start = source.indexOf(`${selector} {`);
  assert.ok(start >= 0, `missing CSS block ${selector}`);
  const open = source.indexOf('{', start);
  const close = source.indexOf('}', open);
  return source.slice(open + 1, close);
}
function token(body, name) {
  const match = body.match(new RegExp(`${name}:\\s*([^;]+);`));
  assert.ok(match, `missing token ${name}`);
  return match[1].trim();
}
function contrast(a, b) {
  const lum = (hex) => {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
      .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

test('keeps every DOM id app.js reads', () => {
  const htmlIds = new Set([...html.matchAll(/\bid="([^"]+)"/g)].map((m) => m[1]));
  const jsIds = [...app.matchAll(/getElementById\(['"]([^'"]+)['"]\)/g)].map((m) => m[1]);
  const missing = [...new Set(jsIds)].filter((id) => !htmlIds.has(id));
  assert.deepEqual(missing, []);
});

test('keeps markup CSP-safe and self-contained', () => {
  assert.doesNotMatch(html, /<style\b/i);
  assert.doesNotMatch(html, /\sstyle\s*=/i);
  assert.doesNotMatch(html, /\son[a-z]+\s*=/i);
  assert.doesNotMatch(html, /(?:src|href)="https?:\/\//i);
});

test('defines the calm palette in both themes', () => {
  const light = block(css, ':root');
  const dark = block(css, 'html[data-theme="dark"]');
  const expected = {
    '--canvas': ['#f7f6f3', '#111315'],
    '--surface': ['#ffffff', '#181b1f'],
    '--surface-2': ['#f1f0ec', '#202429'],
    '--line': ['#e5e2dc', '#2c3238'],
    '--ink': ['#1e2226', '#eceef1'],
    '--muted': ['#5d6570', '#a9b1ba'],
    '--dim': ['#69717c', '#8d97a2'],
    '--accent': ['#355bd9', '#8fa8ff'],
    '--accent-ink': ['#ffffff', '#0e1528'],
    '--good': ['#137a56', '#5acb96'],
    '--warn': ['#925c0b', '#e4ae63'],
    '--bad': ['#b83232', '#f28888'],
  };
  for (const [name, [l, d]] of Object.entries(expected)) {
    assert.equal(token(light, name).toLowerCase(), l, `light ${name}`);
    assert.equal(token(dark, name).toLowerCase(), d, `dark ${name}`);
  }
});

test('keeps readable text contrast in both themes', () => {
  for (const selector of [':root', 'html[data-theme="dark"]']) {
    const body = block(css, selector);
    for (const [fg, bg] of [
      ['--ink', '--surface'], ['--muted', '--surface'], ['--dim', '--canvas'],
      ['--accent-ink', '--accent'], ['--good', '--surface'], ['--warn', '--surface'], ['--bad', '--surface'],
    ]) {
      assert.ok(contrast(token(body, fg), token(body, bg)) >= 4.5, `${selector} ${fg} on ${bg}`);
    }
  }
});

test('uses a top application bar with navigation and the connection control', () => {
  const bar = html.slice(html.indexOf('<div class="appbar">'), html.indexOf('<div class="shell">'));
  assert.ok(bar.indexOf('class="nav"') >= 0);
  assert.ok(bar.indexOf('id="routing-box"') >= 0);
  assert.ok(bar.indexOf('id="toggle"') >= 0);
  assert.doesNotMatch(html, /<aside class="sidebar"/);
  assert.match(css, /\.appbar\s*\{[^}]*position:\s*sticky/s);
  assert.match(css, /\.nav\s*\{[^}]*order:\s*1/s);
});

test('uses a twelve-column overview with peer status and traffic cards', () => {
  const grid = html.indexOf('class="overview-grid"');
  const status = html.indexOf('class="card status-card"');
  const traffic = html.indexOf('class="card traffic-card"');
  const lines = html.indexOf('class="card lines-card"');
  assert.ok(grid >= 0 && status > grid && traffic > status && lines > traffic);
  assert.match(css, /\.overview-grid\s*\{[^}]*grid-template-columns:\s*repeat\(12,\s*minmax\(0,\s*1fr\)\)/s);
  assert.match(css, /\.status-card\s*\{[^}]*grid-column:\s*span 7/s);
  assert.match(css, /\.traffic-card\s*\{[^}]*grid-column:\s*span 5/s);
  assert.match(css, /\.routing-layout\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1\.55fr\)/s);
  assert.match(css, /\.settings-stack\s*\{[^}]*grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\)/s);
});

test('measures the chart and matches browser theme colors', () => {
  assert.match(app, /box\.clientWidth/);
  assert.match(app, /box\.clientHeight/);
  assert.match(app, /new ResizeObserver\(/);
  assert.match(app, /#111315/);
  assert.match(app, /#f7f6f3/);
});

test('uses flat hairline cards and the shared radius system', () => {
  const light = block(css, ':root');
  assert.equal(token(light, '--shadow'), 'none');
  assert.doesNotMatch(css, /\.card\s*\{[^}]*box-shadow/s);
  assert.match(css, /\.tab-panel\s*\{[^}]*max-width:\s*1320px/s);
  assert.match(css, /\.settings-stack\s*\{[^}]*max-width:\s*1120px/s);
});

test('uses the shared dialog radius and scrim', () => {
  assert.match(css, /\.dialog\s*\{[^}]*border-radius:\s*var\(--radius-lg\)/s);
  assert.match(css, /\.dialog::backdrop\s*\{[^}]*background:\s*var\(--scrim\)/s);
});

test('covers the real window minimum and display-scaling widths', () => {
  for (const width of [1060, 980, 860, 700]) {
    assert.match(css, new RegExp(`@media \\(max-width: ${width}px\\)`));
  }
  assert.match(css, /@media \(pointer: coarse\)/);
  assert.match(css, /scroll-padding-top:/);
});

test('keeps reduced motion support', () => {
  assert.match(css, /@media \(prefers-reduced-motion: reduce\)/);
  assert.match(css, /animation:\s*none\s*!important/);
  assert.match(css, /transition:\s*none\s*!important/);
});
