// Just enough colour for the commands and config on this site: comments,
// strings and options. Everything else stays plain.
export const escape = (s: string) =>
  s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");

const parts =
  /(^|\s)(#[^\n]*)|("(?:[^"\\\n]|\\.)*"|'[^'\n]*')|(^|\s)(--?[A-Za-z][\w-]*)/gm;

export function highlight(code: string): string {
  let html = "";
  let at = 0;
  for (const m of code.matchAll(parts)) {
    const lead = m[1] ?? m[4] ?? "";
    const [kind, text] = m[2] ? ["c", m[2]] : m[3] ? ["s", m[3]] : ["o", m[5]];
    html +=
      escape(code.slice(at, m.index) + lead) +
      `<span class="${kind}">${escape(text)}</span>`;
    at = m.index + m[0].length;
  }
  return html + escape(code.slice(at));
}
