# Only the LCD requests removal of the installation. Keep the launcher fd
# open across hand-off so a later USB installation cannot be mistaken for it.
private_install() {
    for dir in "$base" "$ctrl" "$work"; do
        test -d "$dir" && test ! -L "$dir" &&
            ls -ldn "$dir" | awk '$1=="drwx------" && $3==0 {ok=1} END{exit !ok}' || return 1
    done
    test -d "$root" && test ! -L "$root" &&
        regular "$root/launcher" && test "$root/launcher" -ef /proc/self/fd/8 &&
        awk -v base="$base" -v ctrl="$ctrl" -v work="$work" '
            function inside(dir) {return $2==dir || index($2, dir "/")==1}
            $2=="/data" && $3=="ext4" {ok=1}
            inside(base) || inside(ctrl) || inside(work) {busy=1}
            END{exit !(ok && !busy)}' /proc/mounts
}

# The guard may still need the binaries to recover PM2.5. The OTA dispatcher
# also needs ota/original to start Qingping. Neither can finish until we exit.
uninstall_after_return() {
    (
        trap '' HUP
        cd "$base"
        remaining=60
        until regular "$ctrl/returned" && test /data/bin/SnowApp -ef "/proc/$(pidof SnowApp)/exe"; do
            test "$remaining" -gt 0 || exit 1
            remaining=$((remaining-1))
            sleep 1
        done
        test "$base" -ef .
        private_install || exit 1
        regular "$ctrl/session"
        test "$(cat "$ctrl/session")" = "$work"
        regular "$work/restore-stock.v1"
        regular "$work/return.request"
        test "$work/restore-stock.v1" -ef "$work/return.request"
        absent "$work/pm25.dirty"
        absent "$root/keep"
        regular "$start"
        test "$(hash "$start")" = "$stock_hash"
        # Remove the control directory last. USB sees a fresh installation only then.
        rm -rf "$base" "$work"
        rm -rf "$ctrl"
        sync
    ) </dev/null >/dev/null 2>&1 &
}
