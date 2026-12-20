//go:build linux && acceptance

package main

import (
	"github.com/Rishabh-arc/RouteX/internal/engine"
	"github.com/Rishabh-arc/RouteX/internal/engine/linux"
	"github.com/Rishabh-arc/RouteX/internal/engine/protocol"
)

func installTestHooks(p *linux.Platform, e *engine.Engine, s *protocol.Server) {
	p.InstallAcceptanceHooks(e, s)
}
