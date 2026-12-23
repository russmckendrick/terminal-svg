// Shared by the pages: things settling into view, and choosing from tabs.

const root = document.documentElement;
export const moving = () => root.dataset.motion !== "off";

/** Let everything marked data-reveal settle in when it is first seen */
export function reveal() {
  const seen = new IntersectionObserver(
    (all) => {
      for (const e of all) {
        if (!e.isIntersecting) continue;
        e.target.classList.add("in");
        seen.unobserve(e.target);
      }
    },
    { threshold: 0.08 },
  );
  document.querySelectorAll("[data-reveal]").forEach((el) => seen.observe(el));
}

/** Every .tabs list: arrow keys, panels, and the red mark under the choice */
export function tabs() {
  for (const list of document.querySelectorAll<HTMLElement>(".tabs")) {
    const all = [...list.querySelectorAll<HTMLButtonElement>("[role=tab]")];
    const mark = () => {
      const on = all.find((t) => t.ariaSelected === "true")!;
      list.style.setProperty("--x", `${on.offsetLeft}px`);
      list.style.setProperty("--w", `${on.offsetWidth}px`);
      list.scrollTo({
        left: on.offsetLeft - (list.clientWidth - on.offsetWidth) / 2,
        behavior: moving() ? "smooth" : "instant",
      });
    };
    const pick = (tab: HTMLButtonElement) => {
      for (const t of all) {
        const on = t === tab;
        t.ariaSelected = String(on);
        t.tabIndex = on ? 0 : -1;
        const panel = document.getElementById(t.getAttribute("aria-controls")!);
        if (panel) panel.hidden = !on;
      }
      mark();
      list.dispatchEvent(new CustomEvent("pick", { detail: tab }));
    };
    list.addEventListener("click", (e) => {
      const tab = (e.target as Element).closest<HTMLButtonElement>(
        "[role=tab]",
      );
      if (tab) pick(tab);
    });
    list.addEventListener("keydown", (e) => {
      const at = all.indexOf(document.activeElement as HTMLButtonElement);
      const tall = "tall" in list.dataset;
      const to = {
        ...(tall && { ArrowDown: at + 1, ArrowUp: at - 1 }),
        ArrowRight: at + 1,
        ArrowLeft: at - 1,
        Home: 0,
        End: all.length - 1,
      }[e.key];
      if (at < 0 || to === undefined) return;
      e.preventDefault();
      const tab = all[(to + all.length) % all.length];
      tab.focus();
      pick(tab);
    });
    // Fade the end of the row while there is more of it to scroll to
    const more = () =>
      list.classList.toggle(
        "more",
        list.scrollLeft + list.clientWidth < list.scrollWidth - 4,
      );
    list.addEventListener("scroll", more, { passive: true });
    new ResizeObserver(() => {
      mark();
      more();
    }).observe(list);
    document.fonts.ready.then(mark);
  }
}

export const clamp = (v: number, lo = 0, hi = 1) =>
  Math.min(hi, Math.max(lo, v));
/** How far `v` is from `a` to `b`, from 0 to 1 */
export const span = (v: number, a: number, b: number) =>
  clamp((v - a) / (b - a));
export const ease = (t: number) =>
  t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2;

/** Call back with how far a tall section has been scrolled, as it changes */
export function scrolled(
  section: HTMLElement,
  draw: (progress: number) => void,
) {
  let due = 0;
  const run = () => {
    due = 0;
    const r = section.getBoundingClientRect();
    if (r.bottom < -innerHeight || r.top > innerHeight * 2) return;
    draw(clamp(-r.top / Math.max(1, r.height - innerHeight)));
  };
  const ask = () => (due ||= requestAnimationFrame(run));
  addEventListener("scroll", ask, { passive: true });
  addEventListener("resize", ask);
  addEventListener("motionchange", ask);
  ask();
}
