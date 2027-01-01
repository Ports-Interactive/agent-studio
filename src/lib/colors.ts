// Colour maths for themes (themes.ts) and the colour picker. A colour is sRGB with channels from
// 0 to 255, as theme.css writes them.

export type Rgb = { r: number; g: number; b: number };
/** Hue in degrees, saturation and value from 0 to 1, as a colour picker moves through them. */
export type Hsv = { h: number; s: number; v: number };
/** Lightness from 0 to 1, chroma and hue in degrees: steps in lightness look even in any hue. */
export type Oklch = { l: number; c: number; h: number };

export const white: Rgb = { r: 255, g: 255, b: 255 };
export const black: Rgb = { r: 0, g: 0, b: 0 };

const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));

/** Reads `#abc`, `#aabbcc` (with or without the #) and `rgb(1 2 3)` or `rgb(1, 2, 3)`. */
export function parseColor(text: string): Rgb | undefined {
  const value = text.trim().toLowerCase();
  const hex = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/.exec(value)?.[1];
  if (hex) {
    const full = hex.length === 3 ? [...hex].map((digit) => digit + digit).join('') : hex;
    const number = parseInt(full, 16);
    return { r: number >> 16, g: (number >> 8) & 255, b: number & 255 };
  }
  const channels = /^rgb\(\s*(\d{1,3})[\s,]+(\d{1,3})[\s,]+(\d{1,3})\s*\)$/.exec(value);
  if (!channels) return;
  const [r, g, b] = channels.slice(1).map(Number);
  return r <= 255 && g <= 255 && b <= 255 ? { r, g, b } : undefined;
}

export const toHex = ({ r, g, b }: Rgb) =>
  '#' +
  [r, g, b]
    .map((channel) => clamp(Math.round(channel), 0, 255).toString(16).padStart(2, '0'))
    .join('');

/** `share` of `to` in `from`, as `color-mix(in srgb, …)` mixes them. */
export const mix = (from: Rgb, to: Rgb, share: number): Rgb => ({
  r: from.r + (to.r - from.r) * share,
  g: from.g + (to.g - from.g) * share,
  b: from.b + (to.b - from.b) * share,
});

/** The colour at an opacity, as theme.css writes one. */
export function withAlpha(color: Rgb, alpha: number) {
  const [r, g, b] = [color.r, color.g, color.b].map((channel) =>
    clamp(Math.round(channel), 0, 255),
  );
  return `rgb(${r} ${g} ${b} / ${Number(clamp(alpha, 0, 1).toFixed(3))})`;
}

const linear = (channel: number) => {
  const value = clamp(channel, 0, 255) / 255;
  return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
};
const encoded = (value: number) =>
  255 * (value <= 0.0031308 ? value * 12.92 : 1.055 * value ** (1 / 2.4) - 0.055);

/** WCAG relative luminance, from 0 (black) to 1 (white). */
export const luminance = ({ r, g, b }: Rgb) =>
  0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);

/** Whether white reads better on the colour than black does. */
export const isDark = (color: Rgb) => luminance(color) < 0.179;

/** WCAG contrast, from 1 (the same) to 21 (black on white). */
export function contrast(one: Rgb, other: Rgb) {
  const [light, dark] = [luminance(one), luminance(other)].sort((a, b) => b - a);
  return (light + 0.05) / (dark + 0.05);
}

export function toHsv({ r, g, b }: Rgb): Hsv {
  const [red, green, blue] = [r / 255, g / 255, b / 255];
  const high = Math.max(red, green, blue);
  const range = high - Math.min(red, green, blue);
  const sixth =
    range === 0
      ? 0
      : high === red
        ? (green - blue) / range
        : high === green
          ? (blue - red) / range + 2
          : (red - green) / range + 4;
  return { h: (sixth * 60 + 360) % 360, s: high === 0 ? 0 : range / high, v: high };
}

export function fromHsv({ h, s, v }: Hsv): Rgb {
  const channel = (offset: number) => {
    const at = (offset + h / 60) % 6;
    return 255 * (v - v * s * Math.max(0, Math.min(at, 4 - at, 1)));
  };
  return { r: channel(5), g: channel(3), b: channel(1) };
}

// Björn Ottosson's OKLab.
function toOklab(color: Rgb) {
  const [r, g, b] = [linear(color.r), linear(color.g), linear(color.b)];
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return {
    l: 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    a: 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    b: 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  };
}

export function toOklch(color: Rgb): Oklch {
  const { l, a, b } = toOklab(color);
  return { l, c: Math.hypot(a, b), h: ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360 };
}

function channels({ l, c, h }: Oklch) {
  const angle = (h * Math.PI) / 180;
  const [a, b] = [c * Math.cos(angle), c * Math.sin(angle)];
  const long = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const medium = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const short = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short,
    -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short,
    -0.0041960863 * long - 0.7034186147 * medium + 1.707614701 * short,
  ];
}

/** The sRGB colour, with as much of its chroma as a screen can show at that lightness and hue. */
export function fromOklch(color: Oklch): Rgb {
  const l = clamp(color.l, 0, 1);
  const shown = (c: number) =>
    channels({ ...color, l, c }).every((value) => value > -0.0005 && value < 1.0005);
  let c = color.c;
  if (!shown(c)) {
    let [low, high] = [0, c];
    for (let step = 0; step < 24; step++) {
      const middle = (low + high) / 2;
      if (shown(middle)) low = middle;
      else high = middle;
    }
    c = low;
  }
  const [r, g, b] = channels({ ...color, l, c }).map((value) => encoded(clamp(value, 0, 1)));
  return { r, g, b };
}

/** How different two colours look: 0 is the same, about 0.02 just noticeable. */
export function difference(one: Rgb, other: Rgb) {
  const [a, b] = [toOklab(one), toOklab(other)];
  return Math.hypot(a.l - b.l, a.a - b.a, a.b - b.b);
}

const lowest = (color: Rgb, grounds: Rgb[]) =>
  Math.min(...grounds.map((ground) => contrast(color, ground)));

/**
 * The colour itself when it reads on every ground at `ratio`, else the nearest lightness of its
 * hue that does, or black or white when none does.
 */
export function readable(color: Rgb, grounds: Rgb[], ratio: number): Rgb {
  if (lowest(color, grounds) >= ratio) return color;
  const ground = grounds.reduce((sum, each) => sum + luminance(each), 0) / grounds.length;
  // Where black and white read equally well.
  const end = ground < 0.179 ? white : black;
  const start = toOklch(color);
  const at = (share: number) =>
    // Rounded as it is written, so what is checked is what shows.
    parseColor(
      toHex(
        share >= 1
          ? end
          : fromOklch({ ...start, l: start.l + ((end === white ? 1 : 0) - start.l) * share }),
      ),
    )!;
  let [low, high] = [0, 1];
  for (let step = 0; step < 16; step++) {
    const middle = (low + high) / 2;
    if (lowest(at(middle), grounds) >= ratio) high = middle;
    else low = middle;
  }
  return at(high);
}

/**
 * Text for a filled control: white where it reads, else a near-black of the fill's own hue. On the
 * few fills between the two, white, which reads better there than its contrast says.
 */
export function inkOn(fill: Rgb): Rgb {
  if (contrast(white, fill) >= 4.5) return white;
  const { c, h } = toOklch(fill);
  const ink = fromOklch({ l: 0.23, c: Math.min(c * 0.5, 0.05), h });
  return contrast(ink, fill) >= 4.5 || contrast(white, fill) < 3.5 ? ink : white;
}
