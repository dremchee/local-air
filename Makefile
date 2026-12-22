.PHONY: help check emulator lair sdk sdk-archive source tools-check paths preview preview-usb preview-check screens web-preview web-dev web-build web-format web-lint web-check panel panel-base status verify logs metrics weather

help:
	@echo "make check       Run host tests and web/script checks"
	@echo "make check-all   Add ARM checks (STAND=1 adds Docker)"
	@echo "make lair        Build the SDK tool in target/release/lair"
	@echo "make sdk         Build the add-on SDK for a Mac in target/sdk: lair, the simulator and examples"
	@echo "make sdk-archive Pack that SDK into target/local-air-sdk-macos-ARCH.tar.gz"
	@echo "make emulator ADDON=DIR  Run the CGS1 window on a Mac with the add-on in DIR, reloaded on save"
	@echo "make source      Package USB installer source without backups or private assets"
	@echo "make firmware    Build only the two ARM programs for CGS1"
	@echo "make installer   Build target/release/local-air for USB installation and rollback"
	@echo "make package     Build the CGS1 web payload and source archive"
	@echo "make tools-check Test host utilities without a connected CGS1"
	@echo "make paths       Show the CGS1 directories configured in device.toml"
	@echo "make preview     Open the LCD on Mac with simulated data"
	@echo "make preview-usb Follow live LCD readings on Mac over read-only USB"
	@echo "make preview-check  Test navigation and history without a window (USB=1 for real data)"
	@echo "make screens     Render the site's touchscreen screens (SCENE=name for some)"
	@echo "make stand          Run the ARM LCD and simulated sensors in Docker (SCENARIO=warm SPEED=1)"
	@echo "make stand-check    Check the virtual CGS1 without a window or USB"
	@echo "make stand-runners  Replay sensor delays, hangs and a quarter boundary on ARM in Docker"
	@echo "make stand-perf     Measure ARM settings scrolling and flip clock in Docker"
	@echo "make stand-calibrate  Compare Docker CPU quotas against the CGS1"
	@echo "make web-preview    Serve the demo web UI locally on http://127.0.0.1:18080"
	@echo "make web-dev        Run Vite on port 5173 alongside web-preview"
	@echo "make web-build      Build the static web interface in panel/dist"
	@echo "make web-format     Format web sources with Oxfmt"
	@echo "make web-lint       Lint Vue and TypeScript with Oxlint"
	@echo "make web-check      Check formatting, lint and Vue types"
	@echo "make panel       Build and try the LCD + web UI over USB until reboot"
	@echo "make panel-base  Return to the installed LCD without rebooting"
	@echo "make status      Show the current device session"
	@echo "make weather     Serve Moscow weather to the CGS1 (USB detection or LOCAL_AIR_IP)"
	@echo "make verify      Check the live panel, sensors, RTC and SQLite history over USB"
	@echo "make logs        Follow LCD and station events over USB (ONCE=1 for one snapshot)"
	@echo "make metrics     Follow RAM and /data writes every minute (ONCE=1 for one snapshot)"

check:
	@cargo xtask ci

.PHONY: check-all
check-all: check
	@STAND=$(STAND) cargo xtask arm-check

emulator:
	@test -n "$(ADDON)" || { echo "usage: make emulator ADDON=folder" >&2; exit 2; }
	@sh panel/scripts/preview-mac.sh --addon "$(ADDON)"

lair:
	@cd sdk && cargo build --offline --locked --release

sdk:
	@sh panel/scripts/preview-mac.sh --sdk

sdk-archive: sdk
	@archive="target/local-air-sdk-macos-$$(uname -m).tar.gz"; \
	COPYFILE_DISABLE=1 tar --uid 0 --gid 0 --uname root --gname root --no-xattrs --no-acls --no-mac-metadata \
		-s '/^sdk/local-air-sdk/' -czf "$$archive" -C target sdk && echo "$$archive"

tools-check:
	@sh tools/run.sh test

paths:
	@sh tools/run.sh paths show

preview:
	@cd panel && sh scripts/preview-mac.sh

preview-usb:
	@cd panel && sh scripts/preview-mac.sh --usb

screens:
	@sh tools/run.sh screens $(SCENE)

preview-check:
	@cd panel && sh scripts/preview-mac.sh --check $(if $(filter 1,$(USB)),--usb)

.PHONY: stand stand-check stand-runners stand-perf stand-calibrate
stand:
	@sh panel/scripts/stand.sh run

stand-check:
	@sh panel/scripts/stand.sh check

stand-runners:
	@sh station/scripts/stand-runners.sh

stand-perf:
	@sh panel/scripts/stand.sh perf

stand-calibrate:
	@sh panel/scripts/stand.sh calibrate

web-preview:
	@cd panel && cargo run --release --offline --locked --example web_preview

web-dev:
	@cd panel && npm run dev

web-build:
	@cd panel && npm run build

web-format:
	@cd panel && npm run format

web-lint:
	@cd panel && npm run lint

web-check:
	@cd panel && npm run check

panel:
	cd panel && sh scripts/arm-cargo.sh build --release --locked --offline --features device-assets --bin air-display
	sh tools/run.sh appliance-panel dev

panel-base:
	sh tools/run.sh appliance-panel base

weather:
	@sh tools/run.sh serve-device

status:
	sh tools/run.sh appliance status

verify:
	@sh tools/run.sh appliance verify
	@sh tools/run.sh appliance-history --current

logs:
	@sh tools/run.sh appliance-logs $(if $(filter 1,$(ONCE)),--once)

metrics:
	@sh tools/run.sh appliance-metrics $(if $(filter 1,$(ONCE)),--once)

include tools/installer.mk

source:
	@sh tools/source.sh

.PHONY: package
package: firmware
	@sh tools/package.sh
