.PHONY: firmware installer

# The collector stays static. The Mali display needs the vendor glibc.
# Keep paths containing spaces intact. The more specific prefix goes last.
firmware installer: export CARGO_ENCODED_RUSTFLAGS=--remap-path-prefix=$(HOME)=/build$(shell printf '\037')--remap-path-prefix=$(shell pwd -P)=/src/local-air
firmware installer: export CARGO_PROFILE_RELEASE_LTO=fat
firmware installer: export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
firmware:
	cd station && sh scripts/arm-cargo.sh build --release --locked --bin air-service --target-dir target/portable
	cd panel && sh scripts/arm-cargo.sh build --release --locked --features device-assets --bin air-display --target-dir target/portable

# Optional maintenance CLI, never part of a device release.
installer: firmware
	CGS1_STATION="$$PWD/station/target/portable/armv7-unknown-linux-musleabihf/release/air-service" \
	CGS1_DISPLAY="$$PWD/panel/target/portable/armv7-unknown-linux-gnueabihf/release/air-display" \
	cargo build --release --locked --manifest-path tools/appliance/Cargo.toml --bin local-air
	@tools/target/release/local-air info
