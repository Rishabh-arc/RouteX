package lifecycle

import "github.com/Rishabh-arc/RouteX/internal/updates"

func updateClient(data string) *updates.Client {
	return configureUpdateTestClient(data, &updates.Client{})
}
