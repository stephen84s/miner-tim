-include mining.conf

.PHONY: build run bench test verify-jit verify-jit-linux clean check audit dist release help

POOL    ?= pool.supportxmr.com:443
WALLET  ?=
# THREADS unset by default: the binary auto-detects the performance-core count.
THREADS ?=
# DONATE_LEVEL unset by default: the binary uses its built-in default (5%).
DONATE_LEVEL ?=
# NATIVE_LOOP unset by default: the binary uses its built-in default (on).
# Set to "off" to fall back to the per-iteration body JIT without rebuilding —
# see mining.conf.example.
NATIVE_LOOP ?=
# VERIFY_SHARES unset by default: the binary uses its built-in default (on).
VERIFY_SHARES ?=
# TLS_FINGERPRINT unset by default: certificates are fully verified (trust chain,
# hostname, expiry). Set it only for a pool whose certificate cannot pass that —
# several Monero pools ship a self-signed cert named CN=mining.pool. See the
# TLS_FINGERPRINT notes at the end of mining.conf.example for how to read one.
TLS_FINGERPRINT ?=
# PASS and RIG_ID unset by default: the binary logs in with pass "x" and no
# rig-id. Both are free text, so `run` single-quotes them for the shell and reads
# them with $(value), which keeps a literal "$" from being expanded by make.
PASS ?=
RIG_ID ?=
# BACKUP_POOLS unset by default: no failover. Comma-separated pool addresses.
# `run` hands it to the binary as MINERTIM_BACKUP_POOLS, single-quoted for the
# shell. Unset, it leaves an exported MINERTIM_BACKUP_POOLS alone.
BACKUP_POOLS ?=
# Every key above is read from mining.conf or the make command line only. One
# inherited from the shell is ignored: an unrelated exported PASS would be sent
# as the login password, and an exported POOL or WALLET would redirect mining.
# The reset value is written literally, never looked up: a $(k)_DEFAULT read
# from the environment must not stand in for the key it replaces. Everything
# here is `override` so that make -e, under which the environment beats every
# plain assignment, cannot replace the guard itself; `run` refuses to start if
# -e did replace a key. unexport stops make expanding these values while
# building a recipe's environment.
override CONF_KEYS := POOL WALLET THREADS DONATE_LEVEL NATIVE_LOOP VERIFY_SHARES \
                      TLS_FINGERPRINT PASS RIG_ID BACKUP_POOLS
override CONF_FROM_ENV := $(strip $(foreach k,$(CONF_KEYS),$(if $(filter environment%,$(origin $(k))),$(if $(strip $(value $(k))),$(k)))))
override CONF_BY_E := $(strip $(foreach k,$(CONF_KEYS),$(if $(findstring environment override,$(origin $(k))),$(k))))
$(foreach k,$(CONF_KEYS),$(if $(filter environment%,$(origin $(k))),$(eval override $(k) := $(if $(filter POOL,$(k)),pool.supportxmr.com:443))))
unexport $(CONF_KEYS)
# `run` single-quotes every value for the shell. PASS and RIG_ID are free text,
# read with $(value) and passed exactly as written. The other keys are expanded
# by make as before (so `POOL = $(HOST):443` keeps working), stripped, and lose
# one surrounding pair of quotes, which the shell used to remove.
override shell-quote = '$(subst ','\'',$(value $(1)))'
override conf-val = $(patsubst "%",%,$(patsubst '%',%,$(strip $($(1)))))
override conf-word = '$(subst ','\'',$(call conf-val,$(1)))'
override set = $(call conf-val,$(1))
override opt = $(if $(call set,$(1)),$(2) $(call conf-word,$(1)),)
override run-checks = $(if $(CONF_BY_E),$(error make -e replaced $(CONF_BY_E) from mining.conf with the environment; run without -e))$(if $(CONF_FROM_ENV),$(warning ignoring $(CONF_FROM_ENV) from the environment: set them in mining.conf or on the make command line))

VERSION   := $(shell grep '^version' Cargo.toml | head -1 | sed 's/.*"\(.*\)".*/\1/')
DIST_NAME := minertim-$(VERSION)-macos-arm64

help:
	@echo "MinerTim - Monero CLI miner for macOS (Apple Silicon)"
	@echo ""
	@echo "  make build            Build release binary (target-cpu=native, local only)"
	@echo "  make run              Build and run (requires WALLET=...)"
	@echo "  make bench            Run the RandomX hash benchmark"
	@echo "  make test             Run Rust unit tests (debug; NOT the JIT gate)"
	@echo "  make verify-jit       aarch64 JIT gate on this Mac (CI runs it too;"
	@echo "                        useful before a src/randomx/jit/ change has a PR)"
	@echo "  make verify-jit-linux The same gate under native linux/arm64 (colima)"
	@echo "  make check            Quick type-check"
	@echo "  make audit            Scan dependencies for known vulnerabilities"
	@echo "  make dist             Build a portable release tarball + SHA256SUMS"
	@echo "  make release          Tag v$(VERSION) and push (CI then opens a draft"
	@echo "                        release; RELEASING.md says how to fill it)"
	@echo "  make clean            Remove build artifacts"
	@echo ""
	@echo "  make run POOL=host:port WALLET=addr THREADS=8"

build:
	cargo build --release

# The PASS prefix must stay first in the recipe line: its "@" hides the line.
run: build
	$(run-checks)
ifndef WALLET
	$(error WALLET is required. Usage: make run POOL=host:port WALLET=your_address THREADS=N)
endif
	$(if $(value PASS),@MINERTIM_PASS=$(call shell-quote,PASS) ,)$(if $(call set,BACKUP_POOLS),MINERTIM_BACKUP_POOLS=$(call conf-word,BACKUP_POOLS) ,)./target/release/minertim $(call conf-word,POOL) $(call conf-word,WALLET) $(if $(call set,THREADS),$(call conf-word,THREADS),) $(call opt,DONATE_LEVEL,--donate-level) $(call opt,NATIVE_LOOP,--native-loop) $(call opt,VERIFY_SHARES,--verify-shares) $(call opt,TLS_FINGERPRINT,--tls-fingerprint) $(if $(value RIG_ID),--rig-id $(call shell-quote,RIG_ID),)

bench:
	cargo bench

# Debug profile, whole suite. This is NOT the JIT gate: on x86_64 it cannot
# execute one emitted ARM64 instruction, and even on Apple Silicon it is the
# broad regression net rather than the targeted aarch64 evidence. Use
# `make verify-jit` for that.
test:
	cargo test

# ---------------------------------------------------------------------------
# The aarch64 JIT gate (issue #2). Also run in CI by .github/workflows/jit.yml
# on macos-15 and ubuntu-24.04-arm. Historically nothing could run it — GitLab's shared
# runners are x86_64 Linux, where `randomx::jit` is cfg'd out of the build, so a
# green pipeline says nothing about emitted ARM64. Both targets are hard gates:
# non-zero exit on any failing test or an unexpected test count.
#
# No longer mandatory to run by hand: the same gate is a required status check on
# every pull request, so a failure blocks the merge and CI evidence replaces the
# pasted-in kind. It stays useful in one window CI does not cover — the workflows
# trigger on `pull_request` and `workflow_dispatch` only, so a branch with no
# open PR is checked by nothing unless someone dispatches a run by hand.
verify-jit:
	@./scripts/verify-jit.sh

# Expect ~15 minutes on a 4-vCPU colima VM (debug ~12 min, release ~3 min): the
# debug profile generates both 2 GiB test datasets unoptimised. It is not hung.
#
# Pinned image: the JIT is compiler- and libc-sensitive, and 1.97.1 is what
# every recorded Linux aarch64 result on this branch used. The named volumes
# keep the container's CARGO_TARGET_DIR and registry off the host `target/`,
# which holds macOS artifacts, while still making re-runs incremental.
JIT_LINUX_IMAGE  := rust:1.97.1
JIT_LINUX_TARGET := minertim-jit-linux-target
JIT_LINUX_CARGO  := minertim-jit-linux-cargo

verify-jit-linux:
	@command -v docker >/dev/null 2>&1 || { \
		echo "verify-jit-linux: no docker CLI on PATH."; \
		echo "  brew install colima docker && colima start --arch aarch64 --cpu 4 --memory 8"; \
		exit 1; }
	@docker info >/dev/null 2>&1 || { \
		echo "verify-jit-linux: the docker daemon is unreachable — colima is probably not running."; \
		echo "  colima start --arch aarch64 --cpu 4 --memory 8"; \
		echo "Refusing to skip: skipping silently is exactly the failure mode this gate exists to prevent."; \
		exit 1; }
	@a=$$(docker info --format '{{.Architecture}}'); \
		[ "$$a" = "aarch64" ] || { \
			echo "verify-jit-linux: the docker daemon reports $$a, not aarch64."; \
			echo "  A linux/arm64 container would run under qemu emulation, which does not"; \
			echo "  execute the host's real ARM64 — the result would prove nothing."; \
			echo "  colima delete && colima start --arch aarch64 --cpu 4 --memory 8"; \
			exit 1; }
	docker run --rm --platform linux/arm64 \
		-v "$(CURDIR)":/src:ro \
		-v $(JIT_LINUX_TARGET):/target \
		-v $(JIT_LINUX_CARGO):/usr/local/cargo/registry \
		-e CARGO_TARGET_DIR=/target \
		-w /src $(JIT_LINUX_IMAGE) \
		bash -c 'echo "container: $$(uname -m), $$(nproc) cpu, $$(awk "/MemTotal/ {printf \"%.1f GiB\", \$$2/1048576}" /proc/meminfo)"; exec ./scripts/verify-jit.sh'

check:
	cargo check

# Scan the locked dependency tree against the RustSec advisory database.
# Installs cargo-audit on first use if it is missing.
audit:
	@command -v cargo-audit >/dev/null 2>&1 || cargo install cargo-audit --locked
	cargo audit

# Portable release build. Overrides the local target-cpu=native (see
# .cargo/config.toml) with apple-m1 — a baseline that runs on every Apple
# Silicon Mac (M1 and newer), so the artifact won't SIGILL on other machines.
dist:
	@echo "Building portable release $(VERSION) (target-cpu=apple-m1)..."
	@RUSTFLAGS="-C target-cpu=apple-m1" cargo build --release
	@rm -rf dist/$(DIST_NAME) && mkdir -p dist/$(DIST_NAME)
	@cp target/release/minertim README.md LICENSE mining.conf.example dist/$(DIST_NAME)/
	@tar -C dist -czf dist/$(DIST_NAME).tar.gz $(DIST_NAME)
	@rm -rf dist/$(DIST_NAME)
	@cd dist && shasum -a 256 $(DIST_NAME).tar.gz > SHA256SUMS
	@echo "→ dist/$(DIST_NAME).tar.gz"
	@cat dist/SHA256SUMS

# Tag the current commit and push it; the CI 'release' job then creates the
# GitHub Release as a DRAFT. The operator attaches the dist tarball with
# `gh release upload` and publishes it with `gh release edit --draft=false`
# — see RELEASING.md.
#
# NOTE: this tags whatever HEAD is. Release from `main`, after the version-bump
# PR has merged, or you will tag a commit that never landed.
release:
	@test -z "$$(git status --porcelain)" || (echo "Working tree not clean; commit first." && exit 1)
	git tag -a v$(VERSION) -m "MinerTim v$(VERSION)"
	git push origin v$(VERSION)

clean:
	cargo clean
	rm -rf dist
