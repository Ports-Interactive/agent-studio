// @ts-nocheck: it runs in a page's own frame, as it is written here (src/lib/kit.ts).
//
// The drawings of a page an agent made with the kit
// (docs/decisions/one-kit-for-screens-and-visuals.md), the global `kit` there: each draws into an
// element from data, moves to other data when it is called again, and draws itself anew as its
// element gets another width or the reader another look. Its parts are kit.css's.

// ---------- numbers ----------
export const clamp = (value, least, most) => Math.max(least, Math.min(most, value));
const short = (value) => +value.toFixed(2);
/** Round numbers for an axis from `low` to `high`, about `count` of them. */
export function ticks(low, high, count = 4) {
  const raw = (high - low) / count || 1;
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((by) => by * power).find((size) => size >= raw);
  const list = [];
  for (let at = Math.ceil(low / step - 1e-9) * step; at <= high + 1e-9; at += step)
    list.push(+at.toFixed(6));
  return list;
}
/** The nearest of the look's own pixels, `cell` wide, or the value itself where it has none. */
const onCell = (value, cell) => (cell ? Math.round(value / cell) * cell : value);
/** How steep a calm curve is at a point: flat where the line turns, so that it never overshoots. */
function slope([a, b, c]) {
  if (!a || !c || (b[1] - a[1]) * (c[1] - b[1]) <= 0) return 0;
  return (c[1] - a[1]) / (c[0] - a[0]);
}
/** The same curve at every one of the look's pixels. */
function finely(points, slopes, cell) {
  const list = [points[0]];
  for (let i = 1; i < points.length; i++) {
    const [[x0, y0], [x1, y1]] = [points[i - 1], points[i]];
    const wide = x1 - x0;
    const [from, to] = [slopes[i - 1] * wide, slopes[i] * wide];
    for (let x = x0 + cell; x < x1; x += cell) {
      const t = (x - x0) / wide;
      const [t2, t3] = [t * t, t * t * t];
      const y =
        (2 * t3 - 3 * t2 + 1) * y0 +
        (t3 - 2 * t2 + t) * from +
        (-2 * t3 + 3 * t2) * y1 +
        (t3 - t2) * to;
      list.push([x, y]);
    }
    list.push(points[i]);
  }
  return list;
}
/** A line through points: straight, a calm curve, or steps where the look is drawn in pixels. */
export function through(points, curve, cell = 0) {
  if (!points.length) return '';
  const slopes = points.map((_, i) =>
    curve ? slope([points[i - 1], points[i], points[i + 1]]) : 0,
  );
  let [[x, y]] = points;
  if (cell) {
    let path = `M${short(onCell(x, cell))} ${short((y = onCell(y, cell)))}`;
    const list = curve ? finely(points, slopes, cell) : points;
    list.slice(1).forEach(([nextX, nextY], i) => {
      nextY = onCell(nextY, cell);
      if (nextY !== y) path += `H${short(onCell(nextX, cell))}V${short(nextY)}`;
      else if (i === list.length - 2) path += `H${short(onCell(nextX, cell))}`;
      y = nextY;
    });
    return path;
  }
  let path = `M${short(x)} ${short(y)}`;
  points.slice(1).forEach(([nextX, nextY], i) => {
    const third = (nextX - x) / 3;
    path += curve
      ? `C${short(x + third)} ${short(y + slopes[i] * third)} ${short(nextX - third)} ${short(nextY - slopes[i + 1] * third)} ${short(nextX)} ${short(nextY)}`
      : `L${short(nextX)} ${short(nextY)}`;
    [x, y] = [nextX, nextY];
  });
  return path;
}
/** Sizes as areas of a box, each row of them as square as it goes. */
export function squarify(items, width, height) {
  const all = items.reduce((sum, item) => sum + item.v, 0) || 1;
  const sized = items
    .map((item) => ({ ...item, area: (item.v / all) * width * height }))
    .sort((a, b) => b.area - a.area);
  const list = [];
  let [x, y, w, h, row] = [0, 0, width, height, []];
  const sum = (of) => of.reduce((total, item) => total + item.area, 0);
  const worst = (of, side) => {
    const area = sum(of) ** 2;
    return Math.max(
      ...of.map((item) =>
        Math.max((side * side * item.area) / area, area / (side * side * item.area)),
      ),
    );
  };
  const lay = () => {
    const thick = sum(row) / Math.min(w, h);
    let along = 0;
    for (const item of row) {
      const long = item.area / thick;
      list.push(
        w >= h
          ? { ...item, x, y: y + along, w: thick, h: long }
          : { ...item, x: x + along, y, w: long, h: thick },
      );
      along += long;
    }
    if (w >= h) ((x += thick), (w -= thick));
    else ((y += thick), (h -= thick));
    row = [];
  };
  for (const item of sized.filter(({ v }) => v > 0)) {
    const side = Math.min(w, h);
    if (row.length && worst([...row, item], side) > worst(row, side)) lay();
    row.push(item);
  }
  if (row.length) lay();
  return list;
}
/** Which names of `count` stand under a drawing `wide` pixels wide, so that none runs into the next. */
export function everyOf(names, wide) {
  const longest = Math.max(1, ...names.map((name) => String(name).length));
  const room = Math.max(1, Math.floor(wide / (longest * 6.5 + 14)));
  const raw = names.length / room;
  return (
    [1, 2, 3, 4, 5, 6, 7, 10, 12, 14, 15, 20, 24, 30, 50, 60, 100].find((by) => by >= raw) ??
    Math.ceil(raw)
  );
}

/**
 * The kit of a page: `lines` has its icons by name, `pixels` the same for a look drawn in pixels, a bit
 * for each of 24 by 24.
 */
export function studioKit(lines, pixels = {}) {
  const color = (i) => `var(--c${(i % 5) + 1})`;
  const accent = 'var(--k-accent-strong)';

  // ---------- elements ----------
  /** An element to come: its tag, what it has and what is in it. */
  const h = (tag, set, ...within) => ({ tag, set: set ?? {}, within: within.flat(9) });
  const drawnIn = new Set(['svg', 'g', 'path', 'circle', 'rect', 'text']);
  const last = new WeakMap();
  function dress(element, set) {
    const before = last.get(element) ?? {};
    for (const name of Object.keys(before)) if (!(name in set)) put(element, name, null);
    for (const [name, value] of Object.entries(set))
      if (value !== before[name]) put(element, name, value);
    last.set(element, set);
  }
  function put(element, name, value) {
    if (name.startsWith('on')) element[name] = value ?? null;
    else if (value === undefined || value === null || value === false)
      element.removeAttribute(name);
    else element.setAttribute(name, value === true ? '' : value);
  }
  /**
   * Has an element hold `within`: what is of the same kind stays and takes its new attributes, so that
   * it moves there. A text is a text, and an element of the page's own stands as it is.
   */
  function fill(element, within) {
    const list = within.filter(
      (each) => each !== undefined && each !== null && typeof each !== 'boolean',
    );
    list.forEach((each, i) => {
      const there = element.childNodes[i];
      if (each instanceof Node) {
        if (there !== each) element.insertBefore(each, there ?? null);
        return;
      }
      if (!each.tag) {
        if (there?.nodeType === 3) {
          if (there.data !== String(each)) there.data = String(each);
        } else place(element, document.createTextNode(String(each)), there);
        return;
      }
      const known = there && last.has(there) && there.localName === each.tag ? there : undefined;
      const made =
        known ??
        (drawnIn.has(each.tag)
          ? document.createElementNS('http://www.w3.org/2000/svg', each.tag)
          : document.createElement(each.tag));
      dress(made, each.set);
      // An icon draws itself.
      if (each.tag !== 'k-icon') fill(made, each.within);
      if (!known) place(element, made, there);
    });
    while (element.childNodes.length > list.length) element.lastChild.remove();
  }
  /** Puts a new node where one stood, but beside one of the page's own, which may stand elsewhere. */
  const place = (element, node, there) =>
    there && (last.has(there) || there.nodeType === 3)
      ? there.replaceWith(node)
      : element.insertBefore(node, there ?? null);

  // ---------- drawings ----------
  /** How wide one of the look's own pixels is, or 0 in a look of lines, once it was read. */
  let cell;
  const readLook = () => {
    const root = getComputedStyle(document.documentElement);
    cell = Number.parseFloat(root.getPropertyValue('--k-p')) || 0;
  };
  /** What each element shows. Nothing here keeps one the page let go of. */
  const shown = new WeakMap();
  const known = new Set();
  const all = () =>
    [...known].flatMap((ref) => {
      const own = shown.get(ref.deref());
      if (!own) known.delete(ref);
      return own ?? [];
    });
  /** Has `draw` fill an element with what `options` say, now and whenever that would look different. */
  function drawing(target, options, name, draw, measured = true) {
    const element = typeof target === 'string' ? document.querySelector(target) : target;
    if (!(element instanceof Element)) throw new Error(`kit: nothing on this page is ${target}.`);
    let own = shown.get(element);
    if (!own) {
      if (cell === undefined) readLook();
      // What the page had there gives way.
      element.replaceChildren();
      own = { element };
      shown.set(element, own);
      if (known.size % 200 === 199) all();
      known.add(new WeakRef(element));
      if (measured) sizes.observe(element);
    }
    Object.assign(own, { options, draw, measured });
    element.classList.add(...name.split(' '));
    show(own);
    return element;
  }
  function show(own) {
    const { element, options, draw } = own;
    own.wide = own.measured ? Math.round(element.clientWidth) : 1;
    // One that has no width yet draws itself as it gets one.
    if (own.wide > 0) fill(element, [draw(options, own.wide, own)].flat(9));
  }
  const sizes = new ResizeObserver((changes) => {
    for (const { target } of changes) {
      const own = shown.get(target);
      if (own && Math.round(target.clientWidth) !== own.wide) show(own);
    }
  });
  function showAll() {
    readLook();
    all().forEach(show);
    for (const icon of document.querySelectorAll('k-icon')) icon.draw?.();
  }
  /** Drawings of one group point at the same place, told as its share of the way across. */
  function pointAt(own, share) {
    const { group } = own.options;
    for (const each of group ? all().filter(({ options }) => options.group === group) : [own]) {
      if (each.share === share) continue;
      each.share = share;
      show(each);
    }
  }
  const range = (values, least = Infinity, most = -Infinity) => {
    for (const value of values) {
      if (value < least) least = value;
      if (value > most) most = value;
    }
    return least <= most ? [least, most] : [0, 1];
  };
  const style = (of) =>
    Object.entries(of)
      .filter(([, value]) => value !== undefined && value !== null)
      .map(([name, value]) => `${name}:${value}`)
      .join(';');
  const crisp = () => (cell ? 'crispEdges' : undefined);
  const same = (value) => (typeof value === 'number' ? value.toLocaleString('en-US') : value);
  const named = (names, i) => (typeof names === 'function' ? names(i) : names?.[i]);
  const words = (value, { format = same, unit }) =>
    value === undefined || value === null
      ? 'No reading'
      : `${format(value)}${unit ? ` ${unit}` : ''}`;
  /** How a press on something that is no button is one all the same, but for a press on one within it. */
  const pressed = (press, name) => {
    if (!press) return {};
    const own = ({ target, currentTarget }) => {
      const within = target.closest('button, a, input, select, textarea, label');
      return !within || within === currentTarget || !currentTarget.contains(within);
    };
    return {
      role: 'button',
      tabindex: 0,
      'aria-label': name,
      onclick: (event) => own(event) && press(),
      onkeydown: (event) => {
        if ((event.key !== 'Enter' && event.key !== ' ') || !own(event)) return;
        event.preventDefault();
        press();
      },
    };
  };
  /** What a drawing says at one place: the value first, its name after it. */
  const tip = (x, wide, title, rows, top) =>
    h(
      'div',
      {
        class: `k-tip${x > wide * 0.62 ? ' left' : ''}`,
        style: style({ left: `${x}px`, top: top === undefined ? undefined : `${top}px` }),
      },
      title ? h('small', null, title) : null,
      rows.map(([ink, value, name]) =>
        h(
          'p',
          null,
          ink ? h('i', { style: `background:${ink}` }) : null,
          h('b', null, value),
          name ? h('span', null, name) : null,
        ),
      ),
    );
  /** The numbers beside a drawing, with a line at each, and how much room they take. */
  const besides = (list, format) =>
    Math.max(30, 9 + 6.3 * Math.max(...list.map((tick) => String(format(tick)).length)));
  const across = (list, { left, wide, zero, Y, format }) =>
    list.map((tick) =>
      h(
        'g',
        null,
        h('path', {
          class: tick === zero ? 'k-base' : 'k-rule',
          d: `M${left} ${Math.round(Y(tick)) + 0.5}H${wide}`,
        }),
        h(
          'text',
          { class: 'k-tick', x: left - 7, y: Y(tick) + 3.5, 'text-anchor': 'end' },
          format(tick),
        ),
      ),
    );
  /** The names under a drawing: those the page gives by their place, or as many of all as fit. */
  function under({ labels, names }, count, room) {
    if (labels) return labels;
    if (!Array.isArray(names)) return [];
    const every = everyOf(names.slice(0, count), room);
    return names.slice(0, count).flatMap((name, i) => (i % every ? [] : [[i, name]]));
  }

  const line = (target, options) =>
    drawing(target, options, 'k-plot', (o, wide, own) => {
      const series = o.series ?? [
        { name: o.label, data: o.data, color: o.color, area: o.area ?? true },
      ];
      const { height = o.plain ? 30 : 180, plain, curve, format = same } = o;
      const count = Math.max(1, ...series.map(({ data }) => data.length));
      const read = (value) => value !== undefined && value !== null;
      const [least, most] = range(series.flatMap(({ data }) => data.filter(read)));
      const low = o.low ?? (plain ? least - (most - least) * 0.15 : Math.min(0, least));
      const high = o.high ?? (most * 1.08 || 1);
      const [top, bottom] = [8, plain ? 2 : 20];
      const rows = plain
        ? []
        : ticks(low, high, Math.max(2, Math.round((height - top - bottom) / 46)));
      const left = plain ? 0 : besides(rows, format);
      const right = wide - (plain ? 0 : 8);
      const X = (i) => left + (i / Math.max(1, count - 1)) * (right - left);
      const Y = (value) => top + (1 - (value - low) / (high - low || 1)) * (height - top - bottom);
      const ink = (one) => one.color ?? accent;
      const at =
        own.share === undefined || own.share === null || plain
          ? null
          : clamp(Math.round(own.share * (count - 1)), 0, count - 1);
      const point = (i) => pointAt(own, i === null ? null : i / Math.max(1, count - 1));
      dress(own.element, {
        role: 'img',
        'aria-label': o.label,
        ...(plain
          ? {}
          : {
              tabindex: 0,
              onpointermove: (event) => {
                const box = own.element.getBoundingClientRect();
                const x = (event.clientX - box.left) / (box.width / wide || 1);
                point(clamp(Math.round(((x - left) / (right - left)) * (count - 1)), 0, count - 1));
              },
              onpointerleave: () => point(null),
              onblur: () => point(null),
              onkeydown: (event) => {
                const by = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
                if (!by) return;
                event.preventDefault();
                point(clamp((at ?? Math.round(o.now ?? 0)) + by, 0, count - 1));
              },
            }),
      });
      own.element.style.height = `${height}px`;
      /** The stretches of a series without a gap in it. */
      const runs = (data) => {
        const list = [[]];
        data.forEach((value, i) => {
          if (read(value)) list.at(-1).push([X(i), Y(value)]);
          else if (list.at(-1).length) list.push([]);
        });
        return list.filter((run) => run.length);
      };
      const ground = (run) =>
        cell
          ? `V${Y(low)}H${onCell(run[0][0], cell)}Z`
          : `L${run.at(-1)[0]} ${Y(low)}L${run[0][0]} ${Y(low)}Z`;
      const mark = (x, y, anchor, text) =>
        h('text', { class: 'k-mark', x, y, 'text-anchor': anchor }, text);
      return [
        h(
          'svg',
          { width: wide, height, 'shape-rendering': crisp() },
          h('g', null, across(rows, { left, wide, zero: rows.includes(0) ? 0 : low, Y, format })),
          h(
            'g',
            null,
            (plain ? [] : under(o, count, right - left)).map(([i, name]) =>
              h(
                'text',
                {
                  class: 'k-tick',
                  x: clamp(X(i), left + 2, wide - 12),
                  y: height - 4,
                  'text-anchor': i === 0 ? 'start' : 'middle',
                },
                name,
              ),
            ),
          ),
          series.map((one) =>
            h(
              'g',
              null,
              runs(one.data).map((run) =>
                h(
                  'g',
                  null,
                  one.area
                    ? h('path', {
                        class: 'k-area',
                        style: `fill:${ink(one)}`,
                        d: through(run, curve, cell) + ground(run),
                      })
                    : null,
                  h('path', {
                    class: 'k-line',
                    style: style({
                      stroke: ink(one),
                      'stroke-dasharray': one.dash ? '6 5' : undefined,
                    }),
                    d: through(run, curve, cell),
                  }),
                ),
              ),
            ),
          ),
          o.limit
            ? h(
                'g',
                null,
                h('path', { class: 'k-limit', d: `M${left} ${Y(o.limit[0])}H${wide}` }),
                h(
                  'text',
                  {
                    class: 'k-tick strong',
                    x: wide - 4,
                    y: Y(o.limit[0]) - 6,
                    'text-anchor': 'end',
                  },
                  o.limit[1],
                ),
              )
            : null,
          o.now === undefined
            ? null
            : h('path', { class: 'k-now', d: `M${X(o.now)} ${top - 4}V${height - bottom}` }),
          h(
            'g',
            null,
            series.map((one) => {
              const end = one.data.findLastIndex(read);
              if (!one.tag || end < 0) return null;
              const [x, y] = [X(end), Y(one.data[end])];
              return one.side === 'end'
                ? mark(x + 8, y + 4, 'start', one.tag)
                : mark(x - 7, y - 9, 'end', one.tag);
            }),
          ),
          (o.marks ?? []).map(([i, value, text, below]) =>
            h(
              'g',
              null,
              h('circle', {
                class: 'k-dot',
                cx: X(i),
                cy: Y(value),
                r: 4,
                style: `fill:${ink(series[0])}`,
              }),
              mark(
                clamp(X(i), left + 18, wide - 20),
                Y(value) + (below ? 19 : -11),
                'middle',
                text,
              ),
            ),
          ),
          at === null
            ? null
            : h(
                'g',
                null,
                h('path', {
                  class: 'k-cross',
                  d: `M${Math.round(X(at)) + 0.5} ${top}V${height - bottom}`,
                }),
                series.map((one) =>
                  read(one.data[at])
                    ? h('circle', {
                        class: 'k-dot',
                        cx: X(at),
                        cy: Y(one.data[at]),
                        r: 4,
                        style: `fill:${ink(one)}`,
                      })
                    : null,
                ),
              ),
        ),
        at === null
          ? null
          : tip(
              X(at),
              wide,
              named(o.names, at),
              series
                .filter((one) => one.data[at] !== undefined)
                .map((one) =>
                  series.length > 1
                    ? [ink(one), words(one.data[at], o), one.name]
                    : ['', words(one.data[at], o)],
                ),
            ),
      ];
    });

  const bars = (target, options) =>
    drawing(target, options, 'k-plot', (o, wide, own) => {
      const { data, height = 120, plain, on, pick, shift = 0, format = same } = o;
      const count = Math.max(1, data.length);
      const high =
        o.high ??
        (range(
          data.map((value) => value ?? 0),
          0,
        )[1] * 1.1 ||
          1);
      const names = under(o, count, wide - 38);
      const [top, bottom] = [8, names.length ? 20 : 3];
      const rows = plain ? [] : ticks(0, high, 2);
      const left = plain ? 0 : besides(rows, format);
      const slot = (wide - left - (plain ? 0 : 8)) / count;
      const thick = Math.min(count > 14 ? 13 : 22, Math.max(3, slot * 0.6));
      const Y = (value) => top + (1 - value / high) * (height - top - bottom);
      const ground = height - bottom;
      const bar = (i, value) => {
        const [x, y] = [left + slot * i + (slot - thick) / 2, Y(value)];
        if (cell)
          return `M${onCell(x, cell)} ${onCell(ground, cell)}V${onCell(y, cell)}h${Math.max(cell * 2, onCell(thick, cell))}V${onCell(ground, cell)}Z`;
        const round = Math.min(4, thick / 2, ground - y);
        return `M${x} ${ground}V${y + round}q0 ${-round} ${round} ${-round}h${thick - round * 2}q${round} 0 ${round} ${round}V${ground}Z`;
      };
      const at =
        own.share === undefined || own.share === null
          ? null
          : clamp(Math.floor(own.share * count), 0, count - 1);
      const point = (i) => pointAt(own, i === null ? null : (i + 0.5) / count);
      dress(own.element, {
        role: pick ? 'group' : 'img',
        'aria-label': o.label,
        onpointerleave: () => point(null),
      });
      own.element.style.height = `${height}px`;
      return [
        h(
          'svg',
          { width: wide, height, 'shape-rendering': crisp() },
          h('g', null, across(rows, { left, wide, zero: 0, Y, format })),
          o.now === undefined
            ? null
            : h('path', { class: 'k-now', d: `M${left + slot * o.now} ${top - 4}V${ground}` }),
          // `shift` has the bars stand at other places: they slide there, and what a place tells goes with them.
          h(
            'svg',
            { x: left, y: 0, width: Math.max(0, wide - left), height },
            h(
              'g',
              { class: 'k-bars', style: `transform:translateX(${slot * shift - left}px)` },
              data.map((value, i) =>
                h('path', {
                  class: `k-bar${at === i + shift || on === i ? ' on' : ''}${on !== undefined && on !== i ? ' dim' : ''}`,
                  style: `fill:${(Array.isArray(o.color) ? o.color[i] : o.color) ?? accent}`,
                  d: value > 0 ? bar(i, value) : '',
                }),
              ),
            ),
          ),
          h(
            'g',
            null,
            names.map(([i, name]) =>
              h(
                'text',
                {
                  class: `k-tick${on === i ? ' strong' : ''}`,
                  x: left + slot * i + slot / 2,
                  y: height - 4,
                  'text-anchor': 'middle',
                },
                name,
              ),
            ),
          ),
          h(
            'g',
            null,
            data.map((_, i) =>
              h('rect', {
                class: 'k-hit',
                x: left + slot * i,
                y: 0,
                width: slot,
                height,
                onpointerenter: () => point(i),
                onfocus: () => point(i),
                ...pressed(pick && (() => pick(i)), named(o.names, i)),
              }),
            ),
          ),
        ),
        at === null
          ? null
          : tip(left + slot * at + slot / 2, wide, named(o.names, at), [
              ['', words(data[at - shift], o)],
            ]),
      ];
    });

  const inks = (list) => list.map((one, i) => ({ ...one, ink: one.color ?? color(i) }));
  const legendOf = (list) =>
    h(
      'div',
      { class: 'k-legend' },
      list.map(([name, ink, box]) =>
        h('span', null, h('i', { class: box ? 'box' : undefined, style: `--in:${ink}` }), name),
      ),
    );
  /** One whole in its parts. */
  const split = (target, options) =>
    drawing(
      target,
      options,
      'k-parts',
      ({ parts, tall, legend = true, format = same }) => {
        const list = inks(parts);
        const all = list.reduce((sum, { v }) => sum + v, 0) || 1;
        return [
          h(
            'div',
            {
              class: `k-split${tall ? ' tall' : ''}`,
              role: 'img',
              'aria-label': list.map(({ name, v }) => `${name} ${format(v)}`).join(', '),
            },
            list.map(({ name, v, ink }) =>
              v > 0
                ? h(
                    'i',
                    {
                      title: `${name}, ${format(v)}`,
                      style: `flex:${(v / all) * 100} 1 0;--in:${ink}`,
                    },
                    tall && v / all > 0.11 ? h('b', null, format(v)) : null,
                  )
                : h('i', { hidden: true, style: 'display:none' }),
            ),
          ),
          legend ? legendOf(list.map(({ name, ink }) => [name, ink, true])) : null,
        ];
      },
      false,
    );
  const legend = (target, options) =>
    drawing(target, options, 'k-legend', ({ list }) => legendOf(list).within, false);
  /** Bars that lie, in the order they come, each with its value at the end. */
  const rank = (target, options) =>
    drawing(
      target,
      options,
      'k-rank',
      ({ rows, high, format = same }) => {
        const most =
          (high ??
            range(
              rows.map(({ v }) => v),
              0,
            )[1]) ||
          1;
        return rows.map((row) =>
          h(
            'div',
            { ...pressed(row.click, row.name) },
            h('span', { title: row.name }, row.name),
            h(
              'i',
              null,
              h('b', {
                style: style({ width: `${Math.max(1, (row.v / most) * 100)}%`, '--in': row.color }),
              }),
            ),
            h('em', null, format(row.v)),
          ),
        );
      },
      false,
    );
  /** How far something is, from 0 to 100. */
  const ring = (target, options) =>
    drawing(
      target,
      options,
      'k-ring',
      (
        { v, size = 92, width = 9, color: ink = accent, text = `${Math.round(v)}%`, label },
        _,
        own,
      ) => {
        const [r, cells] = [(size - width) / 2, 40];
        const round = 2 * Math.PI * r;
        dress(own.element, { role: 'img', 'aria-label': label ?? String(text) });
        Object.assign(own.element.style, { width: `${size}px`, height: `${size}px` });
        const circle = { cx: size / 2, cy: size / 2, r };
        const full = Array.from(
          { length: Math.round((v / 100) * cells) },
          () => `${(100 / cells) * 0.7} ${(100 / cells) * 0.3}`,
        );
        return [
          h(
            'svg',
            { width: size, height: size, viewBox: `0 0 ${size} ${size}` },
            h('circle', {
              ...circle,
              class: 'k-track',
              style: style({
                'stroke-width': width,
                'stroke-dasharray': cell
                  ? `${(round / cells) * 0.7} ${(round / cells) * 0.3}`
                  : undefined,
              }),
            }),
            h('circle', {
              ...circle,
              class: 'k-arc',
              pathLength: 100,
              style: style({
                stroke: ink,
                'stroke-width': width,
                'stroke-linecap': cell ? 'butt' : 'round',
                'stroke-dasharray': cell ? `${full.join(' ')} 0 100` : `${Math.max(0.01, v)} 100`,
              }),
            }),
          ),
          h('span', null, text),
        ];
      },
      false,
    );
  /** Where something comes from, in degrees from north, and how strong. */
  const dial = (target, options) =>
    drawing(
      target,
      options,
      'k-dial',
      ({ deg, value, unit, size = 118, label }, _, own) => {
        dress(own.element, {
          role: 'img',
          'aria-label': label ?? `${value} ${unit ?? ''}, ${Math.round(deg)}°`,
        });
        Object.assign(own.element.style, { width: `${size}px`, height: `${size}px` });
        return [
          h(
            'svg',
            { width: size, height: size, viewBox: '0 0 120 120' },
            h('circle', { class: 'k-track', cx: 60, cy: 60, r: 50, style: 'stroke-width:1.5' }),
            Array.from({ length: 32 }, (_, i) =>
              h('path', {
                class: i % 8 ? 'k-rule' : 'k-base',
                transform: `rotate(${i * 11.25} 60 60)`,
                d: `M60 ${i % 8 ? 13 : 11}v${i % 8 ? 3 : 6}`,
              }),
            ),
            ['N', 'E', 'S', 'W'].map((name, i) =>
              h(
                'text',
                {
                  class: 'k-tick',
                  x: [60, 94, 60, 26][i],
                  y: [30, 64, 98, 64][i],
                  'text-anchor': 'middle',
                },
                name,
              ),
            ),
            h(
              'g',
              { class: 'k-needle', style: `transform:rotate(${deg}deg)` },
              h('path', { d: 'M60 3l6.5 13h-13z' }),
            ),
          ),
          h('span', null, h('b', null, value), unit ? h('small', null, unit) : null),
        ];
      },
      false,
    );
  /** What takes the room: a press on a part may look into it. */
  const tree = (target, options) =>
    drawing(
      target,
      options,
      'k-tree',
      ({ items, height = 260, on, pick, format = same }, wide, own) => {
        own.element.style.height = `${height}px`;
        return squarify(items, wide, height).map((item) =>
          h(
            'button',
            {
              type: 'button',
              class: on === item.name ? 'on' : undefined,
              disabled: !pick && !item.click,
              title: `${item.name}, ${format(item.v)}`,
              style: style({
                left: `${onCell(item.x, cell) + 1}px`,
                top: `${onCell(item.y, cell) + 1}px`,
                width: `${Math.max(2, onCell(item.w, cell) - 2)}px`,
                height: `${Math.max(2, onCell(item.h, cell) - 2)}px`,
                '--in': item.color ?? color(0),
              }),
              onclick: () => (item.click ? item.click() : pick(item)),
            },
            item.w > 62 && item.h > 30 ? h('b', null, item.name) : null,
            item.w > 62 && item.h > 52 ? h('small', null, item.says ?? format(item.v)) : null,
          ),
        );
      },
    );
  /** The hours of a day in lanes: what ran when. */
  const day = (target, options) =>
    drawing(target, options, 'k-day', ({ lanes, from = 6, to = 24, now, pick }, wide, own) => {
      const [left, step, high, top] = [wide < 520 ? 74 : 108, wide < 520 ? 4 : 2, 30, 22];
      const X = (hour) => left + ((hour - from) / (to - from)) * (wide - left);
      const point = (on) => {
        own.on = on;
        show(own);
      };
      dress(own.element, { onpointerleave: () => point(null) });
      own.element.style.height = `${top + lanes.length * high + 4}px`;
      const { on } = own;
      return [
        Array.from({ length: Math.floor((to - from) / step) + 1 }, (_, i) => from + i * step).map(
          (hour) =>
            h(
              'span',
              { class: 'k-hour', style: `left:${X(hour)}px` },
              h('small', null, hour === 24 ? '' : `${hour}:00`),
            ),
        ),
        inks(lanes).map((lane, i) =>
          h(
            'div',
            { class: 'k-lane', style: `top:${top + i * high}px;height:${high}px` },
            h(
              'span',
              null,
              lane.icon ? h('k-icon', { name: lane.icon, size: 14 }) : null,
              lane.name,
            ),
            lane.blocks.map((block) =>
              h('button', {
                type: 'button',
                class: `k-block${block.live ? ' going' : ''}`,
                style: `left:${X(block.from)}px;width:${Math.max(3, X(block.to) - X(block.from) - 2)}px;--in:${lane.ink}`,
                'aria-label': [block.name, block.says].filter(Boolean).join(', '),
                onpointerenter: () => point({ block, i }),
                onfocus: () => point({ block, i }),
                onclick: () => pick?.(block),
              }),
            ),
          ),
        ),
        now === undefined ? null : h('i', { class: 'k-day-now', style: `left:${X(now)}px` }),
        on
          ? tip(
              X((on.block.from + on.block.to) / 2),
              wide,
              on.block.says,
              [['', on.block.name]],
              top + on.i * high - 4,
            )
          : null,
      ].flat();
    });
  /** Rows one can sort by a press on a column's name. */
  const table = (target, options) =>
    drawing(
      target,
      options,
      'k-table',
      ({ cols, rows, on, click }, _, own) => {
        const plain = (cell) => (cell && typeof cell === 'object' && 'v' in cell ? cell.v : cell);
        const seen = (cell) =>
          cell && typeof cell === 'object' && 'v' in cell ? (cell.show ?? cell.v) : cell;
        const [by, way] = own.sort ?? [];
        const order = new Intl.Collator('en', { numeric: true }).compare;
        const sorted = by
          ? [...rows].sort((a, b) => {
              const [x, y] = [plain(a[by]) ?? '', plain(b[by]) ?? ''];
              return way * (typeof x === 'number' && typeof y === 'number' ? x - y : order(x, y));
            })
          : rows;
        const press = (key) => {
          own.sort = by !== key ? [key, 1] : way > 0 ? [key, -1] : undefined;
          show(own);
        };
        return [
          h(
            'table',
            null,
            h(
              'thead',
              null,
              h(
                'tr',
                null,
                cols.map(([key, name, right]) =>
                  h(
                    'th',
                    {
                      class: right ? 'right' : undefined,
                      'aria-sort': by === key ? (way > 0 ? 'ascending' : 'descending') : undefined,
                    },
                    name
                      ? h(
                          'button',
                          { type: 'button', onclick: () => press(key) },
                          name,
                          by === key
                            ? h('k-icon', { name: way > 0 ? 'arrow-up' : 'arrow-down', size: 12 })
                            : null,
                        )
                      : null,
                  ),
                ),
              ),
            ),
            h(
              'tbody',
              null,
              sorted.map((row, i) =>
                h(
                  'tr',
                  {
                    'aria-selected': on !== undefined && on === (row.id ?? i) ? 'true' : undefined,
                    ...(click && { ...pressed(() => click(row)), role: undefined }),
                  },
                  cols.map(([key, , right]) =>
                    h('td', { class: right ? 'right' : undefined }, seen(row[key])),
                  ),
                ),
              ),
            ),
          ),
        ];
      },
      false,
    );
  /**
   * Boxes and the lines between them: `nodes` stand at x and y, in columns and rows. `t` has a dot run
   * along `path`, from its first box at 0 to its second at 1 and so on.
   */
  const flow = (target, options) =>
    drawing(target, options, 'k-flow', ({ nodes, lines, on, pick, path = [], t }, wide, own) => {
      const cols = range(nodes.map(({ x }) => x))[1] + 1;
      const rows = range(nodes.map(({ y = 0 }) => y))[1] + 1;
      // On a narrow page the boxes stand below each other, in the order of the way.
      const down = wide < cols * 98;
      const w = down ? Math.min(230, wide - 40) : Math.min(148, (wide - (cols - 1) * 26) / cols);
      const tight = !down && w < 122;
      const high = tight ? 62 : 54;
      const [stepX, stepY] = [down ? 0 : (wide - w) / Math.max(1, cols - 1), down ? 78 : 92];
      const at = (node) =>
        down
          ? [node.y ? Math.min(36, wide - w) : 0, nodes.indexOf(node) * stepY]
          : [node.x * stepX, (node.y ?? 0) * stepY];
      const whole = down ? nodes.length * stepY - 24 : (rows - 1) * stepY + high;
      const of = (id) => nodes.find((node) => node.id === id);
      const way = (from, to) => {
        const [[x, y], [u, v]] = [at(of(from)), at(of(to))];
        if (down)
          return `M${x + 26} ${y + high}C${x + 26} ${y + high + 14} ${u + 26} ${v - 14} ${u + 26} ${v}`;
        const [x1, y1, y2] = [x + w, y + high / 2, v + high / 2];
        const half = (u - x1) / 2;
        return cell
          ? `M${x1} ${y1}H${onCell(x1 + half, cell)}V${y2}H${u}`
          : `M${x1} ${y1}C${x1 + half} ${y1} ${u - half} ${y2} ${u} ${y2}`;
      };
      const runs = t !== undefined && t !== null && path.length > 1;
      const leg = runs ? clamp(Math.floor(t), 0, path.length - 2) : -1;
      own.element.style.height = `${whole}px`;
      return [
        h(
          'svg',
          { width: wide, height: whole, 'aria-hidden': 'true', 'shape-rendering': crisp() },
          lines
            .filter((ends) => ends.every(of))
            .map(([from, to]) => {
              const i = path.indexOf(from);
              const lit = i >= 0 && path[i + 1] === to && leg > i;
              const near = on && (on === from || on === to);
              return h(
                'g',
                { class: `${near ? 'near' : ''}${lit ? ' lit' : ''}` },
                h('path', { d: way(from, to) }),
              );
            }),
        ),
        nodes.map((node) => {
          const [x, y] = at(node);
          const been = runs && path.includes(node.id) && t >= path.indexOf(node.id);
          return h(
            pick ? 'button' : 'div',
            {
              type: pick ? 'button' : undefined,
              class: `k-node${tight ? ' tight' : ''}${on === node.id ? ' on' : ''}${been ? ' been' : ''}`,
              title: tight ? node.note : undefined,
              style: `left:${x}px;top:${y}px;width:${w}px;height:${high}px`,
              'aria-pressed': pick ? String(on === node.id) : undefined,
              onclick: () => pick?.(on === node.id ? '' : node.id),
            },
            node.icon ? h('k-icon', { name: node.icon }) : null,
            h(
              'span',
              null,
              h('b', null, node.name),
              node.note ? h('small', null, node.note) : null,
            ),
          );
        }),
        runs
          ? h('i', {
              class: 'k-ball',
              style: `offset-path:path('${way(path[leg], path[leg + 1])}');offset-distance:${((t - leg) * 100).toFixed(1)}%`,
            })
          : null,
      ];
    });
  /** A number to read first, with what it did lately. */
  const stat = (target, options) =>
    drawing(
      target,
      options,
      'k-card k-stat',
      ({ name, value, unit, note, good, icon: sign, line: data, color: ink }, _, own) => {
        const plot = (own.plot ??= document.createElement('div'));
        if (data) line(plot, { data, color: ink, height: 28, plain: true, curve: true });
        return [
          h('small', null, sign ? h('k-icon', { name: sign, size: 14 }) : null, name),
          h('b', null, same(value), unit ? h('i', null, unit) : null),
          note
            ? h('em', { class: good === undefined ? undefined : good ? 'add' : 'del' }, note)
            : null,
          data ? plot : null,
        ];
      },
      false,
    );
  /** What a program prints, its last lines in a frame that keeps its height. */
  const log = (target, options) =>
    drawing(
      target,
      options,
      'k-log',
      ({ lines: text, rows = 4 }, _, own) => {
        own.element.style.setProperty('--rows', rows);
        const list = Array.isArray(text) ? text : String(text).replace(/\n$/, '').split('\n');
        return list.slice(-rows).map((each) => {
          const bad = /✗|error|fail/i.test(each) && !/\b0 (errors|failed)/.test(each);
          return h(
            'span',
            { class: bad ? 'no' : /✓|ready|ok$/.test(each) ? 'ok' : undefined },
            each || ' ',
          );
        });
      },
      false,
    );

  // ---------- icons ----------
  const paths = {};
  function inPixels(name) {
    if (name in paths) return paths[name];
    const bits = atob(pixels[name]);
    const on = (x, y) => (bits.charCodeAt((y * 24 + x) >> 3) >> (7 - ((y * 24 + x) & 7))) & 1;
    let path = '';
    for (let y = 0; y < 24; y++)
      for (let x = 0; x < 24; x++) {
        if (!on(x, y)) continue;
        let long = 1;
        while (x + long < 24 && on(x + long, y)) long++;
        path += `M${x} ${y}h${long}v1h-${long}z`;
        x += long;
      }
    return (paths[name] = path);
  }
  class Icon extends HTMLElement {
    static observedAttributes = ['name', 'size'];
    connectedCallback() {
      this.draw();
    }
    attributeChangedCallback() {
      if (this.isConnected) this.draw();
    }
    draw() {
      const [name, size] = [this.getAttribute('name') ?? '', this.getAttribute('size') || 16];
      if (cell === undefined) readLook();
      const drawn = Object.hasOwn(lines, name) ? lines[name] : '';
      const svg = `<svg width="${Number(size)}" height="${Number(size)}" viewBox="0 0 24 24" aria-hidden="true"`;
      this.innerHTML =
        cell && drawn && pixels[name]
          ? `${svg} fill="currentColor" shape-rendering="crispEdges"><path d="${inPixels(name)}"/></svg>`
          : `${svg} fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">${drawn}</svg>`;
    }
  }
  if (!customElements.get('k-icon')) customElements.define('k-icon', Icon);

  // ---------- controls ----------
  /** The buttons one of which is chosen, by the class of what holds them. */
  const choices = '.kit .tabs, .k-chips';
  const chosenBy = (group) => (group.matches('.tabs') ? 'aria-selected' : 'aria-checked');
  const slid = (range) => {
    const [least, most] = [Number(range.min || 0), Number(range.max || 100)];
    range.style.setProperty(
      '--at',
      `${((range.valueAsNumber - least) / (most - least || 1)) * 100}%`,
    );
  };
  function ready(root) {
    if (!(root instanceof Element || root instanceof Document)) return;
    const all = (selector) => [
      ...(root.matches?.(selector) ? [root] : []),
      ...root.querySelectorAll(selector),
    ];
    // A button may come to a group that stood there before it.
    const within = root.closest?.(choices);
    for (const group of within ? [within] : all(choices)) {
      const tabs = group.matches('.tabs');
      if (!group.hasAttribute('role')) group.setAttribute('role', tabs ? 'tablist' : 'radiogroup');
      for (const button of group.querySelectorAll('button')) {
        if (!button.hasAttribute('role')) button.setAttribute('role', tabs ? 'tab' : 'radio');
        if (!button.hasAttribute(chosenBy(group))) button.setAttribute(chosenBy(group), 'false');
      }
    }
    for (const range of all('.kit input[type="range"]')) slid(range);
  }
  document.addEventListener('click', ({ target }) => {
    const button = target instanceof Element ? target.closest('button') : null;
    const group = button?.closest(choices);
    if (!group || button.getAttribute(chosenBy(group)) === 'true') return;
    for (const each of group.querySelectorAll('button'))
      each.setAttribute(chosenBy(group), String(each === button));
    group.dispatchEvent(
      new CustomEvent('change', {
        detail: button.value || button.textContent.trim(),
        bubbles: true,
      }),
    );
  });
  document.addEventListener('input', ({ target }) => {
    if (target instanceof HTMLInputElement && target.type === 'range') slid(target);
  });
  new MutationObserver((changes) => {
    for (const { addedNodes } of changes) for (const node of addedNodes) ready(node);
  }).observe(document, { childList: true, subtree: true });

  // What breathes does so together, whenever each of it came.
  document.addEventListener('animationstart', ({ animationName, target }) => {
    if (animationName !== 'k-breathe') return;
    for (const moves of target.getAnimations())
      if (moves.animationName === animationName) moves.startTime = 0;
  });

  // The reader's look changed: a screen hears of it from its bridge, a visual from what shows it.
  addEventListener('studio-theme', showAll);
  addEventListener('message', ({ source, data }) => {
    if (source !== parent || data?.type !== 'studio-look' || typeof data.look !== 'string') return;
    const written = document.getElementById('studio-look');
    if (written) written.textContent = data.look;
    dispatchEvent(new CustomEvent('studio-theme', { detail: data.theme }));
  });

  return {
    line,
    bars,
    split,
    legend,
    rank,
    ring,
    dial,
    tree,
    day,
    table,
    flow,
    stat,
    log,
    /** An icon as text of a page: Lucide's names. */
    icon: (name, size = 16) => `<k-icon name="${name}" size="${size}"></k-icon>`,
    /** The first element of a piece of HTML, for what takes text or an element. */
    el(html) {
      const holder = document.createElement('template');
      holder.innerHTML = html;
      return holder.content.firstElementChild;
    },
  };
}
