"""Total a series of transactions supplied on standard input."""
import sys


def total(items):
    return sum(amount for amount in items if amount > 0)


if __name__ == "__main__":
    print(total(map(int, sys.stdin.read().split())))
