//! Modelos e parsers dos formatos `.kanban`, `.notebook` e `.panel` do GSH.
//! Os formatos continuam sendo Markdown/YAML/HTML em texto; o parser guarda
//! a origem para que abrir e serializar sem edição preserve o arquivo inteiro.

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

    fn next(self) -> Self {
        match self {
            Self::Orange => Self::Purple,
            Self::Purple => Self::Red,
            Self::Red => Self::Green,
            Self::Green => Self::Amber,
            Self::Amber => Self::Blue,
            Self::Blue => Self::Gray,
            Self::Gray => Self::Orange,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::Orange => "orange",
            Self::Purple => "purple",
            Self::Red => "red",
            Self::Green => "green",
            Self::Amber => "amber",
            Self::Blue => "blue",
            Self::Gray => "gray",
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

#[derive(Debug, Clone, PartialEq)]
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
    pub new_label_name: String,
    pub new_card_titles: BTreeMap<usize, String>,
    pub column_name_drafts: BTreeMap<usize, String>,
    pub card_dependency_drafts: BTreeMap<usize, String>,
    pub card_title_drafts: BTreeMap<usize, String>,
    pub card_comment_drafts: BTreeMap<usize, String>,
    pub comment_edit_drafts: BTreeMap<(usize, usize), String>,
    pub dragging_card: Option<usize>,
    pub drag_cursor: Option<(f32, f32)>,
    pub list_view: bool,
}

impl KanbanDocument {
    pub fn parse(source: &str) -> Self {
        let source = gsh_core::strip_bom(source);
        let eol = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        }
        .to_owned();
        let lines = source
            .replace("\r\n", "\n")
            .split('\n')
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let frontmatter_end = if lines.first().is_some_and(|line| line.trim() == "---") {
            lines
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, line)| line.trim() == "---")
                .map_or(0, |(index, _)| index + 1)
        } else {
            0
        };
        let mut title = None;
        let mut label_colors = Vec::new();
        for line in lines.iter().take(frontmatter_end) {
            if let Some(value) = line.strip_prefix("title:") {
                let value = yaml_scalar(value);
                if !value.is_empty() {
                    title = Some(value);
                }
            }
            if let Some(value) = line.strip_prefix("labels:") {
                if let Some(inner) = value
                    .split_once('{')
                    .and_then(|(_, tail)| tail.split_once('}').map(|(v, _)| v))
                {
                    for entry in inner.split(',') {
                        if let Some((name, color)) = entry.split_once(':') {
                            let name = name.trim();
                            if !name.is_empty() {
                                label_colors.push((name.to_owned(), LabelColor::parse(color)));
                            }
                        }
                    }
                }
            }
        }
        let mut headings = Vec::new();
        let mut fenced = false;
        for (index, line) in lines.iter().enumerate().skip(frontmatter_end) {
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
            }
            if !fenced && line.strip_prefix("## ").is_some() {
                headings.push(index);
            }
        }
        let mut columns = Vec::new();
        for (position, heading_line) in headings.iter().copied().enumerate() {
            let end_line = headings.get(position + 1).copied().unwrap_or(lines.len());
            let name = lines
                .get(heading_line)
                .and_then(|line| line.strip_prefix("## "))
                .unwrap_or_default()
                .trim()
                .to_owned();
            columns.push(KanbanColumn {
                name,
                heading_line,
                end_line,
                cards: parse_cards(&lines, heading_line.saturating_add(1), end_line),
            });
        }
        Self {
            source: source.to_owned(),
            lines,
            eol,
            frontmatter_end,
            title,
            label_colors,
            columns,
            filter: String::new(),
            new_column_name: String::new(),
            new_label_name: String::new(),
            new_card_titles: BTreeMap::new(),
            column_name_drafts: BTreeMap::new(),
            card_dependency_drafts: BTreeMap::new(),
            card_title_drafts: BTreeMap::new(),
            card_comment_drafts: BTreeMap::new(),
            comment_edit_drafts: BTreeMap::new(),
            dragging_card: None,
            drag_cursor: None,
            list_view: false,
        }
    }

    /// A serialização sem mutação é byte a byte idêntica à origem, inclusive CRLF.
    pub fn serialize(&self) -> String {
        self.source.clone()
    }

    pub fn move_card(&self, card: &KanbanCard, target_column: usize) -> Option<String> {
        self.move_card_to(card, target_column, None)
    }

    pub fn move_card_to(
        &self,
        card: &KanbanCard,
        target_column: usize,
        target_index: Option<usize>,
    ) -> Option<String> {
        if target_column >= self.columns.len()
            || card.start_line >= card.end_line
            || card.end_line > self.lines.len()
        {
            return None;
        }
        let target = self.columns.get(target_column)?;
        let mut end = card.end_line;
        if self
            .lines
            .get(end)
            .is_some_and(|line| line.trim().is_empty())
        {
            end += 1;
        }
        let mut block = self.lines.get(card.start_line..end)?.to_vec();
        if card.recognized {
            if let Some(head) = block.first_mut() {
                let check = if target_column + 1 == self.columns.len() {
                    'x'
                } else {
                    ' '
                };
                if let Some(close) = head.find(']') {
                    head.replace_range(0..=close, &format!("- [{check}]"));
                }
            }
        }
        if block.last().is_some_and(|line| !line.trim().is_empty()) {
            block.push(String::new());
        }
        let remaining_target_cards = target
            .cards
            .iter()
            .filter(|candidate| candidate.start_line != card.start_line)
            .collect::<Vec<_>>();
        let append_at = remaining_target_cards
            .last()
            .map(|last| last.end_line)
            .unwrap_or(target.end_line);
        let mut insert_at = target_index
            .and_then(|index| {
                remaining_target_cards
                    .get(index)
                    .map(|candidate| candidate.start_line)
            })
            .unwrap_or(append_at);
        self.lines.get(card.start_line..end)?;
        let mut lines = self.lines.clone();
        lines.drain(card.start_line..end);
        if insert_at > card.start_line {
            insert_at = insert_at.saturating_sub(end - card.start_line);
        }
        insert_at = insert_at.min(lines.len());
        lines.splice(insert_at..insert_at, block);
        Some(lines.join(&self.eol))
    }

    fn rewrite_card(
        &self,
        card: &KanbanCard,
        title: Option<&str>,
        labels: Option<&[String]>,
        blocked_by: Option<&[String]>,
        comments: Option<&[KanbanComment]>,
    ) -> Option<String> {
        if !card.recognized || card.start_line >= card.end_line {
            return None;
        }
        if title.is_some_and(|title| title.trim().is_empty() || title.contains(['\n', '\r']))
            || blocked_by
                .is_some_and(|values| values.iter().any(|value| value.contains(['\n', '\r'])))
        {
            return None;
        }
        let mut lines = self.lines.clone();
        let header = lines.get_mut(card.start_line)?;
        let indent = header.len().saturating_sub(header.trim_start().len());
        let check = if card.checked { 'x' } else { ' ' };
        let current = header.trim_start();
        let after_checkbox = current.get(6..)?;
        let old_title = after_checkbox
            .rfind("<!--")
            .and_then(|at| after_checkbox.get(..at))
            .unwrap_or(after_checkbox)
            .trim();
        let label_values = labels.unwrap_or(&card.labels);
        let blocker_values = blocked_by.unwrap_or(&card.blocked_by);
        let mut metadata = Vec::new();
        if let Some(id) = card.id.as_ref() {
            metadata.push(format!("id: {id}"));
        }
        if !label_values.is_empty() {
            metadata.push(format!("labels: {}", label_values.join(",")));
        }
        if !blocker_values.is_empty() {
            metadata.push(format!("blockedBy: {}", blocker_values.join(",")));
        }
        let title = title.unwrap_or(old_title);
        *header = format!(
            "{}- [{check}] {}{}",
            " ".repeat(indent),
            title.trim(),
            if metadata.is_empty() {
                String::new()
            } else {
                format!(" <!-- {} -->", metadata.join(" "))
            }
        );
        if let Some(comments) = comments {
            let mut normalized = Vec::new();
            let mut in_comments = false;
            for line in lines.get(card.start_line..card.end_line)? {
                if line.trim_start().starts_with("<!-- comment:") {
                    in_comments = true;
                }
                if !in_comments {
                    normalized.push(line.clone());
                }
            }
            for comment in comments {
                normalized.push(format!(
                    "  <!-- comment: {} -->",
                    comment.created_at.as_deref().unwrap_or("")
                ));
                normalized.extend(comment.text.lines().map(|line| format!("  {line}")));
            }
            lines.splice(card.start_line..card.end_line, normalized);
        }
        Some(lines.join(&self.eol))
    }

    pub fn rename_column(&self, index: usize, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() || name.contains(['\n', '\r']) {
            return None;
        }
        let mut lines = self.lines.clone();
        *lines.get_mut(self.columns.get(index)?.heading_line)? = format!("## {name}");
        Some(lines.join(&self.eol))
    }

    pub fn delete_column(&self, index: usize, move_cards_left: bool) -> Option<String> {
        if self.columns.len() <= 1 {
            return None;
        }
        let column = self.columns.get(index)?;
        if !column.cards.is_empty() && !move_cards_left {
            return None;
        }
        if !column.cards.is_empty() && self.columns.len() < 2 {
            return None;
        }
        let mut lines = self.lines.clone();
        let mut block = lines.get(column.heading_line..column.end_line)?.to_vec();
        let removed = block.len();
        let destination_index = if index == 0 {
            1
        } else {
            index.saturating_sub(1)
        };
        lines.drain(column.heading_line..column.end_line);
        if move_cards_left && index > 0 {
            let destination = self.columns.get(destination_index)?;
            let mut insertion = destination
                .cards
                .last()
                .map(|card| card.end_line)
                .unwrap_or(destination.heading_line.saturating_add(1));
            if destination_index > index {
                insertion = insertion.saturating_sub(removed);
            }
            insertion = insertion.min(lines.len());
            if block.first().is_some_and(|line| line.starts_with("## ")) {
                block.drain(..1);
            }
            while block.first().is_some_and(|line| line.trim().is_empty()) {
                block.drain(..1);
            }
            while block.last().is_some_and(|line| line.trim().is_empty()) {
                block.pop();
            }
            if insertion > 0
                && lines
                    .get(insertion - 1)
                    .is_some_and(|line| !line.trim().is_empty())
            {
                block.insert(0, String::new());
            }
            lines.splice(insertion..insertion, block);
        } else if move_cards_left {
            let destination = self.columns.get(destination_index)?;
            let mut insertion = destination
                .cards
                .last()
                .map(|card| card.end_line)
                .unwrap_or(destination.heading_line.saturating_add(1));
            insertion = insertion.saturating_sub(removed).min(lines.len());
            if block.first().is_some_and(|line| line.starts_with("## ")) {
                block.drain(..1);
            }
            while block.first().is_some_and(|line| line.trim().is_empty()) {
                block.drain(..1);
            }
            while block.last().is_some_and(|line| line.trim().is_empty()) {
                block.pop();
            }
            if insertion > 0
                && lines
                    .get(insertion - 1)
                    .is_some_and(|line| !line.trim().is_empty())
            {
                block.insert(0, String::new());
            }
            lines.splice(insertion..insertion, block);
        }
        Some(lines.join(&self.eol))
    }

    pub fn set_card_title(&self, card: &KanbanCard, title: &str) -> Option<String> {
        self.rewrite_card(card, Some(title), None, None, None)
    }
    pub fn set_card_labels(&self, card: &KanbanCard, labels: &[String]) -> Option<String> {
        self.rewrite_card(card, None, Some(labels), None, None)
    }
    pub fn set_card_dependencies(
        &self,
        card: &KanbanCard,
        dependencies: &[String],
    ) -> Option<String> {
        self.rewrite_card(card, None, None, Some(dependencies), None)
    }
    pub fn set_card_comments(
        &self,
        card: &KanbanCard,
        comments: &[KanbanComment],
    ) -> Option<String> {
        self.rewrite_card(card, None, None, None, Some(comments))
    }

    pub fn all_labels(&self) -> Vec<String> {
        let mut labels = self
            .label_colors
            .iter()
            .map(|(name, _)| name.clone())
            .chain(
                self.columns
                    .iter()
                    .flat_map(|column| column.cards.iter().flat_map(|card| card.labels.clone())),
            )
            .collect::<Vec<_>>();
        labels.sort();
        labels.dedup();
        labels
    }

    pub fn toggle_card_label(&self, card: &KanbanCard, label: &str) -> Option<String> {
        let mut labels = card.labels.clone();
        if let Some(index) = labels.iter().position(|value| value == label) {
            labels.remove(index);
        } else {
            labels.push(label.to_owned());
        }
        self.set_card_labels(card, &labels)
    }

    pub fn set_label_color(&self, name: &str, color: LabelColor) -> Option<String> {
        let name = name.trim();
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        {
            return None;
        }
        let mut colors = self
            .label_colors
            .iter()
            .cloned()
            .collect::<BTreeMap<_, _>>();
        colors.insert(name.to_owned(), color);
        self.write_label_colors(&colors)
    }

    pub fn cycle_label_color(&self, name: &str) -> Option<String> {
        let current = self
            .label_colors
            .iter()
            .find(|(label, _)| label == name)
            .map(|(_, color)| *color)
            .unwrap_or(LabelColor::Gray);
        self.set_label_color(name, current.next())
    }

    pub fn delete_label(&self, name: &str) -> Option<String> {
        let mut source = self.source.clone();
        loop {
            let parsed = Self::parse(&source);
            let Some(current) = parsed
                .columns
                .iter()
                .flat_map(|column| column.cards.iter())
                .find(|card| card.labels.iter().any(|label| label == name))
            else {
                break;
            };
            let mut labels = current.labels.clone();
            labels.retain(|label| label != name);
            source = parsed.set_card_labels(current, &labels)?;
        }
        let parsed = Self::parse(&source);
        let mut colors = parsed
            .label_colors
            .iter()
            .cloned()
            .collect::<BTreeMap<_, _>>();
        colors.remove(name);
        parsed.write_label_colors(&colors)
    }

    fn write_label_colors(&self, colors: &BTreeMap<String, LabelColor>) -> Option<String> {
        let value = colors
            .iter()
            .map(|(name, color)| format!("{name}: {}", color.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        let mut lines = self.lines.clone();
        let serialized = format!("labels: {{{value}}}");
        if self.frontmatter_end > 0 {
            if let Some(index) = lines
                .iter()
                .enumerate()
                .take(self.frontmatter_end)
                .find(|(_, line)| line.starts_with("labels:"))
                .map(|(index, _)| index)
            {
                *lines.get_mut(index)? = serialized;
            } else {
                lines.insert(self.frontmatter_end.saturating_sub(1), serialized);
            }
        } else {
            lines.splice(
                0..0,
                [
                    "---".to_owned(),
                    serialized,
                    "---".to_owned(),
                    String::new(),
                ],
            );
        }
        Some(lines.join(&self.eol))
    }

    pub fn add_card(&self, column_index: usize, title: &str) -> Option<String> {
        let title = title.trim();
        let column = self.columns.get(column_index)?;
        if title.is_empty() {
            return None;
        }
        let used = self
            .columns
            .iter()
            .flat_map(|column| column.cards.iter())
            .filter_map(|card| card.id.as_deref())
            .collect::<Vec<_>>();
        let id = (1_u64..)
            .map(|number| format!("k{number}"))
            .find(|candidate| !used.contains(&candidate.as_str()))?;
        let checked = column_index + 1 == self.columns.len();
        let mut lines = self.lines.clone();
        let at = column.cards.last().map_or_else(
            || column.heading_line.saturating_add(1),
            |card| card.end_line,
        );
        lines.splice(
            at..at,
            [
                format!(
                    "- [{}] {} <!-- id: {id} -->",
                    if checked { 'x' } else { ' ' },
                    title
                ),
                String::new(),
            ],
        );
        Some(lines.join(&self.eol))
    }

    pub fn add_column(&self, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() || name.contains('\n') {
            return None;
        }
        let mut content = self.source.clone();
        if !content.is_empty() {
            if !content.ends_with('\n') {
                content.push_str(&self.eol);
            }
            if !content.ends_with(&format!("{}{}", self.eol, self.eol)) {
                content.push_str(&self.eol);
            }
        }
        content.push_str("## ");
        content.push_str(name);
        content.push_str(&self.eol);
        Some(content)
    }
}

pub(crate) fn yaml_scalar(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')))
    {
        return value
            .get(1..value.len().saturating_sub(1))
            .unwrap_or_default()
            .to_owned();
    }
    value
        .split_once(" #")
        .map_or(value, |(head, _)| head)
        .trim()
        .to_owned()
}

fn parse_cards(lines: &[String], from: usize, to: usize) -> Vec<KanbanCard> {
    let mut cards = Vec::new();
    let mut index = from;
    let mut pending_start = None;
    while index < to {
        let line = lines.get(index).map(String::as_str).unwrap_or_default();
        let trimmed = line.trim_start();
        let checkbox = trimmed
            .strip_prefix("- [")
            .and_then(|tail| tail.chars().next());
        let Some(check) = checkbox
            .filter(|value| matches!(*value, ' ' | 'x' | 'X') && trimmed.get(4..5) == Some("]"))
        else {
            if !line.trim().is_empty() && pending_start.is_none() {
                pending_start = Some(index);
            }
            index += 1;
            continue;
        };
        if let Some(start) = pending_start.take() {
            let mut end = index;
            while end > start
                && lines
                    .get(end.saturating_sub(1))
                    .is_some_and(|line| line.trim().is_empty())
            {
                end -= 1;
            }
            if end > start {
                let raw = lines.get(start..end).unwrap_or_default();
                cards.push(KanbanCard {
                    title: raw
                        .first()
                        .map(|line| line.trim().to_owned())
                        .unwrap_or_default(),
                    checked: false,
                    labels: Vec::new(),
                    blocked_by: Vec::new(),
                    id: None,
                    start_line: start,
                    end_line: end,
                    recognized: false,
                    comments: Vec::new(),
                });
            }
        }
        let start = index;
        index += 1;
        while index < to {
            let next = lines.get(index).map(String::as_str).unwrap_or_default();
            if next.trim().is_empty() {
                let following = lines
                    .iter()
                    .enumerate()
                    .skip(index + 1)
                    .take(to.saturating_sub(index + 1))
                    .find(|(_, line)| !line.trim().is_empty());
                if following
                    .is_some_and(|(_, line)| line.starts_with("  ") || line.starts_with('\t'))
                {
                    index += 1;
                    continue;
                }
                break;
            }
            if !(next.starts_with("  ") || next.starts_with('\t')) {
                break;
            }
            index += 1;
        }
        let end = index;
        let header = trimmed.get(6..).unwrap_or_default();
        let (title, meta) = if let Some(start_meta) = header.rfind("<!--") {
            if header.ends_with("-->") {
                (
                    header.get(..start_meta).unwrap_or_default().trim(),
                    header
                        .get(start_meta + 4..header.len().saturating_sub(3))
                        .unwrap_or_default(),
                )
            } else {
                (header.trim(), "")
            }
        } else {
            (header.trim(), "")
        };
        let read_csv = |key: &str| -> Vec<String> {
            meta.split_once(key)
                .map(|(_, tail)| {
                    let tail = tail.trim_start();
                    let value = tail
                        .split(" blockedBy:")
                        .next()
                        .unwrap_or(tail)
                        .split(" labels:")
                        .next()
                        .unwrap_or(tail)
                        .split("-->")
                        .next()
                        .unwrap_or(tail);
                    value
                        .split(',')
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        let id = meta
            .split_once("id:")
            .and_then(|(_, value)| value.split_whitespace().next())
            .map(str::to_owned);
        let recognized = !title.is_empty();
        let mut comments = Vec::new();
        let mut comment_date = None;
        let mut comment_text = Vec::new();
        for line in lines.get(start.saturating_add(1)..end).unwrap_or_default() {
            if let Some(marker) = line.trim().strip_prefix("<!-- comment:") {
                if comment_date.is_some() || !comment_text.is_empty() {
                    comments.push(KanbanComment {
                        created_at: comment_date.take(),
                        text: comment_text.join("\n").trim().to_owned(),
                    });
                    comment_text.clear();
                }
                comment_date = Some(marker.trim().trim_end_matches("-->").trim().to_owned());
            } else if comment_date.is_some() {
                comment_text.push(line.trim_start());
            }
        }
        if comment_date.is_some() || !comment_text.is_empty() {
            comments.push(KanbanComment {
                created_at: comment_date,
                text: comment_text.join("\n").trim().to_owned(),
            });
        }
        cards.push(KanbanCard {
            title: title.to_owned(),
            checked: check == 'x' || check == 'X',
            labels: read_csv("labels:"),
            blocked_by: read_csv("blockedBy:"),
            id,
            start_line: start,
            end_line: end,
            recognized,
            comments,
        });
        if index == start {
            index += 1;
        }
    }
    if let Some(start) = pending_start {
        let mut end = to;
        while end > start
            && lines
                .get(end.saturating_sub(1))
                .is_some_and(|line| line.trim().is_empty())
        {
            end -= 1;
        }
        if end > start {
            let raw = lines.get(start..end).unwrap_or_default();
            cards.push(KanbanCard {
                title: raw
                    .first()
                    .map(|line| line.trim().to_owned())
                    .unwrap_or_default(),
                checked: false,
                labels: Vec::new(),
                blocked_by: Vec::new(),
                id: None,
                start_line: start,
                end_line: end,
                recognized: false,
                comments: Vec::new(),
            });
        }
    }
    cards
}
