# Local Air handoff for Claude

Start in the **Qingping CGS1** Git repository. Read [CLAUDE.md](../CLAUDE.md), [RULES.md](../RULES.md) and [PLAN.md](../PLAN.md). Reply to the user in Russian. Keep source comments, technical documentation and commit messages in English. Update both language versions of user documentation.

## Start here

```sh
git status --short --branch
git log -8 --oneline
git diff --stat
git diff --cached --stat
```

The previous session made local commits on `main`. No release, push or device installation was performed. The touchscreen, web panel and website changes are now committed separately below. Inspect any new working-tree changes before editing overlapping files. Stage only the intended paths or hunks. The user wants small, verified commits and different subagent models by task complexity, excluding Astra 6.2.

## Completed work

| Commit | Scope |
| --- | --- |
| `988d3f5` | Supervisor gate for interrupted settings resets |
| `d0962c3` | LCD and web reset, credential-free intent, replay and crash tests |
| `8c5cccd` | Reset API and operator documentation |
| `da44cf9` | Supervisor gate for interrupted backup imports and conflicting markers |
| `15fd4c3` | SQLite import, settings recovery, HTTP integration and interruption tests |
| `c2b2d13` | Restore documentation and initial handoff |
| `05451d4` | Inertial scrolling and elastic edges on the LCD |
| `d5ea925` | Dismissible installation prompt and navigation tests |
| `536b6b8` | Graphite web panel and Lucide icons |
| `835b385` | USB updates skip the first-install LCD confirmation prompt |
| `dd512b1` | Landing page and installer headings in both languages |

**Reset and restore have different commit points.** A [reset](../panel/README.md#interrupted-settings-reset) rolls forward from a valid `.reset-v1` intent. A [backup restore](OTA.md#backup) with history needs a committed SQLite row. Its `.restore-v1` marker alone never authorizes a settings write. A settings-only import uses the existing atomic display writer.

Follow the import from [physical confirmation](../panel/src/web/http/maintenance.rs) through [LCD preflight](../panel/src/web/backup_data.rs), [the SQLite transaction](../panel/src/web/backup_data/history.rs) and [recovery](../panel/src/web/backup_data/recovery.rs). The [supervisor](../station/src/supervisor/appliance/reset.rs) invokes the base display before Wi-Fi and the collector start. The live panel also checks both operations on restart.

Keep the portable settings allowlist, local credentials, calibration IDs, recorder checkpoints and existing measurement slots intact. SQL cleanup must follow durable display persistence, and marker removal must come last. If startup reports an invalid or conflicting marker, preserve the marker, database and SQLite sidecars for diagnosis. Avoid deleting evidence or blindly repeating an import.

## Reproduce the checks

Run from the repository root with the dependencies described in [CLAUDE.md](../CLAUDE.md). The panel needs its private assets and installed npm dependencies. Run these commands sequentially because `make check` may clean debug artifacts.

```sh
export CARGO_PROFILE_TEST_DEBUG=0
(cd station && cargo test --offline --locked --lib supervisor::appliance::reset)
(cd panel && cargo test --offline --locked --lib app::reset)
(cd panel && cargo test --offline --locked --features reset-sim --lib -- web::backup_data:: http_requires_origin_login_and_panel_approval)
(cd panel && cargo fmt --all -- --check)
(cd station && cargo fmt --all -- --check)
(cd site && npm test)
make check
git diff --check
git diff --cached --check
```

The full working-tree check passed with 1168 Rust tests and three ignored. All 36 site tests passed. The additional feature-enabled run passed 20 tests. The feature-enabled tests include the production station archive schema and an authenticated HTTP restore. The [power tests](../panel/src/web/backup_data/tests/power.rs) terminate a child process at seven import stages and three recovery stages. The [other cases](../panel/src/web/backup_data/tests/recovery_cases.rs) cover a 2976-row source, a repeated import, a rejected preflight, damaged files and a lost LCD reply. The previous session also checked the real ARM64 Linux display binary with a temporary container harness and production supervisor recovery code. That one-off harness is outside the repository. No hardware power cut was performed.

## Remaining work in priority order

1. **Validate on an authorized test CGS1.** Use a matched service and display pair with a known recovery path, a separate backup and disposable test data. Follow [appliance procedures](../station/docs/APPLIANCE.md). Record the baseline settings, sensor counters and a few overlapping and missing UTC quarter-hours. Verify the reset and restore cases below before marking them complete in [PLAN.md](../PLAN.md). Keep the production monitor untouched unless the user explicitly requests deployment.
2. **Review OTA interruption and rollback.** Trace [installation and trial state](OTA.md), the [OTA launcher](../station/scripts/appliance/appliance-ota.sh.in), and a fallback to an older pair or stock firmware. Confirm an update cannot start during an import and that an unsupported supervisor rejects a history restore. Prioritize a reproducible failing test before changing code.
3. **Review concurrent operations.** Exercise listener loss, session expiry, SQLite contention, low free space, a pending reset and a panel restart during restore. Check that the HTTP worker cannot overwrite later edits and that the collector keeps polling. Then review Wi-Fi and MQTT reconnection and measure CPU, RAM and flash writes on the test rig.
4. **Verify the UI on hardware and in the browser.** Check scrolling at both edges, swiping away the installation prompt, small-screen navigation, and the difference between first installation and update. The site build passed with a size warning for the Three.js chunk. Measure its effect on initial page load before considering changes.

### Device acceptance matrix

| Interruption | Expected result on the next compatible Local Air start |
| --- | --- |
| Reset before the durable intent | Original settings remain |
| Reset after the durable intent | Setup opens, saved Wi-Fi and web credentials are cleared, history and calibration remain |
| Import before SQLite commit | Original settings and history remain, the operator can confirm a new attempt |
| Import after SQLite commit, before display save | Missing quarter-hours and the approved settings are present |
| During replay or immediately after the display save | No duplicate measurements or second PM2.5 run increment |
| After SQL cleanup, before marker removal | The marker is cleared without reapplying an old profile |
| Repeat the same import | Existing readings win, no extra rows appear and unrelated local settings survive |

Check SQLite integrity on a consistent snapshot, including any required sidecars. Keep device identifiers, passwords and private backups out of commits. Record hardware results and the exact tested builds in the relevant component documentation.
