package main

import (
	"strings"
	"testing"
)

func TestRefund(t *testing.T) {
	if got := total(strings.NewReader("25 -3")); got != 22 {
		t.Fatalf("total %d, want 22", got)
	}
}
