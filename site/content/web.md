# Web panel

On the stock firmware, changing settings away from the touchscreen goes through Qingping Home or Mi Home and a vendor account. Local Air serves its own panel over Wi-Fi, and any phone or computer on the same home network can open it in a browser.

::: warning Use a trusted network
The panel uses unencrypted HTTP on port 80. Someone able to observe traffic can read credentials, Wi-Fi passwords, weather keys and downloaded data. Keep the port off the public internet. Use a unique password and turn off access when you finish.
:::

## Connect for the first time {#login}

1. Complete [first start](./guide). From the sensor cards, swipe left and tap the settings icon on the right.
2. Open **Web interface** and turn on **Wi-Fi access**. Wait for an address and QR code. If neither appears, return to Wi-Fi and check that the CGS1 has an IPv4 address.
3. Scan the code or type the exact address into the browser. For example, if the screen shows `192.168.1.42`, open `http://192.168.1.42/`. The address can change after switching networks.
4. Initially enter `root` for both username and password. Select **Sign in**. The CGS1 shows the requesting device's IP address. Compare it with your phone or computer's Wi-Fi address. Tap **Allow** within 45 seconds, or **Deny** for an unexpected request.
5. Open **Access**. Enter the current password, enter the new one twice and select **Change password**. Use at least 10 characters and at most 128 UTF-8 bytes. The password must change. All browsers are signed out.
6. Sign in again as `root` with your new password. Ordinary logins now work without a screen prompt. The CGS1 still asks you to approve a [restore](./backup) or [firmware installation](./ota).

Only one approval can be pending. After five failed attempts from your address, wait at least a minute. Repeated failures extend the pause. These are web credentials, separate from the MQTT broker and USB installer.

## Check live readings {#check-live-readings}

Open **Overview**. Tap a card for its [history and scale](./sensors#history). The connection indicator describes the browser's link to the panel. A single sensor can still be warming up.

<div class="screens">

[![English web panel showing all five indoor readings and the settings menu](/screens/web-overview.png)](/screens/web-overview.png)
*Web panel · Overview*

[![CO₂ history in the browser with a highlighted sample at 03:00 and a gap in the morning](/screens/web-history.png)](/screens/web-history.png)
*History · 1,002 ppm at 03:00*

</div>

When readings disappear, check the current address on the CGS1 and use **Retry**. Reload after a failed save to see what the device actually committed.

## Change settings {#regional}

| Section | What to do |
| --- | --- |
| **Display** | Choose brightness, battery percentage, screen saver, timeouts, PM2.5 standard and units. Save before previewing the chosen saver on the device. |
| **Sensors** | Enable PM2.5 or adjust readings using the [offset examples](./sensors#offsets). |
| **Language & region** | Choose language, time zone and clock format. For a local time service, enter up to three NTP addresses separated by commas. |
| **Location** | Save a city, then test the weather provider below. |
| **Wi-Fi** | Scan, select a saved network, add a hidden network or forget a profile. After switching, reconnect to the new address shown on the device. Other saved networks stay available: if the selected one is out of range, the monitor joins another. |
| **MQTT** | Use the [broker setup guide](./mqtt) to configure publishing and check delivery. |
| **Add-ons** | Install or remove [extra screens and settings](#addons). |

Select **Save** in the section you changed. A tab can hold unsaved edits while you switch sections. If a conflict appears, close the editor on the CGS1, reload current settings and reapply your change. Reloading can discard drafts.

## Set up weather {#weather}

1. In **Location**, choose the city and save it first. If you already selected a specific place on the screen, keep the displayed selection.
2. Choose **Weather source**. Open-Meteo, MET Norway and wttr.in work without an API key. For WeatherAPI.com, OpenWeather, Visual Crossing or Pirate Weather, enter the key for that provider.
3. Select **Test and apply**. Wait for the check to finish. Check the [outdoor summary](./guide#weather) on the CGS1.

For a custom JSON service, enter a URL the CGS1 can reach. For a response like `{"temperature":17.5,"city":"Leeds"}`, use `temperature` for temperature and `city` for the name. A constant such as `=Leeds` also works. If the endpoint provides Local Air's native forecast, leave the mapping fields empty. A current reading alone cannot populate a forecast chart.

The browser does not receive saved URLs or keys. Leave a field blank to reuse a stored value only when the form offers that option.

## Install an add-on {#addons}

An add-on brings its own screens, settings and quick control buttons. You can [make one with the SDK](https://github.com/dremchee/local-air/blob/main/EXTENSIONS.md). Add-ons of this version describe their screens in JSON and contain no program code.

1. Open **Add-ons**. Choose the add-on's `.lair` file under **Package file**, or its folder with `manifest.json` under **Package folder**.
2. Select **Install**. If the package does not pass the check, the page lists each problem with its file, and the monitor keeps the version it had.
3. Find the new screens on the CGS1. Restarting is not needed.

To remove an add-on, select **Remove**, then select the button again to confirm. The values of its settings are kept for the next installation.

Firmware updates also use the `.lair` extension but are signed and belong under **System**. See [Update over Wi-Fi](./ota).

## Read diagnostics {#diagnostics}

Open **System → Diagnostics**. It shows uptime, free storage and RAM, battery, power, sampling cycles and the renderer (**Mali** or a dash). If the display stops updating after a Mali-400 error, System shows a warning, and the web panel still has current readings.

If a card is stuck, first check the [sensor schedule](./sensors#night). Then watch the raw value, its age, polls and errors over several updates: a growing age and error count are worth reporting. **Verify files** checks the installed files against the local manifest. See [Troubleshooting](./troubleshooting) for follow-up checks.

On the CGS1 itself, open **Settings → About** and tap **Diagnostics** at the bottom of the screen.

### Keep a debug log {#debug-log}

For a problem that comes and goes, such as a lost Wi-Fi or MQTT connection, keep a log while it happens:

1. On the CGS1, open **Settings → About → Diagnostics**, scroll down and turn on **Debug log**.
2. Wait for the problem to return.
3. In the web panel, open **System → Diagnostics** and select **Download debug log**.
4. Turn the log off. **Clear log** on the CGS1 deletes the records.

The log is off by default and stays on after a restart once you enable it. It takes up to 768 KiB, and new records replace the oldest. Network names, passwords and keys are not recorded. The file stays on the monitor until you download it.

## Reset settings {#reset-display-settings}

Save a [backup](./backup), close open editors on the CGS1 and wait for Wi-Fi operations to finish. Open **System → Reset settings** and read the warning.

Resetting restores all Local Air defaults. The monitor forgets **all Wi-Fi networks**, removes the web panel password and turns off web access. Initial setup opens on the monitor. Measurement history and sensor calibration are preserved.

If power fails during the reset, check the monitor after Local Air restarts. Once the monitor has recorded your confirmation, it finishes the reset automatically. Complete initial setup on the monitor before turning web access back on.

## End access {#end-access}

**Sign out** ends the current session. Sessions expire after 12 hours without requests or seven days in total. A live tab can keep a session active. Restarting the web server ends all sessions.

To stop the server, open **Access → Wi-Fi access → Turn off web access**. You can enable it again on the CGS1. For technical details see the [API reference](./reference) and [build guide](./build).
