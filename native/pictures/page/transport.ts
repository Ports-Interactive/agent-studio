// The app's transport as the pictured components need it: frames and files come from the picture
// checks' own server (shoot-page.mjs), and a screen from the samples.
import type { ScreenDetail } from '../../../src/lib/screens';
export * from '../../../src/lib/transport';

let native = false;
/** Shows what only the desktop's window has. */
export const pretendDesktop = () => {
  native = true;
};
export const desktop = () => native;
export const watchWindowMaximized = async (tell: (maximized: boolean) => void) => {
  tell(false);
  return () => {};
};

export const artifactPreviewUrl = async (kind: 'frame' | 'page' = 'frame') =>
  kind === 'page' ? '/artifact-page' : '/artifact-preview';

export const sample = async (name: string) => (await fetch(`/samples/${name}`)).text();

export async function readScreen(environmentId: string, id: string): Promise<ScreenDetail> {
  return {
    ...{ id, environmentId, title: 'Build status', description: '', project: '', folder: '' },
    ...{ revision: 1, html: await sample('screen.html'), actions: [], tools: [] },
  } as unknown as ScreenDetail;
}
export const loadScreenData = async () => ({});
export const saveScreenData = async () => {};
export const screenJobs = async () => [];
export const readToolOutputModel = async () => ({
  format: 'glb' as const,
  bytes: await (await fetch('/samples/figure.glb')).arrayBuffer(),
});
