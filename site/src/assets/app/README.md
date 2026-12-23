# Pictures of the Mac app

Put a light picture here for each name, and a dark one if there is one, and
build. The page makes the smaller sizes itself. Without a dark one, the light one
is shown in both. They were cropped to the window from `docs/assets/app/`.

| Files                                       | Shows                                                                                                | Where                         |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------- | ----------------------------- |
| `recording-light.png`, `recording-dark.png` | A recording in progress: Add mark, Pause, Stop                                                       | "Record a command or a shell" |
| `editor-light.png`, `editor-dark.png`       | The editor with a recording open, a stretch of the timeline selected, and the Clean up panel showing | "Edit the recording"          |
| `assistant-light.png`, `assistant-dark.png` | Watching an assistant record, with its steps and Stop                                                | Under "Record with AI"        |
| `library-light.png`, `library-dark.png`     | The library with a few recordings, some from AI                                                      | "Other features"              |
| `export-light.png`, `export-dark.png`       | The export sheet                                                                                     | "Other features"              |

Every file is **2360 by 1560**: the window at its opening size, 1180 by 780
points, on a 2x display, title bar and all, without its shadow
(`screencapture -o -l <window>`). The build stops if a size is wrong. The
list lives in `src/lib/shots.ts`.
