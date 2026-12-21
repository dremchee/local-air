# "Rooms" package for CGS1

A test scenario for the [extension system and SDK](../../EXTENSIONS.md). This two-room design uses future capabilities. The [working API 1 example](../../packages/rooms) uses local readings only. See the [Lua and Canvas proposal](../../docs/LUA-CANVAS.md) for programmable screens. [Current panel guide](../README.md).

## First "Rooms" project

> Show CO₂ here in large type, with temperature and humidity in the office and bedroom below it. When CO₂ is tapped, open the 24-hour history. If the bedroom stops responding, show when data last came from there.

The CGS1 itself sits in the office. The bedroom sends JSON. A single "Room" widget is used twice with different sources. This tests whether a source can be replaced while keeping the styling, and whether the styling of both cards can be changed at once.

```text
┌─────────────────────────────────────┐
│ 09:41           ● ○ ○ ○         86% │
│                                     │
│ CO₂ in office                       │
│  824 ppm                       ▂▅▃▆ │
│                                     │
├──────────────────┬──────────────────┤
│ Office           │ Bedroom          │
│ 22.4 °C          │ 20.1 °C          │
│ 45 %             │ 51 %             │
│                  │ 12 min ago       │
└──────────────────┴──────────────────┘
```

The example shows a lost connection to the bedroom. For fresh data, the age label can be hidden. For stale data, dim the values and label the age. If there has been no sample yet, show a dash. For local sensors, keep the [current rules](../README.md#interface) for warm-up, disconnection, and hiding expired values.

## Display description

This [design study](../../EXTENSIONS.md#extension-contents) assumes a package named `home.rooms` with a version, permissions and a `ui.json` entry point. Below are the contents of `ui.json`. The built-in `reading` widget opens the CO₂ history. The `desk` and `bed` keys denote two independent instances of the custom `room` widget. The `title` input is set as a string, while `t` and `rh` are bound to typed source fields.

```json
{
  "sources": {
    "office": { "kind": "local" },
    "bedroom": {
      "kind": "http_json",
      "connection": "bedroom_sensor",
      "poll_s": 60,
      "stale_after_s": 180,
      "observed_at_s": "/measured_at",
      "fields": {
        "temperature": { "path": "/temp", "unit": "C" },
        "humidity": { "path": "/rh", "unit": "%" }
      }
    }
  },
  "widgets": {
    "room": {
      "inputs": { "title": "text", "t": "temperature", "rh": "humidity" },
      "column": [
        { "label": "title" },
        { "value": "t", "size": "large" },
        { "value": "rh" },
        { "status": ["t", "rh"] }
      ]
    }
  },
  "screens": [
    {
      "id": "climate",
      "title": "Rooms",
      "layout": "wide_over_pair",
      "slots": [
        { "id": "air", "widget": "reading", "bind": { "value": "office.co2" },
          "tap": { "action": "history.open", "period": "24h" } },
        { "id": "desk", "widget": "room", "title": "Office",
          "bind": { "t": "office.temperature", "rh": "office.humidity" } },
        { "id": "bed", "widget": "room", "title": "Bedroom",
          "bind": { "t": "bedroom.temperature", "rh": "bedroom.humidity" } }
      ]
    }
  ]
}
```

A sample bedroom sensor response is `{"measured_at":1800000000,"temp":20.1,"rh":51}`. Time is in UTC seconds. For a reproducible preview, set the clock to 60 and then to 720 seconds after the measurement. The same response should produce a fresh card and a stale card. For the third snapshot, run the project with an empty cache and an unavailable source.

The owner sets the address and credentials for `bedroom_sensor` separately on their own device. The export contains only the connection name. Importing by itself does not trigger network requests. Before a trial run, show which data the project will read and from which connections.

## Testing updates without rebuilding

| Step | Expected result |
| --- | --- |
| Open 1.0.0 in the preview on Mac | Both rooms are visible on the 720 × 720 display. Tapping CO₂ opens the 24-hour history. Back returns to "Rooms" |
| Prepare 1.1.0 with the same `id` | The version changes in `manifest.json`. In `ui.json`, swap the temperature and humidity rows in `widgets.room.column`. The open preview updates both cards and keeps the bindings |
| Submit a deliberately invalid draft | When `bedroom.humidity` is replaced with `bedroom.temperature` in `slots[2].bind.rh`, the SDK reports an incompatible type. The last working version stays on the display |
| Repeat on a device with package support | Install 1.0.0, try 1.1.0, and wait for the timer to cancel it. Repeat and confirm. The hashes and PIDs of the panel and collector do not change |
| Switch the bedroom from JSON to HA | In a separate package variant, replace the `bedroom` source description and the `http.json` requirement with reading HA entities. Keep the output names and types. The widget and layout stay the same. Disabling HA affects only the bedroom |
| Roll the package back to 1.0.0 | The original order of readings returns. Revoked permissions stay revoked. Stock readings and history are available |

For runs on Mac, substitute data from `fixtures/`. While the base build on CGS1 supports only local sources, for a trial run bind both small slots to `office`, label the second one "Office copy", and remove the `bedroom` source, the `http.json` requirement, and the connection permission. Run the full example after HTTP JSON is added. On the device, show "Not connected" when there is no binding. Simulated values must not reach the live display, MQTT, or the archive.

## Navigation and rendering

- Keep the current readings screen as the default. Place new pages to the left of the summary. From the readings screen, swiping left still opens the quick menu, and swiping right opens the summary and then custom pages. Without reliable time, skip only the summary. Do not hide the other pages when a source fails.
- Replace fixed indexes with a single list of available pages for [navigation](../src/app/nav.rs), [gestures](../src/input/motion.rs), and [header dots](../src/ui/cards.rs). Remember the page by its ID. If the current page is removed, return to readings. Do not turn the end of a swipe into a tap.
- Keep only the pair of visible pages in the [cache](../src/ui/layers.rs). Do not animate hidden widgets. Switching projects discards the old layers. Sleep, wake, and night brightness remain under panel control.

## Visual editor

A separate possible stage after the SDK. To install a ready-made package, it is enough to pick a file and fill in the parameter form. The editor becomes useful when the owner wants to **change the composition themselves**. For example, add a kids' room, drag the bedroom to the second screen, enlarge CO₂, or bind a new card to a sensor from a phone without editing JSON by hand.

Start with a grid and a 720 × 720 preview. For the selected card, show suitable sources and its state on connection loss. Separate editing a single instance from editing the shared template. Before changing a template, highlight all affected cards. Preserve scripts and capabilities unknown to the editor unchanged, or open the project read-only.

### Working with an agent

| Step | In the browser | With an agent |
| --- | --- | --- |
| Start | Create a project from a template or open an exported file | Get the available data types, sizes, and actions from the panel capability description. Use the project as a base |
| Build | Choose a layout, compose a widget from elements, bind fields | Create or modify the same file, add sample input data |
| Check | View the display, switch between the "normal", "stale", and "no data" samples | Run validation, get errors with the path to the field and snapshots of all three states |
| Connect | Choose a local connection for each external source | Show the list of missing connections. Use only bindings that are already permitted |
| Install | Review the changes and try them on the LCD. Keep them or revert to the previous version | Output the diff against the active version and start the same trial display via the API |

The exchange works both ways. For example, the owner builds a screen in the browser, asks the agent to add a third room, and continues editing the result by hand. The editor preserves IDs and parameters. If it does not recognize the project version, it offers to download the source and does not overwrite it.

**How to test collaboration.** Give the agent the task "Add a kids' room, keep CO₂ large, and keep the bedroom." The original layout has no free space. The agent creates a second page with a 2 × 2 grid, reuses the "Room" widget, and requests a binding for the new source. Until it is connected, the preview shows the kids' room with clearly marked test data. The owner opens the result in the browser, changes the name, and sees only that edit in the version comparison. On the device without a binding, the card shows "Not connected".

## After the first version

| Area | First scenario |
| --- | --- |
| Custom screensavers and Nothing UI | A dot-matrix clock and a readings line built from the same widgets. Account for [night mode](../README.md#display-backlight-and-sleep). [Styling examples](../../LINKS.md#nothing-ui) |
| Charts and calendar | A 24-hour CO₂ mini chart that opens the history. A date that opens the monthly calendar |
| Project sharing | A local template library with "Air", "Rooms", "Weather", and "Car", including test data and a dependency list |
| Control via HA | Separately permitted actions for lights and scenes. Show the result based on HA state, and do not resend the command after the connection is restored |

## Compatibility and on-device testing

Store projects and the new screensaver selection separately from `display.json`. The [shared profile](../../crates/air-offsets/src/profile.rs) checks the screensaver number when reading sensor corrections. A number unknown to an older collector may cause the corrections to be reset on read. Compare measurements and corrections before installation, after it, and after a rollback.

For each stage, use the Mac first, then the [test rig and trial run](../../PLAN.md#how-to-test). Compare the stock display with single-page and multi-page projects under the same load. Record the first frame, p50 and p95 frame times during swipes, memory after repeated passes, and load with the display off in the [measurement log](COMPARE.md). Check long translations, unit changes, offline operation, and history continuity at quarter-hour boundaries.
