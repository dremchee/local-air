//! Only a signed first boot prepares the local confirmation in private tmpfs.
//! The installed launcher never recreates it during normal boots.
use super::*;

pub(super) fn launcher(
    base: String,
    original: &str,
    checks: &str,
    key: Option<&[u8]>,
    manifest: &str,
) -> Result<String> {
    let mut script = format!(
        r#"umask 077
work=$(cat {CONTROL}/session)
case "$work" in /tmp/air-station.??????) ;; *) exit 1;; esac
case "${{work#/tmp/air-station.}}" in *[!a-zA-Z0-9]*) exit 1;; esac
test ! -L "$work"
test "$work" -ef .
test "$(cat panel.version)" = base
test ! -e {ROOT}/keep
test ! -L {ROOT}/keep
test ! -e shutdown.request
test ! -e return.request
launcher=$(cat {CONTROL}/install.launcher)
test "${{#launcher}}" = 64
case "$launcher" in *[!a-f0-9]*) exit 1;; esac
if test "$1" = sample; then
{sample}
exit 0
fi
test "$1" = install
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
(
{install}
)
"#,
        sample = sample_script(
            "$work",
            &format!("{ROOT}/air-display"),
            device_paths::Programs::CURRENT
        ),
        install = activate("$work", &checks.replace("@LAUNCHER@", "$launcher"))
    );
    if let Some(key) = key {
        let [dispatcher, watch, bootstrap, commit] = crate::ota::browser(key, original, manifest)?;
        ensure!(dispatcher.ends_with('\n') && watch.ends_with('\n'));
        // Keep the staged bytes identical to the CLI's pinned files. Isolate
        // each lock in its own subshell. A failed OTA setup cannot undo keep.
        script += &format!(
            r#"tmp=$(mktemp -d "$work/ota.XXXXXX")
trap 'rm -f "$tmp/dispatcher" "$tmp/watch" "$tmp/public.key"; rmdir "$tmp"' 0
cat >"$tmp/dispatcher" <<'END_DISPATCHER'
{dispatcher}END_DISPATCHER
cat >"$tmp/watch" <<'END_WATCH'
{watch}END_WATCH
printf '{octets}' >"$tmp/public.key"
(
{bootstrap}
)
(
{commit}
)
"#,
            octets = key.iter().map(|b| format!("\\{b:03o}")).collect::<String>(),
            bootstrap = bootstrap.replace("@TMP@", "$tmp"),
            commit = commit
                .replace("@WORK@", "$work")
                .replace("@LAUNCHER@", "$launcher")
        );
    }
    let anchor = "        restore_saved_wifi &";
    ensure!(base.matches(anchor).count() == 1);
    let setup = format!(
        r#"        if test ! -e "$root/keep" && test ! -L "$root/keep"; then
            checksum "$root/launcher" >"$control/install.launcher" || exit 1
            cat >"$control/install.sh" <<'END_LOCAL_INSTALL'
{script}END_LOCAL_INSTALL
            test "$(checksum "$control/install.sh")" = {hash} || exit 1
            echo {hash} >"$control/install.sha256" || exit 1
            echo {profile} >"$control/install.profile" || exit 1
        fi
{anchor}"#,
        hash = digest(script.as_bytes()),
        profile = if original == STOCK { "stock" } else { "custom" }
    );
    Ok(base.replacen(anchor, &setup, 1))
}

#[cfg(test)]
mod tests;
