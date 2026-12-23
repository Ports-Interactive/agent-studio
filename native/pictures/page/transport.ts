// The app's transport as the pictured components need it: frames and files come from the picture
// checks' own server (shoot-page.mjs), and a screen from the samples.
import { pcRecords, pcTurnRecords } from '../../../src/lib/pc-reservations';
import type { ScreenDetail } from '../../../src/lib/screens';
import type { DocumentText, TablePage, ToolOutput } from '../../../src/lib/tool-output';
import work from '../samples/work.json';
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
  if (id === 'opens') return new Promise(() => {});
  if (id === 'fails') throw new Error('This screen is no longer on this computer.');
  return {
    ...{ id, environmentId, title: 'Build status', description: '', project: '', folder: '' },
    ...{ revision: 1, html: await sample('screen.html'), actions: [], tools: [] },
  } as unknown as ScreenDetail;
}
/** What the calls of the work's replies returned (samples/work.json). */
export async function readToolOutput(_run: string, tool: string): Promise<ToolOutput> {
  const output = (work.outputs as Record<string, unknown>)[tool] as { error?: string };
  if (output?.error) throw new Error(output.error);
  return output as unknown as ToolOutput;
}
export const loadScreenData = async () => ({});
export const saveScreenData = async () => {};
export const screenJobs = async () => [];
export const readToolOutputModel = async (...[, , , , connection]: (string | number)[]) => {
  if (connection === 'far') throw new Error('It is too large for the way.');
  return {
    format: 'glb' as const,
    bytes: await (await fetch('/samples/figure.glb')).arrayBuffer(),
  };
};

/** An artifact is saved, and nothing opens on claude.ai. */
export const downloadArtifact = async () => 'C:/Downloads/Release notes.html';
export const showClaudePage = async () => {};

/** What the MCP servers of a scene ask for, by request. */
const forms: Record<string, unknown> = {};
export const standForms = (asked: Record<string, unknown>) => void Object.assign(forms, asked);
/** Answers reach nobody. */
const offline = () => Promise.reject(new Error('Computer offline. Try again.'));
export const answerQuestion = offline;
export const manageElicitation = async (_run: string, input: { requestId: string; action?: string }) =>
  input.action ? offline() : forms[input.requestId];
// What a reply shows (shown.mjs), as this computer keeps it, and what it no longer does.
type Kept = { toolId: string; index: number };
const GONE = 'This result is no longer kept on this computer.';
const isGone = ({ toolId }: Kept) => toolId.startsWith('broken');
const never = new Promise<never>(() => {});
/** Has what is read from now on never come. */
let waits = false;
export const readNothing = () => {
  waits = true;
};
async function mustBeThere(file: Kept) {
  if (waits) await never;
  if (isGone(file)) throw new Error(GONE);
}
export const keptImageFile = (file: Kept) =>
  waits || isGone(file) ? undefined : `/samples/${file.toolId}-${file.index}.png`;
export async function readToolOutputImage(_: string, toolId: string, index: number) {
  await mustBeThere({ toolId, index });
  throw new Error(GONE);
}
// One computer more, whose models come as its pictures of them.
export const modelFromAnotherComputer = (connectionId?: string) => connectionId === 'far';
export async function readToolOutputModelViews() {
  const read = async (at: number) => {
    const bytes = await (await fetch(`/samples/four-${at % 4}.png`)).arrayBuffer();
    let text = '';
    for (const byte of new Uint8Array(bytes)) text += String.fromCharCode(byte);
    return { mediaType: 'image/png', data: btoa(text), bytes: bytes.byteLength };
  };
  return { views: await Promise.all(Array.from({ length: 8 }, (_, at) => read(at))) };
}
// The images of a message, by names of samples.
export const chatImageUrl = (hash: string) =>
  hash === 'missing' ? undefined : `/samples/${hash}.png`;
export const readChatImage = async () => {
  throw new Error('It is not here.');
};
export const toolOutputMedia = async ({ index }: Kept) => ({
  url: index ? '/samples/tone.wav' : '/samples/clip.webm',
  release() {},
});
export async function readToolOutputTable(
  file: Kept,
  sheet: number,
  start: number,
  count: number,
): Promise<TablePage> {
  await mustBeThere(file);
  const table = JSON.parse(await sample('table.json'));
  return {
    ...{ sheets: table.sheets, sheet, start, lengths: table.lengths[sheet] },
    rows: table.rows[sheet].slice(start, start + count),
  } as TablePage;
}
export async function readToolOutputDocument(file: Kept): Promise<DocumentText> {
  await mustBeThere(file);
  const text = await sample('notes.md');
  return { text, bytes: text.length, complete: true };
}

let kept: unknown[] = [];
/** Has this computer keep these lines of its reservations. */
export const pretendPcHistory = (lines: unknown[]) => {
  kept = lines;
};
export const readPcHistory = async () => ({
  reservations: pcRecords(kept),
  turns: pcTurnRecords(kept),
});
/** What the calls of a scene answer, by the names of the interface API (fixtures.ts). */
let answers: Record<string, unknown> = {};
let fails: string | undefined;
export const stand = (given: Record<string, unknown>, failing?: string) => {
  answers = given;
  fails = failing;
};
/** One a scene does not name goes on for good, as one it says waits does. Others fail, saying why. */
async function answered(name: string): Promise<any> {
  const answer = answers[name] as { $waits?: true; $fails?: string } | undefined;
  if (answer === undefined || answer?.$waits) return new Promise(() => {});
  if (answer?.$fails) throw answer.$fails;
  return structuredClone(answer);
}
/** The icon every site of a scene serves for itself, if it names one. */
export const siteIcon = async () => (answers.site_icon as string | undefined) ?? null;
export const contextCache = {
  peek: () => fails && structuredClone(answers.read_context),
  refresh: () => (fails ? Promise.reject(fails) : answered('read_context')),
  clear() {},
};
export const managePlugins = () => answered('manage_plugins');
export const manageMcp = () => answered('manage_mcp');
export const readNativeInstructions = () => answered('read_native_instructions');
export const undoFiles = () => answered('undo_files');
export const listImportSources = () => answered('list_import_sources');
export async function listImportableChats(source: string) {
  const listed = (await answered('list_importable_chats'))[source];
  if (typeof listed === 'string') throw new Error(listed);
  return listed;
}
export const importChat = () => answered('import_chat');
// The private workspaces of a relay that is always there.
export const workspaceStorageScope = () => 'relay';
export const relayConnectionGeneration = () => 1;
export const watchRelayConnection = () => () => {};
export const readWorkspaceAdministration = () => answered('access');
export async function createManagedWorkspace() {
  const made = await answered('made');
  const { workspaces } = answers.access as { workspaces: unknown[] };
  workspaces.push(made.workspace);
  return made;
}
/** What the scenes of branches and worktrees have a computer answer, by the name of what asks. */
export const played: Record<string, (...given: unknown[]) => Promise<any>> = {};
export const switchBranch = (...given: unknown[]) => played.switchBranch(...given);
export const inspectWorktree = (...given: unknown[]) => played.inspectWorktree(...given);
export const removeWorktree = (...given: unknown[]) => played.removeWorktree(...given);
