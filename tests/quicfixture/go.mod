// The acceptance suites' QUIC fixture, in its own module so QUIC stays out of
// RouteX's dependencies: the product's go.mod and vendor/ never see it.
module github.com/Rishabh-arc/RouteX/tests/quicfixture

go 1.27.5

require github.com/quic-go/quic-go v0.64.0

require (
	golang.org/x/crypto v0.54.0 // indirect
	golang.org/x/net v0.56.0 // indirect
	golang.org/x/sys v0.47.0 // indirect
)
