# Workspace administration

Settings follows the verified workspace at the paired relay. The scope, role, rows, dialog, focus and visibility timer are owned by a single workspace instance. Names, error text and issued keys are excluded from the QA probe. A dedicated read-only editor is created for each issued key and discarded with its undo history. Warning and access checks remain available on a temporary outage. A 401, 403, a changed session, role transfer or a server without this feature withdraws administration.

## Hooks

- Add `pub(crate) mod administration;` to the application and `mod administration;` to the workspace. Add the unit variant `Panel::Administration` and a default `Workspace.administration: administration::AdministrationUi`.
- Call `self.observe_administration(w,cx)` in `render_workspace`. Add `.children(self.administration_card(width,cx))` after New chats in Settings. The renderer starts one 15-second check when Settings opens and skips hidden windows.
- In `workspace_panel`, match `Panel::Administration => self.administration_panel(cx)`. On dismissal of this panel, call `self.dismiss_administration(w,cx)` and return. Confirmation cancel returns to Manage. The generic Enter handler should ignore this panel.
- Call `ws.reset_administration()` when receiving a new Ready, SigningOut or Disconnected event. For opt-in QA only, set `report["administration"] = self.administration_probe(cx)`.
- Wire the private fixture driver via the instructions below. No credential service, installed workspace or external network is needed.

## Isolated verification

The `studio-relay` administration test uses the real 1.x relay with temporary synthetic keys. Bridge tests cover retired requests, a member unable to read administrative controls or write, a server missing the endpoint and temporary failures. The GPUI application tests under `administration::tests` cover access loss, old tickets, self-protection, stale edits and role transitions.

The product journey in `qa/journey.mjs` needs a new `pwaFixture()` and a fresh GPUI workspace with the synthetic CLI. **Do not capture a key screen.** Skip automatic failure screenshots in this scenario on both native and web. Never run it on a real workspace.

1. After `pairDesktop(relay)` run `administration({relay,press,shot,input,state:()=>frame.state,raw:text=>desktop.type(handle,text,18),until:async(...args)=>{await until(...args);return frame.state}})` for native. Use `--administration --native-only` for this pass.
2. Run the viewer after pairing to the same isolated host. After the welcome frame in each disposable context call `administration({relay,press:button,until,state,shot:screen,raw:text=>page.keyboard.insertText(text),page,engine:name})`. Assert a clean error list and finish the context. The fixture intercepts clipboard writes in the isolated page. It never writes to the Windows clipboard.
3. The journey uses Settings to create, manage, disable, rotate and transfer. It checks failed duplicate submissions, protected admin operations, temporary admin storage failure and a missing endpoint, then verifies new privileges in a second synthetic workspace and returns administration to the fixture owner.

The desktop fixture models loopback authentication in memory. It cannot attest to the installed operating system’s protected credential service. Browser emulation leaves physical iPhone acceptance open.
