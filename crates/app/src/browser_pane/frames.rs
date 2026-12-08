use iced::{futures::SinkExt, widget::image, Subscription};

use super::{BrowserMsg, BrowserPane};

impl BrowserPane {
    pub(super) fn clear_snapshot(&mut self) {
        self.snapshot_text = Self::wrap_untrusted_web_content("");
    }

    pub(super) fn navigation_finished(
        &mut self,
        page: &str,
        url: &str,
        title: Option<String>,
        snapshot: Result<String, String>,
    ) {
        if page != self.page_name || url != self.current_url || !self.loading {
            return;
        }
        self.loading = false;
        self.stream_ready = snapshot.is_ok();
        self.frame = None;
        if let Some(title) = title.filter(|title| !title.is_empty()) {
            self.title = title;
        }
        match snapshot {
            Ok(snapshot) => {
                self.snapshot_text = Self::wrap_untrusted_web_content(&snapshot);
                self.error = None;
            }
            Err(error) => {
                self.clear_snapshot();
                self.error = Some(if error.contains("No Chrome, Chromium, Edge, or Obscura") {
                    crate::labels::browser_engine_missing()
                } else {
                    error
                });
            }
        }
    }

    pub(super) fn apply_stream_frame(
        &mut self,
        page: &str,
        url: &str,
        title: Option<String>,
        result: Result<Vec<u8>, String>,
    ) {
        if self.stream_ready && !self.loading && page == self.page_name {
            if url != self.current_url {
                let Ok(url) = super::validate_browser_url(url) else {
                    return;
                };
                self.push_history(url.clone());
                self.current_url = url.clone();
                self.url_input = url;
                self.local_address_warning = super::is_local_address(&self.current_url);
            }
            if let Some(title) = title.filter(|title| !title.is_empty()) {
                self.title = title;
            }
            match result {
                Ok(bytes) => self.frame = Some(image::Handle::from_bytes(bytes)),
                Err(error) => {
                    self.stream_ready = false;
                    self.error = Some(error);
                }
            }
        }
    }

    pub(crate) fn frame_subscription(&self) -> Subscription<BrowserMsg> {
        if self.loading || !self.stream_ready {
            return Subscription::none();
        }
        Subscription::run_with(
            (self.page_name.clone(), self.current_url.clone()),
            |target| {
                let (page, url) = target.clone();
                iced::stream::channel(1, async move |mut output| {
                    let mut frames = output.clone();
                    let active = output.clone();
                    let (worker_page, worker_url) = (page.clone(), url.clone());
                    let result = tokio::task::spawn_blocking(move || {
                        gsh_browser::stream_frames_to(
                            &worker_page,
                            None,
                            12,
                            65,
                            || !active.is_closed(),
                            |frame| match frames.try_send(BrowserMsg::StreamFrame {
                                page: worker_page.clone(),
                                url: frame.page_url.clone().unwrap_or_else(|| worker_url.clone()),
                                title: frame.page_title.clone(),
                                dimensions: (frame.width, frame.height),
                                result: Ok(frame.bytes),
                            }) {
                                Ok(()) => true,
                                Err(error) => error.is_full(),
                            },
                        )
                        .map_err(|error| error.to_string())
                    })
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|result| result);
                    if let Err(error) = result {
                        let _ = output
                            .send(BrowserMsg::StreamFrame {
                                page,
                                url,
                                title: None,
                                result: Err(error),
                                dimensions: (0, 0),
                            })
                            .await;
                    }
                })
            },
        )
    }
}
