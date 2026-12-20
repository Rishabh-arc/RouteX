//go:build windows

package udp

import (
	"context"
	"time"

	"github.com/Rishabh-arc/RouteX/internal/winclock"
)

func waitReadRetry(ctx context.Context) bool {
	return winclock.System.Wait(ctx, time.Millisecond) == nil
}
