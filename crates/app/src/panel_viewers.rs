//! Modelo e prévia estática dos arquivos `.panel`.

use crate::document_viewers::yaml_scalar;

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
        if !lines.first().is_some_and(|line| line.trim_end() == "---") {
            return Self {
                title: None,
                reload: true,
                cwd: None,
                fields: Vec::new(),
                body: text.to_owned(),
            };
        }
        let Some(end) = lines
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, line)| matches!(line.trim_end(), "---" | "..."))
            .map(|(index, _)| index)
        else {
            return Self {
                title: None,
                reload: true,
                cwd: None,
                fields: Vec::new(),
                body: text.to_owned(),
            };
        };
        let fields = lines
            .iter()
            .take(end)
            .skip(1)
            .filter_map(|line| {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    return None;
                }
                let (key, value) = line.split_once(':')?;
                Some((key.trim().to_owned(), yaml_scalar(value)))
            })
            .collect::<Vec<_>>();
        let field = |name: &str| {
            fields
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        };
        let reload = !field("reload").is_some_and(|value| {
            matches!(
                value.to_ascii_lowercase().as_str(),
                "false" | "no" | "off" | "0"
            )
        });
        let body = lines
            .iter()
            .skip(end + 1)
            .copied()
            .collect::<Vec<_>>()
            .join("\n");
        Self {
            title: field("title").filter(|value| !value.is_empty()),
            reload,
            cwd: field("cwd").filter(|value| !value.is_empty()),
            fields,
            body,
        }
    }

    pub fn static_text(&self) -> String {
        let mut out = String::new();
        let mut in_tag = false;
        let mut tag = String::new();
        let mut skip_until_close: Option<String> = None;
        for ch in self.body.chars() {
            match ch {
                '<' => {
                    in_tag = true;
                    tag.clear();
                }
                '>' if in_tag => {
                    let name = tag
                        .trim()
                        .trim_start_matches('/')
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .trim_end_matches('/')
                        .to_ascii_lowercase();
                    if !name.is_empty() && (name == "script" || name == "style") {
                        if tag.trim_start().starts_with('/') {
                            skip_until_close = None;
                        } else {
                            skip_until_close = Some(name);
                        }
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
