use super::*;

fn process(action: ReportAction, reports: &mut Reports) -> Option<ReportEvent> {
    Some(match action {
        ReportAction::Sync {
            id,
            changed,
            order,
            fleet,
            live,
            now_ms,
        } => {
            for chat in changed {
                reports.put(&chat);
            }
            reports.sync(id, order, fleet, live, now_ms)
        }
        ReportAction::Cost {
            id,
            choices,
            colors,
            plot_width,
        } => reports.cost(id, choices, colors, plot_width),
        ReportAction::Spend { id, chat } => ReportEvent::Spend {
            id,
            spend: crate::chat_spend(&chat),
        },
        ReportAction::Inspect { id, chat, reply_id } => receipt(id, &chat, &reply_id, None),
        ReportAction::Time { id, chat, reply_id } => {
            let folder = chat.location.as_ref().map(|loc| loc.path.as_str());
            let messages = &chat.messages;
            match scope(messages, reply_id.as_deref()) {
                Some((Some(user), reply)) => respond_time(
                    id,
                    &[messages[user].clone(), messages[reply].clone()],
                    folder,
                ),
                Some((None, reply)) => respond_time(id, &messages[reply..=reply], folder),
                None => respond_time(id, messages, folder),
            }
        }
        // The generation check also protects a sync on another sender racing
        // ahead of the enqueued Clear, so do not clear the same generation twice.
        ReportAction::Clear => return None,
    })
}

pub(super) fn start(
    actions: Receiver<Request>,
    outbox: Sender<ReportEvent>,
    generation: Arc<AtomicUsize>,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("studio-usage".into())
        .spawn(move || {
            let mut reports = Reports::default();
            let mut active = 0usize;
            while let Ok(request) = actions.recv_blocking() {
                if outbox.is_closed() {
                    break;
                }
                let current = || generation.load(Ordering::Acquire) == request.generation;
                if !current() {
                    continue;
                }
                if request.generation != active {
                    reports = Reports::default();
                    active = request.generation;
                }
                if let Some(event) = process(request.action, &mut reports)
                    && current()
                    && outbox.try_send(event).is_err()
                {
                    break;
                }
            }
        })
        .map(|_| ())
        .map_err(|e| format!("Could not start usage reports: {e}"))
}
