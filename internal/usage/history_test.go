package usage

import (
	"testing"
	"time"
)

func TestHistoryRecordsLineDeltasAndKeepsOneMonth(t *testing.T) {
	loc := time.UTC
	h := NewHistory(loc)
	now := time.Date(2026, 12, 22, 12, 0, 0, 0, loc).UnixMilli()
	h.RecordLines(now, map[string]Counter{"a1": {RX: 1000, TX: 200}})
	if got := h.View(now).Days["2026-12-22"].Lines["a1"]; got != (Traffic{}) {
		t.Fatalf("first reading counted as traffic: %+v", got)
	}
	h.RecordLines(now+1000, map[string]Counter{"a1": {RX: 1600, TX: 250}})
	got := h.View(now + 1000).Days["2026-12-22"].Lines["a1"]
	if got.Down != 600 || got.Up != 50 {
		t.Fatalf("delta = %+v, want down 600 up 50", got)
	}
	// A lower reading means the adapter counter restarted: the new reading is new.
	h.RecordLines(now+2000, map[string]Counter{"a1": {RX: 30, TX: 5}})
	got = h.View(now + 2000).Days["2026-12-22"].Lines["a1"]
	if got.Down != 630 || got.Up != 55 {
		t.Fatalf("reset delta = %+v, want down 630 up 55", got)
	}
	for day := 1; day <= 40; day++ {
		at := time.Date(2026, 12, 22, 12, 0, 0, 0, loc).AddDate(0, 0, -day).UnixMilli()
		h.RecordLines(at, map[string]Counter{"a1": {RX: 10, TX: 0}})
		h.RecordLines(at+1000, map[string]Counter{"a1": {RX: 20, TX: 0}})
	}
	view := h.View(now + 2000)
	if len(view.Days) != HistoryRetentionDays {
		t.Fatalf("kept %d days, want %d", len(view.Days), HistoryRetentionDays)
	}
	if _, ok := view.Days["2026-11-21"]; ok {
		t.Fatal("kept the day before the 31-day window")
	}
	if _, ok := view.Days["2026-11-22"]; !ok {
		t.Fatal("dropped the oldest day inside the window")
	}
}

func TestHistoryRecordsRoutedAppGenerations(t *testing.T) {
	h := NewHistory(time.UTC)
	now := time.Date(2026, 12, 22, 8, 0, 0, 0, time.UTC).UnixMilli()
	h.RecordApps(now, "i1", map[string]RoutedCounter{"app": {Up: 100, Down: 200, Generation: "g1"}})
	h.RecordApps(now+1000, "i1", map[string]RoutedCounter{"app": {Up: 130, Down: 260, Generation: "g1"}})
	got := h.View(now + 1000).Days["2026-12-22"].Apps["app"]
	if got.Up != 130 || got.Down != 260 {
		t.Fatalf("same generation = %+v, want up 130 down 260", got)
	}
	h.RecordApps(now+2000, "i1", map[string]RoutedCounter{"app": {Up: 10, Down: 20, Generation: "g2"}})
	got = h.View(now + 2000).Days["2026-12-22"].Apps["app"]
	if got.Up != 140 || got.Down != 280 {
		t.Fatalf("new generation = %+v, want up 140 down 280", got)
	}
	h.RecordApps(now+3000, "i2", map[string]RoutedCounter{"app": {Up: 7, Down: 9, Generation: "g2"}})
	got = h.View(now + 3000).Days["2026-12-22"].Apps["app"]
	if got.Up != 147 || got.Down != 289 {
		t.Fatalf("new instance = %+v, want up 147 down 289", got)
	}
}

func TestHistoryRoundTripKeepsMarksAndDays(t *testing.T) {
	h := NewHistory(time.UTC)
	now := time.Date(2026, 12, 22, 8, 0, 0, 0, time.UTC).UnixMilli()
	h.RecordLines(now, map[string]Counter{"a1": {RX: 100, TX: 10}})
	h.RecordLines(now+1000, map[string]Counter{"a1": {RX: 150, TX: 20}})
	data, version, dirty := h.SaveSnapshot(now + 1000)
	if !dirty || version == 0 {
		t.Fatal("changed history reported clean")
	}
	h.MarkSaved(version)
	if _, _, dirty := h.SaveSnapshot(now + 1000); dirty {
		t.Fatal("saved history still reported dirty")
	}
	loaded := NewHistory(time.UTC)
	if !loaded.Load(data) {
		t.Fatal("load failed")
	}
	loaded.RecordLines(now+2000, map[string]Counter{"a1": {RX: 200, TX: 25}})
	got := loaded.View(now + 2000).Days["2026-12-22"].Lines["a1"]
	if got.Down != 100 || got.Up != 15 {
		t.Fatalf("after reload = %+v, want down 100 up 15", got)
	}
}
