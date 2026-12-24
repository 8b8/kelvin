import '@fontsource-variable/schibsted-grotesk/wght.css';
import '@fontsource-variable/red-hat-mono/wght.css';
import '../styles/tokens.css';
import '../styles/base.css';
import '../styles/sections.css';
import '../styles/cta.css';
import '../styles/polish.css';
import '../styles/docs.css';
import { wireNav } from '../ui/nav';
import { enhance } from './guide';
import '../styles/guide.css';
import { trackSections } from '../ui/seen';

const page = location.pathname;
const track = (event: string, props: Record<string, unknown>) => window.posthog?.capture(event, { page, ...props });
const still = matchMedia('(prefers-reduced-motion: reduce)');

wireNav(document.getElementById('nav')!);
enhance(page.replace(/index\.html$/, ''));

function copyText(pre: HTMLPreElement): string {
  const cmds = [...pre.querySelectorAll('.cmd')];
  return cmds.length ? cmds.map((c) => c.textContent).join('\n') : (pre.textContent ?? '').trimEnd();
}

for (const term of document.querySelectorAll<HTMLElement>('.term')) {
  const pre = term.querySelector('pre');
  const head = term.querySelector('.term-head');
  if (!pre || !head || !(pre.querySelector('.cmd') || 'copy' in term.dataset)) continue;
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'copy-btn';
  btn.innerHTML = '<span>Copy</span><span aria-hidden="true">Copied</span>';
  btn.setAttribute('aria-label', `Copy ${head.firstElementChild?.textContent ?? 'code'}`);
  let reset = 0;
  btn.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(copyText(pre));
    } catch {
      return;
    }
    btn.classList.add('is-copied');
    clearTimeout(reset);
    reset = window.setTimeout(() => btn.classList.remove('is-copied'), 1600);
    track('docs_copied', { block: term.dataset.name ?? head.firstElementChild?.textContent });
  });
  head.append(btn);
}

for (const tabs of document.querySelectorAll<HTMLElement>('.doc-tabs')) {
  const panels = [...tabs.querySelectorAll<HTMLElement>('.tab-panel')];
  const list = document.createElement('div');
  list.className = 'tab-list';
  list.setAttribute('role', 'tablist');
  list.setAttribute('aria-label', tabs.dataset.label ?? 'Options');
  list.style.setProperty('--n', String(panels.length));
  const chip = document.createElement('i');
  chip.className = 'tab-chip';
  chip.setAttribute('aria-hidden', 'true');
  list.append(chip);
  const buttons = panels.map((panel, i) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.id = `${panel.id}-tab`;
    b.setAttribute('role', 'tab');
    b.setAttribute('aria-controls', panel.id);
    b.textContent = panel.dataset.tab ?? '';
    panel.setAttribute('role', 'tabpanel');
    panel.setAttribute('aria-labelledby', b.id);
    b.addEventListener('click', () => {
      select(i);
      track('docs_tab', { tab: b.textContent });
    });
    list.append(b);
    return b;
  });
  const select = (at: number, focus = false) => {
    buttons.forEach((b, i) => {
      b.setAttribute('aria-selected', String(i === at));
      b.tabIndex = i === at ? 0 : -1;
      panels[i].hidden = i !== at;
    });
    list.style.setProperty('--i', String(at));
    if (focus) buttons[at].focus();
  };
  list.addEventListener('keydown', (e) => {
    const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0) return;
    const to = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: buttons.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    select((to + buttons.length) % buttons.length, true);
  });
  tabs.prepend(list);
  select(0);
}

const side = document.getElementById('docs-index')!;
if ('popover' in side) {
  const mobile = matchMedia('(max-width: 899px)');
  const menu = () => {
    side.popover = mobile.matches ? 'auto' : null;
  };
  mobile.addEventListener('change', menu);
  menu();
}

const toc = document.querySelector<HTMLElement>('.doc-toc');
if (toc) {
  const rail = toc.querySelector<HTMLElement>('.doc-toc-rail')!;
  const via = toc.querySelector<HTMLElement>('.doc-toc-via')!;
  const links = [...toc.querySelectorAll<HTMLAnchorElement>('a')];
  const heads = links.map((a) => document.getElementById(a.hash.slice(1))!);
  let current = -1;
  let queued = false;
  const place = () => {
    queued = false;
    if (!toc.offsetParent) return;
    const line = innerHeight * 0.3;
    let at = heads.reduce((last, h, i) => (h.getBoundingClientRect().top < line ? i : last), -1);
    if (innerHeight + scrollY >= document.documentElement.scrollHeight - 4) at = heads.length - 1;
    if (at === current) return;
    current = at;
    links.forEach((a, i) =>
      i === at ? a.setAttribute('aria-current', 'location') : a.removeAttribute('aria-current'),
    );
    toc.classList.toggle('is-live', at >= 0);
    if (at < 0) return rail.style.setProperty('--toc-fill', '0');
    const a = links[at];
    const y = a.parentElement!.offsetTop + a.offsetHeight / 2 - 4;
    via.style.setProperty('--via-y', `${y}px`);
    rail.style.setProperty('--toc-fill', String((y + 4) / rail.offsetHeight));
  };
  const queue = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(place);
  };
  addEventListener('scroll', queue, { passive: true });
  addEventListener('resize', queue, { passive: true });
  place();
}

const races = document.querySelectorAll<HTMLElement>('.race');
if (still.matches) races.forEach((r) => r.classList.add('is-run'));
else {
  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        e.target.classList.add('is-run');
        io.unobserve(e.target);
      }
    },
    { threshold: 0.4 },
  );
  races.forEach((r) => io.observe(r));
}

trackSections(document.querySelectorAll('.doc h2[id]'));

document.documentElement.dataset.ready = '1';
