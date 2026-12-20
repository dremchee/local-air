# First start and daily use

After first setup, check touch and readings. On the CGS1 home screen, tap **Installation → Install**. Wait for **Installation complete** and tap **Restart**. If the Installation button is missing, check the instructions for your version in the [USB wizard](./install#browser).

See the [touchscreen tour](./interface) for examples of gestures, page transitions and screen savers.

## Get the first readings {#get-the-first-readings}

The setup wizard runs once. If you see the sensor cards straight away, Local Air has already loaded your saved profile.

1. Choose a language and tap **Next**. English is selected by default.
2. If your Wi-Fi network has a check mark, tap **Next**. Otherwise, tap a saved network or choose a new one and enter its password if needed. Tap **Skip** to start offline.
3. Check the city and time zone. Tap **City** to change the selection or confirm a suggested name from Qingping. Selecting a new city sets its time zone when available. Tap **Done** to keep your choices. To continue without a city, tap **Skip**.
4. Give each card time to leave its startup state. A countdown belongs to that sensor. You can use the other cards while it runs.
5. Check the time at the top. If it is missing or incorrect, see [Set the clock](#clock) before checking history.

Local Air keeps your choices after installation and restart. You can change them in **Settings**. Indoor measurements work offline. For details about location data, see [outdoor weather](#weather).

<div class="screens">

[![CGS1 showing CO₂ at 761 ppm and four smaller sensor cards](/screens/cgs1-indoor.png)](/screens/cgs1-indoor.png)
*CGS1 · Indoor air*

[![Clock with the current temperature, daily range, AQI and UV index](/screens/cgs1-weather.png)](/screens/cgs1-weather.png)
*Swipe right for the clock and weather.*

</div>

## Find your way around {#find-your-way-around}

Start each gesture below on the indoor readings page. The dots at the top show your position.

| Action | Result |
| --- | --- |
| Tap a small card | That reading moves to the large card. The choice is saved. |
| Tap the large number or its unit | **About this reading** explains the colour scale. |
| Tap the chart icon on the large card | [History](./sensors#history) opens for that sensor. |
| Swipe left | Quick controls appear. Tap Wi-Fi, the light in the middle, or the settings icon on the right. |
| Swipe right | The clock and outdoor summary appear when the device has a usable time source. |

In **Settings**, swipe vertically to see more tiles. Use the back arrow to leave a page. Most settings pages also accept a rightward swipe. On a keyboard, use its own back or close control.

Under **Settings → Navigation**, try **Slide**, **Cover** or **Parallax**. Enable **Wrap around** to continue from the last home page to the first.

<div class="screens">

[![Quick controls for Wi-Fi, brightness and settings](/screens/cgs1-quick.png)](/screens/cgs1-quick.png)
*Swipe left for quick controls.*

[![Settings menu with Display, Language, Date and time and Units](/screens/cgs1-menu.png)](/screens/cgs1-menu.png)
*Tap the rightmost icon to open Settings.*

</div>

## Set the clock {#clock}

1. Open **Settings → Date and time**. Choose the local time zone and 12- or 24-hour display.
2. For automatic time, connect Wi-Fi and allow the device to reach a time server. You can configure a local NTP server in [Language & region](./web#regional).
3. After loss of power the device may ask you to recover the date. Confirm the time zone first, then enter the correct local date and time. Review the proposed time on the CGS1 before accepting.

Check that the header shows local time. History uses the time zone for day boundaries. A missing clock can hide the summary even while live readings continue.

## Add outdoor weather {#weather}

1. Open **Settings → Location** and choose a city. Check the name, especially if several places share it.
2. Open **Weather source**. For a quick test, choose **Open-Meteo** with Wi-Fi connected. The device checks the source. External providers need internet access and receive the location used for the request.
3. Return to the indoor readings and swipe right. Tap the outdoor temperature or air quality area to open a chart when the source supplies forecast data.

For an API key or a local JSON server, use [Location in the web panel](./web#weather). A source marked **Current conditions only** can show a current reading without a forecast. Outdoor air quality and the indoor PM2.5 card come from different sources.

## Adjust the screen {#adjust-the-screen}

Swipe left and tap the middle light control. Turn off **Auto-brightness** to move the brightness slider yourself. Tap the light again to close the panel.

- **Settings → Display → Screen saver** lets you choose an analogue clock, a flip clock or a flip clock with readings. Set the start delay.
- **Auto screen off** has separate delays for external power and battery operation. To see the clock before the display goes dark, choose a shorter saver delay than the screen-off delay.
- A short press of the power button switches the display off or wakes it. The collector continues running while the display is dark. The [PM2.5 night schedule](./sensors#night) controls the fan separately.

## Connect other devices {#connect-other-devices}

Use the [web panel](./web) to review history on a larger screen or [MQTT](./mqtt) to send readings to Home Assistant. Before changing several settings, save a [settings and history backup](./backup). If a screen or reading is missing, start with [Troubleshooting](./troubleshooting).
