package control

import (
	"path/filepath"

	"github.com/Rishabh-arc/RouteX/internal/settings"
	"github.com/Rishabh-arc/RouteX/internal/usage"
)

func (c *Core) loadHistory() {
	if c.history == nil || c.op.IO.Files == nil || c.op.UserDir == "" {
		return
	}
	b, err := c.op.IO.Files.ReadFile(filepath.Join(c.op.UserDir, usage.HistoryFile))
	if err != nil {
		return
	}
	if !c.history.Load(b) {
		c.log("data use history is damaged; starting a new one")
	}
}

// SaveHistory writes the daily history when it changed. It is separate from
// usage.json so existing accounting and replay contracts keep their shape.
func (c *Core) SaveHistory() error {
	if c.history == nil || c.op.IO.Files == nil || c.op.UserDir == "" {
		return nil
	}
	c.historyWrite.Lock()
	defer c.historyWrite.Unlock()
	data, version, dirty := c.history.SaveSnapshot(c.now())
	if !dirty {
		return nil
	}
	if err := settings.AtomicWrite(filepath.Join(c.op.UserDir, usage.HistoryFile), data, c.op.IO); err != nil {
		return err
	}
	c.history.MarkSaved(version)
	return nil
}

// HistoryData returns the last month of daily adapter and app traffic.
func (c *Core) HistoryData() any {
	if c.history == nil {
		return usage.HistoryView{Days: map[string]usage.HistoryDay{}}
	}
	view := c.history.View(c.now())
	c.mu.Lock()
	for key, day := range view.Days {
		for id, app := range day.Apps {
			if info := c.info[id]; info != nil {
				if name := info["name"]; name != nil {
					if text, ok := name.(string); ok && text != "" {
						app.Name = text
					}
				}
			}
			if app.Path == "" {
				app.Path = id
			}
			day.Apps[id] = app
		}
		view.Days[key] = day
	}
	c.mu.Unlock()
	return view
}
