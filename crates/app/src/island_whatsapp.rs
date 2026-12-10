use super::IslandMsg;
use gsh_ipc::whatsapp::{self, PendingSend, Request};
use iced::{futures::stream, Subscription};
use std::{io, time::Duration};

#[derive(Debug, Clone, Default)]
pub(super) struct WhatsAppQueue {
    pending: Vec<PendingSend>,
    decision: Option<Decision>,
}

#[derive(Debug, Clone, Hash)]
struct Decision {
    id: String,
    send: bool,
}

impl WhatsAppQueue {
    pub(super) fn pending(&self) -> &[PendingSend] {
        &self.pending
    }

    pub(super) fn is_busy(&self) -> bool {
        self.decision.is_some()
    }

    pub(super) fn replace(&mut self, pending: Vec<PendingSend>) -> bool {
        let new_request = pending
            .iter()
            .any(|item| self.pending.iter().all(|previous| previous.id != item.id));
        self.pending = pending;
        new_request
    }

    pub(super) fn decide(&mut self, id: String, send: bool) {
        if self.decision.is_none() && self.pending.iter().any(|item| item.id == id) {
            self.decision = Some(Decision { id, send });
        }
    }

    pub(super) fn complete(&mut self, id: &str, ok: bool) -> bool {
        if !self
            .decision
            .as_ref()
            .is_some_and(|decision| decision.id == id)
        {
            return false;
        }
        self.decision = None;
        if ok {
            self.pending.retain(|item| item.id != id);
        }
        true
    }

    pub(super) fn subscription(&self) -> Subscription<IslandMsg> {
        let decisions = self
            .decision
            .clone()
            .map_or_else(Subscription::none, |decision| {
                Subscription::run_with(decision, decision_stream)
            });
        Subscription::batch([Subscription::run(pending_stream), decisions])
    }
}

fn pending_stream() -> impl iced::futures::Stream<Item = IslandMsg> {
    stream::unfold(Vec::new(), |previous| async move {
        let mut interval = tokio::time::interval(Duration::from_secs(2));
        loop {
            interval.tick().await;
            let result = tokio::task::spawn_blocking(|| {
                whatsapp::owner_request::<Vec<PendingSend>>(Request::Pending)
            })
            .await;
            let current = match result {
                Ok(Ok(pending)) => pending,
                Ok(Err(error))
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) =>
                {
                    Vec::new()
                }
                _ => continue,
            };
            if current != previous {
                return Some((IslandMsg::WhatsAppPending(current.clone()), current));
            }
        }
    })
}

fn decision_stream(decision: &Decision) -> impl iced::futures::Stream<Item = IslandMsg> + 'static {
    let Decision { id, send } = decision.clone();
    stream::once(async move {
        let request = Request::Decide {
            id: id.clone(),
            send,
        };
        let ok = tokio::task::spawn_blocking(move || {
            whatsapp::owner_request::<serde_json::Value>(request)
        })
        .await
        .is_ok_and(|response| response.is_ok());
        IslandMsg::WhatsAppDecided { id, ok }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_decision_in_flight_and_stale_results_are_ignored() {
        let mut queue = WhatsAppQueue::default();
        assert_eq!(queue.subscription().units(), 1);
        let message = PendingSend {
            id: "request".into(),
            chat: "123@g.us".into(),
            text: "message".into(),
        };
        assert!(queue.replace(vec![message.clone()]));
        assert!(!queue.replace(vec![message]));
        queue.decide("missing".into(), true);
        assert!(!queue.is_busy());
        queue.decide("request".into(), true);
        assert!(queue.is_busy());
        assert_eq!(queue.subscription().units(), 2);
        assert!(!queue.complete("missing", true));
        assert!(queue.complete("request", false));
        assert_eq!(queue.pending().len(), 1);
        queue.decide("request".into(), false);
        assert!(queue.complete("request", true));
        assert!(!queue.is_busy());
        assert!(queue.pending().is_empty());
        assert_eq!(queue.subscription().units(), 1);
    }
}
