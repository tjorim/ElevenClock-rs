# Calendar pop-up results (issues #239 and #240)

From the [first comparison run](https://github.com/tjorim/ElevenClock-rs/actions/runs/52074837307) (`09e34b2`). Pairs are Windows 11 ARM64 / Server 2025 x64.

| | Custom | GPUI | windows-reactor |
| --- | --- | --- | --- |
| Program, compressed | 0.11 / 0.11 MB | 6.2 / 6.5 MB | 1.05 / 1.07 MB plus the runtime |
| Window visible, median | 52 / 55 ms | 140 / 132 ms | 112 / 108 ms |
| Private working set, open | 3.9 / 4.1 MiB | 9.8 / 8.3 MiB | 14.5 / 16.2 MiB |
| Private working set, closed after 2 opens | 4.1 / 4.2 MiB | 13.8 / 13.5 MiB | 6.9 / 8.1 MiB |
| The same after 22 opens | 4.2 / 4.9 MiB | 13.9 / 19.9 MiB | 8.8 / 10.9 MiB |
| Handles, after 2 and 22 opens (ARM64) | 201, 201 | 331, 333 | 405, 445 |
| Idle CPU, share of one core | 0% / 0% | 0.16% / 0.62% | 0% / 0% |
| Keyboard, mouse, closing on a click elsewhere | work | work | work |
| Named elements for a screen reader | **0** | 46 | 105 |
| Packages in the build | 28 | 396 | 37 |
| Window code, lines | about 1,040 | about 610 | about 750 |

- The windows-reactor version cut off the "Today" button and the arrows. No check caught this; the screenshots did. Fixed since, and confirmed by the screenshots of the [second run](https://github.com/tjorim/ElevenClock-rs/actions/runs/52076762893).
- The second run gave the same ranking. All versions opened faster (40, 103 and 86 ms on ARM64), and GPUI's memory after 22 opens was 20 MiB on both machines.
- windows-reactor gained 40 handles in 20 opens on both machines. The cause was not investigated.
- Its event loop ends when its last window closes, so its "closed" memory is not measured in the same state as the other two.

**Verdict: custom.** It is the lightest and starts fastest, and colors and layout are already fully ours. Its cost is the screen-reader support in #243, which the other two mostly bring along.
