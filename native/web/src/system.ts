// What differs between the systems whose web views hold this page: WebView2 on Windows
// (native/src/web/webview2) and WebKit on a Mac (native/src/web/webkit).
import type { FromApp } from './app';

/**
 * Where an address of the app's own is on this system. WebKit has an app answer only for schemes of its own,
 * WebView2 for any address: `http://studio-file.localhost/a` is `studio-file://localhost/a` on a Mac.
 */
export const address = (url: string) =>
  isWebKit() ? url.replace(/^http:\/\/(studio-[a-z]+)\.localhost\//, '$1://localhost/') : url;

/** Whether WebKit shows this page, which has no picture of a video that knows only its length and size. */
export const isWebKit = () => !!window.webkit?.messageHandlers?.studio;

/** Tells the app something. */
export function tell(message: unknown) {
  window.chrome?.webview?.postMessage(message);
  // Every frame has this way to the app, which hears that of this page alone (hears.rs).
  window.webkit?.messageHandlers?.studio?.postMessage(JSON.stringify(message));
}

/** Has `hear` told what the app says. */
export function listen(hear: (message: FromApp) => void) {
  window.chrome?.webview?.addEventListener('message', ({ data }) => hear(data as FromApp));
  window.studioHears = hear;
}

declare global {
  interface Window {
    chrome?: {
      webview?: {
        postMessage(message: unknown): void;
        addEventListener(type: 'message', hear: (event: { data: unknown }) => void): void;
      };
    };
    webkit?: { messageHandlers?: { studio?: { postMessage(message: string): void } } };
    /** What the app calls in WebKit to tell this page something. */
    studioHears?: (message: FromApp) => void;
  }
}
