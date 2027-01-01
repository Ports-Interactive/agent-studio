#!/usr/bin/env bash
# Draws every place in every look that was dumped and tells how many boxes differ in each: all-looks.sh [options of compare.mjs]
cd "$(dirname "$0")/../../.."
rm -f /tmp/out-*.txt
for look in studio light lime mint mint-light pixels terminal control reading focus before; do
  [ -d artifacts/mock/$look ] || continue
  (MOCK=artifacts/mock/$look native/pictures/mock/prove.sh all --sums "$@" > /tmp/look-$look.txt 2>&1; { echo "== $look"; grep "^not read\|thread\|unread" /tmp/look-$look.txt | head -5; sed -n '/elements off/,$p' /tmp/look-$look.txt | head -${LINES_EACH:-12} | cut -c1-230; } > /tmp/out-$look.txt) &
  # Two looks at a time.
  while [ "$(jobs -rp | wc -l)" -ge 2 ]; do sleep 0.2; done
done
wait
cat /tmp/out-*.txt
