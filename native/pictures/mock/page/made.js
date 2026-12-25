// One kit of parts for screens and visuals. An agent says what it shows and brings the numbers; the app draws it, in
// the reader's own look, with the same hover, keys and table behind every chart. Series take colors in one fixed
// order that also holds for colorblind eyes; a chart of one series takes the accent.

// ---------- ground ----------
/** The width of an element, in its own pixels, so that letters and lines in a drawing are never stretched. */
function useWide() {
  const el = useRef(), [w, setW] = useState(0);
  useLayoutEffect(() => { const box = el.current, go_ = () => setW(Math.round(box.clientWidth)); go_(); const ro = new ResizeObserver(go_); ro.observe(box); return () => ro.disconnect(); }, []);
  return [el, w];
}
const cell = () => (cfg.game >= 1 ? 4 / 3 : 0);
const onCell = (v) => { const p = cell(); return p ? Math.round(v / p) * p : v; };
/** The same curve at every drawn pixel of its width. */
function finely(pts, slope) { const p = cell(), out = [pts[0]]; for (let i = 1; i < pts.length; i++) { const [x0, y0] = pts[i - 1], [x1, y1] = pts[i], w = x1 - x0, m0 = slope(i - 1) * w, m1 = slope(i) * w; for (let x = x0 + p; x < x1; x += p) { const t = (x - x0) / w, t2 = t * t, t3 = t2 * t; out.push([x, (2 * t3 - 3 * t2 + 1) * y0 + (t3 - 2 * t2 + t) * m0 + (-2 * t3 + 3 * t2) * y1 + (t3 - t2) * m1]); } out.push(pts[i]); } return out; }
/** A line through points: a calm curve, or steps where the look is drawn in pixels. */
function through(pts, curve) {
  if (!pts.length) return ''; const f = (n) => +n.toFixed(2), slope = (i) => { const a = pts[i - 1], b = pts[i], c = pts[i + 1]; if (!curve || !a || !c || (b[1] - a[1]) * (c[1] - b[1]) <= 0) return 0; return (c[1] - a[1]) / (c[0] - a[0]); };
  if (cell()) { let y0 = null, d = ''; const list = curve ? finely(pts, slope) : pts; list.forEach(([x, y], i) => { const y1 = onCell(y); if (!i) d = `M${f(onCell(x))} ${f(y1)}`; else if (y1 !== y0) d += `H${f(onCell(x))}V${f(y1)}`; else if (i === list.length - 1) d += `H${f(onCell(x))}`; y0 = y1; }); return d; }
  if (!curve) return pts.map(([x, y], i) => `${i ? 'L' : 'M'}${f(x)} ${f(y)}`).join('');
  let d = `M${f(pts[0][0])} ${f(pts[0][1])}`;
  for (let i = 1; i < pts.length; i++) { const [x0, y0] = pts[i - 1], [x1, y1] = pts[i], t = (x1 - x0) / 3; d += `C${f(x0 + t)} ${f(y0 + slope(i - 1) * t)} ${f(x1 - t)} ${f(y1 - slope(i) * t)} ${f(x1)} ${f(y1)}`; }
  return d;
}
/** Round numbers for an axis. */
function ticksOf(lo, hi, n = 4) { const raw = (hi - lo) / n || 1, mag = 10 ** Math.floor(Math.log10(raw)), step = [1, 2, 2.5, 5, 10].map((k) => k * mag).find((s) => s >= raw), out = []; for (let v = Math.ceil(lo / step - 1e-9) * step; v <= hi + 1e-9; v += step) out.push(+v.toFixed(6)); return out; }
const shade = (i) => `var(--c${(i % 5) + 1})`;
const KCard = ({ title, note, acts, wide, children, flush, c }) => html`<section class=${cx('k-card', flush && 'flush', c)} style=${wide ? `--span:${wide}` : undefined}>${(title || acts) && html`<header>${title && html`<h3>${title}</h3>`}${note && html`<small>${note}</small>`}<span class="gap" />${acts}</header>`}${children}</section>`;
/** What a drawing says at one place: the value first, its name after it. */
const KTip = ({ x, w, top, title, rows }) => html`<div class=${cx('k-tip', x > w * 0.62 && 'left')} style=${`left:${x}px;${top !== undefined ? `top:${top}px` : ''}`}>${title && html`<small>${title}</small>`}${rows.map(([color, value, name]) => html`<p>${color && html`<i style=${`background:${color}`} />`}<b>${value}</b>${name && html`<span>${name}</span>`}</p>`)}</div>`;
/** The names of the series, with the mark each is drawn as. */
const KLegend = ({ list }) => html`<div class="k-legend">${list.map(([name, color, box]) => html`<span key=${name}><i class=${box ? 'as-box' : ''} style=${`--in:${color}`} />${name}</span>`)}</div>`;

// ---------- a line, or several ----------
/** `series`: name, data (null where nothing was read), color, area, dash. `at`: where the reader points, shared by charts on the same hours. */
function KLine({ series, x, h = 180, unit = '', low, high, curve, labels, now: now_, marks = [], fmt = (v) => v, at: outside, over, pad = 30, line: limitAt, name, plain }) {
  const [box, w] = useWide(), [mine_, setMine] = useState(null), at = outside !== undefined ? outside : mine_, point = over || setMine, n = Math.max(...series.map((s) => s.data.length)), all = series.flatMap((s) => s.data.filter((v) => v !== null)), lo = low ?? Math.min(0, ...all), hi = high ?? Math.max(...all) * 1.08, L = plain ? 0 : pad, B = plain ? 2 : 20, T = 8;
  const X = (i) => L + (i / Math.max(1, n - 1)) * (w - L - (plain ? 0 : 8)), Y = (v) => T + (1 - (v - lo) / (hi - lo || 1)) * (h - T - B), ys = plain ? [] : ticksOf(lo, hi, Math.max(2, Math.round((h - T - B) / 46))), xs = labels || [];
  const find = (e) => { const r = box.current.getBoundingClientRect(), k = r.width / w || 1; point(clamp(Math.round((((e.clientX - r.left) / k - L) / (w - L - 8)) * (n - 1)), 0, n - 1)); };
  const keys = (e) => { const d = { ArrowLeft: -1, ArrowRight: 1 }[e.key]; if (!d) return; e.preventDefault(); point(clamp((at ?? Math.round(now_ ?? 0)) + d, 0, n - 1)); };
  const runs = (data) => { const out = []; let cur = []; data.forEach((v, i) => { if (v === null) { if (cur.length) out.push(cur); cur = []; } else cur.push([X(i), Y(v)]); }); if (cur.length) out.push(cur); return out; };
  return html`<div class="k-plot" ref=${box} style=${`height:${h}px`} tabindex=${plain ? undefined : 0} role="img" aria-label=${name} onPointerMove=${plain ? undefined : find} onPointerLeave=${() => point(null)} onKeyDown=${keys} onBlur=${() => point(null)}>${w > 0 && html`<svg width=${w} height=${h} shape-rendering=${cell() ? 'crispEdges' : undefined}>
    ${ys.map((v) => html`<path key=${v} class=${v === lo || v === 0 ? 'k-base' : 'k-rule'} d=${`M${L} ${Math.round(Y(v)) + 0.5}H${w}`} /><text class="k-tick" x=${L - 7} y=${Y(v) + 3.5} text-anchor="end">${fmt(v)}</text>`)}
    ${xs.map(([i, t]) => html`<text key=${i} class="k-tick" x=${clamp(X(i), L + 2, w - 12)} y=${h - 4} text-anchor=${i === 0 ? 'start' : 'middle'}>${t}</text>`)}
    ${series.map((s, k) => html`<g key=${s.name}>${runs(s.data).map((p) => html`${s.area && html`<path class="k-area" style=${`fill:${s.color || 'var(--accent-strong)'}`} d=${`${through(p, curve)}${cell() ? `V${Y(lo)}H${onCell(p[0][0])}Z` : `L${p.at(-1)[0]} ${Y(lo)}L${p[0][0]} ${Y(lo)}Z`}`} />`}<path class="k-line" style=${`stroke:${s.color || 'var(--accent-strong)'}${s.dash ? ';stroke-dasharray:6 5' : ''}`} d=${through(p, curve)} />`)}</g>`)}
    ${limitAt && html`<path class="k-limit" d=${`M${L} ${Y(limitAt[0])}H${w}`} /><text class="k-tick strong" x=${w - 4} y=${Y(limitAt[0]) - 6} text-anchor="end">${limitAt[1]}</text>`}
    ${now_ !== undefined && html`<path class="k-now" d=${`M${X(now_)} ${T - 4}V${h - B}`} />`}
    ${series.map((s) => { if (!s.tag) return null; const i = s.data.findLastIndex((v) => v !== null); return html`<text key=${'t' + s.name} class="k-mark" x=${X(i) + (s.side === 'end' ? 8 : -7)} y=${Y(s.data[i]) + (s.side === 'end' ? 4 : -9)} text-anchor=${s.side === 'end' ? 'start' : 'end'}>${s.tag}</text>`; })}
    ${marks.map(([i, v, t, up]) => html`<g key=${i + t}><circle class="k-dot" cx=${X(i)} cy=${Y(v)} r="4" style=${`fill:${series[0].color || 'var(--accent-strong)'}`} /><text class="k-mark" x=${clamp(X(i), L + 18, w - 20)} y=${Y(v) + (up === false ? 19 : -11)} text-anchor="middle">${t}</text></g>`)}
    ${at !== null && at !== undefined && html`<path class="k-cross" d=${`M${Math.round(X(at)) + 0.5} ${T}V${h - B}`} />${series.map((s) => s.data[at] !== null && s.data[at] !== undefined && html`<circle class="k-dot" cx=${X(at)} cy=${Y(s.data[at])} r="4" style=${`fill:${s.color || 'var(--accent-strong)'}`} />`)}`}</svg>`}
    ${w > 0 && at !== null && at !== undefined && !plain && html`<${KTip} x=${X(at)} w=${w} title=${x ? x(at) : ''} rows=${series.filter((s) => s.data[at] !== undefined).map((s) => [series.length > 1 ? s.color || 'var(--accent-strong)' : '', s.data[at] === null ? 'No reading' : `${fmt(s.data[at])}${unit ? ' ' + unit : ''}`, series.length > 1 ? s.name : ''])} />`}</div>`;
}
/** A line without axes, for beside a number. */
const KSpark = ({ data, h = 30, color, area = true, curve = true }) => html`<${KLine} plain h=${h} curve=${curve} low=${Math.min(...data) - (Math.max(...data) - Math.min(...data)) * 0.15} series=${[{ name: 'line', data, color, area }]} />`;

// ---------- bars ----------
/** Upright bars on the same hours or days; each tells its value on hover and on focus. */
function KBars({ data, names, h = 120, unit = '', color, high, fmt = (v) => v, every = 1, at: outside, over, pad = 30, on, pick: choose, name, x, now: now_, shift = 0 }) {
  const [box, w] = useWide(), [mine_, setMine] = useState(null), at = outside !== undefined ? outside : mine_, point = over || setMine, n = data.length, hi = high ?? Math.max(...data.map((v) => v ?? 0)) * 1.1, L = pad, B = names ? 20 : 3, T = 8, slot = (w - L - 8) / n, bw = Math.min(n > 14 ? 13 : 22, Math.max(3, slot * 0.6)), Y = (v) => T + (1 - v / hi) * (h - T - B), r = cell() ? 0 : Math.min(4, bw / 2);
  const bar = (i, v) => { const bx = L + slot * i + (slot - bw) / 2, y = Y(v), b = h - B, q = Math.min(r, b - y); return cell() ? `M${onCell(bx)} ${onCell(b)}V${onCell(y)}h${Math.max(cell() * 2, onCell(bw))}V${onCell(b)}Z` : `M${bx} ${b}V${y + q}q0 ${-q} ${q} ${-q}h${bw - q * 2}q${q} 0 ${q} ${q}V${b}Z`; };
  // `shift` moves the bars to other hours: they slide there, and what a place tells follows them.
  const val = (i) => data[i - shift];
  return html`<div class="k-plot" ref=${box} style=${`height:${h}px`} role="img" aria-label=${name} onPointerLeave=${() => point(null)}>${w > 0 && html`<svg width=${w} height=${h} shape-rendering=${cell() ? 'crispEdges' : undefined}>
    ${pad > 0 && ticksOf(0, hi, 2).map((v) => html`<path key=${v} class=${v ? 'k-rule' : 'k-base'} d=${`M${L} ${Math.round(Y(v)) + 0.5}H${w}`} /><text class="k-tick" x=${L - 7} y=${Y(v) + 3.5} text-anchor="end">${fmt(v)}</text>`)}
    ${now_ !== undefined && html`<path class="k-now" d=${`M${L + slot * now_} ${T - 4}V${h - B}`} />`}
    <svg class="k-clip" x=${L} y="0" width=${Math.max(0, w - L)} height=${h}><g class="k-bars" style=${`transform:translateX(${slot * shift - L}px)`}>${data.map((v, i) => v !== null && v > 0 && html`<path key=${i} class=${cx('k-bar', (at === i + shift || on === i) && 'on', on !== undefined && on !== i && 'dim')} style=${`fill:${Array.isArray(color) ? color[i] : color || 'var(--accent-strong)'}`} d=${bar(i, v)} />`)}</g></svg>
    ${names && names.map((t, i) => i % every === 0 && html`<text key=${i} class=${cx('k-tick', on === i && 'strong')} x=${L + slot * i + slot / 2} y=${h - 4} text-anchor="middle">${t}</text>`)}
    ${data.map((v, i) => html`<rect key=${i} class="k-hit" x=${L + slot * i} y="0" width=${slot} height=${h} tabindex=${choose ? 0 : undefined} role=${choose ? 'button' : undefined} aria-label=${choose ? names?.[i] : undefined} onPointerEnter=${() => point(i)} onFocus=${() => point(i)} onClick=${choose && (() => choose(i))} onKeyDown=${choose && ((e) => (e.key === 'Enter' || e.key === ' ') && (e.preventDefault(), choose(i)))} />`)}</svg>`}
    ${w > 0 && at !== null && at !== undefined && at < n && html`<${KTip} x=${L + slot * at + slot / 2} w=${w} title=${x ? x(at) : names?.[at]} rows=${[['', val(at) === null || val(at) === undefined ? 'No reading' : `${fmt(val(at))}${unit ? ' ' + unit : ''}`, '']]} />`}</div>`;
}
/** One whole in its parts: 28 pixels high with the share inside, or thin. */
const KSplit = ({ parts, tall, fmt = (v) => v, legend = true }) => { const all = parts.reduce((n, p) => n + p.v, 0) || 1; return html`<div class=${cx('k-split', tall && 'tall')} role="img" aria-label=${parts.map((p) => `${p.name} ${fmt(p.v)}`).join(', ')}>${parts.map((p, i) => p.v > 0 && html`<i key=${p.name} title=${`${p.name}, ${fmt(p.v)}`} style=${`flex:${(p.v / all) * 100} 1 0;background:${p.color || shade(i)}`}>${tall && p.v / all > 0.11 && html`<b>${fmt(p.v)}</b>`}</i>`)}</div>${legend && html`<${KLegend} list=${parts.map((p, i) => [p.name, p.color || shade(i), true])} />`}`; };
/** Bars that lie, longest first, each with its value at the end. */
const KRank = ({ rows, fmt = (v) => v }) => { const hi = Math.max(...rows.map((r) => r.v)) || 1; return html`<div class="k-rank">${rows.map((r) => html`<div key=${r.name} class=${r.click ? 'is-link' : ''} onClick=${r.click}><span>${r.mark}${r.name}</span><i><b style=${`width:${Math.max(1, (r.v / hi) * 100)}%;${r.color ? `background:${r.color}` : ''}`} /></i><em>${fmt(r.v)}</em></div>`)}</div>`; };
/** How far something is, as a ring. */
const KRing = ({ v, s = 92, w = 9, children, color = 'var(--accent-strong)' }) => { const r = (s - w) / 2, c = 2 * Math.PI * r, px = cell(), n = 40; return html`<span class="k-ring" style=${`width:${s}px;height:${s}px`}><svg width=${s} height=${s} viewBox=${`0 0 ${s} ${s}`}><circle class="k-track" cx=${s / 2} cy=${s / 2} r=${r} style=${`stroke-width:${w}${px ? `;stroke-dasharray:${(c / n) * 0.7} ${(c / n) * 0.3}` : ''}`} /><circle class="k-arc" cx=${s / 2} cy=${s / 2} r=${r} pathLength="100" style=${`stroke:${color};stroke-width:${w};stroke-linecap:${px ? 'butt' : 'round'};stroke-dasharray:${px ? Array.from({ length: Math.round((v / 100) * n) }, () => `${(100 / n) * 0.7} ${(100 / n) * 0.3}`).join(' ') + ' 0 100' : `${Math.max(0.01, v)} 100`}`} /></svg><span>${children}</span></span>`; };
/** A number to read first, with what it did lately. */
const KStat = ({ name, value, unit, delta, good, line, color, wide, icon }) => html`<section class="k-card k-stat" style=${wide ? `--span:${wide}` : undefined}><small>${icon && html`<${Icon} n=${icon} s=${14} />`}${name}</small><b>${value}${unit && html`<i>${unit}</i>`}</b>${delta && html`<em class=${good === undefined ? '' : good ? 'add' : 'del'}>${delta}</em>`}${line && html`<${KSpark} data=${line} color=${color} h=${28} />`}</section>`;

// ---------- sizes, hours, directions ----------
/** Sizes as areas: each row is as square as it goes. */
function squarify(items, W, H) {
  const all = items.reduce((n, i) => n + i.v, 0) || 1, list = items.map((i) => ({ ...i, area: (i.v / all) * W * H })).sort((a, b) => b.area - a.area), out = []; let x = 0, y = 0, w = W, h = H, row = [];
  const worst = (r, side) => { const s = r.reduce((n, i) => n + i.area, 0); return Math.max(...r.map((i) => Math.max((side * side * i.area) / (s * s), (s * s) / (side * side * i.area)))); };
  const lay_ = () => { const s = row.reduce((n, i) => n + i.area, 0), side = Math.min(w, h), t = s / side; let o = 0; for (const i of row) { const l = i.area / t; out.push(w >= h ? { ...i, x, y: y + o, w: t, h: l } : { ...i, x: x + o, y, w: l, h: t }); o += l; } if (w >= h) (x += t), (w -= t); else (y += t), (h -= t); row = []; };
  for (const i of list) { const side = Math.min(w, h); if (!row.length || worst([...row, i], side) <= worst(row, side)) row.push(i); else { lay_(); row.push(i); } } if (row.length) lay_(); return out;
}
/** What takes the room: press a part to look into it. */
function KTree({ items, h = 260, fmt, open, on }) {
  const [box, w] = useWide(); return html`<div class="k-tree" ref=${box} style=${`height:${h}px`}>${w > 0 && squarify(items, w, h).map((i) => { const big = i.w > 62 && i.h > 30; return html`<button type="button" key=${i.name} class=${cx(on === i.name && 'on', i.weak && 'weak')} disabled=${!i.into && !i.click} title=${`${i.name}, ${fmt(i.v)}`} data-in=${i.state} style=${`left:${onCell(i.x) + 1}px;top:${onCell(i.y) + 1}px;width:${Math.max(2, onCell(i.w) - 2)}px;height:${Math.max(2, onCell(i.h) - 2)}px;--in:${i.color || 'var(--c1)'}`} onClick=${() => (i.click ? i.click() : open?.(i))}>${big && html`<b>${i.name}</b>${i.h > 52 && html`<small>${i.says ?? fmt(i.v)}</small>`}`}</button>`; })}</div>`;
}
/** Hours of a day in lanes: what ran when. */
function KDay({ lanes, from = 6, to = 24, now: now_, click }) {
  const [box, w] = useWide(), [on, setOn] = useState(null), L = w < 520 ? 74 : 108, X = (t) => L + ((t - from) / (to - from)) * (w - L), hours = Array.from({ length: Math.floor((to - from) / (w < 520 ? 4 : 2)) + 1 }, (_, i) => from + i * (w < 520 ? 4 : 2)), H = 30, top = 22;
  return html`<div class="k-day" ref=${box} style=${`height:${top + lanes.length * H + 4}px`} onPointerLeave=${() => setOn(null)}>${w > 0 && html`${hours.map((t) => html`<span key=${t} class="k-hour" style=${`left:${X(t)}px`}><small>${t === 24 ? '' : `${t}:00`}</small></span>`)}${lanes.map((l, i) => html`<div class="k-lane" key=${l.name} style=${`top:${top + i * H}px;height:${H}px`}><span>${l.icon && html`<${Icon} n=${l.icon} s=${14} />`}${l.name}</span>${l.blocks.map((b, k) => html`<button type="button" key=${k} class=${cx('k-block', b.live && 'going')} style=${`left:${X(b.from)}px;width:${Math.max(3, X(b.to) - X(b.from) - 2)}px;--in:${l.color}`} aria-label=${`${b.name}, ${b.says}`} onPointerEnter=${() => setOn({ ...b, i })} onFocus=${() => setOn({ ...b, i })} onClick=${() => click?.(b)} />`)}</div>`)}${now_ !== undefined && html`<i class="k-day-now" style=${`left:${X(now_)}px`} />`}${on && html`<${KTip} x=${X((on.from + on.to) / 2)} w=${w} top=${top + on.i * H - 4} title=${on.says} rows=${[['', on.name, '']]} />`}`}</div>`;
}
/** Where the wind comes from, and how strong. */
const KDial = ({ deg, value, unit, s = 118 }) => html`<span class="k-dial" style=${`width:${s}px;height:${s}px`}><svg width=${s} height=${s} viewBox="0 0 120 120"><circle class="k-track" cx="60" cy="60" r="50" style="stroke-width:1.5" />${Array.from({ length: 32 }, (_, i) => html`<path class=${i % 8 ? 'k-rule' : 'k-base'} transform=${`rotate(${i * 11.25} 60 60)`} d=${`M60 ${i % 8 ? 13 : 11}v${i % 8 ? 3 : 6}`} />`)}${['N', 'E', 'S', 'W'].map((t, i) => html`<text class="k-tick" x=${[60, 94, 60, 26][i]} y=${[30, 64, 98, 64][i]} text-anchor="middle">${t}</text>`)}<g class="k-needle" style=${`transform:rotate(${deg}deg)`}><path d="M60 3l6.5 13h-13z" /></g></svg><span><b>${value}</b><small>${unit}</small></span></span>`;

// ---------- rows ----------
/** Rows one can sort by a press on a column's name. */
function KTable({ cols, rows, click, on }) {
  const [by, setBy] = useState(null), list = by ? [...rows].sort((a, b) => { const [x, y] = [a[by[0]], b[by[0]]].map((v) => (v && typeof v === 'object' ? v.v : v)); return (x > y ? 1 : x < y ? -1 : 0) * by[1]; }) : rows;
  return html`<div class="k-table scroll-x"><table><thead><tr>${cols.map(([k, name, right]) => html`<th key=${k} class=${right ? 'right' : ''} aria-sort=${by?.[0] === k ? (by[1] > 0 ? 'ascending' : 'descending') : undefined}>${name && html`<button type="button" onClick=${() => setBy(by?.[0] === k ? (by[1] > 0 ? [k, -1] : null) : [k, 1])}>${name}${by?.[0] === k && html`<${Icon} n=${by[1] > 0 ? 'arrow-up' : 'arrow-down'} s=${12} />`}</button>`}</th>`)}</tr></thead><tbody>${list.map((r, i) => html`<tr key=${r.id ?? i} class=${cx(click && 'is-link', on === (r.id ?? i) && 'on')} onClick=${click && (() => click(r))}>${cols.map(([k, , right]) => html`<td key=${k} class=${right ? 'right' : ''}>${r[k] && typeof r[k] === 'object' && 'v' in r[k] ? r[k].show : r[k]}</td>`)}</tr>`)}</tbody></table></div>`;
}
/** One of several to choose from, with a box to tick. */
const KCheck = ({ on, off, set: put_, children, end }) => html`<button type="button" class=${cx('k-check', on && 'on')} role="checkbox" aria-checked=${!!on} disabled=${off} onClick=${() => put_(!on)}><i class="tick box" /><span>${children}</span>${end}</button>`;
const KTag = ({ name, color }) => html`<span class="k-tag">${color && html`<i style=${`background:${color}`} />`}${name}</span>`;
/** What a program prints, newest line last, in a frame that keeps its height. */
const KLog = ({ lines, rows = 4 }) => html`<pre class="k-log" style=${`--rows:${rows}`}>${lines.slice(-rows).map((l, i) => html`<span key=${lines.length - i} class=${/✗|error|fail/i.test(l) && !/\b0 (errors|failed)/.test(l) ? 'no' : /✓|ready|ok$/.test(l) ? 'ok' : ''}>${l}</span>`)}</pre>`;

// ---------- a drawing of boxes and lines ----------
/** `nodes`: id, icon, name, note, x and y in columns and rows. A dot runs along `path` when a reading is sent. */
function KFlow({ nodes, lines, on, pick: choose, path, t }) {
  const [box, w] = useWide(), cols = Math.max(...nodes.map((n) => n.x)) + 1, down = w < cols * 98, rows = Math.max(...nodes.map((n) => n.y)) + 1, bw = down ? Math.min(230, w - 40) : Math.min(148, (w - (cols - 1) * 26) / cols), tight = !down && bw < 122, bh = tight ? 62 : 54, gx = down ? 0 : (w - bw) / Math.max(1, cols - 1), gy = down ? 78 : 92;
  // On a narrow page the boxes stand below each other, in the order of the way.
  const place_ = (n) => { if (!down) return [n.x * gx, n.y * gy]; const i = nodes.indexOf(n); return [n.y ? Math.min(36, w - bw) : 0, i * gy]; }, H = down ? nodes.length * gy - 24 : (rows - 1) * gy + bh, of = (id) => nodes.find((n) => n.id === id), hot = path ? path.map(of) : [];
  const way = (a, b) => { const [x, y] = place_(a), [u, v] = place_(b); if (down) return `M${x + 26} ${y + bh}C${x + 26} ${y + bh + 14} ${u + 26} ${v - 14} ${u + 26} ${v}`; const x1 = x + bw, y1 = y + bh / 2, y2 = v + bh / 2, m = (u - x1) / 2; return cell() ? `M${x1} ${y1}H${onCell(x1 + m)}V${y2}H${u}` : `M${x1} ${y1}C${x1 + m} ${y1} ${u - m} ${y2} ${u} ${y2}`; };
  const step_ = t !== undefined && t !== null ? Math.min(hot.length - 2, Math.floor(t)) : -1;
  return html`<div class="k-flow" ref=${box} style=${`height:${H}px`}>${w > 0 && html`<svg width=${w} height=${H} aria-hidden="true">${lines.map(([a, b, label]) => { const i = path ? path.indexOf(a) : -1, lit_ = i >= 0 && path[i + 1] === b && step_ > i; return html`<g key=${a + b} class=${cx(lit_ && 'lit', on && (on === a || on === b) && 'near')}><path d=${way(of(a), of(b))} />${step_ === i && i >= 0 && path[i + 1] === b && html`<circle r="4.5" class="k-runner"><animateMotion dur="0.01s" fill="freeze" /></circle>`}</g>`; })}</svg>${step_ >= 0 && hot[step_ + 1] && html`<i class="k-ball" style=${`offset-path:path('${way(hot[step_], hot[step_ + 1])}');offset-distance:${((t - step_) * 100).toFixed(1)}%`} />`}${nodes.map((n) => { const [x, y] = place_(n), i = path ? path.indexOf(n.id) : -1; return html`<button type="button" key=${n.id} title=${tight ? n.note : undefined} class=${cx('k-node', tight && 'tight', on === n.id && 'on', step_ >= 0 && i >= 0 && t >= i && 'been')} style=${`left:${x}px;top:${y}px;width:${bw}px;height:${bh}px`} aria-pressed=${on === n.id} onClick=${() => choose(on === n.id ? '' : n.id)}><${Icon} n=${n.icon} s=${16} /><span><b>${n.name}</b><small>${n.note}</small></span></button>`; })}`}</div>`;
}

// ---------- the visuals an agent puts into a chat ----------
/** The review's finding, to try out: the same wind once in world time and once in the time of the harbour. */
function LateWind() {
  const [zone, setZone] = useState(-3), [right, setRight] = useState(false), [at, setAt] = useState(null), wind = Array.from({ length: 24 }, (_, i) => +(2.2 + 6.4 * Math.exp(-(((i - 14) / 4.6) ** 2)) + (i % 3) * 0.3).toFixed(1)), tide = Array.from({ length: 24 }, (_, i) => +(1.2 + 1.2 * Math.cos(((i - 4.2) / 12.42) * Math.PI * 2)).toFixed(2));
  const off = right ? 0 : -zone, hour = (i) => `${String(i).padStart(2, '0')}:00`, peak = (14 + off + 24) % 24;
  return html`<div class="v-controls"><${Tabs} label="Counted" c="small" value=${right ? 'here' : 'utc'} list=${[['utc', 'As it was, in UTC'], ['here', 'At the harbour']]} pick=${(v) => setRight(v === 'here')} /><label class="v-slide"><span>Harbour at UTC${zone > 0 ? '+' : zone < 0 ? '−' : ''}${zone ? Math.abs(zone) : ''}</span><input type="range" min="-5" max="3" step="1" value=${zone} style=${`--at:${((zone + 5) / 8) * 100}%`} onInput=${(e) => setZone(+e.currentTarget.value)} /></label></div>
    <div class="v-pair"><small>Water, m</small><${KLine} name="Height of the water by the hour" h=${104} curve high=${2.8} at=${at} over=${setAt} x=${hour} unit="m" series=${[{ name: 'Water', data: tide, color: 'var(--c1)', area: true }]} /><small>Wind, m/s</small><${KBars} name="Wind by the hour" h=${104} high=${10} at=${at} over=${setAt} x=${hour} unit="m/s" color="var(--c2)" data=${wind} shift=${off} names=${Array.from({ length: 24 }, (_, i) => `${i}:00`)} every=${6} /></div>
    <p class="v-says">${right || !zone ? html`The strongest wind stands at <b>14:00</b>, where it was measured.` : html`The strongest wind stands at <b>${hour(peak)}</b>, ${many(Math.abs(zone), 'hour')} ${zone < 0 ? 'late' : 'early'}.`}</p>`;
}
/** Sun, moon and earth: how far the water goes up and down over a month. */
function NeapTide() {
  const [day, setDay] = useState(7.4), [plays, setPlays] = useState(false), svg_ = useRef(), MONTH = 29.53, th = (day / MONTH) * Math.PI * 2, rangeAt = (d) => { const a = (d / MONTH) * Math.PI * 2; return 2 * Math.sqrt(1 + 0.46 * 0.46 + 2 * 0.46 * Math.cos(2 * a)); }, range = rangeAt(day), tilt = 0.5 * Math.atan2(0.46 * 0 + Math.sin(2 * th), 0.46 + Math.cos(2 * th));
  useEffect(() => { if (!plays) return; let last = performance.now(), id; const go_ = (t) => { setDay((d) => (d + (t - last) / 420) % MONTH); last = t; id = requestAnimationFrame(go_); }; id = requestAnimationFrame(go_); return () => cancelAnimationFrame(id); }, [plays]);
  const R = 84, cxx = 132, cy = 116, mx = cxx - Math.cos(th) * R, my = cy + Math.sin(th) * R, grab = (e) => { e.preventDefault(); setPlays(false); const move = (ev) => { const q = svg_.current.getBoundingClientRect(), k = q.width / 264, a = Math.atan2((ev.clientY - q.top) / k - cy, -((ev.clientX - q.left) / k - cxx)); setDay((((a / (Math.PI * 2)) * MONTH) % MONTH + MONTH) % MONTH); }; move(e); const up = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', up); removeEventListener('pointercancel', up); }; addEventListener('pointermove', move); addEventListener('pointerup', up); addEventListener('pointercancel', up); };
  const spring = Math.abs(Math.cos(2 * th) - 1) < 0.35, neap = Math.abs(Math.cos(2 * th) + 1) < 0.35, name = spring ? 'Spring tide' : neap ? 'Neap tide' : 'Between the two', curve_ = Array.from({ length: 49 }, (_, i) => +(1.6 + (range / 2) * Math.cos(((i / 2 - 4.2) / 12.42) * Math.PI * 2)).toFixed(2)), month = Array.from({ length: 60 }, (_, i) => +rangeAt(i / 2).toFixed(2));
  return html`<div class="v-moon"><svg ref=${svg_} viewBox="0 0 264 232" role="img" shape-rendering=${cell() ? 'crispEdges' : undefined} aria-label="The moon goes around the earth; the sun stands to the left" onPointerDown=${grab}>
      <g class="m-sun"><circle cx="-8" cy=${cy} r="26" />${[-24, -12, 0, 12, 24].map((a) => html`<path d="M26 0H44" transform=${`translate(-8 ${cy}) rotate(${a})`} />`)}</g><circle class="m-way" cx=${cxx} cy=${cy} r=${R} />
      <ellipse class="m-water" cx=${cxx} cy=${cy} rx=${30 + range * 6.4} ry=${30 + (2.92 - range) * 2.4} transform=${`rotate(${(-tilt * 180) / Math.PI} ${cxx} ${cy})`} /><circle class="m-earth" cx=${cxx} cy=${cy} r="24" /><path class="m-land" d=${`M${cxx - 12} ${cy - 9}q8 -9 15 -3t2 10t-11 6t-8 -8zM${cxx + 5} ${cy + 8}q7 -2 8 3t-7 6z`} />
      <g class="m-moon" transform=${`translate(${mx} ${my})`}><circle r="19" class="m-grab" /><circle r="11" /><circle r="2.4" cx="-3" cy="-3" class="m-pit" /><circle r="1.7" cx="4" cy="3" class="m-pit" /></g></svg>
    <div class="v-side"><p class="v-hero"><small>${name}</small><b>${range.toFixed(1)}<i>m between low and high</i></b></p><${KLine} name="Height of the water on that day" h=${104} curve low=${0} high=${3.3} series=${[{ name: 'Water', data: curve_, color: 'var(--c1)', area: true }]} x=${(i) => clockOf(i / 2)} unit="m" labels=${[[0, '0:00'], [24, '12:00'], [48, '24:00']]} /></div></div>
    <div class="v-month"><${IB} n=${plays ? 'pause' : 'play'} t=${plays ? 'Pause' : 'Let the moon go round'} click=${() => setPlays(!plays)} /><div class="v-month-in"><${KLine} name="Range over a month" plain h=${34} curve low=${0} high=${3} series=${[{ name: 'Range', data: month, color: 'var(--c1)', area: true }]} /><input type="range" min="0" max="29.5" step="0.1" aria-label="Day of the moon" value=${day} style=${`--at:${(day / 29.5) * 100}%`} onInput=${(e) => { setPlays(false); setDay(+e.currentTarget.value); }} /></div><small>Day ${Math.floor(day) + 1}</small></div>`;
}
const WAY = [
  { id: 'buoy', icon: 'anchor', name: 'Buoy', note: 'Every 6 minutes', x: 0, y: 0, says: 'Wind, wave and battery, 41 bytes. A buoy that hears nothing back sends the same reading twice.' },
  { id: 'radio', icon: 'activity', name: 'Receiver', note: '156.8 MHz', x: 1, y: 0, says: 'Writes what it hears to `radio.log`. The clock is the receiver’s own, not that of the buoy.' },
  { id: 'read', icon: 'braces', name: 'Importer', note: 'read.rs', x: 2, y: 0, says: 'Drops what came twice, sorts by the clock and rounds to a tenth.' },
  { id: 'data', icon: 'database', name: 'Readings', note: '1,204 rows', x: 3, y: 0, says: 'One row for each buoy and time. The page asks for the last seven days of it.' },
  { id: 'alarm', icon: 'bell', name: 'Alarm', note: 'After 30 minutes', x: 3, y: 1, says: 'A buoy that is silent for 30 minutes rings here, and this chat writes to you.' },
  { id: 'page', icon: 'app-window', name: 'Page', note: 'Tides of the week', x: 4, y: 0, says: 'Reads on opening, and again every ten minutes while it is open.' },
];
/** The way of a reading from the buoy to the page; a press sends one, and a press on a box tells what happens there. */
function ReadingPath() {
  const [on, setOn] = useState(''), [t, setT] = useState(null), path = ['buoy', 'radio', 'read', 'data', 'page'], it = WAY.find((n) => n.id === on), took = [0, 2, 2.04, 2.05, 2.4];
  useEffect(() => { if (t === null) return; if (QUIET) return setT(null); let id; const t0 = performance.now() - t * 900; const go_ = (now_) => { const v = Math.max(0, (now_ - t0) / 900); if (v >= 5.6) return setT(null); setT(Math.min(4, v)); id = requestAnimationFrame(go_); }; id = requestAnimationFrame(go_); return () => cancelAnimationFrame(id); }, [t === null]);
  return html`<${KFlow} nodes=${WAY} lines=${[['buoy', 'radio'], ['radio', 'read'], ['read', 'data'], ['read', 'alarm'], ['data', 'page']]} on=${on} pick=${setOn} path=${path} t=${t} />
    <div class="v-foot"><button type="button" class="soft small" disabled=${t !== null} onClick=${() => { setOn(''); setT(0); }}><${Icon} n="play" s=${13} />Send a reading</button><p class="v-says">${t !== null ? html`<b>${took[Math.floor(t)].toFixed(2)} s</b> ${['It leaves the buoy.', 'The receiver has heard it.', 'Sorted and rounded.', 'Kept.', 'On the page.'][Math.floor(t)]}` : it ? html`<${Rich} text=${it.says} />` : 'From the buoy to the page in 2.4 seconds.'}</p></div>`;
}
const HEAVY = [{ name: 'Photos', before: 3610, after: 0 }, { name: 'Old builds', before: 142, after: 0 }, { name: 'Charts', before: 26, after: 17 }, { name: 'Code', before: 14, after: 14 }];
/** What made the repository heavy, before and after. */
function HeavyRepo() {
  const [now_, setNow] = useState('before'), size = (v) => (v >= 1000 ? `${(v / 1000).toFixed(1)} GB` : `${v} MB`), sum = HEAVY.reduce((n, h) => n + h[now_], 0);
  return html`<div class="v-controls"><${Tabs} label="Time" c="small" value=${now_} list=${[['before', 'Before'], ['after', 'After']]} pick=${setNow} /></div><p class="v-hero"><small>A fresh copy takes</small><b>${now_ === 'before' ? '3.8' : '31'}<i>${now_ === 'before' ? 'GB, 6 min 20 s' : 'MB, 4 s'}</i></b></p><${KSplit} tall legend=${false} fmt=${size} parts=${HEAVY.map((h, i) => ({ name: h.name, v: h[now_], color: shade(i) }))} /><${KRank} fmt=${size} rows=${HEAVY.map((h, i) => ({ name: h.name, v: h[now_], color: shade(i) }))} />`;
}
const SHOWN = {
  late: { name: 'Why the wind stood three hours late', h: 330, View: LateWind, source: ['visual "Why the wind stood three hours late"', '', 'zone   = slider -5 to 3, starts at -3', 'count  = tabs "As it was, in UTC" | "At the harbour"', '', 'line  water  m     from turns(station, day)', 'bars  wind   m/s   from windAt(station, day)', '      shift  = count is UTC ? -zone hours : 0', '', 'say   "The strongest wind stands at {peak(wind)}"'] },
  neap: { name: 'Sun, moon and the height of the tide', h: 372, View: NeapTide, source: ['visual "Sun, moon and the height of the tide"', '', 'day    = slider 0 to 29.5, also by dragging the moon', 'angle  = day / 29.53 turns', 'range  = 2 * sqrt(1 + 0.46² + 2 * 0.46 * cos(2 * angle))', '', 'sky    sun, earth, moon at angle, water by range', 'line   height m over 24 h, range apart', 'line   range over the month, small'] },
  way: { name: 'How a reading gets to the page', h: 262, View: ReadingPath, source: ['visual "How a reading gets to the page"', '', 'flow   Buoy -> Receiver -> Importer -> Readings -> Page', '       Importer -> Alarm', 'press  a box tells what happens there', 'send   a dot goes the way, 2.4 s'] },
  repo: { name: 'What made the repository heavy', h: 330, View: HeavyRepo, source: ['visual "What made the repository heavy"', '', 'when   = tabs "Before" | "After"', 'split  photos, old builds, charts, code by size', 'rank   the same, with their sizes'] },
};
/** A visual in the text of a reply. Its height is known before it is drawn, so nothing moves when it is there. */
function Visual({ p, c, place: at }) {
  const v = SHOWN[p.show], [again, setAgain] = useState(0), [code, setCode] = useState(false), ready = p.part === undefined || p.part >= 1, View = v.View; if (!v) return null;
  return html`<figure class=${cx('visual', at && 'in-' + at, !ready && 'drawing')} style=${`--h:${v.h}px`}><header><h4>${v.name}</h4><span class="v-acts">${ready && html`<${IB} n="rotate-ccw" s=${14} t="Start again" click=${() => { setCode(false); setAgain(again + 1); }} /><${IB} n="code" s=${14} t="What the agent wrote" on=${code || undefined} click=${() => setCode(!code)} />${at !== 'panel' && at !== 'viewer' && html`<${IB} n="panel-right" s=${14} t="Beside the chat" click=${() => showTab('results', { kind: 'visual', id: p.show })} />`}${at !== 'viewer' && html`<${IB} n="maximize-2" s=${14} t="Larger" click=${() => dialog('visual', { v: p.show })} />`}`}</span></header>
    <div class="v-in" key=${again} style=${ready ? undefined : `clip-path:inset(0 ${(100 - p.part * 100).toFixed(1)}% 0 0)`}>${code ? html`<pre class="v-code">${v.source.map((l) => html`<span>${l || ' '}</span>`)}</pre>` : (ready || p.part > 0.06) && html`<${View} />`}</div></figure>`;
}
DIALOGS.visual = ({ d }) => html`<${Box} title=${SHOWN[d.v].name} size="wide"><${Visual} p=${{ show: d.v }} place="viewer" /></${Box}>`;
