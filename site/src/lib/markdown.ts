// Markdown from the repo and from GitHub releases, made into this site's HTML.
import { marked } from "marked";
import { REPO_URL } from "./releases";
import { escape, highlight } from "./highlight";

export interface Heading {
  level: 2 | 3;
  text: string;
  id: string;
}

const names: Record<string, string> = {
  sh: "Terminal",
  shell: "Terminal",
  bash: "Terminal",
  powershell: "PowerShell",
  toml: "TOML",
  json: "JSON",
};

export function plain(html: string): string {
  return html
    .replace(/<[^>]+>/g, "")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, "&");
}

/** Links between the docs stay on the site; the rest of the repo is on GitHub */
function links(html: string): string {
  return html
    .replace(/href="README\.md(#[^"]*)?"/g, 'href="/docs/"')
    .replace(
      /href="([a-z-]+)\.md(#[^"]+)?"/g,
      (_, slug: string, hash = "") => `href="/docs/${slug}/${hash}"`,
    )
    .replace(
      /href="\.\.\/([^"]*)"/g,
      (_, path: string) => `href="${REPO_URL}/blob/main/${path}"`,
    )
    .replace(
      /(href|src)="(assets\/[^"]*)"/g,
      (_, attribute: string, path: string) =>
        `${attribute}="${REPO_URL}/raw/main/docs/${path}"`,
    );
}

function code(html: string): string {
  return html.replace(
    /<pre><code(?: class="language-([^"]+)")?>([\s\S]*?)<\/code><\/pre>/g,
    (_, language: string | undefined, body: string) => {
      const text = plain(body).trimEnd();
      const name = names[language ?? ""] ?? language ?? "Text";
      return `<div class="code"><div class="code-bar"><span class="code-title">${escape(name)}</span><button type="button" class="copy" data-copy="${escape(text)}">Copy</button></div><pre tabindex="0"><code>${language ? highlight(text) : escape(text)}</code></pre></div>`;
    },
  );
}

export async function render(source: string): Promise<string> {
  const html = await marked.parse(source);
  return code(links(html))
    .replace(/<table>/g, '<div class="table"><table>')
    .replace(/<\/table>/g, "</table></div>")
    .replace(/<img /g, '<img loading="lazy" decoding="async" ');
}

/** Give every heading an address. These are linked to, so don't change how
    they are made. */
export function headings(html: string): { html: string; toc: Heading[] } {
  const toc: Heading[] = [];
  const seen = new Map<string, number>();
  const out = html.replace(
    /<h([23])>([\s\S]*?)<\/h\1>/g,
    (_, depth: string, content: string) => {
      const text = plain(content).trim();
      const base =
        text
          .toLowerCase()
          .replace(/[^a-z0-9]+/g, "-")
          .replace(/^-|-$/g, "") || "section";
      const count = (seen.get(base) ?? 0) + 1;
      seen.set(base, count);
      const id = count === 1 ? base : `${base}-${count}`;
      toc.push({ level: Number(depth) as 2 | 3, text, id });
      return `<h${depth} id="${id}">${content}<a class="anchor" href="#${id}" aria-label="Link to ${escape(text)}">#</a></h${depth}>`;
    },
  );
  return { html: out, toc };
}
