# What the VPS updater does with a release's source: npm ci without scripts, then the build and the
# tests with no network but loopback and CI set. The tests run in four parts at once.
set -euo pipefail
version=v24.20.0
name=node-$version-linux-x64
work=$(mktemp -d /var/tmp/beta-page.XXXXXX)
trap 'rm -rf "$work"' EXIT
cd "$work"
curl -fsSLO "https://nodejs.org/dist/$version/$name.tar.xz"
curl -fsSL "https://nodejs.org/dist/$version/SHASUMS256.txt" | grep " $name.tar.xz\$" | sha256sum -c -
mkdir node source
tar -xJf "$name.tar.xz" -C node --strip-components=1
tar -xf "$1" -C source
export PATH="$work/node/bin:/usr/sbin:/usr/bin:/bin" CI=1
cd source
echo "node $(node --version)"
npm ci --ignore-scripts --no-audit --no-fund 2>&1 | tail -2
alone() { unshare -rn sh -c 'ip link set lo up && exec "$@"' sh "$@"; }
alone npm run build > "$work/build.log" 2>&1 || { tail -40 "$work/build.log"; echo "BUILD FAILED"; exit 1; }
echo "build ok"
for part in 1 2 3 4; do
  (alone npx vitest run --shard=$part/4 > "$work/test-$part.log" 2>&1; echo $? > "$work/exit-$part") &
done
wait
result=0
for part in 1 2 3 4; do
  grep -aE 'Test Files|Tests ' "$work/test-$part.log" || true
  [ "$(cat "$work/exit-$part")" = 0 ] || { result=1; grep -aE 'FAIL|Error:|AssertionError|Timeout' "$work/test-$part.log" | head -40; }
done
echo "linux page exit $result"
exit $result
