package main

import (
	"errors"
	"fmt"
	"os"
	"runtime"

	assets "github.com/Rishabh-arc/RouteX"
	"github.com/Rishabh-arc/RouteX/internal/buildinfo"
)

const productUsage = "usage: routex service <command> | routex worker <mode> | routex -version\n" +
	"Control runs as the installed RouteX service, started by the service manager; install it with routexctl"

// run is what a product routex does when started as neither the service nor
// a worker: it explains itself and exits without starting anything. Control
// runs as the installed service (spec §2), and no path in this build can start
// an engine directly from the desktop.
func run() error {
	if len(os.Args) == 2 && (os.Args[1] == "-version" || os.Args[1] == "--version") {
		fmt.Printf("RouteX control %s (build %s; %s/%s; %s)\n", assets.AppVersion(), buildinfo.String(), runtime.GOOS, runtime.GOARCH, runtime.Version())
		return nil
	}
	return errors.New(productUsage)
}
