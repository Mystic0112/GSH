//! Captura o corpo do viewer .panel que está montado na janela principal.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::SyncSender;

use iced::advanced::widget::{operation::Outcome, Operation};
use iced::widget::{pane_grid::Pane, Id};
use iced::window::Screenshot;
use iced::{Rectangle, Size, Task};
use image::ImageEncoder;
use serde_json::{json, Value};

use crate::{file_viewer::FileViewerState, labels, Msg, PaneTab, Shell};

pub(crate) fn file_tab_id(path: &Path) -> String {
    format!("f:{}", path.display())
}

pub(crate) fn widget_id(pane: Pane, path: &Path) -> Id {
    Id::from(format!("panel-screenshot-{pane:?}:{}", path.display()))
}

struct PanelTab<'a> {
    pane: Pane,
    path: &'a Path,
    label: Option<&'a str>,
    visible: bool,
}

fn resolve_panel<'a>(
    tabs: &'a [PanelTab<'a>],
    target: &str,
    caller: &str,
) -> Result<&'a PanelTab<'a>, String> {
    let id = if target.is_empty() { caller } else { target };
    if id.is_empty() {
        return Err(labels::CLI_PANEL_SCREENSHOT_MISSING_TARGET.into());
    }
    let by_visible_path = |path: &Path| {
        tabs.iter()
            .filter(|tab| tab.path == path)
            .max_by_key(|tab| tab.visible)
    };
    let selected = if let Some(path) = id.strip_prefix("f:") {
        by_visible_path(Path::new(path))
    } else if target.to_ascii_lowercase().ends_with(".panel") {
        by_visible_path(Path::new(target))
    } else if !target.is_empty() {
        let lower = target.to_lowercase();
        let mut matching = tabs
            .iter()
            .filter(|tab| tab.label.is_some_and(|label| label.to_lowercase() == lower));
        let first = matching.next();
        if matching.next().is_some() {
            return Err(labels::cli_panel_screenshot_ambiguous(target));
        }
        first
    } else {
        None
    };
    let tab = selected.ok_or_else(|| labels::cli_panel_screenshot_unknown(id))?;
    if !tab.visible {
        return Err(labels::cli_panel_screenshot_hidden(&file_tab_id(tab.path)));
    }
    Ok(tab)
}

struct PanelBounds {
    id: Id,
    bounds: Option<Rectangle>,
}

impl Operation<Option<Rectangle>> for PanelBounds {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<Rectangle>>)) {
        if self.bounds.is_none() {
            operate(self);
        }
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&self.id) {
            self.bounds = Some(bounds);
        }
    }

    fn finish(&self) -> Outcome<Option<Rectangle>> {
        Outcome::Some(self.bounds)
    }
}

fn pixel_region(bounds: Rectangle, scale: f32, size: Size<u32>) -> Option<Rectangle<u32>> {
    if !scale.is_finite()
        || scale <= 0.0
        || ![bounds.x, bounds.y, bounds.width, bounds.height]
            .into_iter()
            .all(f32::is_finite)
        || bounds.width <= 0.0
        || bounds.height <= 0.0
    {
        return None;
    }
    let x = ((bounds.x * scale).floor() as u32).min(size.width);
    let y = ((bounds.y * scale).floor() as u32).min(size.height);
    let right = (((bounds.x + bounds.width) * scale).ceil() as u32).min(size.width);
    let bottom = (((bounds.y + bounds.height) * scale).ceil() as u32).min(size.height);
    (right > x && bottom > y).then(|| Rectangle {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

fn write_png(
    screenshot: Screenshot,
    bounds: Rectangle,
    out: Option<PathBuf>,
) -> Result<Value, String> {
    let failure = || labels::CLI_PANEL_SCREENSHOT_FAILED.to_owned();
    let region =
        pixel_region(bounds, screenshot.scale_factor, screenshot.size).ok_or_else(failure)?;
    let cropped = screenshot.crop(region).map_err(|_| failure())?;
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            cropped.as_ref(),
            region.width,
            region.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| labels::cli_panel_screenshot_write_error(&error))?;
    let path = match out {
        Some(path) => {
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                std::fs::create_dir_all(parent)
                    .map_err(|error| labels::cli_panel_screenshot_write_error(&error))?;
            }
            std::fs::write(&path, &png)
                .map_err(|error| labels::cli_panel_screenshot_write_error(&error))?;
            path
        }
        None => {
            let mut file = tempfile::Builder::new()
                .prefix("gsh-panel-")
                .suffix(".png")
                .tempfile()
                .map_err(|error| labels::cli_panel_screenshot_write_error(&error))?;
            file.write_all(&png)
                .map_err(|error| labels::cli_panel_screenshot_write_error(&error))?;
            let (_, path) = file
                .keep()
                .map_err(|error| labels::cli_panel_screenshot_write_error(&error))?;
            path
        }
    };
    Ok(json!({"path":path,"bytes":png.len()}))
}

fn reply(sender: &SyncSender<Value>, result: Result<Value, String>) {
    let value = match result {
        Ok(data) => json!({"ok":true,"data":data}),
        Err(error) => json!({"ok":false,"error":error}),
    };
    let _ = sender.send(value);
}

impl Shell {
    pub(crate) fn capture_panel(&self, command: gsh_ipc::PendingCommand) -> Task<Msg> {
        let request = &command.request;
        let target = request
            .pointer("/args/target")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let caller = request
            .get("tabId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // File tabs use canonical paths when GSH opens them.
        let canonical = match Path::new(target) {
            path if path.is_absolute() => path.canonicalize().ok(),
            _ => None,
        };
        let target = canonical
            .as_deref()
            .and_then(Path::to_str)
            .unwrap_or(target);
        let mut tabs = Vec::new();
        for pane in self.panes.leaves() {
            let Some(model) = self.panes.model(pane) else {
                continue;
            };
            for tab in model.tabs() {
                let PaneTab::File(path) = tab else { continue };
                if !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("panel"))
                {
                    continue;
                }
                let document = match self.file_viewers.get(path) {
                    Some(FileViewerState::Panel(_, document)) => Some(document),
                    _ => None,
                };
                tabs.push(PanelTab {
                    pane,
                    path,
                    label: document.and_then(|document| document.title.as_deref()),
                    visible: model.active_tab() == Some(tab)
                        && document.is_some()
                        && !self.editors.contains_key(path),
                });
            }
        }
        let sender = command.reply;
        let tab = match resolve_panel(&tabs, target, caller) {
            Ok(tab) => tab,
            Err(error) => {
                reply(&sender, Err(error));
                return Task::none();
            }
        };
        let out = request
            .pointer("/args/out")
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        if out.as_ref().is_some_and(|path| !path.is_absolute()) {
            reply(
                &sender,
                Err(labels::CLI_PANEL_SCREENSHOT_ABSOLUTE_PATH.into()),
            );
            return Task::none();
        }

        let id = widget_id(tab.pane, tab.path);
        let tab_id = file_tab_id(tab.path);
        iced::window::oldest().then(move |window| {
            let Some(window) = window else {
                reply(&sender, Err(labels::CLI_PANEL_SCREENSHOT_NO_WINDOW.into()));
                return Task::none();
            };
            let sender = sender.clone();
            let out = out.clone();
            let tab_id = tab_id.clone();
            iced_runtime::task::widget(PanelBounds {
                id: id.clone(),
                bounds: None,
            })
            .then(move |bounds| {
                let Some(bounds) = bounds else {
                    reply(&sender, Err(labels::cli_panel_screenshot_hidden(&tab_id)));
                    return Task::none();
                };
                let sender = sender.clone();
                let out = out.clone();
                iced::window::screenshot(window).then(move |screenshot| {
                    let sender = sender.clone();
                    let out = out.clone();
                    Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || write_png(screenshot, bounds, out))
                                .await
                                .map_err(|error| labels::cli_panel_screenshot_write_error(&error))?
                        },
                        move |result| {
                            reply(&sender, result);
                            Msg::Noop
                        },
                    )
                })
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane_tree::PaneTree;

    #[test]
    fn resolves_id_path_label_and_panel_caller_without_changing_focus() {
        let pane = PaneTree::default().focused();
        let path = Path::new("/workspace/status.panel");
        let tabs = [PanelTab {
            pane,
            path,
            label: Some("Status"),
            visible: true,
        }];
        let id = file_tab_id(path);
        for (target, caller) in [
            (id.as_str(), ""),
            (path.to_str().unwrap(), ""),
            ("sTaTuS", ""),
            ("", id.as_str()),
        ] {
            assert_eq!(resolve_panel(&tabs, target, caller).unwrap().path, path);
        }
        assert!(resolve_panel(&tabs, "", "").is_err());
        assert!(resolve_panel(&tabs, "", "t1").is_err());
    }

    #[test]
    fn rejects_hidden_and_ambiguous_panels() {
        let pane = PaneTree::default().focused();
        let tabs = [
            PanelTab {
                pane,
                path: Path::new("/one/status.panel"),
                label: Some("Status"),
                visible: true,
            },
            PanelTab {
                pane,
                path: Path::new("/two/status.panel"),
                label: Some("status"),
                visible: false,
            },
        ];
        assert!(resolve_panel(&tabs, "status", "").is_err());
        assert!(resolve_panel(&tabs, "f:/two/status.panel", "").is_err());
        assert!(resolve_panel(&tabs, "f:/one/status.panel", "").is_ok());
    }

    #[test]
    fn crops_in_physical_pixels_with_outward_rounding_and_window_clipping() {
        let size = Size::new(100, 80);
        let bounds = Rectangle {
            x: 9.5,
            y: 3.25,
            width: 55.0,
            height: 80.0,
        };
        let region = pixel_region(bounds, 2.0, size).unwrap();
        assert_eq!(
            region,
            Rectangle {
                x: 19,
                y: 6,
                width: 81,
                height: 74
            }
        );
        assert!(pixel_region(Rectangle { x: 200.0, ..bounds }, 2.0, size).is_none());
        assert!(pixel_region(bounds, f32::NAN, size).is_none());
    }

    #[test]
    fn encodes_only_the_panel_and_reports_the_png_byte_count() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/shot.png");
        let shot = Screenshot::new(vec![255_u8; 4 * 6 * 4], Size::new(6, 4), 2.0);
        let bounds = Rectangle {
            x: 1.0,
            y: 0.5,
            width: 1.0,
            height: 1.0,
        };
        let result = write_png(shot, bounds, Some(path.clone())).unwrap();
        let png = std::fs::read(&path).unwrap();
        let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap();
        assert_eq!((image.width(), image.height()), (2, 2));
        assert_eq!(
            result.get("bytes").and_then(Value::as_u64),
            Some(png.len() as u64)
        );
    }
}
