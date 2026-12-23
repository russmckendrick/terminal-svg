// The built-in themes' own colours, read from the repo's themes/*.toml.
import { THEME_META } from "./gallery";
const files = import.meta.glob<string>("../../../themes/*.toml", {
  query: "?raw",
  import: "default",
  eager: true,
});
export const themes = THEME_META.map(({ key, label }) => {
  const toml = files[`../../../themes/${key}.toml`];
  const colour = (name: string) =>
    toml.match(new RegExp(`^${name}\\s*=\\s*"(#[0-9a-f]+)"`, "im"))![1];
  return {
    key,
    label,
    back: colour("background"),
    ink: colour("foreground"),
    accents: ["red", "yellow", "green", "cyan", "blue", "magenta"].map(colour),
  };
});
