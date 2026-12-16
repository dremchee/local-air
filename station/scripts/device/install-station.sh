#!/bin/sh
# Provision only our isolated data and binary. No init script changes.
set -eu
umask 077
bin=target/armv7-unknown-linux-musleabihf/release/local-air
test -x "$bin"
sh ../tools/run.sh paths check "$bin"
root=$(sh ../tools/run.sh paths ROOT)
sha=$(shasum -a 256 "$bin" | awk '{print $1}')
dir=$(adb -d shell 'test -x /data/bin/SnowApp && grep -q "^/dev/rknand_data /data ext4 rw," /proc/mounts && umask 077 && mktemp -d /tmp/air-install.XXXXXX' | tr -d '\r\n')
echo "$dir" | grep -Eq '^/tmp/air-install\.[a-zA-Z0-9]{6}$'
adb -d push "$bin" "$dir/"
adb -d shell "cd $dir && chmod 700 local-air && sha256sum local-air" | grep -q "^$sha "
adb -d shell "set -e
cd $dir
umask 077
df -k /data | awk 'NR==2 {ok=(\$4>12288)} END{exit !ok}'
./local-air --setup-station
dst=$root
test ! -e \$dst/local-air.new
cp local-air \$dst/local-air.new
chmod 700 \$dst/local-air.new
sha256sum \$dst/local-air.new | grep -q '^$sha '
mv \$dst/local-air.new \$dst/local-air
\$dst/local-air --device-history
rm local-air
rmdir $dir
echo STATION_READY" | tr -d '\r' | awk '{print} /^STATION_READY$/{ok=1} END{exit !ok}'
