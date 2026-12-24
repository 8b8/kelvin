import { el, link } from '../ui/dom';
import { figures } from './figures';
import {
  jobNames,
  largestGainFirst,
  mebibytes,
  measured as data,
  peakJobs,
  percentLess,
  shorter,
  speedup,
} from '../ui/jobs';
import copy from '../content/copy.json';

function searchDocs() {
  const dialog = document.querySelector<HTMLDialogElement>('#search-docs')!;
  const input = dialog.querySelector('input')!;
  const nav = dialog.querySelector('nav')!;
  const items = Array.from(dialog.querySelectorAll('a'));
  const show = () => {
    dialog.showModal();
    input.select();
  };
  document.querySelectorAll<HTMLElement>('.find-doc').forEach((button) => (button.onclick = show));
  input.oninput = () => {
    const words = input.value.toLowerCase().trim().split(/\s+/);
    for (const item of items) item.hidden = !words.every((w) => item.textContent.toLowerCase().includes(w));
    dialog.scrollTop = 0;
    nav.querySelector('p')!.hidden = items.some((item) => !item.hidden);
  };
  input.onkeydown = (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      items.find((item) => !item.hidden)?.click();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      items.find((item) => !item.hidden)?.focus();
    }
  };
  dialog.onclick = (e) => {
    if (e.target === dialog || (e.target as Element).closest('a')) dialog.close();
  };
  document.addEventListener('keydown', (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      show();
    }
  });
}

function select(label: string, choices: string[]) {
  const control = el('select');
  control.setAttribute('aria-label', label);
  choices.forEach((name) => control.add(new Option(name)));
  return control;
}

function benchmarks(container: HTMLElement) {
  const names: Record<string, string> = copy.every.boards;
  const jobName = (job: string) => jobNames[job] ?? job;
  const boards = select('Board', ['All boards', ...Object.values(names)]);
  const jobs = select('Job', []);
  const tools = el('div', 'figure-tools benchmark-tools');
  const metric = select('Measure', ['Time', 'Peak memory']);
  const setJobs = () => {
    const prev = jobs.value;
    const source = metric.selectedIndex ? peakJobs : data;
    jobs.replaceChildren(
      new Option('All jobs'),
      ...[...new Set(source.map((r) => jobName(r.job)))].sort().map((s) => new Option(s)),
    );
    jobs.value = prev;
    if (jobs.selectedIndex < 0) jobs.selectedIndex = 0;
  };
  tools.append(metric, boards, jobs, link('', '#method', 'Method'));
  const summary = el('p', 'doc-lead');
  summary.setAttribute('aria-live', 'polite');
  const output = el('div', 'all-results');
  output.setAttribute('role', 'region');
  output.setAttribute('aria-label', 'Benchmark results');
  output.tabIndex = 0;
  const incomplete = el('details');
  incomplete.append(el('summary', '', '2 incomplete comparisons'), ...copy.every.failed.map((s) => el('p', '', s)));
  const render = () => {
    const memory = metric.selectedIndex === 1;
    const source = memory ? peakJobs : data;
    const rows = source.filter(
      (r) =>
        (!boards.selectedIndex || names[r.board] === boards.value) &&
        (!jobs.selectedIndex || jobName(r.job) === jobs.value),
    );
    const count = rows.length === source.length ? 'all ' + source.length : rows.length + ' of ' + source.length;
    summary.textContent = 'Showing ' + count + (memory ? ' peak memory readings in MiB.' : ' timings in seconds.');
    const table = el('table');
    table
      .createTHead()
      .insertRow()
      .append(...['Job', 'Kelvin', 'KiCad 10', memory ? 'Less RAM' : 'Speedup'].map((s) => el('th', '', s)));
    const body = table.createTBody();
    table.tHead!.rows[0].cells[3].setAttribute('aria-sort', 'descending');
    const quantity = (value: number) => {
      const cell = el('td', '', memory ? mebibytes(value) : shorter(value));
      cell.append(el('span', 'metric-unit', memory ? ' MiB' : ' s'));
      return cell;
    };
    for (const row of rows.sort(largestGainFirst(memory))) {
      const name = el('th', '', jobName(row.job));
      const info = [
        boards.selectedIndex ? '' : names[row.board],
        row.kind === 'derived' ? 'Estimate' : row.kind === 'phase' ? 'Timed step' : '',
      ].filter(Boolean);
      if (info.length) name.append(el('small', '', info.join(' · ')));
      body
        .insertRow()
        .append(
          name,
          quantity(memory ? row.peak!.kelvin : row.kelvin),
          quantity(memory ? row.peak!.kicad : row.kicad),
          el('td', '', memory ? percentLess(row.peak!.kelvin, row.peak!.kicad) : speedup(row.ratio)),
        );
    }
    output.replaceChildren(rows.length ? table : el('p', '', 'No matching jobs. Choose another board.'));
    output.scrollTop = 0;
  };
  boards.onchange = jobs.onchange = render;
  metric.onchange = () => {
    setJobs();
    render();
  };
  setJobs();
  render();
  container.append(summary, tools, output, incomplete);
}

function shortcuts(container: HTMLElement) {
  const tables = Array.from(document.querySelectorAll<HTMLTableElement>('.doc table')).filter(
    (t) => t.tHead?.textContent.includes('macOS') && t.tHead.rows[0].cells.length === 3,
  );
  const editors = tables.map((t) => t.parentElement!.previousElementSibling!.textContent.replace(/^#/, ''));
  const editor = select('Editor', ['All editors', ...editors]);
  editor.selectedIndex = editors.indexOf('Board editor') + 1;
  const os = select('Operating system', ['Windows and Linux', 'macOS']);
  os.selectedIndex = Number(/Mac/.test(navigator.platform));
  const filter = el('input');
  filter.type = 'search';
  filter.placeholder = 'Find an action or a key';
  filter.setAttribute('aria-label', filter.placeholder);
  filter.value = 'route';
  const keyboard = el('div', 'keymap');
  for (const row of ['1234567890-=', 'QWERTYUIOP', 'ASDFGHJKL', 'ZXCVBNM']) {
    const strip = el('div');
    for (const key of row) strip.append(el('kbd', '', key));
    keyboard.append(strip);
  }
  const results = el('div', 'bindings');
  const render = () => {
    results.replaceChildren();
    const pressed = new Set<string>();
    tables.forEach((table, i) => {
      if (editor.selectedIndex && i + 1 !== editor.selectedIndex) return;
      for (const row of table.tBodies[0].rows) {
        const name = row.cells[0].textContent;
        const key = row.cells[os.selectedIndex + 1].textContent;
        if (!(name + ' ' + key).toLowerCase().includes(filter.value.trim().toLowerCase())) continue;
        const result = el('div', 'binding', name);
        if (!editor.selectedIndex) result.append(el('small', '', editors[i]));
        result.append(el('kbd', '', key));
        results.append(result);
        pressed.add(key.slice(-1).toUpperCase());
      }
    });
    if (!results.children.length) results.textContent = 'No matching shortcuts.';
    keyboard.querySelectorAll('kbd').forEach((k) => k.classList.toggle('pressed', pressed.has(k.textContent)));
  };
  os.onchange = editor.onchange = filter.oninput = render;
  const tools = el('div', 'figure-tools');
  tools.append(editor, os);
  container.append(tools, keyboard, filter, results);
  render();
}

function command(container: HTMLElement) {
  const job = select('Command', ['Design rule check', 'Electrical rule check', 'Gerber export']);
  const strict = el('input');
  strict.type = 'checkbox';
  const label = el('label');
  label.append(strict, ' Fail on violations');
  const code = el('div', 'arguments');
  const copyBtn = el('button', '', 'Copy');
  const update = () => {
    const i = job.selectedIndex;
    label.hidden = i === 2;
    const args = [
      'kelvin',
      ['pcb drc', 'sch erc', 'pcb export gerbers'][i] + (i !== 2 && strict.checked ? ' --exit-code-violations' : ''),
      '-o ' + ['drc.rpt', 'erc.rpt', 'gerbers/'][i],
      i === 1 ? 'schematic.kicad_sch' : 'board.kicad_pcb',
    ];
    code.replaceChildren(
      ...args.map((v, j) => {
        const part = el('code', '', v);
        part.append(
          el(
            'small',
            '',
            ['Program', 'Command', i === 2 ? 'Output folder' : 'Report', i === 1 ? 'Schematic' : 'Board'][j],
          ),
        );
        return part;
      }),
    );
    copyBtn.textContent = 'Copy';
    copyBtn.onclick = async () => {
      try {
        await navigator.clipboard.writeText(args.join(' '));
        copyBtn.textContent = 'Copied';
      } catch {
        copyBtn.textContent = 'Select text to copy';
      }
    };
  };
  job.onchange = strict.onchange = update;
  const tools = el('div', 'figure-tools');
  tools.append(job, copyBtn);
  container.append(tools, code, label, link('ci-link', '/ci/', 'Use in GitHub Actions'));
  update();
}

function migration(container: HTMLElement) {
  const tables = Array.from(document.querySelectorAll<HTMLTableElement>('.doc table'));
  const source = select('Previous editor', ['KiCad', 'Altium']);
  const list = el('div', 'bindings');
  source.onchange = () => {
    const rows = Array.from(tables[source.selectedIndex].tBodies[0].rows);
    list.replaceChildren(
      ...rows.map((row) => {
        const line = el('div', 'binding');
        line.append(el('span', '', row.cells[0].textContent), el('span', '', row.cells[1].textContent));
        return line;
      }),
    );
  };
  source.dispatchEvent(new Event('change'));
  container.append(source, list);
}

export function enhance(path: string) {
  const h1 = document.querySelector('.doc h1')!;
  const panel = el('div', 'guide-figure');
  const page = path.split('/').filter(Boolean).pop() ?? '';
  if (page === 'speed') benchmarks(panel);
  else if (page === 'keyboard-shortcuts') shortcuts(panel);
  else if (page === 'command-line') command(panel);
  else if (page === 'from-kicad-and-altium') migration(panel);
  else panel.innerHTML = figures[page] ?? '';
  if (page === 'mcp') document.querySelector('.doc-tabs')?.after(panel);
  else if (page === 'window') {
    const figure = document.querySelector('.doc figure')!;
    const frame = figure.querySelector('.shot-frame')!;
    for (const [key, name] of [
      ['side', 'Layers'],
      ['switch', 'Views'],
      ['checks', 'Checks'],
      ['bottom', 'Tool strip'],
    ]) {
      const callout = el('span', 'callout ' + key, name);
      callout.setAttribute('aria-hidden', 'true');
      frame.append(callout);
    }
    figure.classList.add('window-diagram');
    panel.prepend(figure);
    h1.after(panel);
  } else h1.after(panel);
  searchDocs();
}
