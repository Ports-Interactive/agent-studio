# Shared composer, toolbar and project browser

The native application and the paired Viewer render the same GPUI controls. Their owner is the verified workspace. The offline gallery does not route requests to this code.

## Responsibilities

| Surface                    | Source of truth                                                                      | GPUI behavior                                                                                                                                                                                                                                                                                          |
| -------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Toolbar and welcome        | `+page.svelte`, `ToolbarActions.svelte`, `ChoicePicker.svelte`, `QuotaBars.svelte`   | `header/{mod,menus,actions,agents}.rs`, `workspace/usage/view.rs`. Fold actions into a three-column popover on narrow chat panels. Keep fixed projects on sent chats and offer additional accounts only for the same installed provider and environment.                                               |
| Locations and folder icons | `locations.ts`, `folders.ts`, `FolderBrowser.svelte`, `folder-icons.ts`              | `header/{location,paths,selection,browser,browser_view,preferences,icons}.rs`. Distinguish display computer from host environment, including legacy Windows chats working on WSL folders. Normalize fresh choices inside their distributions. Reuse the host's listing and catalog-selection commands. |
| Commands and mentions      | `commands.ts`, `mentions.ts`, `ComposerCommands.svelte`                              | `commands.rs`, `mentions.rs`, `completion.rs`, `hooks.rs`. Choose among in-app commands, installed Claude commands or Codex skills. Resolve only authorized, scoped file and app references.                                                                                                           |
| Mode and model             | `PlanModePicker.svelte`, `ReasoningLevel.svelte`, `ChoiceSlider.svelte`, `models.ts` | `options.rs`, `levels.rs`, `toolbar.rs`. Preserve selected options, lock unsupported controls, and require a deliberate step from the highest reasoning level into Persistent. Workspace owns provider discovery and settings.                                                                         |
| Input templates            | `InputTemplates.svelte`, `TemplateField.svelte`, `input-templates.ts`                | `template.rs`, `library.rs`, `library/view.rs`. Save definitions to workspace metadata. Keep entered values in the open dialog. Insert into drafts without sending.                                                                                                                                    |
| Delivery                   | `drafts.ts`, `draft-exchange.ts`, `queue.ts`, `steering.ts`, `codex-goals.ts`        | `delivery.rs`, `goals.rs`, `scratch.rs` with the workspace's media, persistence, conversations and revisions controllers. Keep unsent image bytes out of the draft store. Revalidate steering and mention identity before dispatch.                                                                    |

## Data and ownership

Chat IDs, scratch IDs, connection IDs and environment IDs are distinct. An in-flight completion, listing or icon response must still belong to its original session. A superseded folder request cannot enable **Use this folder**. Listings are decoded and filtered asynchronously and rendered with a virtual GPUI list. The browser opens only locations reported by the selected host. The Viewer never tries to open Windows, Linux or WSL paths locally. Local history uses the device preferences store, including the Viewer's verified workspace binding. Hidden folder visibility is a small per-device preference.

Folder marks come from a generated static allowlist of the same 338 Lucide icons used in 1.x. The generator checks both the catalog and Svelte rendering map. It reuses the app's shared SVG assets for icons already present. See `desktop-gpui/assets/LUCIDE-LICENSE.txt`. A host response may name an icon. It cannot supply SVG markup. If generation fails the project keeps its normal folder mark.

## First message and recent projects

A native launch starts on the local computer when no usable recent project is known. A freshly paired Viewer initially knows only its computer. With no saved project it waits for a folder or Standalone and an agent, keeping typed text and images available. An explicit new conversation can use Standalone and the preferred account. A chosen account stays on its environment even when a more recent project belongs to another host.

`header/start.rs` resolves these choices with the same fleet validation used by the folder picker. The device-local project read is tied to the verified workspace and can complete across a chat switch. It may update the editor only for the untouched initial scratch. Changing the draft, selection or dialog prevents a late read from changing the destination.

The `--first-send` check uses a new desktop profile and one new browser context per engine. It verifies draft membership through the first and last keystrokes, a title matching search as it is typed, Enter and touch submission guards, restoration across reload, account selection and the exact first persisted reply and location. The regular conversation row has no draft glyph in `+page.svelte`. Its first and last keystrokes retain that same row. The pencil and discard action belong to a scratch. The `--images --composition` scenario adds and removes text from an image-only scratch, switches drafts and sends the original attachment. These checks use a synthetic CLI and workspace.

The sidebar uses `header/places.rs` for computer and project actions. Its view ID, underlying computer and execution environment can be distinct. The project picker and newly created scratches resolve Windows shares into the associated distribution only when the share and folder are on the same computer. Existing chats retain their original execution binding. See the [sidebar checks](../workspace/sidebar/README.md) for the session and computer cases.

When reopening an older scratch, retain an explicit connection ID
even if the account is now offline or disconnected. An unpinned WSL
share can use the discovered distribution only when its source environment
belongs to this computer. The path conversion alone cannot
validate a source. Validate membership at the navigation boundary and
keep the standalone path conversion compatible with the 1.x oracle.
The first-send, grouped navigation and disconnected account journeys
use distinct synthetic profiles.

## Verification

Use the GPUI build instructions from the repository root first. The journeys use isolated synthetic homes, CLI protocol fixtures and a loopback relay. Their screenshots are saved below `artifacts/gpui/product-*`. Do not run them against an installed profile or combine them with a pre-existing fixture.

```powershell
node desktop-gpui/src/composition/icons.mjs
node desktop-gpui/src/composition/header/icons.mjs
node desktop-gpui/qa/workspace-native.mjs --first-send
node desktop-gpui/qa/workspace-native.mjs --composition --native-only
node desktop-gpui/qa/workspace-native.mjs --composition --web-only
node desktop-gpui/qa/workspace-native.mjs --images --composition
node desktop-gpui/qa/workspace-native.mjs --folders --native-only
node desktop-gpui/qa/workspace-native.mjs --folders --web-only
```

The Windows-only image journey additionally opens a hidden common dialog, exercises attachment preview, and checks cancel and confirm on a draft with unsent attachments. The paired journeys select fresh test accounts from the host, use test helpers from `host/tests/support`, and run the installed Chromium and WebKit engines with emulated phone dimensions. The `--folders` flag creates a small `Projects` tree in the marked fixture profile, enables its restricted metadata fixture, and exercises opening a directory, toggling hidden folders, handling an invalid path, recovering through the path editor, choosing and recalling a project, and sending one synthetic request. Its assertions include the committed project location, account switches within the selected agent, a catalog-validated icon and the narrow toolbar's actions.

### Development checks

| Evidence                       | Result                                                                                                                                                                                                                                                                                                                   |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Reference sources and tests    | The fixture oracle under `reference.mjs` and `header/reference.rs` checks the 1.x TypeScript implementations directly. It covers command recognition, malformed substitutions, changed scopes, path filtering, WSL and Windows choices, roots and breadcrumb derivation.                                                 |
| Native and WASM release Clippy | Passed in the isolated header candidate. All 19 filtered composition tests and both catalog checks passed, including all 338 supported folder marks.                                                                                                                                                                     |
| Windows hidden desktop         | The release build passed `--composition --native-only`, `--images --composition` and `--folders --native-only` with separate profiles. Initial captures were `product-Jy8xn5`, `product-JmYnyJ` and `product-FJEOXl`.                                                                                                    |
| Paired Chromium and WebKit     | Both passed `--composition --web-only` and `--folders --web-only` with synthetic connected agents (`product-M8Z3ab`, `product-p4sQba`).                                                                                                                                                                                  |
| Visual inspection              | Compared original Svelte desktop and phone layouts to captures of GPUI. The path editor, Places and Git marks were visible with fixed outside bounds. The GPUI phone spends about one extra line of height above the file list. Native profiles and machine labels intentionally differ from 1.x demonstration fixtures. |

The initial captures are ignored local artifacts of the module verification worktree. Recreate them against the integrated application with the commands above. They do not prove real CLI account discovery, provider authentication, remote WSL distribution availability, iOS input behavior or real-device performance. The fixture never runs a model, signs in to a provider or asks the user's desktop to open a real folder.

### Regression notes

- A Windows and WSL alias can resolve to the same location key. Preserve the original insertion slot with the latest normalized value, matching JavaScript Map semantics. Verify the distribution choice and legacy execution location together.
- Clearing the filter via Escape changes the GPUI input programmatically. Refresh the visible directory listing explicitly. The input's change signal is not guaranteed to fire on a programmatic reset.
- Put an opacity transition on the measured panel. Adding a new containing box can remove the height available to the file list.
- Verify focus by observing the operation after a key press. A rendered option alone is insufficient to prove the key reached the correct form.
