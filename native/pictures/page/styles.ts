// The styles a component gives what it holds, for scenes that show only what it holds.

/** A component's `<style>` as the page has it, the selectors it marks `:global()` and its own alike. */
export function stylesOf(source: string): string {
  const style = /<style>([\s\S]*)<\/style>/.exec(source)?.[1] ?? '';
  let out = '';
  for (let at = 0; at < style.length;) {
    const mark = style.indexOf(':global(', at);
    if (mark < 0) return out + style.slice(at);
    out += style.slice(at, mark);
    // To the bracket that closes it.
    let end = mark + ':global('.length;
    for (let open = 1; open; end++) open += { '(': 1, ')': -1 }[style[end]] ?? 0;
    out += style.slice(mark + ':global('.length, end - 1);
    at = end;
  }
  return out;
}
