.DEFAULT_GOAL := check

CARGO_TARGET_DIR ?= $(HOME)/construction_side/lens/target
LOCAL_BIN_DIR = $(if $(INSTALL_DIR),$(INSTALL_DIR),$(if $(wildcard $(HOME)/.toolbelt/lens/bin/lens),$(HOME)/.toolbelt/lens/bin,$(HOME)/.lens/bin))
RELEASE_DIR ?= $(CARGO_TARGET_DIR)/release-assets
RELEASE_TARGET := aarch64-apple-darwin
RELEASE_ARCHIVE := lens-macos-aarch64.tar.gz
export CARGO_TARGET_DIR

.PHONY: check check-design design design-tokens build local install install-local install-release version package release release-push

check: check-design
	sh -n scripts/release.sh
	sh -n scripts/install-release.sh
	cargo fmt --check
	cargo clippy --locked --all-targets -- -D warnings
	cargo test --locked

check-design:
	sh -n scripts/run-frameground.sh
	node scripts/check-design.mjs

design:
	sh scripts/run-frameground.sh

design-tokens:
	node scripts/design-tokens.mjs

build:
	cargo build --locked --release

local: install-local

install-local: build
	mkdir -p "$(LOCAL_BIN_DIR)"
	install -m 755 "$(CARGO_TARGET_DIR)/release/lens" "$(LOCAL_BIN_DIR)/lens"
	@if [ "$$(basename "$(LOCAL_BIN_DIR)")" = bin ]; then marker="$$(dirname "$(LOCAL_BIN_DIR)")/.lens-install"; test -e "$$marker" || test -L "$$marker" || touch "$$marker"; fi
	"$(LOCAL_BIN_DIR)/lens" --version

install: install-release

install-release:
	$(if $(INSTALL_DIR),LENS_INSTALL_DIR="$(INSTALL_DIR)") sh scripts/install-release.sh --force

version:
	cargo run --locked -- --version

package:
	cargo build --locked --release --target "$(RELEASE_TARGET)"
	mkdir -p "$(RELEASE_DIR)"
	COPYFILE_DISABLE=1 tar -C "$(abspath $(CARGO_TARGET_DIR))/$(RELEASE_TARGET)/release" -czf "$(abspath $(RELEASE_DIR))/$(RELEASE_ARCHIVE)" lens
	cd "$(RELEASE_DIR)" && shasum -a 256 "$(RELEASE_ARCHIVE)" > "$(RELEASE_ARCHIVE).sha256"

release:
	sh scripts/release.sh

release-push:
	sh scripts/release.sh push

.PHONY: vibe-kernel-path vibe-kernel-set vibe-pull

vibe-kernel-path:
	@test -f .vibe/KERNEL_SOURCE || { echo "Missing .vibe/KERNEL_SOURCE. Run: make vibe-kernel-set" >&2; exit 1; }
	@sed -n '1p' .vibe/KERNEL_SOURCE

vibe-kernel-set:
	@mkdir -p .vibe; \
	if [ -n "$(KERNEL)" ]; then kernel_root="$(KERNEL)"; else printf "Kernel path: "; read -r kernel_root; fi; \
	case "$$kernel_root" in /*) ;; *) echo "ERROR: kernel path must be absolute." >&2; exit 1;; esac; \
	test -f "$$kernel_root/tools/vibe-pull" || { echo "ERROR: invalid kernel path: $$kernel_root" >&2; exit 1; }; \
	printf "%s\n" "$$kernel_root" > .vibe/KERNEL_SOURCE

vibe-pull:
	@test -f .vibe/KERNEL_SOURCE || { echo "Missing .vibe/KERNEL_SOURCE. Run: make vibe-kernel-set" >&2; exit 1; }
	@kernel_root="$$(sed -n '1p' .vibe/KERNEL_SOURCE)"; \
	python3 "$$kernel_root/tools/vibe-pull" .

# VIBE:KERNEL_MAKE_START

.PHONY: vibe-propose

vibe-propose:
	@test -f .vibe/KERNEL_SOURCE || { echo "Missing .vibe/KERNEL_SOURCE. Run: make vibe-kernel-set" >&2; exit 1; }
	@kernel_root="$$(sed -n '1p' .vibe/KERNEL_SOURCE)"; \
	test -f "$$kernel_root/tools/vibe-propose" || { echo "Missing $$kernel_root/tools/vibe-propose. Update the kernel source first." >&2; exit 1; }; \
	python3 "$$kernel_root/tools/vibe-propose" .

# VIBE:KERNEL_MAKE_END
