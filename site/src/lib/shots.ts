// Every picture of the Mac app the site has room for. The app's window opens
// at 1180 by 780 points, so at 2x a picture of it is 2360 by 1560.
const window = { width: 2360, height: 1560 };

export const shots = {
  editor: {
    ...window,
    shows: "The editor",
    alt: "The Terminal SVG editor. A recording fills the window, with style choices beside it and a timeline underneath.",
  },
  recording: {
    ...window,
    shows: "Recording a terminal",
    alt: "A terminal being recorded in Terminal SVG, with Add mark, Pause and Stop above it.",
  },
  cut: {
    ...window,
    shows: "Cutting a stretch of the timeline",
    alt: "The Terminal SVG editor with part of the timeline selected, ready to cut out.",
  },
  assistant: {
    ...window,
    shows: "Watching an assistant record",
    alt: "Terminal SVG showing an assistant's recording as it happens, with a list of its steps and a button to stop it.",
  },
  library: {
    ...window,
    shows: "The library",
    alt: "The Terminal SVG library, with a field to record a command and everything recorded so far.",
  },
  export: {
    ...window,
    shows: "Exporting",
    alt: "The Terminal SVG export sheet, with a choice of animated SVG, light and dark SVG, still SVG and PNG.",
  },
} as const;

export type ShotName = keyof typeof shots;
