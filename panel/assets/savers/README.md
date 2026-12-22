# Screen saver and table graphics

Open stand-ins for the 22 PNGs of the stock firmware listed in [assets.txt](../../../platform/device-assets/src/assets.txt): the flip and number clock digits, the flip clock cards and axis, the analog clock dial, hands and date disc, the lattice and minus of the number clock, and the table background of the About page. Builds without the `device-assets` feature, such as the Mac window and the tests, draw these at their stock size. The device build still reads the stock PNGs from SnowApp.

The shapes were drawn to the sizes, colors and positions of the stock images. The digits are the outlines of [D-DIN Condensed](../fonts/README.md) under the SIL OFL, scaled to the 94 × 190 cell of the stock digits, so the screen savers use the same digits as the readings.
