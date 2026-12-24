// Command export-protocol-fixtures records Go engine protocol frames for the
// Rust codec parity tests. Run from the repository root:
//
//	go run scripts/export-protocol-fixtures.go
package main

import (
	"encoding/json"
	"fmt"
	"net/netip"
	"os"
	"path/filepath"
	"time"

	"github.com/Rishabh-arc/RouteX/internal/engine/flows"
	"github.com/Rishabh-arc/RouteX/internal/engine/platform"
	"github.com/Rishabh-arc/RouteX/internal/engine/policy"
	"github.com/Rishabh-arc/RouteX/internal/engine/protocol"
)

type fixture struct {
	Name   string `json:"name"`
	Kind   string `json:"kind"`
	Method string `json:"method,omitempty"`
	Frame  string `json:"frame"`
}

func main() {
	var fixtures []fixture
	addRequest := func(name string, r protocol.Request) {
		b, err := json.Marshal(r)
		if err != nil {
			panic(err)
		}
		fixtures = append(fixtures, fixture{Name: name, Kind: "request", Method: r.Method, Frame: string(b) + "\n"})
	}
	addReply := func(name, method string, r protocol.Reply) {
		b, err := json.Marshal(r)
		if err != nil {
			panic(err)
		}
		fixtures = append(fixtures, fixture{Name: name, Kind: "reply", Method: method, Frame: string(b) + "\n"})
	}

	config := policy.Config{
		Lines: []platform.Line{
			{ID: "A", Interface: "Ethernet", Addresses: []netip.Addr{netip.MustParseAddr("198.18.0.2")}},
			{ID: "B", Interface: "Wi-Fi", Addresses: []netip.Addr{}},
		},
		AppLines:     map[string]string{"c:\\apps\\game.exe": "A"},
		BlockedApps:  []string{"c:\\apps\\blocked.exe"},
		AppLimits:    map[string]policy.AppLimit{"c:\\apps\\slow.exe": {Down: 50000, Up: 20000}},
		Combine:      true,
		AutoBalance:  true,
		Shares:       map[string]uint64{"A": 500000, "B": 500000},
		Lanes:        map[string]string{"A": "A", "B": "B"},
		Blocked:      []string{},
		IPv6:         true,
	}
	revision := policy.Revision{N: 7, Hash: policy.Hash(config), Config: config}
	nextConfig := config
	nextConfig.IPv6 = false
	nextRevision := policy.Revision{N: 8, Hash: policy.Hash(nextConfig), Config: nextConfig}
	selector := flows.Selector{IDs: []uint64{7, 8}, Line: "A", App: "c:\\apps\\game.exe", Source: netip.MustParseAddr("198.18.0.2")}
	selector.OutsideOnly = false
	proxyTest := &protocol.ProxyTestSpec{
		Line:     platform.ProxyLine{Protocol: "socks5", Server: "127.0.0.1:1080", Carrier: "local"},
		Username: "user",
		Password: "pass",
		Target:   "example.com:443",
	}

	addRequest("hello_request", protocol.Request{ID: "hello-1", Method: "hello"})
	addRequest("attach_request", protocol.Request{ID: "attach-1", Method: "attach", Instance: "inst-1", Epoch: 0})
	addRequest("start_request", protocol.Request{ID: "start-1", Method: "start", Instance: "inst-1", Epoch: 1, Revision: &revision})
	addRequest("apply_request", protocol.Request{ID: "apply-1", Method: "apply", Instance: "inst-1", Epoch: 1, Revision: &nextRevision})
	addRequest("stop_request", protocol.Request{ID: "stop-1", Method: "stop", Instance: "inst-1", Epoch: 1})
	addRequest("closeFlows_request", protocol.Request{ID: "close-1", Method: "closeFlows", Instance: "inst-1", Epoch: 1, OpID: "closure-1", Selector: selector, StartedBefore: 42})
	addRequest("ackTotals_request", protocol.Request{ID: "ack-1", Method: "ackTotals", Instance: "inst-1", Epoch: 1, OpID: "ack-op-1", Receipt: "receipt-1"})
	addRequest("setProxyCredentials_request", protocol.Request{ID: "creds-1", Method: "setProxyCredentials", Instance: "inst-1", Epoch: 1, Credentials: map[string]protocol.ProxyCredential{"proxy-A": {Username: "user", Password: "pass"}}})
	addRequest("testProxy_request", protocol.Request{ID: "testproxy-1", Method: "testProxy", Instance: "inst-1", Epoch: 1, OpID: "testproxy-op-1", Listen: "127.0.0.1:0"})
	addRequest("testFault_request", protocol.Request{ID: "fault-1", Method: "testFault", Instance: "inst-1", Epoch: 1, OpID: "fault-op-1", Fault: json.RawMessage(`{"kind":"crash"}`)})
	addRequest("testProxyLine_request", protocol.Request{ID: "testline-1", Method: "testProxyLine", Instance: "inst-1", Epoch: 1, ProxyTest: proxyTest})
	addRequest("renew_request", protocol.Request{ID: "renew-1", Method: "renew", Instance: "inst-1", Epoch: 1})
	addRequest("version_request", protocol.Request{ID: "version-1", Method: "version", Instance: "inst-1", Epoch: 1})
	addRequest("status_request", protocol.Request{ID: "status-1", Method: "status", Instance: "inst-1", Epoch: 1})
	addRequest("flows_request", protocol.Request{ID: "flows-1", Method: "flows", Instance: "inst-1", Epoch: 1, Cursor: "cursor-1"})
	addRequest("flows_all_request", protocol.Request{ID: "flows-all-1", Method: "flows", Instance: "inst-1", Epoch: 1, Cursor: "cursor-2", All: true})
	addRequest("totals_request", protocol.Request{ID: "totals-1", Method: "totals", Instance: "inst-1", Epoch: 1, Cursor: "totals-1"})
	addRequest("stats_request", protocol.Request{ID: "stats-1", Method: "stats", Instance: "inst-1", Epoch: 1})
	addRequest("predict_request", protocol.Request{ID: "predict-1", Method: "predict", Instance: "inst-1", Epoch: 1, App: "c:\\apps\\game.exe"})
	addRequest("probe_request", protocol.Request{ID: "probe-1", Method: "probe", Instance: "inst-1", Epoch: 1, Line: "A", Operator: "download", Target: "1.1.1.1:443", Quick: true, Custom: true})

	started := time.Date(2026, 12, 24, 7, 30, 0, 0, time.UTC)
	addReply("hello_reply", "hello", protocol.Reply{ID: "hello-1", Result: map[string]any{
		"version":          "1.3.0",
		"engineInstanceId": "inst-1",
		"status": map[string]any{
			"engineInstanceId": "inst-1", "pid": 1234, "status": "off",
			"startedAt": "0001-01-01T00:00:00Z", "appliedRevision": nil,
		},
		"epoch": uint64(2),
		"capabilities": []string{"tcp", "udp-nat", "revisions", "snapshots", "lease", "status", "paged-totals", "totals-ack"},
	}})
	addReply("attach_reply", "attach", protocol.Reply{ID: "attach-1", Result: map[string]any{"epoch": uint64(3), "leaseSeconds": 30}})
	addReply("start_reply", "start", protocol.Reply{ID: "start-1", Result: policy.Applied{N: revision.N, Hash: revision.Hash, Point: 9}})
	addReply("apply_reply", "apply", protocol.Reply{ID: "apply-1", Result: policy.Applied{N: nextRevision.N, Hash: nextRevision.Hash, Point: 10}})
	addReply("stop_reply", "stop", protocol.Reply{ID: "stop-1", Result: true})
	addReply("closeFlows_reply", "closeFlows", protocol.Reply{ID: "close-1", Result: flows.CloseResult{Closed: 2, Failed: 1, Gone: 3}})
	addReply("ackTotals_reply", "ackTotals", protocol.Reply{ID: "ack-1", Result: map[string]any{"apps": 4, "lines": 5}})
	addReply("setProxyCredentials_reply", "setProxyCredentials", protocol.Reply{ID: "creds-1", Result: true})
	addReply("testProxy_reply", "testProxy", protocol.Reply{ID: "testproxy-1", Result: map[string]any{"ok": true}})
	addReply("testFault_reply", "testFault", protocol.Reply{ID: "fault-1", Result: map[string]any{"fault": "accepted"}})
	addReply("testProxyLine_reply", "testProxyLine", protocol.Reply{ID: "testline-1", Result: map[string]any{"ok": true, "latencyMs": 12.5}})
	addReply("renew_reply", "renew", protocol.Reply{ID: "renew-1", Result: true})
	addReply("version_reply", "version", protocol.Reply{ID: "version-1", Result: "1.3.0"})
	addReply("status_reply", "status", protocol.Reply{ID: "status-1", Result: map[string]any{
		"engineInstanceId": "inst-1", "pid": 1234, "status": "on", "startedAt": started.Format(time.RFC3339Nano),
		"appliedRevision": map[string]any{"n": revision.N, "hash": revision.Hash, "point": 9},
	}})
	flowItems := make([]map[string]any, 0, 250)
	for i := 0; i < 250; i++ {
		flowItems = append(flowItems, map[string]any{
			"id": i + 1, "epoch": 1, "start": started.Format(time.RFC3339Nano), "point": 9,
			"app": map[string]any{"path": "c:\\apps\\game.exe", "appId": "game.exe"},
			"protocol": "tcp", "source": "198.18.0.2:40000", "destination": "203.0.113.2:443",
			"physicalSource": "198.18.0.2", "line": "A", "lane": "A", "up": 100, "down": 200,
		})
	}
	addReply("flows_reply", "flows", protocol.Reply{ID: "flows-1", Result: map[string]any{"flows": flowItems[:1], "cursor": "next", "counted": map[string]any{"flows": 1, "udp": 0, "handshakes": 0}}})
	addReply("flows_all_reply", "flows", protocol.Reply{ID: "flows-all-1", Result: map[string]any{"flows": flowItems[:1], "counted": map[string]any{"flows": 1, "udp": 0, "handshakes": 0}}})
	addReply("large_flows_reply", "flows", protocol.Reply{ID: "flows-large-1", Result: map[string]any{"flows": flowItems, "cursor": "next-large", "counted": map[string]any{"flows": len(flowItems), "udp": 0, "handshakes": 0}}})
	addReply("totals_reply", "totals", protocol.Reply{ID: "totals-1", Result: map[string]any{
		"apps": map[string]any{"game.exe": map[string]any{"up": 10, "down": 20}},
		"lines": map[string]any{"A": map[string]any{"up": 30, "down": 40}},
		"cursor": "totals-next", "receipt": "receipt-1", "count": 2, "engineInstanceId": "inst-1",
	}})
	addReply("stats_reply", "stats", protocol.Reply{ID: "stats-1", Result: map[string]any{"engine": map[string]any{"flows": 1}, "eventsDropped": 0}})
	addReply("predict_reply", "predict", protocol.Reply{ID: "predict-1", Result: map[string]any{"line": "A", "distribution": map[string]any{"A": 0.5, "B": 0.5}}})
	addReply("probe_reply", "probe", protocol.Reply{ID: "probe-1", Result: map[string]any{"ok": true, "kind": "quick"}})
	addReply("closeFlows_error_reply", "closeFlows", protocol.Reply{ID: "close-1", Error: "opId required"})
	addReply("attach_error_reply", "attach", protocol.Reply{ID: "attach-1", Error: "attach refused"})

	dir := filepath.Join("rust", "fixtures", "protocol")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		panic(err)
	}
	payload := map[string]any{
		"source":    "internal/engine/protocol Go structs",
		"generated": "go run scripts/export-protocol-fixtures.go",
		"fixtures":  fixtures,
	}
	data, err := json.MarshalIndent(payload, "", "  ")
	if err != nil {
		panic(err)
	}
	data = append(data, '\n')
	if err := os.WriteFile(filepath.Join(dir, "frames.txt"), data, 0o644); err != nil {
		panic(err)
	}
	fmt.Printf("wrote %d protocol fixtures\n", len(fixtures))
}
