# Pictures of the Mac app

Put two files here for each name, one in each appearance, and build. The page
swaps its placeholder for them, and makes the smaller sizes itself.

| Files                                       | Shows                                                                      | Where                      |
| ------------------------------------------- | -------------------------------------------------------------------------- | -------------------------- |
| `editor-light.png`, `editor-dark.png`       | The editor with a finished recording open, Style panel showing             | Top of the front page      |
| `recording-light.png`, `recording-dark.png` | A recording in progress: Add mark, Pause, Stop                             | "Press Record."            |
| `cut-light.png`, `cut-dark.png`             | The editor with a stretch of the timeline selected, Clean up panel showing | "Cut the waiting."         |
| `assistant-light.png`, `assistant-dark.png` | Watching an assistant record, with its steps and Stop                      | "Ask Claude to record it." |
| `library-light.png`, `library-dark.png`     | The library with a few recordings, some from AI                            | "And the rest."            |
| `export-light.png`, `export-dark.png`       | The export sheet                                                           | "And the rest."            |

Every file is **2360 by 1560**: the window at its opening size, 1180 by 780
points, on a 2x display, title bar and all, without its shadow
(`screencapture -o -l <window>`). The build stops if a size is wrong. The
list lives in `src/lib/shots.ts`.
