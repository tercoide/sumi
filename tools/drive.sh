#!/bin/sh
# Runs sumi-designer (or $SUMI_BIN, e.g. sumi-2d) under Xvfb and drives it: tools/drive.sh "commands for xdrive.py" -- app args...
# (the window fills a 1400x900 screen; see xdrive.py for the commands)
cmds=$1; shift; [ "$1" = "--" ] && shift
dir=$(cd "$(dirname "$0")/.." && pwd)
xvfb-run -a -s "-screen 0 1400x900x24" sh -c "
  env -u WAYLAND_DISPLAY WINIT_UNIX_BACKEND=x11 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
      '$dir/target/release/${SUMI_BIN:-sumi-designer}' \"\$@\" > /tmp/sumi-drive.log 2>&1 &
  pid=\$!; sleep ${SUMI_WAIT:-6}
  python3 '$dir/tools/xdrive.py' \"$cmds\"
  kill \$pid" sh "$@"
