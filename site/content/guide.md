# First start and daily use

This page covers the first minutes after [installation](./install) and the everyday controls. The [touchscreen tour](./interface) shows each screen.

## First setup {#get-the-first-readings}

The setup wizard runs once. If the sensor cards appear straight away, Local Air has loaded a saved profile.

1. Choose a language and tap **Next**.
2. Pick your Wi-Fi network and enter its password, or tap **Skip** to start offline.
3. Check the city and time zone. A new city sets its time zone. Tap **Done**, or **Skip** to continue without a city.
4. Wait for the cards to leave their startup state. A countdown belongs to that sensor only, and the other cards work meanwhile.
5. Check the time at the top. If it is missing or wrong, [set the clock](#clock) before you look at history.

Then confirm the install: on the home screen tap **Installation → Install**, wait for **Installation complete** and tap **Restart**.

<div class="screens">

[![CGS1 showing CO₂ at 460 ppm and four smaller sensor cards](/screens/cgs1-indoor.png)](/screens/cgs1-indoor.png)
*CGS1 · Indoor air*

[![Clock with the current temperature, daily range, AQI and UV index](/screens/cgs1-weather.png)](/screens/cgs1-weather.png)
*Swipe right for the clock and weather.*

</div>

## Gestures {#find-your-way-around}

Start on the indoor readings page. The dots at the top show where you are.

| Action | Result |
| --- | --- |
| Tap a small card | It becomes the main reading. The choice is saved. |
| Tap the large number | **About this reading** explains the colour scale. |
| Tap the chart icon | [History](./sensors#history) of that reading. |
| Swipe left | Quick controls: Wi-Fi, brightness and settings. |
| Swipe right | Clock and outdoor weather, once the clock is set. |

In **Settings**, swipe up and down for more tiles. The back arrow leaves a page, and on most pages so does a swipe to the right. **Settings → Navigation** has three transition effects and **Wrap around**, which continues from the last home page to the first.

<div class="screens">

[![Quick controls for Wi-Fi, brightness and settings](/screens/cgs1-quick.png)](/screens/cgs1-quick.png)
*Swipe left for quick controls.*

[![Settings menu with Display, Language, Date and time and Units](/screens/cgs1-menu.png)](/screens/cgs1-menu.png)
*Tap the rightmost icon to open Settings.*

</div>

## Set the clock {#clock}

1. Open **Settings → Date and time** and choose the time zone and 12- or 24-hour display.
2. For automatic time, connect Wi-Fi. A local NTP server can be set in the [web panel](./web#regional).
3. After a power loss the CGS1 may ask for the date. Confirm the time zone first, then enter the local date and time.

History uses the time zone for day boundaries. Without a clock, the weather page stays hidden, but live readings continue.

## Outdoor weather {#weather}

1. Open **Settings → Location** and choose a city. Check the name if several places share it.
2. Open **Weather source** and choose **Open-Meteo** for a quick start. External providers need internet access and receive the location of the request.
3. Swipe right on the indoor readings. Tap the temperature or air quality to open the forecast.

API keys and a local JSON server are set up in the [web panel](./web#weather). A source marked **Current conditions only** shows the current weather without a forecast. Outdoor AQI and the indoor PM2.5 card come from different sources.

## Screen {#adjust-the-screen}

- Swipe left and tap the light in the middle for brightness. Turn off **Auto-brightness** to set it yourself.
- **Settings → Display → Screen saver** offers Eyes, an analogue clock and a flip clock with or without readings. You choose the delay.
- **Auto screen off** has separate delays on power and on battery. Make the saver delay shorter to see the screen saver before the screen goes dark.
- A short press of the power button turns the display off or on. Measurements continue while it is dark. The PM2.5 fan follows its own [night schedule](./sensors#night).

## Other devices {#connect-other-devices}

The [web panel](./web) shows history on a larger screen, and [MQTT](./mqtt) sends readings to Home Assistant. Save a [backup](./backup) before you change many settings at once. If something is missing, see [Troubleshooting](./troubleshooting).
