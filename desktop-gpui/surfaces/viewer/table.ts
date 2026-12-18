import { columnWidths, columnWindow, numeric, rowWindow } from '../../../src/lib/tables';
import { tablePageSchema, type TablePage } from '../../../src/lib/tool-output';
import { button, element, failure, ownKeys, type Mount } from './controls';

const PAGE = 200;

export async function table(mount: Mount) {
  const { api, signal, slot, stage } = mount;
  const grid = element('div', 'grid');
  ownKeys(grid);
  grid.setAttribute('role', 'table');
  grid.setAttribute('aria-label', mount.file.name);
  const canvas = element('div', 'sheet');
  grid.append(canvas);
  const tabs = element('div', 'tabs');
  tabs.setAttribute('role', 'tablist');
  tabs.setAttribute('aria-label', 'Worksheets');
  stage.classList.add('sheet-container');
  stage.replaceChildren(grid, tabs);
  let sheet = 0;
  let version = 0;
  let page: TablePage | undefined;
  let widths: number[] = [];
  let offsets: number[] = [];
  let firstRow = 0;
  let gutter = 0;
  let height = 0;
  let resize: { column: number; start: number; initial: number } | undefined;
  let scheduled = 0;
  const windowPages = new Map<number, TablePage>();
  const pending = new Set<number>();
  function schedule() {
    if (!scheduled && !signal.aborted) scheduled = requestAnimationFrame(draw);
  }
  const sizes = new ResizeObserver(schedule);
  sizes.observe(grid);
  signal.addEventListener(
    'abort',
    () => {
      sizes.disconnect();
      cancelAnimationFrame(scheduled);
    },
    { once: true },
  );

  async function read(start: number) {
    const request = version;
    pending.add(start);
    try {
      const fetched = tablePageSchema.parse(
        await api.ask({ method: 'table', slot, sheet, start, count: PAGE }),
      );
      if (signal.aborted || request !== version) return;
      if (fetched.sheet !== sheet || fetched.start !== start || !fetched.sheets[sheet]) {
        throw new Error('Could not read this sheet.');
      }
      windowPages.set(start, fetched);
      if (start === 0) first(fetched);
      schedule();
    } catch (error) {
      if (request === version) failure(mount, error);
    } finally {
      if (request === version) pending.delete(start);
    }
  }
  function align() {
    offsets = [0];
    for (const width of widths) offsets.push(offsets[offsets.length - 1] + width);
    canvas.style.width = offsets[offsets.length - 1] + gutter + 'px';
  }
  function first(data: TablePage) {
    page = data;
    const meta = page.sheets[sheet];
    grid.setAttribute('aria-rowcount', String(meta.rows));
    grid.setAttribute('aria-colcount', String(meta.columns));
    const scale =
      parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--text-scale')) || 1;
    height = Math.round(30 * scale);
    grid.style.setProperty('--row', height + 'px');
    widths = columnWidths(page.rows, meta.columns, page.lengths, scale);
    firstRow = meta.firstRow;
    gutter = Math.ceil((String(firstRow + meta.rows).length * 7.4 + 24) * scale);
    align();
    tabs.hidden = data.sheets.length < 2;
    const items = data.sheets.map((info, index) => {
      const item = button(info.name, () => {
        if (index === sheet) return;
        const prior = tabs.children[sheet] as HTMLButtonElement;
        prior.tabIndex = -1;
        prior.setAttribute('aria-selected', 'false');
        item.tabIndex = 0;
        item.setAttribute('aria-selected', 'true');
        sheet = index;
        version++;
        pending.clear();
        windowPages.clear();
        page = undefined;
        canvas.replaceChildren();
        resize = undefined;
        grid.scrollTop = 0;
        grid.scrollLeft = 0;
        void read(0);
      });
      item.setAttribute('role', 'tab');
      item.setAttribute('aria-selected', String(index === sheet));
      item.tabIndex = index === sheet ? 0 : -1;
      item.onkeydown = (event) => {
        const to = { ArrowLeft: index - 1, ArrowRight: index + 1, Home: 0, End: items.length - 1 }[
          event.key
        ];
        if (to === undefined) return;
        const next = items[(to + items.length) % items.length];
        event.preventDefault();
        next.focus();
        next.click();
      };
      return item;
    });
    const focused = tabs.contains(document.activeElement);
    tabs.replaceChildren(...items);
    if (focused) items[sheet].focus({ preventScroll: true });
  }
  function row(index: number, content: string[], columns: number[], top: number) {
    const header = index === 0;
    const strip = element('div', header ? 'row header' : 'row');
    strip.setAttribute('role', 'row');
    strip.setAttribute('aria-rowindex', String(index + 1));
    strip.style.top = top + 'px';
    const number = element('div', 'cell number', String(firstRow + index));
    number.style.width = gutter + 'px';
    number.setAttribute('role', 'rowheader');
    strip.append(number);
    for (const column of columns) {
      const text = content[column] || '';
      const cell = element('div', 'cell', text);
      cell.title = text;
      cell.setAttribute('role', header ? 'columnheader' : 'cell');
      cell.setAttribute('aria-colindex', String(column + 1));
      if (numeric(text)) cell.classList.add('numeric');
      cell.style.width = widths[column] + 'px';
      cell.style.left = gutter + offsets[column] + 'px';
      if (header) {
        const handle = element('span', 'column-size');
        handle.setAttribute('role', 'separator');
        handle.setAttribute('aria-orientation', 'vertical');
        handle.setAttribute(
          'aria-label',
          'Resize column ' + (column + page!.sheets[sheet].firstColumn),
        );
        handle.setAttribute('aria-valuenow', String(widths[column]));
        handle.tabIndex = 0;
        handle.onkeydown = (event) => {
          const change = { ArrowLeft: -10, ArrowRight: 10 }[event.key];
          if (!change) return;
          event.preventDefault();
          widths[column] = Math.max(36, widths[column] + change);
          align();
          schedule();
        };
        handle.onpointerdown = (event) => {
          event.preventDefault();
          grid.setPointerCapture(event.pointerId);
          resize = { column, start: event.clientX, initial: widths[column] };
        };
        cell.append(handle);
      }
      strip.append(cell);
    }
    return strip;
  }
  grid.onpointermove = (event) => {
    if (!resize) return;
    widths[resize.column] = Math.max(36, resize.initial + event.clientX - resize.start);
    align();
    schedule();
  };
  grid.onlostpointercapture =
    grid.onpointercancel =
    grid.onpointerup =
      () => {
        resize = undefined;
      };
  function draw() {
    scheduled = 0;
    if (!page || signal.aborted) return;
    const meta = page.sheets[sheet];
    if (!meta.rows) {
      canvas.style.height = 'auto';
      canvas.replaceChildren(element('div', 'notice', 'Empty sheet'));
      return;
    }
    const visible = rowWindow({
      row: height,
      rows: meta.rows - 1,
      scrollTop: grid.scrollTop,
      viewport: grid.clientHeight - height,
    });
    const columns = columnWindow({
      offsets,
      gutter,
      scrollLeft: grid.scrollLeft,
      viewport: grid.clientWidth,
    });
    canvas.style.height = visible.height + height + 'px';
    const selection = canvas.contains(document.activeElement)
      ? document.activeElement?.parentElement?.getAttribute('aria-colindex')
      : null;
    const fragment = document.createDocumentFragment();
    fragment.append(row(0, page.rows[0] || [], columns, 0));
    const used = new Set([0]);
    for (let index = visible.first; index <= visible.last; index++) {
      const start = Math.floor((index + 1) / PAGE) * PAGE;
      used.add(start);
      const data = windowPages.get(start);
      if (!data && !pending.has(start)) void read(start);
      const text = data?.rows[index + 1 - start];
      if (text)
        fragment.append(
          row(index + 1, text, columns, visible.top + height * (1 + index - visible.first)),
        );
    }
    for (const start of windowPages.keys()) if (!used.has(start)) windowPages.delete(start);
    canvas.replaceChildren(fragment);
    if (selection)
      canvas
        .querySelector<HTMLElement>('[aria-colindex="' + selection + '"] .column-size')
        ?.focus({ preventScroll: true });
  }
  grid.addEventListener('scroll', schedule, { passive: true, signal });
  await read(0);
}
