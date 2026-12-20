package service

import "github.com/Rishabh-arc/RouteX/internal/wintrust"

func checkInstalledPath(path string, ancestor bool) error { return wintrust.Path(path, ancestor) }
