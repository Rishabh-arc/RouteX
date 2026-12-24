// Command gofixtures writes JSON parity fixtures from the existing Go code.
// Each fixture has an input and the output produced by the Go implementation.
package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"net/netip"
	"os"
	"path/filepath"
	"time"

	"github.com/Rishabh-arc/RouteX/internal/engine/flowapi"
	"github.com/Rishabh-arc/RouteX/internal/engine/platform"
	"github.com/Rishabh-arc/RouteX/internal/engine/policy"
	"github.com/Rishabh-arc/RouteX/internal/lines"
	"github.com/Rishabh-arc/RouteX/internal/settings"
	"github.com/Rishabh-arc/RouteX/internal/usage"
)

type envelope struct {
	Operation string `json:"operation,omitempty"`
	Input     any    `json:"input"`
	Expected  any    `json:"expected"`
}

func main() {
	out := flag.String("out", "rust/fixtures", "fixture output directory")
	flag.Parse()
	if err := run(*out); err != nil {
		fmt.Fprintln(os.Stderr, "gofixtures:", err)
		os.Exit(1)
	}
	fmt.Println("wrote Rust parity fixtures to", *out)
}

func run(out string) error {
	if err := linesFixtures(out); err != nil {
		return fmt.Errorf("lines: %w", err)
	}
	if err := policyFixtures(out); err != nil {
		return fmt.Errorf("policy: %w", err)
	}
	if err := usageFixtures(out); err != nil {
		return fmt.Errorf("usage: %w", err)
	}
	if err := settingsFixtures(out); err != nil {
		return fmt.Errorf("settings: %w", err)
	}
	return nil
}

func writeFixture(out, dir, name string, doc envelope) error {
	path := filepath.Join(out, dir, name+".json")
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	data, err := json.MarshalIndent(doc, "", "  ")
	if err != nil {
		return err
	}
	data = append(data, '\n')
	return os.WriteFile(path, data, 0o644)
}

// ------------------------------------------------------------ lines

func linesFixtures(out string) error {
	empty := []any{}
	if err := writeFixture(out, "lines", "empty_input", envelope{
		Operation: "normalize_lines",
		Input:     empty,
		Expected:  lines.NormalizeLines(empty),
	}); err != nil {
		return err
	}

	malformed := []any{
		"not an object",
		map[string]any{"id": "zz", "alias": "Bad id"},
		map[string]any{"id": "a1", "alias": "Ethernet", "label": "Cable", "kind": "wired", "weight": 2.5},
		map[string]any{"id": "a1", "alias": "Duplicate"},
		map[string]any{
			"id": "b2", "alias": "Phone", "label": "  Tether  ", "kind": "phone",
			"metered": true, "strict": true, "cap": map[string]any{"bytes": 1000.5, "period": "month", "resetDay": 99},
		},
		map[string]any{"id": "c3", "alias": "Work VPN", "vpn": true, "onlyChosen": false, "fallback": false},
		map[string]any{
			"id": "d4", "label": "Home proxy",
			"proxy": map[string]any{"protocol": "socks5", "server": "127.0.0.1:7890", "carrier": "local", "udp": true},
		},
		map[string]any{
			"id": "e5", "alias": "Bad proxy",
			"proxy": map[string]any{"protocol": "socks5", "server": "127.0.0.1:7890", "carrier": "e5"},
		},
		map[string]any{"id": "f6", "alias": "Bad cap", "cap": map[string]any{"bytes": -1}},
	}
	if err := writeFixture(out, "lines", "malformed_entries", envelope{
		Operation: "normalize_lines",
		Input:     malformed,
		Expected:  lines.NormalizeLines(malformed),
	}); err != nil {
		return err
	}

	legacy := map[string]any{
		"mainAlias":   "Ethernet",
		"mainGuid":    "",
		"secondAlias": "Phone",
		"secondGuid":  123,
		"secondLabel": "Cable",
		"secondKind":  "phone",
		"cableApps":   []any{`C:\Games\Alpha.exe`, 42},
		"secondApps":  []any{`C:\Games\Beta.exe`, 42},
	}
	ids := []string{"a1", "b2"}
	next := 0
	migration := lines.MigrateSettings(legacy, func() string {
		id := ids[next%len(ids)]
		next++
		return id
	})
	var migratedRaw []any
	if err := roundTrip(migration.Lines, &migratedRaw); err != nil {
		return err
	}
	expected := map[string]any{
		"migration": migration,
		"lines":     lines.NormalizeLines(migratedRaw),
	}
	return writeFixture(out, "lines", "legacy_keys", envelope{
		Operation: "migrate_settings",
		Input:     map[string]any{"values": legacy, "ids": ids},
		Expected:  expected,
	})
}

func roundTrip(v, out any) error {
	data, err := json.Marshal(v)
	if err != nil {
		return err
	}
	return json.Unmarshal(data, out)
}

// ------------------------------------------------------------ policy

type flowSpec struct {
	App         string `json:"appId"`
	SourcePort  uint16 `json:"sourcePort"`
	IPv6        bool   `json:"ipv6,omitempty"`
	Destination string `json:"destination,omitempty"`
	Name        string `json:"name,omitempty"`
	K           uint64 `json:"k"`
}

type shareTargetView struct {
	Lane   string `json:"lane"`
	Line   string `json:"line"`
	Weight uint64 `json:"weight"`
}

type decisionView struct {
	AppID       string            `json:"appId"`
	SourcePort  uint16            `json:"sourcePort"`
	IPv6        bool              `json:"ipv6"`
	Destination string            `json:"destination,omitempty"`
	Name        string            `json:"name,omitempty"`
	K           uint64            `json:"k"`
	Decision    *flowapi.Decision `json:"decision,omitempty"`
	Combined    bool              `json:"combined"`
	Error       string            `json:"error,omitempty"`
}

type policySummary struct {
	OK           bool                         `json:"ok"`
	Error        string                       `json:"error,omitempty"`
	N            uint64                       `json:"n,omitempty"`
	Hash         string                       `json:"hash,omitempty"`
	AutoBalance  bool                         `json:"autoBalance"`
	IPv6         bool                         `json:"ipv6"`
	Named        bool                         `json:"named"`
	AppLimits    map[string]policy.AppLimit   `json:"appLimits,omitempty"`
	ShareTargets []shareTargetView            `json:"shareTargets"`
	Predictions  map[string]policy.Prediction `json:"predictions"`
	Decisions    []decisionView               `json:"decisions"`
}

func policyFixtures(out string) error {
	addr := func(s string) netip.Addr { return netip.MustParseAddr(s) }
	single := policy.Config{
		Lines:    []platform.Line{{ID: "a1", Interface: "Ethernet", Addresses: []netip.Addr{addr("192.0.2.10")}}},
		AppLines: map[string]string{},
		Shares:   map[string]uint64{},
		Lanes:    map[string]string{},
		Blocked:  []string{},
	}
	singleRev := policy.Revision{N: 1, Hash: policy.Hash(single), Config: single}
	if err := writePolicy(out, "single_line", singleRev,
		[]string{"browser"},
		[]flowSpec{
			{App: "browser", SourcePort: 443},
			{App: "", SourcePort: 80},
		}); err != nil {
		return err
	}

	shared := policy.Config{
		Lines: []platform.Line{
			{ID: "a1", Interface: "Ethernet", Addresses: []netip.Addr{addr("192.0.2.10")}},
			{ID: "b2", Interface: "Wi-Fi", Addresses: []netip.Addr{addr("198.51.100.20")}},
		},
		AppLines:    map[string]string{"pinned": "b2"},
		Combine:     true,
		AutoBalance: true,
		Shares:      map[string]uint64{"a1": 12, "b2": 8},
		Lanes:       map[string]string{"a1": "a1", "b2": "b2"},
		Blocked:     []string{},
	}
	sharedRev := policy.Revision{N: 2, Hash: policy.Hash(shared), Config: shared}
	if err := writePolicy(out, "two_lines_auto_shares", sharedRev,
		[]string{"browser", "pinned", ""},
		[]flowSpec{
			{App: "browser", SourcePort: 80, K: 0},
			{App: "browser", SourcePort: 40000, K: 0},
			{App: "browser", SourcePort: 40000, K: 1},
			{App: "browser", SourcePort: 40000, K: 2},
			{App: "browser", SourcePort: 40000, K: 7},
			{App: "pinned", SourcePort: 40000, K: 1},
			{App: "browser", SourcePort: 40000, IPv6: true, K: 1},
		}); err != nil {
		return err
	}

	rich := policy.Config{
		Lines: []platform.Line{
			{ID: "a1", Interface: "Ethernet", Addresses: []netip.Addr{addr("192.0.2.10")}},
			{ID: "b2", Interface: "Wi-Fi", Addresses: []netip.Addr{addr("198.51.100.20")}},
			{ID: "c3", Interface: "Phone", Addresses: []netip.Addr{addr("203.0.113.30")}},
		},
		AppLines: map[string]string{"steam.exe": "a1", "game.exe": "b2"},
		Places: map[string][]policy.Place{
			"game.exe": {
				{Name: "example.com", Line: "c3"},
				{Name: "cdn.example.com", PortFrom: 443, PortTo: 443, Line: "b2"},
				{Prefix: netip.MustParsePrefix("203.0.113.0/24"), Line: "c3"},
			},
		},
		BlockedApps: []string{"blocked.exe"},
		AppLimits:   map[string]policy.AppLimit{"steam.exe": {Down: 1 << 20, Up: 512 << 10}},
		Shares:      map[string]uint64{},
		Lanes:       map[string]string{},
		Blocked:     []string{},
	}
	richRev := policy.Revision{N: 3, Hash: policy.Hash(rich), Config: rich}
	if err := writePolicy(out, "pins_places_blocked_limits", richRev,
		[]string{"steam.exe", "game.exe", "blocked.exe", "other.exe"},
		[]flowSpec{
			{App: "steam.exe", SourcePort: 40000, Destination: "198.51.100.10:443"},
			{App: "game.exe", SourcePort: 40000, Destination: "198.51.100.10:443", Name: "example.com"},
			{App: "game.exe", SourcePort: 40000, Destination: "198.51.100.10:443", Name: "cdn.example.com"},
			{App: "game.exe", SourcePort: 40000, Destination: "203.0.113.7:8443"},
			{App: "blocked.exe", SourcePort: 40000, Destination: "198.51.100.10:443"},
			{App: "other.exe", SourcePort: 40000, Destination: "198.51.100.10:443"},
		}); err != nil {
		return err
	}

	duplicate := policy.Config{
		Lines:    []platform.Line{{ID: "a1", Addresses: []netip.Addr{addr("192.0.2.10")}}, {ID: "a1", Addresses: []netip.Addr{addr("198.51.100.20")}}},
		AppLines: map[string]string{},
		Shares:   map[string]uint64{},
		Lanes:    map[string]string{},
		Blocked:  []string{},
	}
	if err := writePolicy(out, "invalid_duplicate_line",
		policy.Revision{N: 4, Hash: policy.Hash(duplicate), Config: duplicate}, nil, nil); err != nil {
		return err
	}
	badLimit := policy.Config{
		Lines:     []platform.Line{{ID: "a1", Addresses: []netip.Addr{addr("192.0.2.10")}}},
		AppLines:  map[string]string{},
		AppLimits: map[string]policy.AppLimit{"steam.exe": {Down: policy.MinAppLimit - 1}},
		Shares:    map[string]uint64{},
		Lanes:     map[string]string{},
		Blocked:   []string{},
	}
	return writePolicy(out, "invalid_app_limit",
		policy.Revision{N: 5, Hash: policy.Hash(badLimit), Config: badLimit}, nil, nil)
}

func writePolicy(out, name string, rev policy.Revision, apps []string, flows []flowSpec) error {
	if apps == nil {
		apps = []string{}
	}
	if flows == nil {
		flows = []flowSpec{}
	}
	summary := policySummary{
		ShareTargets: []shareTargetView{},
		Predictions:  map[string]policy.Prediction{},
		Decisions:    []decisionView{},
	}
	p, err := policy.Compile(rev)
	if err != nil {
		summary.Error = err.Error()
	} else {
		summary.OK = true
		summary.N = rev.N
		summary.Hash = rev.Hash
		summary.AutoBalance = p.AutoBalance()
		summary.IPv6 = p.IPv6()
		summary.Named = p.Named()
		summary.AppLimits = p.AppLimits()
		for _, target := range p.ShareTargets() {
			summary.ShareTargets = append(summary.ShareTargets, shareTargetView{Lane: target.Lane, Line: target.Line, Weight: target.Weight})
		}
		for _, app := range apps {
			summary.Predictions[app] = p.Predict(app)
		}
		for _, flow := range flows {
			owner := platform.Owner{AppID: flow.App}
			to := policy.Destination{Name: flow.Name}
			if flow.Destination != "" {
				to.AddrPort = netip.MustParseAddrPort(flow.Destination)
			}
			decision, combined, decideErr := p.DecideWith(owner, flow.SourcePort, flow.IPv6, to, flow.K, nil)
			view := decisionView{
				AppID: flow.App, SourcePort: flow.SourcePort, IPv6: flow.IPv6,
				Destination: flow.Destination, Name: flow.Name, K: flow.K, Combined: combined,
			}
			if decideErr != nil {
				view.Error = decideErr.Error()
			} else {
				view.Decision = &decision
			}
			summary.Decisions = append(summary.Decisions, view)
		}
	}
	return writeFixture(out, "policy", name, envelope{
		Operation: "compile_policy",
		Input: map[string]any{
			"revision":    rev,
			"predictApps": apps,
			"flows":       flows,
		},
		Expected: summary,
	})
}

// ------------------------------------------------------------ usage

func usageFixtures(out string) error {
	loc, err := time.LoadLocation("Asia/Kathmandu")
	if err != nil {
		return err
	}
	dayCap := &lines.Cap{Bytes: 1000, Period: "day"}
	monthCap := &lines.Cap{Bytes: 1000, Period: "month", ResetDay: 15}
	times := []string{"2026-12-22T18:20:00Z", "2027-01-05T10:00:00Z"}
	type periodCheck struct {
		Now        int64 `json:"now"`
		DayStart   int64 `json:"dayStart"`
		MonthStart int64 `json:"monthStart"`
	}
	checks := []periodCheck{}
	for _, text := range times {
		at, err := time.Parse(time.RFC3339, text)
		if err != nil {
			return err
		}
		ms := at.UnixMilli()
		checks = append(checks, periodCheck{
			Now:        ms,
			DayStart:   usage.PeriodStart(dayCap, ms, loc),
			MonthStart: usage.PeriodStart(monthCap, ms, loc),
		})
	}
	if err := writeFixture(out, "usage", "fractional_day", envelope{
		Operation: "period_start",
		Input: map[string]any{
			"location": "Asia/Kathmandu",
			"dayCap":   dayCap,
			"monthCap": monthCap,
			"times":    times,
		},
		Expected: checks,
	}); err != nil {
		return err
	}

	base := time.Date(2026, 12, 22, 12, 0, 0, 0, time.UTC)
	history := usage.NewHistory(time.UTC)
	events := []map[string]any{}
	for daysBack := 40; daysBack >= 0; daysBack-- {
		at := base.AddDate(0, 0, -daysBack).UnixMilli()
		for _, reading := range []struct {
			at     int64
			rx, tx float64
		}{{at, 0, 0}, {at + 1000, 10, 5}} {
			history.RecordLines(reading.at, map[string]usage.Counter{"a1": {RX: reading.rx, TX: reading.tx}})
			events = append(events, map[string]any{
				"at":       reading.at,
				"counters": map[string]any{"a1": map[string]any{"rx": reading.rx, "tx": reading.tx}},
			})
		}
	}
	viewAt := base.UnixMilli() + 2000
	if err := writeFixture(out, "usage", "retention_boundary", envelope{
		Operation: "history_view",
		Input: map[string]any{
			"location": "UTC",
			"events":   events,
			"viewAt":   viewAt,
		},
		Expected: history.View(viewAt),
	}); err != nil {
		return err
	}

	u := usage.New(time.UTC)
	items := []lines.Line{{ID: "a1"}, {ID: "b2"}}
	rates := map[string]any{"a1": float64(4 * 1024 * 1024), "b2": float64(1 * 1024 * 1024)}
	readings := []map[string]any{{"now": base.UnixMilli(), "rates": rates}}
	for _, reading := range readings {
		at := reading["now"].(int64)
		rateMap := reading["rates"].(map[string]any)
		u.Ingest(items, func(lines.Line) *usage.Counter { return nil }, func(line lines.Line) *float64 {
			value := rateMap[line.ID].(float64)
			return &value
		}, at)
	}
	return writeFixture(out, "usage", "auto_weights_two_lines", envelope{
		Operation: "auto_weights",
		Input: map[string]any{
			"lines":    []map[string]any{{"id": "a1"}, {"id": "b2"}},
			"readings": readings,
		},
		Expected: u.AutoWeights(items),
	})
}

// ------------------------------------------------------------ settings

func settingsFixtures(out string) error {
	fixedNow := time.Date(2026, 12, 22, 12, 0, 0, 0, time.UTC)
	cases := []struct {
		name, file, backup string
	}{
		{
			name: "valid_file",
			file: `{
  "lines": [{"id": "a1", "alias": "Ethernet", "label": "Cable"}],
  "appLines": {"C:\\Games\\Alpha.exe": "a1"},
  "combine": true,
  "combineMode": "manual",
  "theme": "dark",
  "probeTargets": ["9.9.9.9:443"],
  "checkForUpdates": false
}`,
		},
		{
			name: "unknown_key",
			file: `{
  "combine": true,
  "theme": "light",
  "futureSetting": {"enabled": true, "days": 7}
}`,
		},
		{
			name:   "truncated_with_backup",
			file:   `{"lines":[{"id":"a1"`,
			backup: `{"combine":true,"theme":"dark","futureSetting":"kept from backup"}`,
		},
	}
	for _, testCase := range cases {
		dir, err := os.MkdirTemp("", "routex-fixture-*")
		if err != nil {
			return err
		}
		err = func() error {
			defer os.RemoveAll(dir)
			store := settings.New(dir, settings.Options{
				Now: func() time.Time { return fixedNow },
				ID:  func() string { return "fixedid" },
			})
			if err := os.WriteFile(store.File, []byte(testCase.file), 0o600); err != nil {
				return err
			}
			if testCase.backup != "" {
				if err := os.WriteFile(store.File+".bak", []byte(testCase.backup), 0o600); err != nil {
					return err
				}
			}
			values, err := store.Load()
			if err != nil {
				return err
			}
			recovery := store.Recovery
			if recovery != nil && recovery.SavedAs != nil {
				relative, err := filepath.Rel(dir, *recovery.SavedAs)
				if err != nil {
					return err
				}
				copy := *recovery
				copy.SavedAs = &relative
				recovery = &copy
			}
			input := map[string]any{"file": testCase.file}
			if testCase.backup != "" {
				input["backup"] = testCase.backup
			}
			return writeFixture(out, "settings", testCase.name, envelope{
				Operation: "load_settings",
				Input:     input,
				Expected:  map[string]any{"values": values, "recovery": recovery},
			})
		}()
		if err != nil {
			return fmt.Errorf("%s: %w", testCase.name, err)
		}
	}
	return nil
}
