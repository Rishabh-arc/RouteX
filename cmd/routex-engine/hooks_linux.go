//go:build linux && !acceptance

package main

import (
	"github.com/Rishabh-arc/RouteX/internal/engine"
	"github.com/Rishabh-arc/RouteX/internal/engine/linux"
	"github.com/Rishabh-arc/RouteX/internal/engine/protocol"
)

func installTestHooks(*linux.Platform, *engine.Engine, *protocol.Server) {}
