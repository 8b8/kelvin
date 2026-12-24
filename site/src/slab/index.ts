import { Slab } from './engine';

const motion = matchMedia('(prefers-reduced-motion: reduce)');

export async function playIntro(canvas: HTMLCanvasElement, signal: AbortSignal): Promise<DOMRect | undefined> {
  const portrait = matchMedia('(max-aspect-ratio: 5/4)').matches;
  const slab = new Slab(canvas, portrait ? 'intro-m' : 'intro');
  let frame = 0;
  signal.addEventListener('abort', () => {
    cancelAnimationFrame(frame);
    if (canvas.classList.contains('is-lit')) window.setTimeout(() => slab.dispose(), 600);
    else slab.dispose();
  });
  await slab.load(true);
  if (signal.aborted || !slab.ready) return;
  const end = Number(slab.manifest.t_word_end);
  const [x, y, w, h] = slab.manifest.word as number[];
  slab.hold[1] = slab.hold[2] = 0.14;
  slab.done[1] = end - 0.85;
  slab.done[2] = end;
  slab.focus = [0.5, (y + h / 2) / slab.manifest.H];
  slab.attachDirect();
  return new Promise((resolve) => {
    signal.addEventListener('abort', () => resolve(undefined), { once: true });
    const start = performance.now();
    let previous = start;
    let slow = 0;
    const draw = (now: number) => {
      if (!slab.ready) return resolve(undefined);
      const t = Math.max(0, (now - start) / 1000);
      const dt = now - previous;
      previous = now;
      if (dt > 27 && t > 0.1) slow++;
      slab.time = 0.18 + t * 1.66;
      slab.syncRect();
      const done = slab.time >= end + 1.22;
      const cap = slow >= 5 && !done ? Math.max(0.72, 1 / devicePixelRatio) : 1;
      slab.draw(now / 1000, false, cap);
      if (!done) {
        frame = requestAnimationFrame(draw);
        return;
      }
      const [left, top] = slab.toClient(x, y);
      const [right, bottom] = slab.toClient(x + w, y + h);
      slab.detachDirect(true);
      canvas.classList.add('is-lit');
      resolve(new DOMRect(left, top, right - left, bottom - top));
    };
    frame = requestAnimationFrame(draw);
  });
}

async function mount(canvas: HTMLCanvasElement): Promise<void> {
  const key = canvas.dataset.slab!;
  const slab = new Slab(canvas, key);
  try {
    await slab.load();
  } catch (error) {
    slab.dispose();
    throw error;
  }
  const end = Number(slab.manifest.end);
  slab.hold[1] = 0.1;
  slab.done[1] = end - 0.58;
  let elapsed = 0;
  let last = 0;
  let visible = false;
  let frame = 0;
  let settle = 0;
  let slow = 0;
  const draw = (now: number) => {
    frame = 0;
    if (!visible || !slab.ready) return;
    const r = slab.syncRect();
    const dt = last ? Math.min(60, now - last) : 0;
    last = now;
    const started = r.top < innerHeight * 0.87;
    const before = elapsed;
    if (motion.matches) elapsed = 1600;
    else if (started) elapsed = Math.min(1600, elapsed + dt);
    const running = elapsed < 1600 && started;
    if (running && dt > 29) slow++;
    if (before < 1600 && elapsed === 1600) slab.invalidateFull();
    slab.time = elapsed === 1600 ? 30 : 0.16 + (elapsed / 1600) * (end + 1.35);
    slab.draw(now / 1000, false, running && slow >= 5 && devicePixelRatio > 1 ? 0.78 : 1);
    canvas.classList.add('is-lit');
    if (running || slab.warm) schedule();
  };
  function schedule() {
    if (visible && !frame) frame = requestAnimationFrame(draw);
  }
  const resize = () => {
    if (key === 'everything') {
      const layout = canvas.clientWidth < canvas.clientHeight ? 'compact' : 'view';
      slab.view = slab.manifest[layout] as [number, number, number];
    } else slab.view = [800, 344, innerWidth < 720 ? 1110 : 1600];
    slab.invalidateFull();
  };
  const onScroll = () => {
    if (elapsed === 0) schedule();
    clearTimeout(settle);
    settle = window.setTimeout(schedule, 110);
  };
  const observer = new IntersectionObserver((entries) => {
    slab.visible = visible = entries[entries.length - 1].isIntersecting;
    if (visible) {
      last = 0;
      window.addEventListener('scroll', onScroll, { passive: true });
      schedule();
    } else {
      window.removeEventListener('scroll', onScroll);
      clearTimeout(settle);
    }
  });
  canvas.addEventListener('invalidate', schedule);
  new ResizeObserver(resize).observe(canvas);
  motion.addEventListener('change', schedule);
  canvas.addEventListener('pointermove', (e) => {
    if (motion.matches || e.pointerType === 'touch') return;
    slab.syncRect();
    slab.pointer(e.clientX, e.clientY, true);
    schedule();
  });
  canvas.addEventListener('pointerleave', () => {
    slab.pointer(0, 0, false);
    schedule();
  });
  resize();
  observer.observe(canvas);
}

export function mountSlabs(): void {
  const lazy = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        const canvas = entry.target as HTMLCanvasElement;
        lazy.unobserve(canvas);
        void mount(canvas).catch(() => canvas.classList.add('is-off'));
      }
    },
    { rootMargin: '120% 0px' },
  );
  for (const canvas of document.querySelectorAll('main canvas[data-slab]')) lazy.observe(canvas);
}
