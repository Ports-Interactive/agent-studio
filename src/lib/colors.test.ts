import { describe, expect, it } from 'vitest';
import {
  black,
  contrast,
  difference,
  fromHsv,
  fromOklch,
  inkOn,
  luminance,
  mix,
  parseColor,
  readable,
  toHex,
  toHsv,
  toOklch,
  white,
  withAlpha,
} from './colors';

const samples = [
  '#000000',
  '#ffffff',
  '#c4e88c',
  '#111113',
  '#8839ef',
  '#ff0000',
  '#00ff00',
].concat('#0000ff', '#7f7f7f', '#fabd2f');

describe('reading and writing colors', () => {
  it('reads the forms a person pastes', () => {
    expect(parseColor('#c4e88c')).toEqual({ r: 196, g: 232, b: 140 });
    expect(parseColor(' C4E88C ')).toEqual({ r: 196, g: 232, b: 140 });
    expect(parseColor('#abc')).toEqual({ r: 170, g: 187, b: 204 });
    expect(parseColor('rgb(196 232 140)')).toEqual({ r: 196, g: 232, b: 140 });
    expect(parseColor('rgb(196, 232, 140)')).toEqual({ r: 196, g: 232, b: 140 });
  });

  it('refuses anything else', () => {
    for (const text of ['', '#', '#12', '#12345', '#1234567', 'red', 'rgb(1 2)', 'rgb(256 0 0)'])
      expect(parseColor(text), text).toBeUndefined();
    expect(parseColor('#fff; background: url(x)')).toBeUndefined();
  });

  it('writes what it reads', () => {
    for (const color of samples) expect(toHex(parseColor(color)!)).toBe(color);
    expect(toHex({ r: -4, g: 300, b: 127.6 })).toBe('#00ff80');
    expect(withAlpha(white, 0.0756)).toBe('rgb(255 255 255 / 0.076)');
    expect(withAlpha(black, 2)).toBe('rgb(0 0 0 / 1)');
  });
});

describe('color spaces', () => {
  it('returns from HSV and OKLCH to the same color', () => {
    for (const color of samples) {
      const rgb = parseColor(color)!;
      expect(toHex(fromHsv(toHsv(rgb))), `HSV of ${color}`).toBe(color);
      expect(toHex(fromOklch(toOklch(rgb))), `OKLCH of ${color}`).toBe(color);
    }
  });

  it('keeps the lightness and hue of a color no screen shows', () => {
    const shown = toOklch(fromOklch({ l: 0.7, c: 0.4, h: 130 }));
    expect(shown.l).toBeCloseTo(0.7, 2);
    expect(shown.h).toBeCloseTo(130, 0);
    expect(shown.c).toBeLessThan(0.3);
  });

  it('mixes as color-mix does', () => {
    expect(toHex(mix(black, white, 0.5))).toBe('#808080');
    expect(mix(black, white, 0)).toEqual(black);
    expect(mix(black, white, 1)).toEqual(white);
  });

  it('measures contrast as WCAG does', () => {
    expect(contrast(black, white)).toBeCloseTo(21, 5);
    expect(contrast(white, black)).toBeCloseTo(21, 5);
    expect(contrast(parseColor('#767676')!, white)).toBeCloseTo(4.54, 2);
    expect(luminance(white)).toBeCloseTo(1, 5);
    expect(difference(white, white)).toBe(0);
  });
});

describe('colors that stay readable', () => {
  it('leaves a color that reads alone', () => {
    const lime = parseColor('#c4e88c')!;
    expect(readable(lime, [parseColor('#111113')!], 4.5)).toBe(lime);
  });

  it('moves one that does not only as far as it must', () => {
    const lime = parseColor('#c4e88c')!;
    const onWhite = readable(lime, [white], 4.5);
    expect(contrast(onWhite, white)).toBeGreaterThanOrEqual(4.5);
    expect(contrast(onWhite, white)).toBeLessThan(4.7);
    // Still a green of nearly the same hue.
    expect(Math.abs(toOklch(onWhite).h - toOklch(lime).h)).toBeLessThan(6);
  });

  it('reads on every ground at once', () => {
    for (const color of samples)
      for (const grounds of [
        [black, parseColor('#1c1c1f')!],
        [white, parseColor('#eaeaec')!],
      ]) {
        const shown = readable(parseColor(color)!, grounds, 4.5);
        for (const ground of grounds)
          expect(contrast(shown, ground), `${color} on ${toHex(ground)}`).toBeGreaterThanOrEqual(
            4.5,
          );
      }
  });

  it('gives the end of the scale where the ratio cannot be reached', () => {
    expect(toHex(readable(parseColor('#888888')!, [parseColor('#777777')!], 21))).toBe('#000000');
  });

  it('writes on any fill', () => {
    for (let hue = 0; hue < 360; hue += 15)
      for (const s of [0, 0.4, 1])
        for (const v of [0.15, 0.4, 0.6, 0.8, 1]) {
          const fill = fromHsv({ h: hue, s, v });
          expect(contrast(inkOn(fill), fill), toHex(fill)).toBeGreaterThanOrEqual(3.5);
        }
  });
});
