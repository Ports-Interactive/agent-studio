// Runs inside a visual's, an artifact's or a screen's own frame, before its page (WebView2 puts it
// there), and tells the page around it two things: when the frame has drawn what it shows, and what
// the wheel would do where the pointer is, so that a turn goes on to the chat once the frame cannot
// scroll further, as it does between a page and its frame in a browser.
(() => {
  if (location.host !== 'studio-artifact.localhost') return;
  // What may keep a turn for itself, as a map that zooms does.
  const hears = new WeakSet();
  const add = EventTarget.prototype.addEventListener;
  const say = (message) => parent.postMessage(message, '*');
  // The frame's page writes what it shows into its own document, which draws nothing before.
  let written = false;
  let drawn = false;
  function draw() {
    if (!written || drawn) return;
    drawn = true;
    say({ type: 'studio-drawn' });
  }
  new PerformanceObserver(draw).observe({ type: 'paint' });
  EventTarget.prototype.addEventListener = function (type, listener, options) {
    if ((type === 'wheel' || type === 'mousewheel') && listener) {
      const passive = typeof options === 'object' && options ? options.passive : undefined;
      const target = this ?? window;
      // On the whole page a listener is passive unless it says otherwise.
      const whole = target === window || target === document || target === document.body;
      if (passive === false || (passive === undefined && !whole)) hears.add(target);
    }
    return add.call(this, type, listener, options);
  };
  function reach(target) {
    const all = { up: false, down: false, left: false, right: false, keeps: hears.has(window) };
    for (let node = target; node; node = node.parentNode ?? node.host) {
      if (hears.has(node) || node.onwheel) all.keeps = true;
      if (!(node instanceof Element)) continue;
      const root = node === document.scrollingElement;
      const style = getComputedStyle(node);
      const scrolls = (overflow) =>
        overflow === 'auto' || overflow === 'scroll' || (root && overflow === 'visible');
      const holds = (contains) => contains === 'contain' || contains === 'none';
      if (scrolls(style.overflowY) && node.scrollHeight > node.clientHeight) {
        const kept = !root && holds(style.overscrollBehaviorY);
        all.up ||= kept || node.scrollTop > 0;
        all.down ||= kept || Math.ceil(node.scrollTop) < node.scrollHeight - node.clientHeight;
      }
      if (scrolls(style.overflowX) && node.scrollWidth > node.clientWidth) {
        const kept = !root && holds(style.overscrollBehaviorX);
        const [from, to] = [Math.min(0, node.scrollLeft), Math.abs(node.scrollLeft)];
        const room = node.scrollWidth - node.clientWidth;
        // Written from right to left, a page scrolls below zero.
        all.left ||= kept || (from < 0 ? to < room : to > 0);
        all.right ||= kept || (from < 0 ? to > 0 : Math.ceil(to) < room);
      }
    }
    return all;
  }
  let under = null;
  let said = '';
  let asked = false;
  function look() {
    asked = false;
    const now = reach(under?.isConnected ? under : document.scrollingElement);
    const text = JSON.stringify(now);
    if (text === said) return;
    said = text;
    say({ type: 'studio-wheel', ...now });
  }
  function soon() {
    if (asked) return;
    asked = true;
    requestAnimationFrame(look);
  }
  function listen() {
    const quietly = { capture: true, passive: true };
    const over = (event) => {
      if (event.target !== under) {
        under = event.target;
        soon();
      }
    };
    add.call(window, 'pointermove', over, quietly);
    add.call(window, 'pointerover', over, quietly);
    add.call(window, 'scroll', soon, quietly);
    add.call(window, 'resize', soon, quietly);
    // After every listener of the page: what none of them kept, and nothing here scrolls with,
    // goes back.
    add.call(
      window,
      'wheel',
      (event) => {
        if (event.defaultPrevented || event.ctrlKey) return;
        const { up, down, left, right } = reach(event.target);
        const [x, y] = [event.deltaX, event.deltaY];
        const kept = (y < 0 && up) || (y > 0 && down) || (x < 0 && left) || (x > 0 && right);
        if (!kept) say({ type: 'studio-wheel-left', x, y });
      },
      { passive: true },
    );
    soon();
  }
  // Writing the document takes what listens to it.
  const open = Document.prototype.open;
  Document.prototype.open = function (...rest) {
    const opened = open.apply(this, rest);
    if (this === document) {
      written = true;
      said = '';
      listen();
      // What has nothing to draw is as it will be, too.
      const loaded = () => requestAnimationFrame(() => requestAnimationFrame(draw));
      add.call(window, 'load', loaded, { once: true });
    }
    return opened;
  };
  listen();
})();
