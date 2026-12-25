// What the page and the app tell each other (native/src/web/host.rs).
import type { KitLook, OwnLook } from '$lib/kit';
import type { PageScroll } from '$lib/page-scroll';
import type { ScreenCall } from '$lib/screens';
import type { ThemeMode } from '$lib/themes';
import type { CameraView, Lighting, ModelFormat, ModelViewImage } from '$lib/model-scene';

/**
 * The device's appearance as it is kept (`agent-studio.appearance`), whether it is dark, the color the
 * window has around the page, and what of the window's arrangement those settings have no word for.
 */
export type Look = {
  appearance: string | null;
  mode: ThemeMode;
  surface: string;
  own: OwnLook;
};
/** What that shows, as src/lib/frame-look.ts takes it. */
export type Shown = KitLook;

/** A visual, `height` as high as it was when it last showed, if it did. */
export type Visual = { kind: 'visual'; source: string; height: number | null };
export type Artifact = {
  kind: 'artifact';
  source: string;
  /** A visual opened large keeps its offline frame and the chat's look. */
  visual: boolean;
  scroll: PageScroll[];
};
export type Screen = {
  kind: 'screen';
  source: string;
  screen: { id: string; title: string };
  values: Record<string, unknown>;
  shell: 'powershell' | 'bash';
};
export type Model = {
  kind: 'model';
  name: string;
  format: ModelFormat;
  url: string;
  lighting: Lighting;
  /** Whether it stands in a chat, whose scrolling a wheel over it goes on with (wheel-focus.ts). */
  chat: boolean;
  /**
   * Where the reader left one that opens again: its camera, its animation, whether that plays and
   * how far it had run.
   */
  camera?: CameraView;
  clip?: number;
  playing?: boolean;
  time?: number;
};
/** Pictures of a model from around it, `side` pixels each way, told with `views` and never shown. */
export type Views = {
  kind: 'views';
  format: ModelFormat;
  url: string;
  count: number;
  side: number;
};
export type Media = { kind: 'video' | 'audio'; name: string; url: string; time: number };

export type FromApp =
  /** Shows a page in the place of the last one, `turn` counting them. */
  | {
      type: 'show';
      page: Visual | Artifact | Screen | Model | Views | Media;
      look: Look;
      turn: number;
    }
  | { type: 'look'; look: Look }
  /** Nothing shows until the next page. */
  | { type: 'rest' }
  | ToPage;
/** What the app asks of the page it shows. */
export type ToPage =
  | { type: 'answer'; id: string; ok: boolean; value?: unknown; error?: string }
  | { type: 'zoom'; factor: number }
  | { type: 'reset' }
  | { type: 'retry' }
  | { type: 'clip'; clip: number }
  | { type: 'playing'; playing: boolean }
  /** The pointer came near the controls of a sound, which may play in a moment. */
  | { type: 'near' }
  | { type: 'lighting'; lighting: Lighting }
  /** Takes the view of a model beside it, without telling of it. */
  | { type: 'camera'; camera: CameraView }
  /** A model goes out of sight, and may open again on another page: it tells where it is (`left`). */
  | { type: 'leaves' }
  /** Whether a wheel over a model zooms it, as it does while the reader works with its card. */
  | { type: 'engaged'; engaged: boolean }
  | { type: 'seek'; time: number }
  | { type: 'muted'; muted: boolean };

/** What the wheel would do where the pointer is (inside.js). */
export type Reach = { up: boolean; down: boolean; left: boolean; right: boolean; keeps: boolean };

export type ToApp =
  /** This page can show something. */
  | { type: 'ready' }
  /** What it shows was drawn. */
  | { type: 'shown' }
  /** How high a visual's content is, in pixels at its usual size. */
  | { type: 'height'; height: number }
  | { type: 'scrolled'; places: PageScroll[] }
  | ({ type: 'wheel' } & Reach)
  /** A turn of the wheel the content left. */
  | { type: 'wheelLeft'; x: number; y: number }
  /** A call of a screen's page, its id told apart from those of the page before it. */
  | { type: 'screen'; call: Omit<ScreenCall, 'id'> & { id: string } }
  | { type: 'model'; phase: 'loading' | 'ready' | 'failed'; message: string; clips: string[] }
  /** Where the reader moved a model's camera. */
  | { type: 'camera'; camera: CameraView }
  /** Where a model that goes out of sight is: its camera, and how far its animation ran. */
  | { type: 'left'; camera: CameraView; time: number }
  /** Escape was pressed, and nothing the page shows used it. */
  | { type: 'escape' }
  | { type: 'views'; views?: ModelViewImage[]; error?: string }
  | {
      type: 'media';
      time: number;
      length: number;
      playing: boolean;
      muted: boolean;
      width: number;
      height: number;
      error?: string;
    };

declare global {
  interface Window {
    chrome?: {
      webview?: {
        postMessage(message: unknown): void;
        addEventListener(type: 'message', hear: (event: { data: unknown }) => void): void;
      };
    };
  }
}
/** Tells the app of the page of `turn`: what the one before it still says is left unheard. */
export type Tell = (message: ToApp) => void;
export const teller =
  (turn: number): Tell =>
  (message) =>
    window.chrome?.webview?.postMessage({ ...message, turn });

/** What this page shows: its element, and what it does with the app's messages. */
export type Page = {
  element: HTMLElement;
  restyle?(shown: Shown): void;
  hear?(message: ToPage): void;
  close(): void;
};
