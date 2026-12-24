# Rust parity fixtures

These files are generated from the existing Go behavior at base commit
`66eff71` on `main`. Do not edit them by hand.

Regenerate from the repository root:

```bash
node scripts/export-rust-fixtures.mjs
```

The script runs `rust/tools/gofixtures/main.go` with the pinned Go 1.27.5
toolchain from `dist/cache/go-1.27.5` when present, otherwise `go` from PATH.

Each file is a JSON object with:

- `operation`: the Go behavior that produced the expected value.
- `input`: the input passed to the Go code.
- `expected`: the output returned by the Go code.

Cases:

- `lines/empty_input.json`: `lines.NormalizeLines` on an empty array.
- `lines/malformed_entries.json`: `lines.NormalizeLines` on invalid,
  duplicate, VPN, proxy, cap, and physical entries.
- `lines/legacy_keys.json`: `lines.MigrateSettings` on legacy settings keys
  with deterministic IDs, then `lines.NormalizeLines` on the migrated lines.
- `policy/single_line.json`: `policy.Compile` and predictions/decisions for
  one physical line.
- `policy/two_lines_auto_shares.json`: two lines with `AutoBalance`, shares,
  a pin, and the low-port main-line rule.
- `policy/pins_places_blocked_limits.json`: app pins, site/prefix places,
  a blocked app, and per-app speed limits.
- `policy/invalid_duplicate_line.json`: compile error for a duplicate line ID.
- `policy/invalid_app_limit.json`: compile error for a limit below the minimum.
- `usage/fractional_day.json`: `usage.PeriodStart` in `Asia/Kathmandu` for a
  daily cap and a monthly cap reset on day 15.
- `usage/retention_boundary.json`: `usage.History` line deltas across 41 days,
  showing the 31-day retention window and its boundary.
- `usage/auto_weights_two_lines.json`: `Usage.AutoWeights` after one busy
  reading on two lines.
- `settings/valid_file.json`: `settings.Store.Load` with valid JSON.
- `settings/unknown_key.json`: unknown keys survive load.
- `settings/truncated_with_backup.json`: truncated primary file falls back to
  the `.bak` file and records recovery details.
