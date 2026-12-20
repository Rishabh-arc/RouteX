import { windows } from './windows.mjs';

export function platformFor(name = process.platform) {
  if (name === 'win32') return windows;
  throw new Error(`RouteX doesn't support ${name} yet`);
}
