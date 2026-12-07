package gorunner

import (
	"fmt"
	"strings"
)

// Add is the happy-path exported function with grouped parameters.
func Add(a, b int) int {
	return a + b
}

// Noisy writes to stdout before returning; the harness must capture it.
func Noisy(text string) string {
	fmt.Println("go noise")
	return strings.ToUpper(text)
}

// Flag exercises a bool parameter and return.
func Flag(value bool) bool {
	return !value
}

// Big exercises int64.
func Big(value int64) int64 {
	return value * 2
}

// Wide exercises the expanded primitive set.
func Wide(a uint8, b int32, c float32) float64 {
	return float64(a) + float64(b) + float64(c)
}

// Counter is a pointer-receiver method target with JSON-decodable state.
type Counter struct {
	Total int
}

// Increment mutates the receiver and returns the new total.
func (c *Counter) Increment(n int) int {
	c.Total += n
	return c.Total
}

// hidden is intentionally unexported.
func hidden(value int) int {
	return value
}

// Bad has an unsupported parameter type.
func Bad(values map[string]int) int {
	return len(values)
}

// Boom panics in the target call.
func Boom() int {
	panic("boom")
}

// Spin never returns; the server deadline must kill it.
func Spin() {
	for {
	}
}
