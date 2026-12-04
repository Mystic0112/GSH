//! Modelos e parsers dos formatos `.kanban`, `.notebook` e `.panel` do GSH.
//! Os formatos continuam sendo Markdown/YAML/HTML em texto; o parser guarda
//! a origem para que abrir e serializar sem edição preserve o arquivo inteiro.

use std::path::{Path, PathBuf};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelColor {
    Orange,
    Purple,
    Red,
    Green,
    Amber,
    Blue,
    Gray,
}

impl LabelColor {
    fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "orange" => Self::Orange,
            "purple" => Self::Purple,
            "red" => Self::Red,
            "green" => Self::Green,
            "amber" => Self::Amber,
            "blue" => Self::Blue,
            _ => Self::Gray,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanbanCard {
    pub title: String,
    pub checked: bool,
    pub labels: Vec<String>,
    pub blocked_by: Vec<String>,
    pub id: Option<String>,
    pub start_line: usize,
    pub end_line: usize,
    pub recognized: bool,
    pub comments: Vec<KanbanComment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanbanComment {
    pub created_at: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanbanColumn {
    pub name: String,
    pub heading_line: usize,
    pub end_line: usize,
    pub cards: Vec<KanbanCard>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanbanDocument {
    pub source: String,
    pub lines: Vec<String>,
    pub eol: String,
    pub frontmatter_end: usize,
    pub title: Option<String>,
    pub label_colors: Vec<(String, LabelColor)>,
    pub columns: Vec<KanbanColumn>,
    pub filter: String,
    pub new_column_name: String,
    pub new_card_titles: BTreeMap<usize, String>,
    pub list_view: bool,
}

impl KanbanDocument {
    pub fn parse(source: &str) -> Self {
        let eol = if source.contains("\r\n") { "\r\n" } else { "\n" }.to_owned();
        let lines = source.replace("\r\n", "\n").split('\n').map(str::to_owned).collect::<Vec<_>>();
        let frontmatter_end = if lines.first().is_some_and(|line| line.trim() == "---") {
            lines.iter().enumerate().skip(1).find(|(_, line)| line.trim() == "---")
                .map_or(0, |(index, _)| index + 1)
        } else { 0 };
        let mut title = None;
        let mut label_colors = Vec::new();
        for line in lines.iter().take(frontmatter_end) {
            if let Some(value) = line.strip_prefix("title:") {
                let value = yaml_scalar(value);
                if !value.is_empty() { title = Some(value); }
            }
            if let Some(value) = line.strip_prefix("labels:") {
                if let Some(inner) = value.split_once('{').and_then(|(_, tail)| tail.split_once('}').map(|(v, _)| v)) {
                    for entry in inner.split(',') {
                        if let Some((name, color)) = entry.split_once(':') {
                            let name = name.trim();
                            if !name.is_empty() { label_colors.push((name.to_owned(), LabelColor::parse(color))); }
                        }
                    }
                }
            }
        }
        let mut headings = Vec::new();
        let mut fenced = false;
        for (index, line) in lines.iter().enumerate().skip(frontmatter_end) {
            if line.trim_start().starts_with("```") { fenced = !fenced; }
            if !fenced && line.strip_prefix("## ").is_some() { headings.push(index); }
        }
        let mut columns = Vec::new();
        for (position, heading_line) in headings.iter().copied().enumerate() {
            let end_line = headings.get(position + 1).copied().unwrap_or(lines.len());
            let name = lines.get(heading_line).and_then(|line| line.strip_prefix("## ")).unwrap_or_default().trim().to_owned();
            columns.push(KanbanColumn { name, heading_line, end_line, cards: parse_cards(&lines, heading_line.saturating_add(1), end_line) });
        }
        Self { source: source.to_owned(), lines, eol, frontmatter_end, title, label_colors, columns, filter: String::new(), new_column_name: String::new(), new_card_titles: BTreeMap::new(), list_view: false }
    }

    /// A serialização sem mutação é byte a byte idêntica à origem, inclusive CRLF.
    pub fn serialize(&self) -> String { self.source.clone() }

    pub fn move_card(&self, card: &KanbanCard, target_column: usize) -> Option<String> {
        if target_column >= self.columns.len() || card.start_line >= card.end_line || card.end_line > self.lines.len() { return None; }
        let target = self.columns.get(target_column)?;
        let mut end = card.end_line;
        if self.lines.get(end).is_some_and(|line| line.trim().is_empty()) { end += 1; }
        let mut block = self.lines.get(card.start_line..end)?.to_vec();
        if card.recognized {
            if let Some(head) = block.first_mut() {
                let check = if target_column + 1 == self.columns.len() { 'x' } else { ' ' };
                if let Some(close) = head.find(']') { head.replace_range(0..=close, &format!("- [{check}]")); }
            }
        }
        if block.last().is_some_and(|line| !line.trim().is_empty()) { block.push(String::new()); }
        let mut insert_at = target.cards.last().map_or(target.end_line, |last| last.end_line);
        self.lines.get(card.start_line..end)?;
        let mut lines = self.lines.clone();
        lines.drain(card.start_line..end);
        if insert_at > card.start_line { insert_at = insert_at.saturating_sub(end - card.start_line); }
        insert_at = insert_at.min(lines.len());
        lines.splice(insert_at..insert_at, block);
        Some(lines.join(&self.eol))
    }

    pub fn add_card(&self, column_index: usize, title: &str) -> Option<String> {
        let title = title.trim();
        let column = self.columns.get(column_index)?;
        if title.is_empty() { return None; }
        let used = self.columns.iter().flat_map(|column| column.cards.iter()).filter_map(|card| card.id.as_deref()).collect::<Vec<_>>();
        let id = (1_u64..).map(|number| format!("k{number}")).find(|candidate| !used.contains(&candidate.as_str()))?;
        let checked = column_index + 1 == self.columns.len();
        let mut lines = self.lines.clone();
        let at = column.cards.last().map_or_else(|| column.heading_line.saturating_add(1), |card| card.end_line);
        lines.splice(at..at, [format!("- [{}] {} <!-- id: {id} -->", if checked { 'x' } else { ' ' }, title), String::new()]);
        Some(lines.join(&self.eol))
    }

    pub fn add_column(&self, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() || name.contains('\n') { return None; }
        let mut content = self.source.clone();
        if !content.is_empty() {
            if !content.ends_with('\n') { content.push_str(&self.eol); }
            if !content.ends_with(&format!("{}{}", self.eol, self.eol)) { content.push_str(&self.eol); }
        }
        content.push_str("## ");
        content.push_str(name);
        content.push_str(&self.eol);
        Some(content)
    }
}

fn yaml_scalar(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2 && ((value.starts_with('"') && value.ends_with('"')) || (value.starts_with('\'') && value.ends_with('\''))) {
        return value.get(1..value.len().saturating_sub(1)).unwrap_or_default().to_owned();
    }
    value.split_once(" #").map_or(value, |(head, _)| head).trim().to_owned()
}

fn parse_cards(lines: &[String], from: usize, to: usize) -> Vec<KanbanCard> {
    let mut cards = Vec::new();
    let mut index = from;
    let mut pending_start = None;
    while index < to {
        let line = lines.get(index).map(String::as_str).unwrap_or_default();
        let trimmed = line.trim_start();
        let checkbox = trimmed.strip_prefix("- [").and_then(|tail| tail.chars().next());
        let Some(check) = checkbox.filter(|value| matches!(*value, ' ' | 'x' | 'X') && trimmed.get(4..5) == Some("]")) else {
            if !line.trim().is_empty() && pending_start.is_none() { pending_start = Some(index); }
            index += 1;
            continue;
        };
        if let Some(start) = pending_start.take() {
            let mut end = index;
            while end > start && lines.get(end.saturating_sub(1)).is_some_and(|line| line.trim().is_empty()) { end -= 1; }
            if end > start {
                let raw = lines.get(start..end).unwrap_or_default();
                cards.push(KanbanCard { title: raw.first().map(|line| line.trim().to_owned()).unwrap_or_default(), checked: false, labels: Vec::new(), blocked_by: Vec::new(), id: None, start_line: start, end_line: end, recognized: false, comments: Vec::new() });
            }
        }
        let start = index;
        index += 1;
        while index < to {
            let next = lines.get(index).map(String::as_str).unwrap_or_default();
            if next.trim().is_empty() {
                let following = lines.iter().enumerate().skip(index + 1).take(to.saturating_sub(index + 1)).find(|(_, line)| !line.trim().is_empty());
                if following.is_some_and(|(_, line)| line.starts_with("  ") || line.starts_with('\t')) { index += 1; continue; }
                break;
            }
            if !(next.starts_with("  ") || next.starts_with('\t')) { break; }
            index += 1;
        }
        let end = index;
        let header = trimmed.get(6..).unwrap_or_default();
        let (title, meta) = if let Some(start_meta) = header.rfind("<!--") {
            if header.ends_with("-->") { (header.get(..start_meta).unwrap_or_default().trim(), header.get(start_meta + 4..header.len().saturating_sub(3)).unwrap_or_default()) }
            else { (header.trim(), "") }
        } else { (header.trim(), "") };
        let read_csv = |key: &str| -> Vec<String> {
            meta.split_once(key).and_then(|(_, tail)| {
                let tail = tail.trim_start();
                let value = tail.split(" blockedBy:").next().unwrap_or(tail).split(" labels:").next().unwrap_or(tail).split("-->").next().unwrap_or(tail);
                Some(value.split(',').map(str::trim).filter(|value| !value.is_empty()).map(str::to_owned).collect())
            }).unwrap_or_default()
        };
        let id = meta.split_once("id:").and_then(|(_, value)| value.split_whitespace().next()).map(str::to_owned);
        let recognized = !title.is_empty();
        let mut comments = Vec::new();
        let mut comment_date = None;
        let mut comment_text = Vec::new();
        for line in lines.get(start.saturating_add(1)..end).unwrap_or_default() {
            if let Some(marker) = line.trim().strip_prefix("<!-- comment:") {
                if comment_date.is_some() || !comment_text.is_empty() {
                    comments.push(KanbanComment { created_at: comment_date.take(), text: comment_text.join("\n").trim().to_owned() });
                    comment_text.clear();
                }
                comment_date = Some(marker.trim().trim_end_matches("-->").trim().to_owned());
            } else if comment_date.is_some() {
                comment_text.push(line.trim_start());
            }
        }
        if comment_date.is_some() || !comment_text.is_empty() {
            comments.push(KanbanComment { created_at: comment_date, text: comment_text.join("\n").trim().to_owned() });
        }
        cards.push(KanbanCard { title: title.to_owned(), checked: check == 'x' || check == 'X', labels: read_csv("labels:"), blocked_by: read_csv("blockedBy:"), id, start_line: start, end_line: end, recognized, comments });
        if index == start { index += 1; }
    }
    if let Some(start) = pending_start {
        let mut end = to;
        while end > start && lines.get(end.saturating_sub(1)).is_some_and(|line| line.trim().is_empty()) { end -= 1; }
        if end > start {
            let raw = lines.get(start..end).unwrap_or_default();
            cards.push(KanbanCard { title: raw.first().map(|line| line.trim().to_owned()).unwrap_or_default(), checked: false, labels: Vec::new(), blocked_by: Vec::new(), id: None, start_line: start, end_line: end, recognized: false, comments: Vec::new() });
        }
    }
    cards
}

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

impl NotebookNote {
    pub fn parse(path: PathBuf, raw: &str) -> Self {
        let lines = raw.split('\n').collect::<Vec<_>>();
        let closing = lines.first().is_some_and(|line| line.trim() == "---")
            .then(|| lines.iter().enumerate().skip(1).find(|(_, line)| line.trim() == "---").map(|(index, _)| index))
            .flatten();
        let mut title = None;
        let mut tags = Vec::new();
        let mut created = None;
        let mut updated = None;
        if let Some(end) = closing {
            for line in lines.iter().take(end).skip(1) {
                if let Some(value) = line.strip_prefix("title:") { title = Some(yaml_scalar(value)); }
                if let Some(value) = line.strip_prefix("created:") { created = Some(yaml_scalar(value)); }
                if let Some(value) = line.strip_prefix("updated:") { updated = Some(yaml_scalar(value)); }
                if let Some(value) = line.strip_prefix("tags:") {
                    let value = value.trim().trim_start_matches('[').trim_end_matches(']');
                    tags = value.split(',').map(|tag| yaml_scalar(tag).to_lowercase()).filter(|tag| !tag.is_empty()).collect();
                }
            }
        }
        let stem = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let body = if let Some(end) = closing {
            let body = lines.iter().skip(end + 1).copied().collect::<Vec<_>>().join("\n");
            body.strip_prefix('\n').unwrap_or(&body).to_owned()
        } else {
            raw.to_owned()
        };
        Self { path, title: title.filter(|title| !title.is_empty()).unwrap_or(stem), tags: if tags.is_empty() { vec!["untagged".to_owned()] } else { tags }, body, raw: raw.to_owned(), created, updated }
    }

    pub fn serialize(&self) -> String { self.raw.clone() }
}

#[derive(Debug)]
pub struct NotebookDocument {
    pub directory: PathBuf,
    pub notes: Vec<NotebookNote>,
    pub selected_path: Option<PathBuf>,
    pub query: String,
    pub editor: iced::widget::text_editor::Content,
}

impl NotebookDocument {
    pub fn from_notes(directory: PathBuf, notes: Vec<NotebookNote>) -> Self {
        let selected_path = notes.first().map(|note| note.path.clone());
        let editor = notes.first().map_or_else(iced::widget::text_editor::Content::new, |note| iced::widget::text_editor::Content::with_text(&note.raw));
        Self { directory, notes, selected_path, query: String::new(), editor }
    }
    pub fn backlinks(&self, title: &str) -> Vec<&NotebookNote> {
        let link = format!("[[{title}]]");
        self.notes.iter().filter(|note| note.body.contains(&link)).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelDocument {
    pub title: Option<String>,
    pub reload: bool,
    pub cwd: Option<String>,
    pub fields: Vec<(String, String)>,
    pub body: String,
}

impl PanelDocument {
    pub fn parse(raw: &str) -> Self {
        let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
        let lines = text.split('\n').collect::<Vec<_>>();
        if !lines.first().is_some_and(|line| line.trim_end() == "---") { return Self { title: None, reload: true, cwd: None, fields: Vec::new(), body: text.to_owned() }; }
        let Some(end) = lines.iter().enumerate().skip(1).find(|(_, line)| matches!(line.trim_end(), "---" | "...")).map(|(index, _)| index) else {
            return Self { title: None, reload: true, cwd: None, fields: Vec::new(), body: text.to_owned() };
        };
        let fields = lines.iter().take(end).skip(1).filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') { return None; }
            let (key, value) = line.split_once(':')?;
            Some((key.trim().to_owned(), yaml_scalar(value)))
        }).collect::<Vec<_>>();
        let field = |name: &str| fields.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone());
        let reload = !field("reload").is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "false" | "no" | "off" | "0"));
        let body = lines.iter().skip(end + 1).copied().collect::<Vec<_>>().join("\n");
        Self { title: field("title").filter(|value| !value.is_empty()), reload, cwd: field("cwd").filter(|value| !value.is_empty()), fields, body }
    }

    pub fn static_text(&self) -> String {
        let mut out = String::new();
        let mut in_tag = false;
        let mut tag = String::new();
        let mut skip_until_close: Option<String> = None;
        for ch in self.body.chars() {
            match ch {
                '<' => { in_tag = true; tag.clear(); }
                '>' if in_tag => {
                    let name = tag.trim().trim_start_matches('/').split_whitespace().next().unwrap_or_default().trim_end_matches('/').to_ascii_lowercase();
                    if !name.is_empty() && (name == "script" || name == "style") {
                        if tag.trim_start().starts_with('/') { skip_until_close = None; } else { skip_until_close = Some(name); }
                    }
                    in_tag = false;
                }
                _ if in_tag => tag.push(ch),
                _ if skip_until_close.is_none() => out.push(ch),
                _ => {}
            }
        }
        out
    }
}

pub fn is_notebook_directory(path: &Path) -> bool {
    path.is_dir() && path.file_name().is_some_and(|name| name.to_string_lossy().to_ascii_lowercase().ends_with(".notebook"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kanban_sample_round_trips_semantically_and_preserves_crlf() {
        let source = "---\r\ntitle: Sprint\r\nlabels: {bug: red}\r\n---\r\n\r\n## Doing\r\n\r\n- [ ] Card <!-- id: k1 labels: bug blockedBy: k0 -->\r\n  Nota\r\n";
        let parsed = KanbanDocument::parse(source);
        assert_eq!(parsed.serialize(), source);
        assert_eq!(parsed.title.as_deref(), Some("Sprint"));
        assert_eq!(parsed.columns.first().and_then(|column| column.cards.first()).map(|card| card.title.as_str()), Some("Card"));
        assert_eq!(parsed.columns.first().and_then(|column| column.cards.first()).map(|card| card.blocked_by.as_slice()), Some(["k0".to_owned()].as_slice()));
    }

    #[test]
    fn kanban_edits_move_and_add_cards_without_rebuilding_markdown() {
        let source = "---\ntitle: Board\n---\n\n## Backlog\n\n- [ ] Card <!-- id: k1 -->\n\n## Done\n";
        let document = KanbanDocument::parse(source);
        let card = document.columns.first().and_then(|column| column.cards.first()).expect("card in fixture");
        let moved = document.move_card(card, 1).expect("valid destination");
        assert!(moved.contains("## Backlog\n\n## Done"));
        assert!(moved.contains("- [x] Card <!-- id: k1 -->"));
        let added = KanbanDocument::parse(source).add_card(0, "Second").expect("valid column");
        assert!(added.contains("- [ ] Second <!-- id: k2 -->"));
        assert!(added.contains("title: Board"));
    }

    #[test]
    fn kanban_preserves_unrecognized_markdown_blocks_when_moving_them() {
        let source = "## Backlog\n\nFree-form markdown\n\n## Done\n";
        let document = KanbanDocument::parse(source);
        let card = document.columns.first().and_then(|column| column.cards.first()).expect("markdown block fixture");
        assert!(!card.recognized);
        let moved = document.move_card(card, 1).expect("valid destination");
        assert!(moved.contains("Free-form markdown"));
    }

    #[test]
    fn notebook_frontmatter_and_body_round_trip() {
        let source = "---\ntitle: Nota\ntags: [gsh, rust]\n---\n\n[[Outra]]\n";
        let note = NotebookNote::parse(PathBuf::from("nota.md"), source);
        assert_eq!(note.title, "Nota");
        assert_eq!(note.tags, ["gsh", "rust"]);
        assert_eq!(note.body, "[[Outra]]\n");
        assert_eq!(note.serialize(), source);
    }

    #[test]
    fn panel_frontmatter_and_static_html_preview_are_parsed() {
        let panel = PanelDocument::parse("---\ntitle: Status\nreload: false\n---\n<h1>Pronto</h1><script>secret()</script>");
        assert_eq!(panel.title.as_deref(), Some("Status"));
        assert!(!panel.reload);
        assert!(panel.static_text().contains("Pronto"));
        assert!(!panel.static_text().contains("secret"));
    }
}
