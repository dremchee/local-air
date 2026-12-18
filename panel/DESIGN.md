# Qingping CGS1 settings

The web panel follows the design of the CGS1 display. Start with the [web styles](web/style.css) and the [web access screen](src/ui/web.rs).

Use dark navy for the background (#0f1125), #27293b for groups, #191c30 for fields and white outlines for icons. Blue marks the selected item, switches that are on and the primary action. Always show the connection status in text. Use the system font so the browser can render the interface offline.

Before sign-in, show only the sign-in form. On wide screens, place the section list on the left. On narrow screens, arrange the sections in a row above the settings. At widths of 550 pixels or less, stack the broker username and password fields. The MQTT destination confirmation shows the address, port and format. Users enable web access on the device using a dedicated switch on the last menu tile.
