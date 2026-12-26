.PHONY: build test

build:
	cp worker.py worker
	chmod 755 worker

test:
	python3 -m unittest discover -v
	printf 'FAIL: test_total\n' | ./worker | grep -F test_total
