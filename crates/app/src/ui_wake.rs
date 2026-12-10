use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::futures::{stream, FutureExt};
use iced::Subscription;
use tokio::sync::Notify;

/// One pending wake is enough: consumers drain all available work.
#[derive(Clone, Default)]
pub(crate) struct Wake(Arc<Notify>);

impl Hash for Wake {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

impl Wake {
    pub(crate) fn callback(&self) -> impl Fn() + Send + Sync + 'static {
        let notify = Arc::clone(&self.0);
        move || notify.notify_one()
    }

    pub(crate) fn subscription(&self) -> Subscription<()> {
        self.coalesced_subscription(Duration::ZERO)
    }

    pub(crate) fn coalesced_subscription(&self, delay: Duration) -> Subscription<()> {
        Subscription::run_with((self.clone(), delay), |(wake, delay)| {
            stream::unfold(
                (Arc::clone(&wake.0), *delay),
                |(notify, delay)| async move {
                    notify.notified().await;
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                        let _ = notify.notified().now_or_never();
                    }
                    Some(((), (notify, delay)))
                },
            )
        })
    }
}

pub(crate) fn deadline(due: Instant) -> Subscription<()> {
    Subscription::run_with(due, |due| {
        let due = *due;
        stream::once(async move {
            tokio::time::sleep_until(due.into()).await;
        })
    })
}
