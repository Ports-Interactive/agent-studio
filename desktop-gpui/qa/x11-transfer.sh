#!/bin/sh
# Linux only. Never connect an image, pointer or clipboard to the user's X server.
set -eu
test "$#" -eq 2 || test "$#" -eq 3 || exit 64
case "${3:-}" in ""|--short|--incremental) ;; *) exit 64;; esac
app=$(realpath "$1")
source=$(realpath "$2")
test -x "$app" && test -x "$source" || exit 66
out=$(mktemp -d "$PWD/xdnd-XXXXXX")
printf 'X11 test files in %s\n' "$out"
cd "$out"
unset DISPLAY WAYLAND_DISPLAY XAUTHORITY DBUS_SESSION_BUS_ADDRESS
Xvfb -displayfd 3 -screen 0 1280x820x24 -nolisten tcp -noreset 3>display >xvfb.log 2>&1 &
xserver=$!
trap 'kill "$xserver" 2>/dev/null || true' EXIT
for i in $(seq 1 60); do
    if test -s display; then break; fi
    kill -0 "$xserver" || exit 1
    sleep 1
done
number=$(cat display)
case "$number" in ""|*[!0-9]*) exit 1;; esac
kill -0 "$xserver"
mkdir -m 700 home runtime tmp
env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$out/home" XDG_RUNTIME_DIR="$out/runtime" \
    TMPDIR="$out/tmp" DISPLAY=":$number" STUDIO_GPUI_PROFILE="$out/profile" \
    GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 STUDIO_X11_TEST=isolated \
    VK_DRIVER_FILES="$out/no-vulkan" VK_ICD_FILENAMES="$out/no-vulkan" \
    dbus-run-session -- sh -eu -s "$app" "$source" "${3:-}" <<'GUEST'
app=$1
sender=$2
target() {
    for i in $(seq 1 120); do
        kill -0 "$1" || return 1
        window=$(xdotool search --onlyvisible --name "$2" 2>/dev/null | head -1)
        if test -n "$window"; then echo "$window"; return; fi
        sleep 1
    done
    return 1
}
openbox >openbox.log 2>&1 &
"$app" >studio.log 2>&1 &
studio=$!
window=$(target "$studio" "Agent Studio")
xdotool windowactivate "$window" windowsize "$window" 1150 714
sleep 9
xdotool mousemove --window "$window" 475 555 click 1
"$sender" --paste
xclip -selection clipboard -target image/png -i "$TMPDIR/paste.png"
sleep 1
xdotool key --clearmodifiers ctrl+v
sleep 3
xdotool type --delay 80 'A planted bed'
sleep 2
"$sender" "$3" >sender.log 2>&1 &
drag=$!
from=$(target "$drag" "Image drag QA")
xdotool mousemove --window "$from" 45 32 mousedown 1
sleep 1
xdotool mousemove --window "$from" 86 45
sleep 1
xdotool mousemove --window "$window" 253 338
sleep 1
xdotool mousemove --window "$window" 450 490
sleep 1
xdotool mousemove --window "$window" 500 497
sleep 1
xdotool mouseup 1
for i in $(seq 1 60); do
    if ! kill -0 "$drag" 2>/dev/null; then break; fi
    sleep 1
done
grep -E '^DRAG_(OFFER|INCR) 3 ' sender.log
grep '^DRAG_END' sender.log
wait "$drag"
xdotool mousemove --window "$window" 215 348
for i in $(seq 1 45); do
    sleep 1
    xwd -silent -id "$window" -out "$TMPDIR/frame.xwd"
    if "$sender" --check 2>check.log; then break; fi
done
"$sender" --check
xdotool windowactivate "$window" key --clearmodifiers ctrl+a ctrl+c
sleep 1
timeout 30 xclip -selection clipboard -o >copied.txt
printf %s 'A planted bed' | cmp - copied.txt
xdotool key alt+F4
for i in $(seq 1 60); do
    if ! kill -0 "$studio" 2>/dev/null; then break; fi
    sleep 1
done
if kill -0 "$studio" 2>/dev/null; then echo 'Application did not close' >&2; exit 1; fi
wait "$studio"
echo X11_TRANSFER_OK
GUEST
