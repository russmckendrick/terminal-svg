// The docs are the Markdown in the repo's docs/, read when the site is built.
import { headings, plain, render, type Heading } from "./markdown";

export interface Doc {
  slug: string;
  /** Its own heading */
  title: string;
  /** A shorter one, for menus */
  name: string;
  description: string;
  html: string;
  toc: Heading[];
}

const sources = import.meta.glob<string>(
  ["../../../docs/*.md", "!../../../docs/README.md"],
  { query: "?raw", import: "default", eager: true },
);

// In menu order. One that isn't here comes last, under its own heading.
const names: Record<string, string> = {
  install: "Install",
  app: "Mac app",
  usage: "Command line",
  mcp: "AI assistants",
  themes: "Themes",
  architecture: "How it works",
};
const order = Object.keys(names);
const place = (slug: string) =>
  (order.indexOf(slug) + order.length + 1) % (order.length + 1);

function shorten(text: string): string {
  const flat = text.replace(/\s+/g, " ").trim();
  return flat.length > 180
    ? `${flat.slice(0, 177).replace(/\s+\S*$/, "")}…`
    : flat;
}

export const docs: Doc[] = (
  await Promise.all(
    Object.entries(sources).map(async ([path, source]) => {
      const slug = path.split("/").pop()!.replace(/\.md$/, "");
      const html = await render(source);
      const title = plain(html.match(/<h1>([\s\S]*?)<\/h1>/)?.[1] ?? slug);
      const first = plain(html.match(/<p>([\s\S]*?)<\/p>/)?.[1] ?? title);
      const body = headings(html.replace(/<h1>[\s\S]*?<\/h1>\s*/, ""));
      return {
        slug,
        title,
        name: names[slug] ?? title,
        description: shorten(first),
        ...body,
      };
    }),
  )
).sort((a, b) => place(a.slug) - place(b.slug));
