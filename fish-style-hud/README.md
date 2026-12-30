# fish-style-hud

A silent, terminal-only style meter for Fish, docked in the bottom-right corner.

    ┌─ DECENT ─────────────┐
    │ STYLE        262 x4  │
    │ +SEARCH +PIPE        │
    │ +FILTER +SORT        │
    │ +262                 │
    └──────────────────────┘

## Status

MVP. The core and the terminal handling are tested (unit tests, and end to end in
tmux with bash standing in for Fish). **Not yet run against a real Fish, xterm or Kitty.**

## Requirements

Linux (x86_64 or aarch64), Fish 3.x or 4.x (hook not yet run on either), Rust 1.89+
to build. No crates.

## Install

    cargo build --release
    install -Dm755 target/release/fish-style-hud ~/.local/bin/fish-style-hud
    install -Dm644 fish/style_hud.fish ~/.config/fish/conf.d/style_hud.fish

Optional settings: copy `config.example` to `~/.config/fish-style-hud/config`.

## Use

    fish-style-hud            # starts a Fish session with the HUD; `exit` leaves it
    style-hud off|on|reset    # inside that session
    fish-style-hud explain 'find . | grep x | sort'

Try it this way before making it automatic. To start it with every interactive shell,
add this to the END of `~/.config/fish/config.fish` (needs `~/.local/bin` in PATH):

    if status is-interactive; and not set -q FISH_STYLE_HUD; and command -q fish-style-hud
        exec fish-style-hud
    end

`exec` means a bug in the HUD would close your terminal. `fish --no-config` gets you back in.

Uninstall: remove that block and the two installed files.

## Scoring

| Tag | Examples | Points |
|---|---|---|
| FILE | cp, mv, cat, tar | 10 |
| NAV | cd, ls, pwd | 5 |
| SEARCH | find, fd, which | 20 |
| FILTER | grep, awk, sed, wc | 20 |
| SORT | sort | 15 |
| PROCESS | ps, kill, pgrep | 15 |
| NETWORK | curl, ssh, git push | 15 |
| SCRIPT | python, bash, for | 20 |
| SYSTEM | df, free, systemctl | 10 |
| PIPE | `a \| b` | 25 |
| REDIRECT | `> file` | 15 |
| CHAIN | `;`, `and`, `&&` | 10 |

- Each tag counts once per line, so longer pipelines can't farm points.
- PIPE with FILTER or SORT: +25.
- Combo: the larger of (tags in this line) and (previous combo + 1), up to x5.
  Each level above x1 adds 50%.
- A failed command or a risky one (sudo, `rm -r/-f`, `dd`, `mkfs`, `chmod 777`,
  `find -exec/-delete`, download piped to a shell...) earns nothing and breaks the combo.
  This affects scoring only. It blocks nothing.
- The same line repeated halves each time and earns nothing from the fourth.
- Unknown commands are neutral.
- Achievements: FIRST PIPE, PLUMBER, EXPLORER (10 different commands), MAX COMBO.

## Limitations

- The dock reserves **6 full-width rows** (3 in compact mode). The box sits on the right and
  the rest of those rows stays blank. Terminals cannot reserve just a corner portably.
- Programs see a terminal that is that much shorter. Full-screen programs that use the
  alternate screen (vim, less, htop) get the whole window and the HUD is hidden.
  Full-screen programs that don't use it stay above the dock.
- Hidden when the window is under 12 rows or 24 columns.
- Score lasts for the session only.
- The analyzer is not a full Fish parser: it doesn't look inside `(...)` or expand
  aliases, abbreviations or functions.
- A failed pipeline is judged by the last command's status, as `$status` is.
- Commands starting with a space are ignored.

## Test

    cargo test
    cargo build --release && tests/terminal.sh   # needs tmux

### Manual checks still needed with real Fish (in Kitty and xterm)

1. The box survives several empty Enters and Tab completion menus.
2. `find . -type f | grep rs | sort` shows the four tags and x4.
3. Ctrl-L, `clear`, `reset` and window resizing leave one box, bottom right.
4. `vim` / `man ls` use the whole window, and the box returns afterwards.
5. Long output is still in scrollback.
