# Local Air display artwork

Both display builds embed these 21 SVGs. They contain paths and primitives only. The renderer loads the hand sprites, flip digits and large hinge at startup. Other textures are cached on first use.

The hand sprites rotate around (360, 360). Each numeral occupies 94 × 190 px. The shared CPU and GPU placement keeps the fold at y = 360 and a gap of 20 px between cells. The 318 px hinge extends 3 px beyond each edge of the 312 px card. Only hours and minutes flip. The analog clock has 12 hour dots, 48 minute dots and a date without a background. The painter draws 30 colored dots around AQI and 36 around each indoor reading. The round status indicator uses a solid 34 px disc in a 50 px transparent square. The graph uses the same nonlinear axes as the temperature and humidity marker.

The host checks cover icon uploads, chart placement and CPU/GPU agreement during the midnight flip. Run them with
`cargo test --locked --offline -p air-display --lib -- ui::icons ui::history ui::savers ui::forecast`.
