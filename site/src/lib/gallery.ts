// Gallery SVGs live at the repo root (/gallery), outside site/. Vite emits each
// one into dist/_astro/ with a content hash via the ?url glob, so nothing is
// committed twice. The ?raw glob is only used to read intrinsic dimensions.

// Theme names contain hyphens (catppuccin-mocha, github-dark, ...), so
// filenames must be parsed against this explicit list, never split on '-'.
const THEMES = [
  "catppuccin-mocha",
  "dracula",
  "github-dark",
  "github-light",
  "nord",
  "powershell",
  "solarized-dark",
  "tokyo-night",
  "ubuntu",
] as const;

export interface GalleryItem {
  theme: string;
  fixture: string;
  url: string;
  width: number;
  height: number;
  animated: boolean;
  still?: string;
}

const urls = import.meta.glob<string>("../../../gallery/*.svg", {
  query: "?url&no-inline",
  import: "default",
  eager: true,
});

// Drawn by scripts/render.sh, for when motion is off
const stills = import.meta.glob<string>("../assets/still/*.svg", {
  query: "?url&no-inline",
  import: "default",
  eager: true,
});

const raws = import.meta.glob<string>("../../../gallery/*.svg", {
  query: "?raw",
  import: "default",
  eager: true,
});

function dimensions(svg: string): { width: number; height: number } {
  const w = svg.match(/\bwidth="(\d+(?:\.\d+)?)"/);
  const h = svg.match(/\bheight="(\d+(?:\.\d+)?)"/);
  return { width: w ? Number(w[1]) : 668, height: h ? Number(h[1]) : 400 };
}

export const items: GalleryItem[] = Object.entries(urls)
  .map(([path, url]) => {
    const base = path
      .split("/")
      .pop()!
      .replace(/\.svg$/, "");
    const theme = THEMES.find((t) => base.startsWith(`${t}-`));
    if (!theme)
      throw new Error(`Gallery file has unknown theme prefix: ${base}`);
    const fixture = base.slice(theme.length + 1);
    return {
      theme,
      fixture,
      url,
      ...dimensions(raws[path] ?? ""),
      animated: fixture.endsWith("-anim"),
      still: stills[`../assets/still/${base}.svg`],
    };
  })
  .sort(
    (a, b) =>
      a.fixture.localeCompare(b.fixture) || a.theme.localeCompare(b.theme),
  );

export const themes: string[] = [...new Set(items.map((i) => i.theme))].sort();
export const fixtures: string[] = [
  ...new Set(items.map((i) => i.fixture)),
].sort();

export const THEME_META = [
  { key: "dracula", label: "Dracula" },
  { key: "catppuccin-mocha", label: "Catppuccin Mocha" },
  { key: "nord", label: "Nord" },
  { key: "tokyo-night", label: "Tokyo Night" },
  { key: "github-dark", label: "GitHub Dark" },
  { key: "github-light", label: "GitHub Light" },
  { key: "solarized-dark", label: "Solarized Dark" },
  { key: "powershell", label: "PowerShell" },
  { key: "ubuntu", label: "Ubuntu" },
] as const;

export const FIXTURE_META = [
  { key: "starship", label: "Prompt" },
  { key: "typing-anim", label: "Typing" },
  { key: "progress", label: "Progress" },
  { key: "sgr-styles", label: "Text styles" },
  { key: "colors16", label: "16 colours" },
  { key: "colors256", label: "256 colours" },
  { key: "truecolor", label: "True colour" },
  { key: "boxdrawing", label: "Box drawing" },
  { key: "cjk-emoji", label: "Languages and emoji" },
  { key: "typing-v3-anim", label: "Typing, asciicast v3" },
] as const;

export function themeLabel(key: string): string {
  return THEME_META.find((t) => t.key === key)?.label ?? key;
}

export function fixtureLabel(key: string): string {
  return FIXTURE_META.find((f) => f.key === key)?.label ?? key;
}
