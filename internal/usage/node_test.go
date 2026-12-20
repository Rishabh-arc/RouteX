package usage_test

import (
	"github.com/Rishabh-arc/RouteX/tests/testsupport"
	"testing"
)

func TestNodeParity(t *testing.T) { testsupport.Run(t, "node-tests.json") }
func TestZoneParity(t *testing.T) { testsupport.Run(t, "node-zones.json") }
