# Cost report and Time report

Mount one `Reports::new(w, cx)` entity alongside the signed-in workspace’s
`studio_usage::ReportWorker`. Drop both on sign-out or workspace replacement.
The report pages have no filesystem, credential or relay access.

- Render `Page::Cost` in the page frame under the Cost report title.
  Call `show_cost(w, cx)` from the usage menu.
- Render `Page::Time` across the fully visible window with an absolute inset.
  Open with `show_time(chat, Some(reply_id), w, cx)` from a measured reply or
  `show_time(chat, None, w, cx)` for the entire chat. Supply a hydrated
  `Arc<studio_domain::Chat>`. Call `update_chat` when that chat changes.
- Forward `Event::Cost` to `ReportAction::Cost` with the current account colors.
  Forward `Event::Time` to `ReportAction::Time` unchanged. Pass query responses
  including errors to `accept(event, cx)`. On a send failure, pass a
  `ReportEvent::Error` with the query ID. IDs set bit 63 to distinguish queries
  from ordinary sync revisions. Call `refresh(cx)` after the worker has new data.
- Call `close(w, cx)` when navigating away. Honor `Event::Closed` on Escape or
  modal dismissal. Stop workspace shortcuts behind a dialog. Filters survive a
  round trip to chat. No report content persists on the device.

## Regression checks

`fixture.mjs` generates nine disposable chats matching the 1.x Cost and Time
report browser specs. Use its default `now` as the worker clock for deterministic
screenshots, or pass a local clock to `reportFixture(Date.now())`. Keep this
data in an isolated test profile. The last chat and reply are `chatId` and
`replyId`. The first eight chats are archived on purpose.

For the optional QA driver provide a geometry callback with
`Reports::inspect` and include `reports: view.read(cx).report()` in the
opt-in frame. `journey.mjs` exports `exerciseReports`, accepting these inputs.

- `openCost()`, `closeCost()`, `openTime()` navigate through the host controls.
- `until(predicate, message)` waits for a frame with the requested state.
- `press(id)`, `point(id,x,y)` and `scroll(id,end)` drive real controls.
  Coordinates are fractions of the probed bounds. End is `top` or `bottom`.
- `shot(name)` captures the current stage after animations settle.
- `mobile` selects the narrow layout. `keyboard(key)` adds chart key checks.
  `clipboard.read()` and `clipboard.deny()` should be supplied only with an
  isolated browser clipboard. The journey then verifies success and denial.

An integration test can reuse the same callbacks on either platform. Here
`tap` and `wheel` resolve bounds against the active frame of the test driver.

```javascript
import { reportFixture } from './fixture.mjs';
import { exerciseReports } from './journey.mjs';

const sample = reportFixture();
await driver.startInDisposableProfile(sample.workspace, sample.now);
await exerciseReports({
  openCost: () => driver.openCost(),
  closeCost: () => driver.backToChat(),
  openTime: () => driver.openTime(sample.chatId, sample.replyId),
  until: (test, reason) => driver.until(test, reason),
  press: (id) => driver.tap(id, 0.5, 0.5),
  point: (id, x, y) => driver.tap(id, x, y),
  scroll: (id, end) => driver.wheel(id, end === 'top' ? -2600 : 2600),
  shot: (stage) => driver.screenshot(stage),
  mobile: true,
});
```

The separate report integration lab mounts the views and worker in the actual
GPUI workspace under a test-only launcher. The native driver uses an isolated
Windows desktop. Browser drivers use a loopback 1.x relay with temporary data,
phone viewports and synthetic input. These checks do not prove physical iPhone
behavior, system clipboard permissions or the surrounding navigation in another
build. Report calculations and TypeScript comparisons live in `../../usage`.
