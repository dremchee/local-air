---
title: Mac simulator
description: Try Local Air without a device, connect a CGS1 over USB and check which add-ons are installed on the monitor.
---

# Local Air Simulator for Mac {#simulator}

The CGS1 touchscreen is on the left and the controls are on the right. The title bar tells you where the readings come from. In **Demo**, you set the values. In **Monitor**, the CGS1 supplies them over USB. In both modes, taps stay in the Mac window.

## Get started {#start}

On a Mac with Apple silicon, [download the simulator](https://github.com/dremchee/local-air/releases/latest/download/local-air-simulator-macos.zip), unzip it and open **Local Air Simulator**. You can explore the interface without a monitor or development tools. If macOS blocks the first launch, open **System Settings → Privacy & Security** and choose **Open Anyway** if you trust the download.

You need Rust to [develop add-ons](./addons#create). On an Intel Mac, or to change the firmware itself, [run the simulator from source](./develop#simulator).

<div class="screens wide">

[![The Demo home screen and Sensors tab](/screens/simulator-demo.png)](/screens/simulator-demo.png)
*The Sensors tab lets you change each sensor’s state and reading.*

</div>

## Demo controls {#demo}

Click the display to tap. Hold the left mouse button and drag to swipe or scroll. A translucent ring follows the gesture and fades on release. The ring appears only in the simulator.

| Tab | What to try |
| --- | --- |
| **Sensors** | Adjust **Value** or use **State** to simulate warm-up, missing data, a sensor error or a sensor that is off. |
| **Network** | Set the Wi-Fi signal, scan results, MQTT and web access status, and update progress. |
| **Device** | Change the power source, battery level, time or language. Enable **Settings cannot be saved** to test a save failure. |
| **Logs** | Read simulator messages and add-on build errors. |
| **Project** | Open a project, try its screens and settings, or build a package. |

For example, open **Sensors → CO₂ → State** and choose **No data**. The display replaces the number with dashes. Select **Measuring** to restore the reading.

| Keys | Action |
| --- | --- |
| `1`, `2`, `3`, `4`, `5` | Select PM2.5, tVOC, CO₂, humidity or temperature, respectively |
| `↑` and `↓` | Adjust the selected reading |
| `0` | Hide or restore the reading |
| `←` and `→` | Swipe between home pages |
| `Esc` | Return home |

### Power button and screen saver {#power}

Open **Screens** at the bottom of any tab. Choose **Power menu** to see what a long press of the power button does. **Screen off** blanks the display until you click it. Set the power source and battery level separately under **Device → Power**.

The same list opens the **Screen saver**, **First setup**, the **USB install** preview and **Home**.

## Connect a CGS1 over USB {#monitor}

1. Install `adb` from Android SDK Platform Tools on the Mac. Connect a CGS1 running Local Air with a USB data cable and enable [USB debugging](./install#stock-debug).
2. Choose **Device → Monitor over USB → Connect**. A spinner appears while the simulator checks the connection.
3. In **Monitor**, open **Sensors** for live readings or **Device** for the battery level, memory, free storage and installed add-ons. In **Logs**, switch between **Monitor** and **Simulator** messages.

The simulator reads measurements, history and display settings from the CGS1. You can open a different page on the Mac while the monitor stays on its current screen. Change the monitor’s network settings on the device itself.

<div class="screens wide">

[![Searching for a CGS1 over USB with Back to demo in the sidebar](/screens/simulator-usb.png)](/screens/simulator-usb.png)
*If the connection drops, the simulator keeps searching in the background.*

</div>

If you see **Device not connected**, check the cable and USB debugging. Run `adb devices` in Terminal and check that the CGS1 appears with the status `device`. **Waiting for readings** means the device has answered but sensor data has yet to arrive. In both cases the simulator retries automatically and restores the open page when readings resume.

To return to **Demo**, choose **Disconnect** in **Device**. While waiting, use **Back to demo** at the bottom of the sidebar.

### Diagnostics {#diagnostics}

On the left, open **Settings → About → Diagnostics** and scroll to **System** just below **Screen test**. Demo shows sample data. Monitor shows CPU usage, memory and free space on the CGS1’s `/data` partition. In [Processes](./interface/diagnostics), tap **CPU** or **RAM** to put the busiest processes or largest memory users first. CPU usage needs two samples.

## Where an add-on runs {#project}

Choose **Project → Open…** and select an existing project folder or an empty folder for a [new add-on](./addons#create).

**Running** in **Project** means the add-on is running on the Mac. The simulator reopens your local project when you switch to Monitor. **Open on the display** can still show its screens even if **Device** lists **Add-ons** as **None**. Connecting over USB alone installs nothing.

- **×** beside the status closes the project and stops it from reopening at startup. The Mac files and any copy on the CGS1 stay in place.
- **Package → Package to a file** saves an `.addon` file on the Mac.
- **Package → Package and upload** [installs or updates the add-on](./addons#upload) on the connected CGS1.
- **Device → Remove** deletes the add-on from the CGS1 along with its settings and data.
