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
      const to = {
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
