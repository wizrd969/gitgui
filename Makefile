.PHONY: build test dmg build-all

HOST_OS := $(shell uname -s)

build:
	cargo build --locked --release
ifeq ($(HOST_OS),Darwin)
	@set -eu; \
	dist="$(MACOS_DIST)"; \
	app="$(MACOS_APP)"; \
	mkdir -p "$$dist"; \
	stage=$$(mktemp -d "$$dist/.gitgui-build.XXXXXX"); \
	trap 'if [ -d "$$stage/$$app" ] && [ ! -e "$$dist/$$app" ]; then \
		mv "$$stage/$$app" "$$dist/"; \
	fi; rm -rf "$$stage"' EXIT; \
	bundle="$$stage/new/$$app"; \
	mkdir -p "$$bundle/Contents/MacOS" "$$bundle/Contents/Resources"; \
	install -m 644 resources/macos/Info.plist "$$bundle/Contents/"; \
	install -m 644 resources/macos/GitGui.icns resources/macos/OpenSourceNotices.txt "$$bundle/Contents/Resources/"; \
	install -m 755 "$(CARGO_TARGET_DIR)/release/GitGui" "$$bundle/Contents/MacOS/GitGui"; \
	codesign --force --sign - --timestamp=none "$$bundle"; \
	codesign --verify --strict "$$bundle"; \
	if [ -d "$$dist/$$app" ]; then mv "$$dist/$$app" "$$stage/"; fi; \
	mv "$$bundle" "$$dist/"
endif

test:
	cargo test --locked

# Build the native macOS app and DMG plus both Windows and Linux architectures.
build-all: dmg
ifeq ($(HOST_OS),Darwin)
	@docker info >/dev/null 2>&1 || docker desktop start
endif
	docker buildx build --platform linux/amd64 -f Dockerfile.cross --output type=local,dest=target/dist .
	$(RM) target/dist/linux-x86_64/gitgui-x86_64 target/dist/linux-arm64/gitgui-arm64

ifeq ($(HOST_OS),Darwin)
build-all: export DOCKER_CONTEXT := desktop-linux
build-all: export BUILDX_BUILDER := desktop-linux
MACOS_ARCH := $(shell uname -m)
MACOS_DIST := target/dist/macos-$(MACOS_ARCH)
MACOS_APP := GitGui.app
MACOS_DMG := gitgui-$(MACOS_ARCH).dmg

# Use the SDK of the shipped release when it is installed.
export SDKROOT ?= $(shell xcrun --sdk macosx26.5 --show-sdk-path 2>/dev/null || xcrun --sdk macosx --show-sdk-path)
export MACOSX_DEPLOYMENT_TARGET ?= $(shell plutil -extract LSMinimumSystemVersion raw resources/macos/Info.plist)
export CARGO_TARGET_DIR ?= target/macos-$(shell xcrun --sdk "$(SDKROOT)" --show-sdk-version)

dmg: build
	@set -eu; \
	stage=$$(mktemp -d "$(MACOS_DIST)/.gitgui-dmg.XXXXXX"); \
	trap 'rm -rf "$$stage"' EXIT; \
	mkdir "$$stage/volume"; \
	ditto --norsrc --noextattr "$(MACOS_DIST)/$(MACOS_APP)" "$$stage/volume/$(MACOS_APP)"; \
	ln -s /Applications "$$stage/volume/Applications"; \
	hdiutil makehybrid -hfs -hfs-volume-name GitGui -o "$$stage/volume.dmg" "$$stage/volume"; \
	hdiutil convert "$$stage/volume.dmg" -format UDZO -o "$$stage/$(MACOS_DMG)"; \
	hdiutil verify "$$stage/$(MACOS_DMG)"; \
	mv -f "$$stage/$(MACOS_DMG)" "$(MACOS_DIST)/"
else
dmg:
	@echo "Building the DMG requires macOS." >&2; exit 1
endif
