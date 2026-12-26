.PHONY: firmware firmware-station firmware-panel installer

# The collector stays static. The Mali display needs the vendor glibc.
# Keep paths containing spaces intact. The more specific prefix goes last.
firmware-station firmware-panel installer firmware-full: export CARGO_ENCODED_RUSTFLAGS=--remap-path-prefix=$(HOME)=/build$(shell printf '\037')--remap-path-prefix=$(shell pwd -P)=/src/local-air
firmware: firmware-station firmware-panel

firmware-station:
	cd station && sh scripts/arm-cargo.sh build --profile firmware --locked --features compact-firmware --bin air-service

firmware-panel:
	cd panel && sh scripts/arm-cargo.sh build --profile firmware --locked --features device-assets,compact-firmware --bin air-display

# Keep previews and hardware trial commands outside the release directories.
.PHONY: firmware-full
firmware-full: export CARGO_TARGET_DIR=$(CURDIR)/target/firmware-full
firmware-full:
	cd station && sh scripts/arm-cargo.sh build --profile firmware --locked --bin air-service
	cd panel && sh scripts/arm-cargo.sh build --profile firmware --locked --features device-assets --bin air-display

# Optional maintenance CLI, never part of a device release.
installer: firmware
	CGS1_STATION="$$PWD/target/armv7-unknown-linux-musleabihf/firmware/air-service" \
	CGS1_DISPLAY="$$PWD/target/armv7-unknown-linux-gnueabihf/firmware/air-display" \
	cargo build --release --locked --manifest-path tools/appliance/Cargo.toml --bin local-air
	@target/release/local-air info
