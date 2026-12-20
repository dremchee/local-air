# Qingping CGS1 settings

The web panel follows the design of the CGS1 display. Start with the [web styles](web/style.css) and the [web access screen](src/ui/web.rs).

Match the LCD with a graphite background (#131516), raised groups (#292c2e), inset fields (#1d2022) and Lucide line icons. White marks the selected item, switches that are on and the primary action. Use graphite text and icons on white. Keep the measurement scales and status colours. Always show the connection status in text. Use the system font so the browser can render the interface offline.

Before sign-in, show only the sign-in form. On wide screens, place the section list on the left. On narrow screens, arrange the sections in a row above the settings. At widths of 550 pixels or less, stack the broker username and password fields. The MQTT destination confirmation shows the address, port and format. Users enable web access on the device using a dedicated switch on the last menu tile.

## LCD typography

Use the paragraph styles in [typography.rs](src/ui/typography.rs) for the 720 × 720 display. Body text uses 28 px type on 40 px lines. Supporting notes use 24 px type on 34 px lines. Separate paragraphs with a blank line for a 20 px gap. Position the next item using the measured bottom of the block. Let long descriptions and their references scroll together below the shared header.

Keep navigation titles, rows and buttons on one line at 30 px when they fit. Numeric readings and timers use their own scales. Centre status groups between the header and the action using only the visible elements.
