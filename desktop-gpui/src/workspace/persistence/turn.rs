//! The reply may outlive a stalled save. Both outcomes compete for a
//! single continuation. A late save must never send a second provider turn.
use super::*;
use std::{cell::RefCell, rc::Rc};

const WAIT: Duration = Duration::from_secs(10);

struct First<T>(RefCell<Option<T>>);
impl<T> First<T> {
    fn new(value: T) -> Self {
        Self(RefCell::new(Some(value)))
    }
    fn take(&self) -> Option<T> {
        self.0.borrow_mut().take()
    }
}

impl Studio {
    pub(in crate::workspace) fn before_turn(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        done: Callback,
    ) {
        let pending = Rc::new(First::new(done));
        let timer = Rc::downgrade(&pending);
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                if let Some(done) = pending.take() {
                    done(s, result, w, cx);
                }
            }),
        );
        if timer.strong_count() == 0 {
            return;
        }
        let instance = self.ws().instance.clone();
        cx.spawn_in(w, async move |weak, app| {
            app.background_executor().timer(WAIT).await;
            if let Some(slot) = timer.upgrade()
                && let Some(done) = slot.take()
            {
                let _ = weak.update_in(app, |s, w, cx| {
                    let ws = s.ws();
                    if !ws.ready || ws.instance != instance {
                        return;
                    }
                    let result = match &ws.sync.fault {
                        Some(message) => Err(message.clone()),
                        #[cfg(not(target_family = "wasm"))]
                        None if ws.recovery.disconnected() => Err(recovery::CLOSED.into()),
                        None => Ok(Value::Null),
                    };
                    done(s, result, w, cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::First;
    #[test]
    fn the_timer_and_the_save_have_one_dispatch_slot() {
        let turn = First::new("send");
        assert_eq!(turn.take(), Some("send"));
        assert_eq!(turn.take(), None);
    }
}
