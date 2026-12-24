import { readFileSync } from 'node:fs';

const text = readFileSync(new URL('../rust-toolchain.toml', import.meta.url), 'utf8');
const match = text.match(/^\s*channel\s*=\s*"([^"]*)"\s*$/m);
const channel = match?.[1]?.trim() ?? '';

if (!channel) {
  console.error('rust-toolchain.toml must set a non-empty channel.');
  process.exit(1);
}
if (/nightly/i.test(channel)) {
  console.error(`rust-toolchain.toml pins nightly (${channel}); RouteX needs a stable Rust release.`);
  process.exit(1);
}

console.log(`Rust toolchain: ${channel}`);
