// Runs only in the outer document's named WebKit script world. This world
// has no access from either the sandboxed viewer or the artifact inside it.
(() => {
  function viewer() {
    return document.getElementById('viewer');
  }
  addEventListener('message', (event) => {
    if (event.origin !== 'null' || typeof event.data !== 'string') return;
    const frame = viewer();
    if (frame && event.source === frame.contentWindow)
      window.webkit.messageHandlers.studio.postMessage(event.data);
  });
  window.deliver = (text) => viewer().contentWindow.postMessage(text, '*');
  window.positionViewer = (geometry) => {
    const [left, top, width, height, ratio, label] = JSON.parse(geometry);
    const frame = viewer();
    if (frame.title !== label) frame.title = label;
    const style = frame.style;
    style.width = width + 'px';
    style.height = height + 'px';
    style.transformOrigin = '0 0';
    style.transform = 'scale(' + ratio / devicePixelRatio + ') translate(' + left + 'px,' + top + 'px)';
  };
})();
