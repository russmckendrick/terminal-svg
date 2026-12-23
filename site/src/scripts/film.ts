// An animated SVG the page can pause, wind on and look inside. The file is
// opened as a document of its own. It holds every frame at once, each shown
// for its moment by a CSS animation, and a browser goes on laying out and
// painting the ones that can't be seen. So the times are read from those
// animations, and then only the frame that is showing is kept in the page.
// Browsers stop those animations for people who ask for less motion; then
// there is nothing to open, and the still picture stays.

export interface Film {
  length: number;
  root: SVGSVGElement;
  element: HTMLObjectElement;
  seek(seconds: number): void;
}

/** Put an SVG in the page as a document, so that it can be reached into */
export function load(
  url: string,
  into: HTMLElement,
): Promise<HTMLObjectElement | null> {
  return new Promise((done) => {
    const element = document.createElement("object");
    element.type = "image/svg+xml";
    element.tabIndex = -1;
    element.ariaHidden = "true";
    element.addEventListener("load", () => done(element));
    element.addEventListener("error", () => {
      element.remove();
      done(null);
    });
    element.data = url;
    into.append(element);
  });
}

type Part = {
  style: CSSStyleDeclaration;
  on: [number, number][];
  now: boolean;
};

export async function open(
  url: string,
  length: number,
  into: HTMLElement,
): Promise<Film | null> {
  const element = await load(url, into);
  const inside = element?.contentDocument;
  const moves = inside?.getAnimations() ?? [];
  if (!element || !inside || !moves.length) {
    element?.remove();
    return null;
  }
  const parts: Part[] = [];
  const others: Animation[] = [];
  for (const move of moves) {
    move.pause();
    const effect = move.effect as KeyframeEffect;
    const frames = effect.getKeyframes();
    if (frames.some((f) => f.opacity === undefined)) {
      others.push(move);
      continue;
    }
    // Each step holds until the next one
    const on: [number, number][] = frames.flatMap((f, i) =>
      Number(f.opacity) > 0
        ? [
            [
              f.computedOffset * length,
              (frames[i + 1]?.computedOffset ?? 2) * length,
            ] as [number, number],
          ]
        : [],
    );
    const { style } = effect.target as SVGElement;
    parts.push({ style, on, now: false });
  }
  for (const { style } of parts) {
    style.animation = "none";
    style.opacity = "1";
    style.display = "none";
  }
  return {
    length,
    element,
    root: inside.documentElement as unknown as SVGSVGElement,
    seek(seconds) {
      const at = Math.max(0, Math.min(length - 0.01, seconds));
      for (const part of parts) {
        const now = part.on.some(([from, to]) => at >= from && at < to);
        if (now === part.now) continue;
        part.now = now;
        part.style.display = now ? "" : "none";
      }
      for (const move of others) move.currentTime = at * 1000;
    },
  };
}

/** Open a <Film>, once it is near enough to be needed */
export function near(box: HTMLElement): Promise<Film | null> {
  return new Promise((done) => {
    new IntersectionObserver(
      ([e], all) => {
        if (!e.isIntersecting) return;
        all.disconnect();
        open(box.dataset.film!, Number(box.dataset.length), box).then(
          (film) => {
            if (film) box.classList.add("open");
            done(film);
          },
        );
      },
      { rootMargin: "700px" },
    ).observe(box);
  });
}

/** Call back with the seconds that have passed, while `el` is on screen */
export function clock(el: Element, tick: (seconds: number) => void) {
  let frame = 0;
  let last = 0;
  const loop = (now: number) => {
    tick(Math.min(0.1, (now - last) / 1000));
    last = now;
    frame = requestAnimationFrame(loop);
  };
  new IntersectionObserver(([e]) => {
    cancelAnimationFrame(frame);
    if (!e.isIntersecting) return;
    last = performance.now();
    frame = requestAnimationFrame(loop);
  }).observe(el);
}
