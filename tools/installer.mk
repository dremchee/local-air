.PHONY: installer

# Compact release for the current host, with two self-contained ARMv7 payloads.
# Keep paths containing spaces intact. The more specific prefix goes last.
installer: export CARGO_ENCODED_RUSTFLAGS=--remap-path-prefix=$(HOME)=/build$(shell printf '\037')--remap-path-prefix=$(shell pwd -P)=/src/local-air
installer: export CARGO_PROFILE_RELEASE_LTO=fat
installer: export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
installer:
	cd station && sh scripts/arm-cargo.sh build --release --locked --bin local-air --target-dir target/portable
	cd panel && sh scripts/arm-cargo.sh build --release --locked --features device-assets --bin air-display --target-dir target/portable
	CGS1_STATION="$$PWD/station/target/portable/armv7-unknown-linux-musleabihf/release/local-air" \
	CGS1_DISPLAY="$$PWD/panel/target/portable/armv7-unknown-linux-musleabihf/release/air-display" \
	cargo build --release --locked --manifest-path tools/appliance/Cargo.toml --bin local-air
	@tools/target/release/local-air info
