//! Account-wide observations belong to this saved message, independently
//! of the login selected now. They never form part of the reply's own cost.
use super::*;
use studio_domain::Message;

const SUMMARY: &str = "Account changes during this reply";
const NOTE: &str = "Other chats may contribute to these account changes.";

impl Studio {
    pub(in crate::workspace) fn reply_account_changes(
        &self,
        chat: &str,
        message: &Message,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let changes = quota::account_changes(message)?;
        let p = palette();
        let ws = self.ws();
        let key = format!("account-changes-{chat}-{}", message.id);
        let expanded = ws.expanded.contains(&key);
        let toggle = self
            .action_base(key.clone(), SUMMARY, cx, move |s, _, _| {
                s.hold_reading_position();
                let open = &mut s.ws_mut().expanded;
                if !open.remove(&key) {
                    open.insert(key.clone());
                }
            })
            .aria_expanded(expanded)
            .group("account-disclosure")
            .max_w_full()
            .min_h(control_px(24.))
            .gap(zoom_px(4.))
            .child(icon(
                if expanded {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                12.,
                p.muted,
            ))
            .child(
                label(SUMMARY, 12., p.muted)
                    .font_weight(FontWeight::MEDIUM)
                    .min_w_0()
                    .group_hover("account-disclosure", move |d| d.text_color(rgb(p.txt))),
            );
        let mut section = col().w_full().min_w_0().mt(zoom_px(6.)).child(toggle);
        if expanded {
            let sample = message.get("accountUsage");
            let at = |key: &str| ws.calendar.observation(sample[key]["checkedAt"].as_u64()?);
            let range = at("before")
                .zip(at("after"))
                .map(|(a, b)| format!("{a} – {b}"));
            let key = SharedString::from(format!("account-readings-{chat}-{}", message.id));
            let info = |id: &'static str, text: String| {
                label(text.clone(), 12., p.muted)
                    .min_w_0()
                    .id(id)
                    .role(Role::Label)
                    .aria_label(text)
            };
            let mut content = col()
                .w_full()
                .min_w_0()
                .gap(zoom_px(5.))
                .id(key.clone())
                .role(Role::Group)
                .aria_label("Account observations")
                .when_some(ws.inspect.as_ref(), |d, p| d.child(p.bounds(key)))
                .when_some(range, |d, text| d.child(info("observation-range", text)));
            for row_data in changes.rows() {
                let name = row_data.label;
                let value = row_data.value;
                content = content.child(
                    row()
                        .min_w_0()
                        .w_full()
                        .flex_wrap()
                        .gap_x(zoom_px(16.))
                        .gap_y(zoom_px(3.))
                        .justify_between()
                        .id(name)
                        .role(Role::Label)
                        .aria_label(format!("{name} {value}"))
                        .child(label(name, 12., p.muted).min_w_0())
                        .child(label(value, 12., p.sub).min_w_0()),
                );
            }
            section = section.child(content.child(info("observation-note", NOTE.to_owned())));
        }
        Some(section)
    }
}
