//! Numeração de linhas e decoração da margem do editor.
use crate::theme;
use iced::widget::{column, container, row, text, Space};
use iced::{Element, Fill, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScmLineKind {
    Added,
    Modified,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScmLineDecorations {
    pub lines: std::collections::BTreeMap<usize, ScmLineKind>,
    pub removal_boundaries: std::collections::BTreeSet<usize>,
}

pub fn decorations_from_diff(diff: &gsh_git::FileDiff) -> ScmLineDecorations {
    let mut added = std::collections::BTreeSet::new();
    let mut removed = std::collections::BTreeSet::new();
    for hunk in &diff.hunks {
        let parsed_start = hunk
            .header
            .split_whitespace()
            .find_map(|part| part.strip_prefix('+'))
            .and_then(|range| range.split(',').next())
            .and_then(|line| line.parse::<usize>().ok());
        let mut last_new_line = parsed_start.unwrap_or(1);
        let mut removed_in_group = false;
        for line in &hunk.lines {
            match line.kind {
                gsh_git::DiffLineKind::Added => {
                    if let Some(number) = line.new_line {
                        added.insert(number);
                        if removed_in_group {
                            removed.insert(number);
                        }
                        last_new_line = number;
                    }
                }
                gsh_git::DiffLineKind::Removed => removed_in_group = true,
                gsh_git::DiffLineKind::Context => {
                    if removed_in_group {
                        removed.insert(last_new_line);
                        removed_in_group = false;
                    }
                    if let Some(number) = line.new_line {
                        last_new_line = number;
                    }
                }
            }
        }
        if removed_in_group {
            removed.insert(last_new_line);
        }
    }
    let mut marks = ScmLineDecorations::default();
    for line in added {
        marks.lines.insert(line, ScmLineKind::Added);
        if removed.remove(&line) {
            marks.lines.insert(line, ScmLineKind::Modified);
        }
    }
    marks.removal_boundaries = removed;
    marks
}

pub fn merge_decorations(
    mut left: ScmLineDecorations,
    right: ScmLineDecorations,
) -> ScmLineDecorations {
    for (line, kind) in right.lines {
        left.lines.entry(line).or_insert(kind);
    }
    left.removal_boundaries.extend(right.removal_boundaries);
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_git_diff_lines_and_removals_to_editor_marks() {
        let diff = gsh_git::parse_unified_diff(
            "@@ -1,3 +1,3 @@\n keep\n-old\n+new\n@@ -8,1 +7,0 @@\n-last",
            "src/main.rs",
            false,
        );
        let marks = decorations_from_diff(&diff);
        assert_eq!(marks.lines.get(&2), Some(&ScmLineKind::Modified));
        assert!(marks.removal_boundaries.contains(&7));
    }
}

#[derive(Debug, Default)]
pub struct Gutter {
    numbers: Vec<String>,
    scm: ScmLineDecorations,
}
impl Gutter {
    pub fn set_scm(&mut self, scm: ScmLineDecorations) {
        self.scm = scm;
    }
    pub fn update(&mut self, count: usize) {
        if count == self.numbers.len() {
            return;
        }
        let digits = count.to_string().len().max(2);
        self.numbers = (1..=count).map(|n| format!("{n:>digits$}")).collect();
    }
    pub fn view<'a, M: 'a>(&'a self, active: usize) -> Element<'a, M> {
        let mut numbers = column![];
        for (index, value) in self.numbers.iter().enumerate() {
            let marker = self
                .scm
                .lines
                .get(&(index + 1))
                .copied()
                .map(|kind| match kind {
                    ScmLineKind::Added => theme::palette().ok,
                    ScmLineKind::Modified => theme::palette().warn,
                });
            let boundary = self.scm.removal_boundaries.contains(&(index + 1));
            numbers = numbers.push(
                row![
                    container(Space::new().width(2.0).height(theme::LINE_HEIGHT_MONO)).style(
                        move |_: &Theme| container::Style {
                            background: marker.map(iced::Background::Color).or_else(|| {
                                boundary.then_some(iced::Background::Color(theme::palette().error))
                            }),
                            ..Default::default()
                        }
                    ),
                    text(value)
                        .font(theme::FONT_MONO)
                        .size(theme::SIZE_MONO)
                        .line_height(theme::LINE_HEIGHT_MONO)
                        .color(if index == active {
                            theme::palette().text
                        } else {
                            theme::EDITOR_GUTTER
                        })
                ]
                .align_y(iced::Alignment::Center),
            );
        }
        let divider =
            container(Space::new().width(1.0).height(Fill)).style(|_: &Theme| container::Style {
                background: Some(theme::palette().border.into()),
                ..Default::default()
            });
        row![
            Space::new().width(theme::GUTTER_ICON),
            container(numbers).padding([0.0, theme::GUTTER_PAD]),
            divider
        ]
        .into()
    }
}
