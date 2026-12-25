//! What / @ and $ offer over the message box, in their groups, the one the keys are at marked.
use super::view::Composer;
use crate::kit::{El, el, icon, scrolled_by};
use gpui_kit::{Context, InteractiveElement as _, MouseButton, SharedString, Window, px};

/// Something that completes what is written.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub id: SharedString,
    pub group: SharedString,
    pub icon: &'static str,
    pub name: SharedString,
    pub note: Option<SharedString>,
    /// Said in full as the pointer rests on it.
    pub title: Option<SharedString>,
}

impl Composer {
    pub(super) fn offers(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<El> {
        let assist = self.assist.read(cx);
        let listed = assist.listed()?;
        let at = assist.offered.highlighted(cx);
        let options = listed.options;
        let mut children: Vec<El> = Vec::new();
        let mut group = SharedString::default();
        for (n, offer) in options.into_iter().enumerate() {
            if n == 0 || offer.group != group {
                group = offer.group.clone();
                children.push(el("h5").child(group.clone()));
            }
            children.push(self.offer(offer, n == at, cx));
        }
        let none = children
            .is_empty()
            .then(|| el("p.none").child(listed.empty));
        let list = el("div.offers")
            .key("offers")
            .role("listbox")
            .says(listed.label)
            .occlude()
            .children(children)
            .children(none);
        Some(scrolled_by("offers", &self.offered, list, window, cx))
    }

    fn offer(&self, offer: Offer, on: bool, cx: &mut Context<Self>) -> El {
        let id = offer.id;
        let choose = cx.listener(move |composer, _, window, cx| {
            // The keyboard stays in the message box.
            window.prevent_default();
            cx.stop_propagation();
            composer.choose(&id, window, cx);
        });
        let list = self.offered.clone();
        let own = el("button.item")
            .key(SharedString::from(format!("offer/{}", offer.name)))
            .role("option")
            .says(offer.name.clone())
            .selected(on)
            .class_if(on, "on")
            .tab(false)
            .on_mouse_down(MouseButton::Left, choose)
            // The one the keys are at stays in sight.
            .lies(move |bounds, window, _| {
                let view = list.bounds();
                if !on || view.size.height <= px(0.) {
                    return;
                }
                let over = view.top() + px(5.) - bounds.top();
                let under = bounds.bottom() + px(5.) - view.bottom();
                let by = match () {
                    () if over > px(0.) => over,
                    () if under > px(0.) => -under,
                    () => return,
                };
                let mut offset = list.offset();
                offset.y += by;
                list.set_offset(offset);
                window.refresh();
            })
            .child(icon(offer.icon, 15.))
            .child(el("span").child(offer.name))
            .children(offer.note.map(|note| el("small").child(note)));
        match offer.title {
            Some(title) => own.title(title),
            None => own,
        }
    }
}
