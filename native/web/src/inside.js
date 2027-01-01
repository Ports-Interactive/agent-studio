// Runs inside a visual's, an artifact's or a screen's own frame, before its page (the web view puts it
// there), and tells the page around it two things: when the frame has drawn what it shows, and what
// the wheel would do where the pointer is, so that a turn goes on to the chat once the frame cannot
// scroll further, as it does between a page and its frame in a browser.
(() => {
  // The second is its address on a Mac (system.ts).
  const own =
    location.host === 'studio-artifact.localhost' || location.protocol === 'studio-artifact:';
  if (!own) return;
  // What may keep a turn for itself, as a map that zooms does.
  const hears = new WeakSet();
  const { addEventListener: add, removeEventListener: drop } = EventTarget.prototype;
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
  // What the browser closes with Escape by itself, by names an older one does not know.
  const knows = (name) => CSS.supports(`selector(${name})`);
  const modal = knows(':modal') ? ':modal' : 'dialog[open]';
  const popovers = knows(':popover-open') ? [':popover-open'] : [];
  const closes = [modal, ...popovers.map((name) => `${name}:not([popover="manual" i])`)].join();
  // How an element stands that none of its attributes says, and which those are.
  const states = [':checked', modal, ...popovers].join();
  const stands = 'input, textarea, option, dialog, [popover]';
  /** What `root` holds, and every shadow in it that a script can reach. */
  const within = (root) => [
    root,
    ...[...root.querySelectorAll('*')].flatMap((node) =>
      node.shadowRoot ? within(node.shadowRoot) : [],
    ),
  ];
  /** Whether the page is as it was before the Escape that its listeners hear now. */
  let stays;
  /**
   * Whether an Escape is the page's is seen by what comes of it, since most that close something with it say so to
   * nobody: the page is as it was once each of its listeners has heard it, or it is not.
   */
  function hearsFirst(event) {
    stays = undefined;
    if (event.key !== 'Escape' || event.isComposing) return;
    const has = within(document).some((root) => root.querySelector(closes));
    if (document.fullscreenElement || has) return;
    // By what is there and not by which elements those are: a page may draw all of itself anew with every key.
    const looks = () =>
      within(document).flatMap((root) => [
        root.documentElement?.outerHTML ?? root.innerHTML,
        [...root.querySelectorAll('*')].indexOf(root.activeElement),
        ...[...root.querySelectorAll(stands)].map(
          (node) => `${node.matches(states)} ${node.value}`,
        ),
      ]);
    const before = looks();
    stays = () => {
      const now = looks();
      return now.length === before.length && now.every((part, at) => part === before[at]);
    };
    // Behind all that listen by now.
    drop.call(window, 'keydown', hearsLast);
    add.call(window, 'keydown', hearsLast);
    // One that ends on its way is let go of all the same, with what the page was.
    setTimeout(() => (stays = undefined));
  }
  function hearsLast(event) {
    if (!stays || event.defaultPrevented || !stays()) return;
    const [field] = event.composedPath();
    const text = field.value;
    // The browser empties a search field with it, after everybody else.
    setTimeout(() => {
      if (field.value === text) say({ type: 'studio-escape' });
    });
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
    add.call(window, 'keydown', hearsFirst, true);
    // One that the page around this one heard, while the keyboard was still on its way here (host.ts).
    add.call(window, 'message', (event) => {
      if (event.source !== parent || event.data?.type !== 'studio-takes-escape') return;
      event.stopImmediatePropagation();
      let at = document.activeElement ?? document.documentElement;
      while (at.shadowRoot?.activeElement) at = at.shadowRoot.activeElement;
      const how = { key: 'Escape', code: 'Escape', keyCode: 27 };
      at.dispatchEvent(
        new KeyboardEvent('keydown', { ...how, bubbles: true, cancelable: true, composed: true }),
      );
    });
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
