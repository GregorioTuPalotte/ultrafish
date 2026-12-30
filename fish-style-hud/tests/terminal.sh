#!/usr/bin/env bash
# End-to-end test in a real terminal emulator (tmux). bash stands in for fish:
# a PROMPT_COMMAND sends the same report the fish hook sends, then clears to the
# end of screen the way fish's prompt repaint does.
set -u
cd "$(dirname "$0")/.."
BIN=$PWD/target/release/fish-style-hud
T="tmux -L stylehud -f /dev/null"
tmp=$(mktemp -d); trap '$T kill-server 2>/dev/null; rm -rf "$tmp"' EXIT
cat > "$tmp/rc" <<'RC'
send() { printf '\e]7777;%s;%s\a' "$FISH_STYLE_HUD" "$1"; }
report() { local s=$? c; c=$(HISTTIMEFORMAT= history 1 | sed 's/^ *[0-9]* *//'); c=${c//%/%25}; c=${c//;/%3B}; send "cmd;$s;$c"; printf '\e[J'; }
HISTCONTROL=; PS1='$ '; PROMPT_COMMAND=report; history -c
RC
fail=0
screen() { sleep 0.5; $T capture-pane -p; }
run() { $T send-keys -l "$1"; $T send-keys Enter; }
want() { if screen | grep -qF -- "$2"; then echo "ok   $1"; else echo "FAIL $1"; screen; fail=1; fi; }
absent() { if screen | grep -qF -- "$2"; then echo "FAIL $1"; screen; fail=1; else echo "ok   $1"; fi; }

$T new-session -d -x 90 -y 28 "env XDG_CONFIG_HOME=$tmp HISTFILE=$tmp/h $BIN -- bash --rcfile $tmp/rc -i; echo EXITED:\$?; sleep 30"
want "dock drawn at start" "DORMANT"
run "find . -type f | grep rs | sort"
want "pipeline classified" "+SEARCH +PIPE"
want "combo x4" "x4"
run "seq 1 200"
want "dock survives scrolling" "STYLE"
[ "$(screen | tail -1 | grep -c '└')" = 1 ] && echo "ok   anchored on last row" || { echo "FAIL anchor"; fail=1; }
[ "$($T capture-pane -p -S -300 | grep -cx '57')" = 1 ] && echo "ok   scrollback kept" || { echo "FAIL scrollback"; fail=1; }
[ "$($T capture-pane -p -S -300 | grep -c '└')" = 1 ] && echo "ok   no HUD copies in scrollback" || { echo "FAIL HUD copies"; $T capture-pane -p -S -300 | grep -n '└'; fail=1; }
run "stty size"; want "child sees 22 rows" "22 90"
run "printf '\\e[2J\\e[H'"; want "redrawn after clear" "STYLE"
run "printf '\\e[r'; seq 1 60"; want "child cannot reset the region" "STYLE"
seq 1 100 > "$tmp/long"
run "less $tmp/long"; absent "hidden in full-screen app" "STYLE"
want "full-screen app gets all rows" "27"
$T send-keys q; want "back after full-screen app" "STYLE"
$T resize-window -x 70 -y 24; want "after shrinking" "STYLE"
run "stty size"; want "child size updated" "18 70"
$T resize-window -x 100 -y 32; want "after growing" "STYLE"
[ "$(screen | grep -c '└')" = 1 ] && echo "ok   no leftover boxes after resize" || { echo "FAIL leftovers"; screen; fail=1; }
run "send off"; absent "off" "STYLE"
run "stty size"; want "full size when off" "32 100"
run "send on"; want "on" "STYLE"
run "exit"; want "clean exit" "EXITED:0"
absent "dock removed on exit" "STYLE"
exit $fail
