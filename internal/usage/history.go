package usage

import (
	"encoding/json"
	"math"
	"sync"
	"time"
)

// HistoryFile is the durable daily traffic history next to usage.json.
const HistoryFile = "usage-history.json"

// HistoryRetentionDays is how many local calendar days stay in the list:
// today and the 30 days before it.
const HistoryRetentionDays = 31

type Traffic struct {
	Up   uint64 `json:"up"`
	Down uint64 `json:"down"`
}

type HistoryApp struct {
	Name string `json:"name,omitempty"`
	Path string `json:"path,omitempty"`
	Up   uint64 `json:"up"`
	Down uint64 `json:"down"`
}

type HistoryDay struct {
	Lines map[string]Traffic    `json:"lines"`
	Apps  map[string]HistoryApp `json:"apps"`
}

// HistoryView is the shape returned by GET /api/history.
type HistoryView struct {
	Days map[string]HistoryDay `json:"days"`
}

// History keeps one month of daily adapter and app traffic. Line counters come
// from the adapter meter; app counters come from the engine's exact routed
// totals. Marks make each reading a delta, so a saved month survives restarts
// without counting the same bytes twice.
type History struct {
	mu          sync.Mutex
	loc         *time.Location
	version     uint64
	saved       uint64
	Days        map[string]*HistoryDay   `json:"days"`
	LineMarks   map[string]Counter       `json:"lineMarks,omitempty"`
	AppMarks    map[string]RoutedCounter `json:"appMarks,omitempty"`
	AppInstance string                   `json:"appInstance,omitempty"`
}

func NewHistory(loc *time.Location) *History {
	if loc == nil {
		loc = time.Local
	}
	return &History{
		loc:       loc,
		Days:      map[string]*HistoryDay{},
		LineMarks: map[string]Counter{},
		AppMarks:  map[string]RoutedCounter{},
	}
}

func (h *History) Load(data []byte) bool {
	if h == nil {
		return false
	}
	var saved History
	if err := json.Unmarshal(data, &saved); err != nil {
		return false
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	h.Days = saved.Days
	if h.Days == nil {
		h.Days = map[string]*HistoryDay{}
	}
	for key, day := range h.Days {
		if day == nil {
			delete(h.Days, key)
			continue
		}
		if day.Lines == nil {
			day.Lines = map[string]Traffic{}
		}
		if day.Apps == nil {
			day.Apps = map[string]HistoryApp{}
		}
	}
	h.LineMarks = saved.LineMarks
	if h.LineMarks == nil {
		h.LineMarks = map[string]Counter{}
	}
	h.AppMarks = saved.AppMarks
	if h.AppMarks == nil {
		h.AppMarks = map[string]RoutedCounter{}
	}
	h.AppInstance = saved.AppInstance
	h.version++
	h.saved = h.version
	return true
}

func (h *History) dateKey(now int64) string {
	return time.UnixMilli(now).In(h.loc).Format("2006-01-02")
}

func (h *History) pruneLocked(now int64) {
	cutoff := time.UnixMilli(now).In(h.loc).AddDate(0, 0, -(HistoryRetentionDays - 1)).Format("2006-01-02")
	for key := range h.Days {
		if _, err := time.Parse("2006-01-02", key); err != nil || key < cutoff {
			delete(h.Days, key)
		}
	}
}

func (h *History) dayLocked(now int64) *HistoryDay {
	h.pruneLocked(now)
	key := h.dateKey(now)
	day := h.Days[key]
	if day == nil {
		day = &HistoryDay{Lines: map[string]Traffic{}, Apps: map[string]HistoryApp{}}
		h.Days[key] = day
	}
	return day
}

func whole(v float64) uint64 {
	if math.IsNaN(v) || math.IsInf(v, 0) || v <= 0 {
		return 0
	}
	if v >= math.MaxUint64 {
		return math.MaxUint64
	}
	return uint64(v)
}

func addTraffic(a *Traffic, up, down uint64) {
	if math.MaxUint64-a.Up < up {
		a.Up = math.MaxUint64
	} else {
		a.Up += up
	}
	if math.MaxUint64-a.Down < down {
		a.Down = math.MaxUint64
	} else {
		a.Down += down
	}
}

// RecordLines adds the traffic since the last line reading to today's record.
// RX is download and TX is upload. A missing mark only starts tracking; a
// lower reading means the adapter counter restarted, so the whole reading is
// new.
func (h *History) RecordLines(now int64, counters map[string]Counter) {
	if h == nil || len(counters) == 0 {
		return
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	changed := false
	for id, counter := range counters {
		var up, down uint64
		if before, ok := h.LineMarks[id]; ok {
			rx, tx := counter.RX-before.RX, counter.TX-before.TX
			if rx < 0 {
				rx = counter.RX
			}
			if tx < 0 {
				tx = counter.TX
			}
			up, down = whole(tx), whole(rx)
		}
		if !sameCounter(h.LineMarks[id], counter) {
			changed = true
		}
		h.LineMarks[id] = counter
		if up == 0 && down == 0 {
			continue
		}
		day := h.dayLocked(now)
		t := day.Lines[id]
		addTraffic(&t, up, down)
		day.Lines[id] = t
	}
	if changed {
		h.version++
	}
}

func sameCounter(a, b Counter) bool {
	return a.RX == b.RX && a.TX == b.TX
}

// RecordApps adds the newly routed bytes for each app to today's record using
// the engine's generation marks, the same way Routed.Absorb does.
func (h *History) RecordApps(now int64, instance string, counters map[string]RoutedCounter) {
	if h == nil {
		return
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.AppInstance != instance {
		h.AppInstance = instance
		h.AppMarks = map[string]RoutedCounter{}
		h.version++
	}
	changed := false
	for id, counter := range counters {
		before, ok := h.AppMarks[id]
		var up, down uint64
		if ok && before.Generation == counter.Generation && counter.Generation != "" {
			up = counter.Up - min(counter.Up, before.Up)
			down = counter.Down - min(counter.Down, before.Down)
		} else {
			up, down = counter.Up, counter.Down
		}
		if before != counter {
			changed = true
		}
		h.AppMarks[id] = counter
		if up == 0 && down == 0 {
			continue
		}
		day := h.dayLocked(now)
		a := day.Apps[id]
		if a.Path == "" {
			a.Path = id
		}
		if math.MaxUint64-a.Up < up {
			a.Up = math.MaxUint64
		} else {
			a.Up += up
		}
		if math.MaxUint64-a.Down < down {
			a.Down = math.MaxUint64
		} else {
			a.Down += down
		}
		day.Apps[id] = a
	}
	if changed {
		h.version++
	}
}

// SetAppNames remembers readable names so history stays useful after an app
// is no longer listed in the live state.
func (h *History) SetAppNames(names map[string]HistoryApp) {
	if h == nil || len(names) == 0 {
		return
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	changed := false
	for key, away := range h.Days {
		for id, app := range away.Apps {
			name, ok := names[id]
			if !ok || (app.Name == name.Name && app.Path == name.Path) {
				continue
			}
			app.Name, app.Path = name.Name, name.Path
			away.Apps[id] = app
			changed = true
		}
		h.Days[key] = away
	}
	if changed {
		h.version++
	}
}

// SaveSnapshot returns the encoded history only when it changed since the
// last MarkSaved.
func (h *History) SaveSnapshot(now int64) ([]byte, uint64, bool) {
	if h == nil {
		return nil, 0, false
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.version == h.saved {
		return nil, h.version, false
	}
	h.pruneLocked(now)
	data, err := json.Marshal(h)
	if err != nil {
		return nil, h.version, false
	}
	return data, h.version, true
}

func (h *History) MarkSaved(version uint64) {
	if h == nil {
		return
	}
	h.mu.Lock()
	if version > h.saved {
		h.saved = version
	}
	h.mu.Unlock()
}

func (h *History) View(now int64) HistoryView {
	view := HistoryView{Days: map[string]HistoryDay{}}
	if h == nil {
		return view
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	h.pruneLocked(now)
	for key, day := range h.Days {
		out := HistoryDay{Lines: map[string]Traffic{}, Apps: map[string]HistoryApp{}}
		for id, value := range day.Lines {
			out.Lines[id] = value
		}
		for id, value := range day.Apps {
			out.Apps[id] = value
		}
		view.Days[key] = out
	}
	return view
}
