package gen

//go:generate go run github.com/ZhijieGears/gearkit/go/cmd/fragment ../contract docstruct
//go:generate go tool ogen --target . --package gen --clean ../contract/openapi.yaml
