CARGO ?= cargo
DIR := $(dir $(abspath $(lastword $(MAKEFILE_LIST))))

.PHONY: build test run clean

build:
	@cd "$(DIR)" && $(CARGO) build

test:
	@cd "$(DIR)" && $(CARGO) test

run:
	@cd "$(DIR)" && $(CARGO) run

clean:
	@cd "$(DIR)" && $(CARGO) clean
