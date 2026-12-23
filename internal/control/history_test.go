package control

import (
	"context"
	"encoding/json"
	"path/filepath"
	"testing"
	"time"

	"github.com/Rishabh-arc/RouteX/internal/usage"
)

func TestHistoryEndpointAndPersistence(t *testing.T) {
	base, _, clock, files := testCore(t, map[string]any{"lines": testLines()})
	op := base.op
	op.History = true
	c, err := New(context.Background(), op)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(c.cancel)
	now := clock.Now().UnixMilli()
	appKey := "c:/apps/game.exe"
	c.history.RecordLines(now, map[string]usage.Counter{"a1": {RX: 100, TX: 20}})
	c.history.RecordLines(now+1000, map[string]usage.Counter{"a1": {RX: 200, TX: 30}})
	c.history.RecordApps(now+1000, "engine-1", map[string]usage.RoutedCounter{
		appKey: {Up: 50, Down: 100, Generation: "g1"},
	})
	action, err := c.Action(context.Background(), "GET", "/api/history", nil)
	if err != nil {
		t.Fatal(err)
	}
	raw, err := json.Marshal(action)
	if err != nil {
		t.Fatal(err)
	}
	var view usage.HistoryView
	if err := json.Unmarshal(raw, &view); err != nil {
		t.Fatal(err)
	}
	day := view.Days[time.UnixMilli(now+1000).In(time.UTC).Format("2006-01-02")]
	if day.Lines["a1"].Down != 100 || day.Lines["a1"].Up != 10 {
		t.Fatalf("line history = %+v", day.Lines["a1"])
	}
	if day.Apps[appKey].Down != 100 || day.Apps[appKey].Up != 50 {
		t.Fatalf("app history = %+v", day.Apps[appKey])
	}
	if err := c.SaveHistory(); err != nil {
		t.Fatal(err)
	}
	if _, err := files.ReadFile(filepath.Join("/test", usage.HistoryFile)); err != nil {
		t.Fatalf("history file was not written: %v", err)
	}
	c2, err := New(context.Background(), op)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(c2.cancel)
	reloaded, err := c2.Action(context.Background(), "GET", "/api/history", nil)
	if err != nil {
		t.Fatal(err)
	}
	raw, _ = json.Marshal(reloaded)
	var after usage.HistoryView
	if err := json.Unmarshal(raw, &after); err != nil {
		t.Fatal(err)
	}
	day = after.Days[time.UnixMilli(now+1000).In(time.UTC).Format("2006-01-02")]
	if day.Lines["a1"].Down != 100 || day.Apps[appKey].Down != 100 {
		t.Fatalf("reloaded history = %+v", day)
	}
}
