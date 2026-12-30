// What a browser of today has and the WebKit of an older Mac does not, before Safari 15.4 (macOS 11 and the first of
// 12): the page, the modules of 1.x it is made of and what runs in its frames go by it. Loaded before any of those,
// and in a frame before its page (native/src/web/webkit/mod.rs).
(() => {
  const add = (of, name, value) => {
    if (!(name in of))
      Object.defineProperty(of, name, { value, writable: true, configurable: true });
  };
  function at(index) {
    const from = Math.trunc(index) || 0;
    return this[from < 0 ? this.length + from : from];
  }
  for (const kind of [Array, String, Object.getPrototypeOf(Uint8Array)])
    add(kind.prototype, 'at', at);
  add(Array.prototype, 'findLastIndex', function (is, own) {
    for (let index = this.length - 1; index >= 0; index--)
      if (is.call(own, this[index], index, this)) return index;
    return -1;
  });
  add(Array.prototype, 'findLast', function (is, own) {
    return this[this.findLastIndex(is, own)];
  });
  add(Object, 'hasOwn', (of, name) => Object.prototype.hasOwnProperty.call(of, name));
  // One that lets go of what its page took out of itself, once it is asked for that: what the kit draws in a page
  // (src/lib/kit/kit.js) would pile up otherwise. What a page puts back later is not known here any more, and keeps the
  // look it had.
  add(
    globalThis,
    'WeakRef',
    class {
      constructor(of) {
        this.of = of;
      }
      deref() {
        if (this.of?.isConnected === false) this.of = undefined;
        return this.of;
      }
    },
  );
  // Of random numbers alone (RFC 9562, version 4).
  add(crypto, 'randomUUID', () => {
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
    return hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, '$1-$2-$3-$4-$5');
  });
})();
