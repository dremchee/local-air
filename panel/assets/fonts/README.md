# Fonts

The desktop preview and simulator embed these open fonts.

| File | Font | License | Used for |
| --- | --- | --- | --- |
| `D-DINCondensed.ttf` | D-DIN Condensed | [SIL OFL 1.1](D-DIN-OFL.txt) | Reading digits in desktop builds and tests |
| `Roboto-Regular.ttf` | Roboto 2.137 by Google | [Apache License 2.0](../../../crates/LICENSE-APACHE) | Text in desktop builds, tests and the SDK preview |

The Eyes clock uses coverage masks computed at build time from the bundled Roboto Regular font. The CGS1 build reads Roboto from `/usr/lib/fonts/Roboto-Regular.ttf`. Readings use the monitor’s DIN Condensed at `/data/lib/DNC57.OTF` if its size and digest match the known CGS1 file. Otherwise the panel uses Roboto for digits too. The optional Chinese font is `/usr/lib/fonts/SourceHanSansCN-Regular.otf`. The device binary embeds none of these fonts. Add-on measurements use the same font selection as the display.
