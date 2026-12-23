// Everything terminal-svg drew for the site, by name, with its size.
const urls = {
  ...import.meta.glob<string>("../assets/out/*.svg", {
    query: "?url&no-inline",
    import: "default",
    eager: true,
  }),
  ...import.meta.glob<string>("../assets/themes/*.svg", {
    query: "?url&no-inline",
    import: "default",
    eager: true,
  }),
};
const raws = {
  ...import.meta.glob<string>("../assets/out/*.svg", {
    query: "?raw",
    import: "default",
    eager: true,
  }),
  ...import.meta.glob<string>("../assets/themes/*.svg", {
    query: "?raw",
    import: "default",
    eager: true,
  }),
};

const packed = async (text: string) =>
  (
    await new Response(
      new Blob([text]).stream().pipeThrough(new CompressionStream("gzip")),
    ).arrayBuffer()
  ).byteLength;
const sizes = Object.fromEntries(
  await Promise.all(
    Object.entries(raws).map(
      async ([path, raw]) => [path, await packed(raw)] as const,
    ),
  ),
);

export interface Output {
  url: string;
  raw: string;
  width: number;
  height: number;
  /** Seconds, or 0 for one that doesn't move */
  length: number;
  /** What a browser downloads, in KB */
  kb: number;
}

export function output(name: string, folder = "out"): Output {
  const path = `../assets/${folder}/${name}.svg`;
  const raw = raws[path];
  if (!raw) throw new Error(`There is no ${path}. See scripts/render.sh`);
  const [, width, height] = raw.match(/width="([\d.]+)" height="([\d.]+)"/)!;
  return {
    url: urls[path],
    raw,
    width: Number(width),
    height: Number(height),
    length: Number(raw.match(/animation-duration:([\d.]+)s/)?.[1] ?? 0),
    kb: Math.round(sizes[path] / 1000),
  };
}
