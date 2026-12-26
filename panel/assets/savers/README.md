# Local Air display artwork

The desktop preview and CGS1 share these 21 SVG sources. The default build embeds compressed textures. The renderer loads the hand sprites, flip digits and large hinge at startup. Other textures are cached on first use.

The hand sprites rotate around (360, 360). Each numeral occupies 94 × 190 px. The shared CPU and GPU placement keeps the fold at y = 360 and a gap of 20 px between cells. The 318 px hinge extends 3 px beyond each edge of the 312 px card. Only hours and minutes flip. The analog clock has 12 hour dots, 48 minute dots and a date without a background. The painter draws 30 colored dots around AQI and 36 around each indoor reading. The round status indicator uses a solid 34 px disc in a 50 px transparent square. The graph uses the same nonlinear axes as the temperature and humidity marker.

The host checks cover icon uploads, chart placement and CPU/GPU agreement during the midnight flip. Run them with
`cargo test --locked --offline -p air-display --lib -- ui::icons ui::history ui::savers ui::forecast`.

## Build-time rasterization

With the default `packed-art` feature, [the build script](../../src/ui/icons/pack.rs) renders the SVG sources on the build host. It stores premultiplied white textures as alpha masks and preserves all four channels for other images. Each texture has its own zlib stream. The [decoder](../../src/ui/icons/packed.rs) expands only the requested size. Weather icons have five sizes. Add any new size to the packer and test before using it in a layout.

To compare both ARM builds without replacing the normal firmware, run from the project root:

```sh
cargo test --locked --offline -p air-display --lib
cargo test --locked --offline -p air-display --no-default-features --features web-gzip,packed-tzdb --lib ui::icons
(
  cd panel
  export CARGO_TARGET_DIR="$PWD/../target/artwork-check"
  build_panel() {
    sh scripts/arm-cargo.sh build --locked --profile firmware --features device-assets --bin air-display "$@" || exit 1
    wc -c "$CARGO_TARGET_DIR/armv7-unknown-linux-gnueabihf/firmware/air-display"
  }
  build_panel --no-default-features --features web-gzip,packed-tzdb
  build_panel
)
```

All 148 textures matched the reference rasterizer byte for byte on the Mac. On the CGS1, both builds rendered 54 identical PNGs in tmpfs using the same simulated state. This covered boot, sensor cards, settings and the setup guide. The comparison used off-screen previews.
