import { existsSync, mkdirSync, readdirSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const out = path.join(root, 'rust', 'fixtures');
const goRoot = path.join(root, 'dist', 'cache', 'go-1.27.5', 'go');
const pinned = path.join(goRoot, 'bin', process.platform === 'win32' ? 'go.exe' : 'go');
const go = existsSync(pinned) ? pinned : 'go';
const env = { ...process.env };
if (go === pinned) {
  env.GOROOT = goRoot;
  env.GOTOOLCHAIN = 'local';
}

mkdirSync(out, { recursive: true });
const result = spawnSync(go, ['run', './rust/tools/gofixtures', '-out', out], {
  cwd: root,
  env,
  stdio: 'inherit',
});
if (result.error) {
  console.error(`Could not run ${go}: ${result.error.message}`);
  process.exit(1);
}
if (result.status !== 0) process.exit(result.status ?? 1);

for (const dir of ['lines', 'policy', 'usage', 'settings']) {
  const files = existsSync(path.join(out, dir))
    ? readdirSync(path.join(out, dir)).filter((name) => name.endsWith('.json'))
    : [];
  if (files.length === 0) {
    console.error(`No fixtures were written for ${dir}.`);
    process.exit(1);
  }
}
console.log('Rust parity fixtures are up to date.');
