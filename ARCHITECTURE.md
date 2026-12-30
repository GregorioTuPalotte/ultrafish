# Design decisions

## Can a corner HUD stay anchored from Fish hooks alone? No.

1. Normal terminal output scrolls every cell, including anything drawn there.
   A scroll region (DECSTBM) prevents that, but only portably for full-width rows.
2. "Clear to end of screen" (`ESC[J`) ignores the scroll region.
3. Fish's source (commit f3a3842, `src/reader/reader.rs`, `src/screen.rs`) fires
   `fish_prompt` *before* painting the prompt, and that first paint requests a screen
   clear. A HUD drawn from the hook would be erased straight away.
4. Fish has no "prompt has been painted" event.

## Options

| Option | Verdict |
|---|---|
| ANSI drawing from Fish hooks | Erased on each prompt (3) |
| Delayed background redraw | Timing race; still lost on later repaints |
| Right prompt | Robust, but moves with every command |
| TUI library (ratatui etc.) | Expects to own the screen, not share it with a shell |
| tmux pane or status line | Extra dependency; no corner box that keeps the shell normal |
| **Small PTY wrapper + ANSI** | Chosen |

## Chosen design

    terminal <-> fish-style-hud <-> PTY (N rows shorter) <-> fish
                     ^                                        |
                     +------ ESC]7777;token;cmd;... <---------+

The wrapper passes bytes through. It only follows sequence boundaries, so that it can:
redraw after a clear, give full-screen apps the whole window, keep the child's scroll
region and cursor moves out of the dock, and take its own reports out of the stream.
It is not a terminal emulator and keeps no screen contents.

Reports travel in-band, so no process is spawned per command and there are no temp
files or sockets. A per-session token stops stray file contents from scoring.
(Programs in the session can read the token. That only risks a fake score.)

**Is Rust necessary?** For scoring alone, no. For the wrapper, something with PTY and
poll access is needed. Rust was preferred and needs no crates; the cost is a small
hand-written Linux FFI layer in `sys.rs`.

## Modules

| File | Role |
|---|---|
| fish/style_hud.fish | Fish integration |
| analyzer.rs | Command line -> commands and operators |
| classify.rs | Tags and risk rule |
| score.rs, combo.rs | Points, ranks, achievements, streaks |
| hud.rs | Renderer |
| config.rs | Configuration |
| stream.rs | Output watcher |
| proxy.rs, sys.rs | PTY loop and dock layout |

## Known risks

- The redraw uses the terminal's single cursor-save slot. It waits while a program has
  a cursor saved, but for at most one second.
- Scrollback with a top-anchored region is verified in tmux only.
- Every byte of the session passes through the wrapper.

## Measured (build machine, release build)

434 KiB binary, 2.5 MB resident, no measurable CPU over 10 s idle. Printing 2 million
lines took about 2 s both with and without the wrapper (one run each).
