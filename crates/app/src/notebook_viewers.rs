//! Modelos e operações das notas `.notebook`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::document_viewers::yaml_scalar;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotebookNote {
    pub path: PathBuf,
    pub title: String,
    pub tags: Vec<String>,
    pub body: String,
    pub raw: String,
    pub created: Option<String>,
    pub updated: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotebookSort {
    #[default]
    Updated,
    Created,
    Title,
}

impl NotebookNote {
    pub fn parse(path: PathBuf, raw: &str) -> Self {
        let normalized = gsh_core::strip_bom(raw).replace("\r\n", "\n");
        let lines = normalized.split('\n').collect::<Vec<_>>();
        let closing = lines
            .first()
            .is_some_and(|line| line.trim() == "---")
            .then(|| {
                lines
                    .iter()
                    .enumerate()
                    .skip(1)
                    .find(|(_, line)| line.trim() == "---")
                    .map(|(index, _)| index)
            })
            .flatten();
        let mut title = None;
        let mut tags = Vec::new();
        let mut created = None;
        let mut updated = None;
        if let Some(end) = closing {
            for line in lines.iter().take(end).skip(1) {
                if let Some(value) = line.strip_prefix("title:") {
                    title = Some(yaml_scalar(value));
                }
                if let Some(value) = line.strip_prefix("created:") {
                    created = Some(yaml_scalar(value));
                }
                if let Some(value) = line.strip_prefix("updated:") {
                    updated = Some(yaml_scalar(value));
                }
                if let Some(value) = line.strip_prefix("tags:") {
                    let value = value.trim().trim_start_matches('[').trim_end_matches(']');
                    tags = value
                        .split(',')
                        .map(|tag| yaml_scalar(tag).to_lowercase())
                        .filter(|tag| !tag.is_empty())
                        .collect();
                }
            }
        }
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let body = if let Some(end) = closing {
            let body = lines
                .iter()
                .skip(end + 1)
                .copied()
                .collect::<Vec<_>>()
                .join("\n");
            body.strip_prefix('\n').unwrap_or(&body).to_owned()
        } else {
            raw.to_owned()
        };
        Self {
            path,
            title: title.filter(|title| !title.is_empty()).unwrap_or(stem),
            tags: if tags.is_empty() {
                vec!["untagged".to_owned()]
            } else {
                tags
            },
            body,
            raw: raw.to_owned(),
            created,
            updated,
        }
    }

    pub fn serialize(&self) -> String {
        self.raw.clone()
    }

    pub fn set_title(&self, title: &str) -> Option<String> {
        let title = title.trim();
        if title.is_empty() || title.contains(['\n', '\r']) {
            return None;
        }
        let quoted = format!("\"{}\"", title.replace('\\', "\\\\").replace('"', "\\\""));
        let eol = if self.raw.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let normalized = self.raw.replace("\r\n", "\n");
        let mut lines = normalized
            .split('\n')
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if lines.first().is_some_and(|line| line.trim() == "---") {
            let end = lines
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, line)| line.trim() == "---")
                .map(|(index, _)| index)?;
            if let Some(index) = lines
                .iter()
                .enumerate()
                .take(end)
                .find(|(_, line)| line.starts_with("title:"))
                .map(|(index, _)| index)
            {
                *lines.get_mut(index)? = format!("title: {quoted}");
            } else {
                lines.insert(1, format!("title: {quoted}"));
            }
        } else {
            lines.splice(
                0..0,
                [
                    "---".to_owned(),
                    format!("title: {quoted}"),
                    "---".to_owned(),
                    String::new(),
                ],
            );
        }
        Some(lines.join(eol))
    }

    pub fn set_tags(&self, tags: &[String]) -> Option<String> {
        let clean = tags
            .iter()
            .map(|tag| {
                tag.trim()
                    .to_lowercase()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join("-")
            })
            .filter(|tag| !tag.is_empty())
            .collect::<Vec<_>>();
        if clean.iter().any(|tag| {
            !tag.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        }) {
            return None;
        }
        let eol = if self.raw.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let normalized = self.raw.replace("\r\n", "\n");
        let mut lines = normalized
            .split('\n')
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if lines.first().is_some_and(|line| line.trim() == "---") {
            let end = lines
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, line)| line.trim() == "---")
                .map(|(index, _)| index)?;
            let value = format!("tags: [{}]", clean.join(", "));
            if let Some(index) = lines
                .iter()
                .enumerate()
                .take(end)
                .find(|(_, line)| line.starts_with("tags:"))
                .map(|(index, _)| index)
            {
                *lines.get_mut(index)? = value;
            } else {
                lines.insert(end, value);
            }
        } else {
            let value = format!("tags: [{}]", clean.join(", "));
            lines.splice(
                0..0,
                ["---".to_owned(), value, "---".to_owned(), String::new()],
            );
        }
        Some(lines.join(eol))
    }

    pub fn replace_body(&self, body: &str) -> String {
        let eol = if self.raw.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let normalized = self.raw.replace("\r\n", "\n");
        let Some(end) = normalized
            .lines()
            .enumerate()
            .skip(1)
            .find(|(_, line)| line.trim() == "---")
            .map(|(index, _)| index)
            .filter(|_| {
                normalized
                    .lines()
                    .next()
                    .is_some_and(|line| line.trim() == "---")
            })
        else {
            return body.to_owned();
        };
        let lines = normalized.split('\n').collect::<Vec<_>>();
        let prefix = lines
            .iter()
            .take(end.saturating_add(1))
            .copied()
            .collect::<Vec<_>>()
            .join(eol);
        let original_body = self.body.as_str();
        let tail = lines
            .iter()
            .skip(end.saturating_add(1))
            .copied()
            .collect::<Vec<_>>()
            .join("\n");
        let separator_len = tail.len().saturating_sub(original_body.len());
        let separator = tail.get(..separator_len).unwrap_or_default();
        format!("{prefix}{eol}{}{body}", separator.replace('\n', eol))
    }

    /// Atualiza o timestamp usado pela ordenação do caderno, preservando o
    /// front matter, a quebra de linha e o corpo editado.
    pub fn touch_updated(raw: &str) -> Option<String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        let timestamp = unix_seconds_to_rfc3339(now.as_secs(), now.subsec_millis());
        let eol = if raw.contains("\r\n") { "\r\n" } else { "\n" };
        let normalized = raw.replace("\r\n", "\n");
        let mut lines = normalized
            .split('\n')
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let has_frontmatter = lines.first().is_some_and(|line| line.trim() == "---");
        if has_frontmatter {
            let end = lines
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, line)| line.trim() == "---")
                .map(|(index, _)| index)?;
            if let Some(index) = lines
                .iter()
                .enumerate()
                .take(end)
                .find(|(_, line)| line.starts_with("updated:"))
                .map(|(index, _)| index)
            {
                *lines.get_mut(index)? = format!("updated: {timestamp}");
            } else {
                lines.insert(end, format!("updated: {timestamp}"));
            }
        } else {
            lines.splice(
                0..0,
                [
                    "---".to_owned(),
                    format!("updated: {timestamp}"),
                    "---".to_owned(),
                    String::new(),
                ],
            );
        }
        Some(lines.join(eol))
    }
}

fn unix_seconds_to_rfc3339(seconds: u64, millis: u32) -> String {
    let days = seconds / 86_400;
    let day_seconds = seconds % 86_400;
    // Conversão civil de dias desde 1970-01-01 (calendário gregoriano).
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    let hour = day_seconds / 3_600;
    let minute = (day_seconds % 3_600) / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

#[derive(Debug)]
pub struct NotebookDocument {
    pub directory: PathBuf,
    pub notes: Vec<NotebookNote>,
    pub selected_path: Option<PathBuf>,
    pub query: String,
    pub editor: iced::widget::text_editor::Content,
    pub sort: NotebookSort,
    pub pending_delete: Option<PathBuf>,
    pub title_draft: Option<String>,
    pub tags_draft: Option<String>,
    pub selected_tag: Option<String>,
    pub collapsed_tags: Vec<String>,
    pub sidebar_collapsed: bool,
}

impl NotebookDocument {
    pub fn from_notes(directory: PathBuf, notes: Vec<NotebookNote>) -> Self {
        let selected_path = notes.first().map(|note| note.path.clone());
        let editor = notes
            .first()
            .map_or_else(iced::widget::text_editor::Content::new, |note| {
                iced::widget::text_editor::Content::with_text(&note.body)
            });
        Self {
            directory,
            notes,
            selected_path,
            query: String::new(),
            editor,
            sort: NotebookSort::default(),
            pending_delete: None,
            title_draft: None,
            tags_draft: None,
            selected_tag: None,
            collapsed_tags: Vec::new(),
            sidebar_collapsed: false,
        }
    }
    pub fn backlinks(&self, title: &str) -> Vec<&NotebookNote> {
        let link = format!("[[{title}]]").to_lowercase();
        self.notes
            .iter()
            .filter(|note| {
                self.selected_path.as_ref() != Some(&note.path)
                    && note.body.to_lowercase().contains(&link)
            })
            .collect()
    }

    pub fn all_tags(&self) -> Vec<String> {
        let mut tags = self
            .notes
            .iter()
            .flat_map(|note| note.tags.iter().cloned())
            .filter(|tag| tag != "untagged")
            .collect::<Vec<_>>();
        tags.sort();
        tags.dedup();
        tags
    }

    pub fn format_selection(&mut self, marker: &str) {
        let selected = self.editor.selection().unwrap_or_default();
        let replacement = format!("{marker}{selected}{marker}");
        self.editor.perform(iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Paste(std::sync::Arc::new(replacement)),
        ));
    }

    pub fn sorted_notes(&self) -> Vec<&NotebookNote> {
        let mut notes = self.notes.iter().collect::<Vec<_>>();
        notes.sort_by(|left, right| match self.sort {
            NotebookSort::Title => left.title.to_lowercase().cmp(&right.title.to_lowercase()),
            NotebookSort::Created => date_order(
                left.created.as_deref(),
                right.created.as_deref(),
                &left.title,
                &right.title,
            ),
            NotebookSort::Updated => date_order(
                left.updated.as_deref().or(left.created.as_deref()),
                right.updated.as_deref().or(right.created.as_deref()),
                &left.title,
                &right.title,
            ),
        });
        notes
    }

    /// Grupos de notas usados pela coluna lateral, na mesma ordem do Flutter.
    pub fn grouped_notes(&self) -> Vec<(String, Vec<&NotebookNote>)> {
        let query = self.query.trim().to_lowercase();
        let mut groups: BTreeMap<String, Vec<&NotebookNote>> = BTreeMap::new();
        for note in self.sorted_notes() {
            if !query.is_empty()
                && !note.title.to_lowercase().contains(&query)
                && !note.body.to_lowercase().contains(&query)
                && !note.tags.iter().any(|tag| tag.contains(&query))
            {
                continue;
            }
            if self
                .selected_tag
                .as_ref()
                .is_some_and(|tag| !note.tags.contains(tag))
            {
                continue;
            }
            for tag in &note.tags {
                groups.entry(tag.clone()).or_default().push(note);
            }
        }
        let mut groups = groups.into_iter().collect::<Vec<_>>();
        groups.sort_by(|(left, _), (right, _)| {
            let rank = |tag: &str| {
                if tag == "untagged" {
                    0
                } else if tag == "agent" {
                    1
                } else {
                    2
                }
            };
            rank(left).cmp(&rank(right)).then_with(|| left.cmp(right))
        });
        groups
    }

    pub fn toggle_tag_group(&mut self, tag: &str) {
        if let Some(index) = self
            .collapsed_tags
            .iter()
            .position(|current| current == tag)
        {
            self.collapsed_tags.remove(index);
        } else {
            self.collapsed_tags.push(tag.to_owned());
        }
    }
}

fn date_order(
    left: Option<&str>,
    right: Option<&str>,
    left_title: &str,
    right_title: &str,
) -> std::cmp::Ordering {
    match (left, right) {
        (Some(left), Some(right)) => right.cmp(left),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => left_title.to_lowercase().cmp(&right_title.to_lowercase()),
    }
}

pub fn is_notebook_directory(path: &Path) -> bool {
    path.is_dir()
        && path.file_name().is_some_and(|name| {
            name.to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(".notebook")
        })
}
