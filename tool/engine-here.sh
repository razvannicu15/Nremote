#!/bin/bash
# For checks on Linux: the same engine as on the PCs, on a screen nobody sees.
# $1: its password, $2: size, $3: anything for two screens.
export LC_ALL=C.UTF-8 DISPLAY=:7 XDG_SESSION_TYPE=x11
Xvfb :7 -noreset -screen 0 ${2:-1920x1080}x24 >/dev/null 2>&1 &
until xrandr >/dev/null 2>&1; do sleep 1; done
# Two screens side by side.
[ -z "$3" ] || { xrandr --setmonitor unu 1920/500x1080/300+0+0 screen; xrandr --setmonitor doi 1280/330x1024/270+1920+0 none; }
 openbox >/dev/null 2>&1 &
xterm -geometry 60x12+200+200 -fa Monospace -fs 22 -title Foaie >/dev/null 2>&1 &
mkdir -p ~/.config/rustdesk
printf "[options]\ndirect-server = 'Y'\ndirect-access-port = '21118'\nwhitelist = '127.0.0.1'\ncustom-rendezvous-server = '127.0.0.1'\nverification-method = 'use-permanent-password'\napprove-mode = 'password'\nallow-hide-cm = 'Y'\n" > ~/.config/rustdesk/RustDesk2.toml
printf "password = '%s'\n" "$1" > ~/.config/rustdesk/RustDesk.toml
rustdesk --server >/tmp/engine.txt 2>&1 &
