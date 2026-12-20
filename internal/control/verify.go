package control

import (
	"context"
	"strings"

	"github.com/Rishabh-arc/RouteX/internal/apps"
	js "github.com/Rishabh-arc/RouteX/internal/jsvalue"
)

// Verify answers what each app's open connections really use. For every flow
// the engine reports, it names the local address the socket was bound to, the
// Windows adapter that owns that address, and the line the app was assigned.
// A dropdown choosing Wi-Fi is not proof; a source address on the Wi-Fi
// adapter is. It also reports connections that go around routing. It changes
// nothing.
func (c *Core) Verify(ctx context.Context) (map[string]any, error) {
	connections, err := c.op.Engine.Connections(ctx)
	if err != nil {
		return nil, err
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	s := c.op.Engine.Snapshot()
	byAddr := map[string]string{}
	adapters := []any{}
	for _, a := range c.adapters {
		alias := js.Text(a["alias"])
		for _, ip := range array(a["ipv4s"]) {
			if text := js.Text(ip); text != "" {
				byAddr[text] = alias
			}
		}
		if text := js.Text(a["ipv4"]); text != "" {
			byAddr[text] = alias
		}
		if a["connected"] == true {
			adapters = append(adapters, map[string]any{
				"alias": alias, "kind": a["kind"], "ipv4s": a["ipv4s"],
				"gateway": a["gateway"], "description": a["description"],
			})
		}
	}
	items := c.itemsLocked()
	lineLabel := map[string]string{}
	lineAlias := map[string]string{}
	mainID := ""
	if len(items) > 0 {
		mainID = items[0].ID
	}
	for _, l := range items {
		lineLabel[l.ID] = l.Label
		lineAlias[l.ID] = l.Alias
	}
	// With combine on, an app without a pin sends new connections over every
	// sharing line. Each sharing adapter is then a correct result.
	combine := s.Policy.Combine && len(s.Policy.Shares) >= 2
	sharedAlias := map[string]bool{}
	for _, share := range s.Policy.Shares {
		if alias := lineAlias[share.ID]; alias != "" {
			sharedAlias[strings.ToLower(alias)] = true
		}
	}
	type appVerify struct {
		key, path, name, assigned, assignedAlias string
		shared                                   bool
		rows                                     []map[string]any
		matched, mismatched, unknown             int
	}
	found := map[string]*appVerify{}
	order := []string{}
	for _, v := range connections {
		path := v.Metadata.ProcessPath
		if path == "" {
			path = v.AppID
		}
		key := c.appKey(path)
		av := found[key]
		if av == nil {
			row := c.describeLocked(path, "")
			av = &appVerify{key: key, path: path, name: js.Text(row["name"])}
			assigned := ""
			for _, p := range c.pinsLocked() {
				if c.appKey(p.Path) == key {
					assigned = p.LineID
				}
			}
			if assigned == "" && combine && len(sharedAlias) > 0 {
				// No pin and Combine is on: any sharing line is correct.
				av.assigned = "Combine (all lines)"
				av.shared = true
			} else {
				if assigned == "" {
					assigned = mainID
				}
				av.assigned = lineLabel[assigned]
				av.assignedAlias = lineAlias[assigned]
			}
			found[key] = av
			order = append(order, key)
		}
		adapter := ""
		if v.Source != "" {
			adapter = byAddr[v.Source]
		}
		lineID := v.Line
		if lineID == "" {
			if l := apps.ConnectionLine(&v.Connection); l != nil {
				lineID = *l
			}
		}
		unknown := adapter == ""
		match := false
		if av.shared {
			match = sharedAlias[strings.ToLower(adapter)]
		} else if !unknown {
			match = av.assignedAlias != "" && strings.EqualFold(adapter, av.assignedAlias)
		}
		switch {
		case match:
			av.matched++
		case unknown:
			av.unknown++
		default:
			av.mismatched++
		}
		av.rows = append(av.rows, map[string]any{
			"id": v.ID, "protocol": v.Protocol, "source": v.Source, "destination": v.Destination,
			"adapter": adapter, "line": lineLabel[lineID], "lineId": lineID, "match": match,
			"unknown": unknown, "shared": av.shared,
			"tcp": v.TCP, "down": v.Download, "up": v.Upload,
		})
	}
	rows := []any{}
	for _, key := range order {
		av := found[key]
		bypass := 0
		bypassLines := map[string]int{}
		if o := c.outside.Get(av.key); o != nil {
			bypass = o.Connections
			for _, id := range o.IDs {
				label := lineLabel[id.Line]
				if label == "" {
					label = id.Line
				}
				bypassLines[label]++
			}
		}
		rows = append(rows, map[string]any{
			"key": av.key, "path": av.path, "name": av.name,
			"assigned": av.assigned, "assignedAlias": av.assignedAlias,
			"ok": av.mismatched == 0 && av.matched > 0, "matched": av.matched,
			"mismatched": av.mismatched, "unknown": av.unknown, "shared": av.shared, "connections": av.rows,
			"bypass": bypass, "bypassLines": bypassLines,
		})
	}
	return map[string]any{
		"routing": s.Status == "on", "main": mainID, "combine": combine,
		"adapters": adapters, "apps": rows,
	}, nil
}

// RestartRouting stops routing and starts it again with the current settings.
// The window uses it after the person picks a line, so the engine reads the
// new line bindings from scratch.
func (c *Core) RestartRouting(ctx context.Context) error {
	if err := c.Routing(ctx, false); err != nil {
		return err
	}
	return c.Routing(ctx, true)
}
