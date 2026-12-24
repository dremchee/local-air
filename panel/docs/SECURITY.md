# CGS1 web panel review, December 18, 2026

The review covered sign-in, session revocation, the LCD command queue, and handling of concurrent requests. Three issues were fixed. The most important one allowed an already accepted command to wait for the user to sign out and then change settings.

The project's accepted [local HTTP access](WEB.md) model remains in place. The review covers the panel source code and local tests. Line numbers refer to changes on top of `0cb8926` without parallel web UI development. Testing of the physical device, the manufacturer's firmware, and third-party libraries is out of scope.

## Medium priority

### 1. Commands from a closed session (fixed)

Previously, between the session check in the HTTP handler and the `handle` call, the main loop checked only the command's wait timeout. In testing, a command to disable web access ran even after the user signed out and signed back in. This required a valid session at the time the command was sent.

Now [Session::drop and Permit::valid](../src/web/auth.rs#L42) revoke and check the permit for a specific session. In [Request::apply, lines 78–98](../src/web/settings.rs#L78), the `!self.permit.valid(now)` check returns 401 before the handler is called. A password change, session eviction, and sign-out revoke the permit. Reusing an index in the session table does not restore it. Operations already in progress complete normally.

Tests cover [signing out and back in](../src/web/tests.rs#L166), [password change](../src/web/tests.rs#L39), and [expiration](../src/web/tests.rs#L128). The server-side revocation principle is described in the [OWASP session management guidance](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html).

### 2. Command processing after web access is disabled (fixed)

At the start of each pass, `Server::poll` checked the access switch once for the whole batch of commands. After a successful `/api/stop`, the next command in the same batch could still run. Now the `if !nav.screen.prefs.web_enabled` condition [exits the loop immediately after access is disabled](../src/web/mod.rs#L212). The [queue test](../src/web/mod.rs#L365) verifies that after a confirmed stop, a second request receives no data.

## Low priority

### 3. Waiting for password verification tied up HTTP handlers (fixed)

The server handles up to four ordinary requests at once. Concurrent password checks waited on a shared lock, leaving fewer threads for reading data. In [Site::api](../src/web/http.rs), sign-in and password change now reserve the check before registering the attempt. Sign-in waits up to two seconds for a check of another address. A busy server responds with 503. Attempt limits and waiting for confirmation on the LCD still return 429. Writes are not retried automatically.

### 4. Unauthenticated clients could hold the web panel (fixed)

Four silent or slow connections took all the handlers. Connections now [wait for their request](../src/web/intake.rs) without a handler, one address can hold at most three of the four, and a [reply](../src/web/http.rs) has a time limit. Several hosts that send complete requests together can still slow the panel down.

With the initial password, any device could repeat the confirmation request on the LCD without a pause, and guesses from many addresses closed sign-in for the owner. [Auth](../src/web/auth.rs) now pauses an address after two refusals, lengthens the common pause and exempts addresses that have already signed in.

## Resource usage

[Queue::try_send, lines 250–254](../src/web/mod.rs#L250) wakes the panel loop after a successful send. The intermediate queue and the separate `web-wake` thread were removed. Four slots remain for commands and one for sign-in confirmation. The [test](../src/web/mod.rs#L316) checks wake-up, overflow, and the limit on operations per pass. No latency, CPU, or memory measurements on the CGS1 are available.

## Reproducing the checks

In the `panel` directory, run `cargo test --offline --locked --lib web::`. From the project root, run `make check-all` for the Rust tests, the ARM check, and the web code checks.
