# Fonts

Every font Local Air draws with lives here.

| File | Font | License | Used for |
| --- | --- | --- | --- |
| `D-DINCondensed.ttf` | D-DIN Condensed | [SIL OFL 1.1](D-DIN-OFL.txt) | Reading digits, built into the panel |
| `Roboto-Regular.ttf` | Roboto 2.137 by Google | [Apache License 2.0](../../../crates/LICENSE-APACHE) | Text in desktop builds, tests and the SDK preview |

On the CGS1 the panel reads Roboto from the stock firmware at `/usr/lib/fonts/Roboto-Regular.ttf` and does not ship this copy. D-DIN has no Cyrillic, so all text stays in Roboto.
