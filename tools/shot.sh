#!/bin/sh
# Screenshot of sumi-designer under Xvfb: tools/shot.sh out.png [seconds] -- app args...
# Uses Mesa's software Vulkan (lavapipe), so it runs without a GPU.
out=$1; shift; secs=${1:-6}; shift; [ "$1" = "--" ] && shift
dir=$(cd "$(dirname "$0")/.." && pwd)
xvfb-run -a -s "-screen 0 1400x900x24" sh -c "
  env -u WAYLAND_DISPLAY WINIT_UNIX_BACKEND=x11 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
      '$dir/target/release/sumi-designer' \"\$@\" > /tmp/sumi-shot.log 2>&1 &
  pid=\$!; sleep $secs
  python3 -c 'from PIL import ImageGrab; ImageGrab.grab().save(\"$out\")'
  kill \$pid" sh "$@"
