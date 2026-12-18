.PHONY: installer

# The collector stays static. Only the optional Mali panel needs vendor glibc.
ifeq ($(GPU),1)
panel_target := armv7-unknown-linux-gnueabihf
else
panel_target := armv7-unknown-linux-musleabihf
endif
# Keep paths containing spaces intact. The more specific prefix goes last.
installer: export CARGO_ENCODED_RUSTFLAGS=--remap-path-prefix=$(HOME)=/build$(shell printf '\037')--remap-path-prefix=$(shell pwd -P)=/src/local-air
installer: export CARGO_PROFILE_RELEASE_LTO=fat
installer: export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
installer:
	cd station && sh scripts/arm-cargo.sh build --release --locked --bin local-air --target-dir target/portable
ifeq ($(GPU),1)
	cd panel && sh scripts/gpu-bench.sh --installer-build
else
	cd panel && sh scripts/arm-cargo.sh build --release --locked --features device-assets --bin air-display --target-dir target/portable
endif
	CGS1_STATION="$$PWD/station/target/portable/armv7-unknown-linux-musleabihf/release/local-air" \
	CGS1_DISPLAY="$$PWD/panel/target/portable/$(panel_target)/release/air-display" \
	cargo build --release --locked --manifest-path tools/appliance/Cargo.toml --bin local-air
	@tools/target/release/local-air info
