package main

import (
	"fmt"
	"io"
	"os"
)

func total(input io.Reader) int {
	sum := 0
	for {
		var amount int
		if _, err := fmt.Fscan(input, &amount); err != nil {
			return sum
		}
		sum += amount
	}
}

func main() { fmt.Println(total(os.Stdin)) }
