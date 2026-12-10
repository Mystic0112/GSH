#[cfg(test)]
mod tests {
    use crate::document_viewers::*;
    use crate::notebook_viewers::*;
    use crate::panel_viewers::*;
    use std::path::PathBuf;

    #[test]
    fn kanban_sample_round_trips_semantically_and_preserves_crlf() {
        let source = "---\r\ntitle: Sprint\r\nlabels: {bug: red}\r\n---\r\n\r\n## Doing\r\n\r\n- [ ] Card <!-- id: k1 labels: bug blockedBy: k0 -->\r\n  Nota\r\n";
        let parsed = KanbanDocument::parse(source);
        assert_eq!(parsed.serialize(), source);
        assert_eq!(
            KanbanDocument::parse(&format!("\u{feff}{source}")).serialize(),
            source
        );
        assert_eq!(parsed.title.as_deref(), Some("Sprint"));
        assert_eq!(
            parsed
                .columns
                .first()
                .and_then(|column| column.cards.first())
                .map(|card| card.title.as_str()),
            Some("Card")
        );
        assert_eq!(
            parsed
                .columns
                .first()
                .and_then(|column| column.cards.first())
                .map(|card| card.blocked_by.as_slice()),
            Some(["k0".to_owned()].as_slice())
        );
    }

    #[test]
    fn kanban_edits_move_and_add_cards_without_rebuilding_markdown() {
        let source =
            "---\ntitle: Board\n---\n\n## Backlog\n\n- [ ] Card <!-- id: k1 -->\n\n## Done\n";
        let document = KanbanDocument::parse(source);
        let card = document
            .columns
            .first()
            .and_then(|column| column.cards.first())
            .expect("card in fixture");
        let moved = document.move_card(card, 1).expect("valid destination");
        assert!(moved.contains("## Backlog\n\n## Done"));
        assert!(moved.contains("- [x] Card <!-- id: k1 -->"));
        let added = KanbanDocument::parse(source)
            .add_card(0, "Second")
            .expect("valid column");
        assert!(added.contains("- [ ] Second <!-- id: k2 -->"));
        assert!(added.contains("title: Board"));
    }

    #[test]
    fn kanban_preserves_unrecognized_markdown_blocks_when_moving_them() {
        let source = "## Backlog\n\nFree-form markdown\n\n## Done\n";
        let document = KanbanDocument::parse(source);
        let card = document
            .columns
            .first()
            .and_then(|column| column.cards.first())
            .expect("markdown block fixture");
        assert!(!card.recognized);
        let moved = document.move_card(card, 1).expect("valid destination");
        assert!(moved.contains("Free-form markdown"));
    }

    #[test]
    fn kanban_renames_and_deletes_columns_without_losing_cards() {
        let source = "## Backlog\n\n- [ ] Card <!-- id: k1 -->\n\n## Done\n";
        let document = KanbanDocument::parse(source);
        assert!(document.delete_column(0, false).is_none());
        let renamed = document.rename_column(0, "A fazer").expect("rename column");
        assert!(renamed.contains("## A fazer"));
        let moved = document
            .delete_column(1, true)
            .expect("move cards before deleting column");
        assert!(moved.contains("## Backlog"));
        assert!(moved.contains("Card <!-- id: k1 -->"));
        assert!(!moved.contains("## Done"));
    }

    #[test]
    fn kanban_reorders_cards_and_edits_dependencies_labels_and_comments() {
        let source = "## Doing\n- [ ] First <!-- id: k1 -->\n\n- [ ] Second <!-- id: k2 -->\n";
        let document = KanbanDocument::parse(source);
        let first = document
            .columns
            .first()
            .and_then(|column| column.cards.first())
            .expect("first card");
        let moved = document
            .move_card_to(first, 0, Some(1))
            .expect("reorder card");
        assert!(moved
            .find("Second")
            .zip(moved.find("First"))
            .is_some_and(|(second, first)| second < first));
        let dependency = document
            .set_card_dependencies(first, &["k2".to_owned()])
            .expect("set dependency");
        assert!(dependency.contains("blockedBy: k2"));
        let dependency_doc = KanbanDocument::parse(&dependency);
        let dependency_card = dependency_doc
            .columns
            .first()
            .and_then(|column| column.cards.first())
            .expect("dependency card");
        let labeled = dependency_doc
            .set_card_labels(dependency_card, &["urgent".to_owned()])
            .expect("set label");
        assert!(labeled.contains("labels: urgent"));
        let card = KanbanDocument::parse(&labeled)
            .columns
            .first()
            .and_then(|column| column.cards.first())
            .expect("labeled card")
            .clone();
        let commented = KanbanDocument::parse(&labeled)
            .set_card_comments(
                &card,
                &[KanbanComment {
                    created_at: Some("2026-12-04T12:00:00Z".to_owned()),
                    text: "Review this".to_owned(),
                }],
            )
            .expect("set comment");
        let parsed = KanbanDocument::parse(&commented);
        assert_eq!(
            parsed
                .columns
                .first()
                .and_then(|column| column.cards.first())
                .and_then(|card| card.comments.first())
                .map(|comment| comment.text.as_str()),
            Some("Review this")
        );
    }

    #[test]
    fn kanban_marker_colors_and_deletion_persist_in_frontmatter_and_cards() {
        let source =
            "---\ntitle: Board\n---\n\n## Doing\n- [ ] Card <!-- id: k1 labels: urgent -->\n";
        let document = KanbanDocument::parse(source);
        let colored = document
            .set_label_color("urgent", LabelColor::Red)
            .expect("set marker color");
        assert!(colored.contains("labels: {urgent: red}"));
        let parsed = KanbanDocument::parse(&colored);
        assert_eq!(parsed.all_labels(), ["urgent"]);
        let deleted = parsed.delete_label("urgent").expect("delete marker");
        assert!(!deleted.contains("labels: urgent"));
        assert!(!deleted.contains("urgent: red"));
    }

    #[test]
    fn notebook_frontmatter_and_body_round_trip() {
        let source = "---\ntitle: Nota\ntags: [gsh, rust]\n---\n\n[[Outra]]\n";
        let note = NotebookNote::parse(PathBuf::from("nota.md"), source);
        assert_eq!(note.title, "Nota");
        assert_eq!(note.tags, ["gsh", "rust"]);
        assert_eq!(note.body, "[[Outra]]\n");
        assert_eq!(note.serialize(), source);
        assert_eq!(
            note.replace_body("Corpo novo"),
            "---\ntitle: Nota\ntags: [gsh, rust]\n---\n\nCorpo novo"
        );
        let crlf = NotebookNote::parse(
            PathBuf::from("crlf.md"),
            "---\r\ntitle: Nota\r\n---\r\n\r\nCorpo\r\n",
        );
        assert_eq!(crlf.body, "Corpo\n");
        assert_eq!(
            crlf.replace_body("Novo"),
            "---\r\ntitle: Nota\r\n---\r\n\r\nNovo"
        );
    }

    #[test]
    fn notebook_title_changes_preserve_body_and_sort_modes_are_applied() {
        let first_path = PathBuf::from("first.md");
        let second_path = PathBuf::from("second.md");
        let first = NotebookNote::parse(
            first_path,
            "---\ntitle: Zulu\ncreated: 2026-01-01\nupdated: 2026-02-01\n---\nBody",
        );
        let second = NotebookNote::parse(
            second_path,
            "---\ntitle: Alpha\ncreated: 2026-02-01\nupdated: 2026-01-01\n---\nBody",
        );
        let renamed = first.set_title("New name").expect("rename note");
        assert!(renamed.contains("title: \"New name\""));
        assert!(renamed.ends_with("Body"));
        let tags = NotebookNote::parse(PathBuf::from("tags.md"), &renamed)
            .set_tags(&["work".to_owned(), "gsh".to_owned()])
            .expect("set note tags");
        assert!(tags.contains("tags: [work, gsh]"));
        assert!(tags.ends_with("Body"));
        let mut document =
            NotebookDocument::from_notes(PathBuf::from("notes.notebook"), vec![first, second]);
        assert_eq!(
            document
                .sorted_notes()
                .first()
                .map(|note| note.title.as_str()),
            Some("Zulu")
        );
        document.sort = NotebookSort::Title;
        assert_eq!(
            document
                .sorted_notes()
                .first()
                .map(|note| note.title.as_str()),
            Some("Alpha")
        );
        document.sort = NotebookSort::Created;
        assert_eq!(
            document
                .sorted_notes()
                .first()
                .map(|note| note.title.as_str()),
            Some("Alpha")
        );
    }

    #[test]
    fn notebook_touch_updated_preserves_frontmatter_body_and_line_ending() {
        let source = "---\r\ntitle: Nota\r\ncreated: 2026-01-01\r\n---\r\n\r\nCorpo\r\n";
        let updated = NotebookNote::touch_updated(source).expect("front matter timestamp");
        assert!(updated.contains("updated: 20"));
        assert!(updated.contains("title: Nota\r\ncreated: 2026-01-01"));
        assert!(updated.ends_with("\r\n\r\nCorpo\r\n"));
        assert!(!updated.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn notebook_groups_notes_by_all_tags_and_can_collapse_a_group() {
        let alpha = NotebookNote::parse(
            PathBuf::from("alpha.md"),
            "---\ntitle: Alpha\ntags: [rust, agent]\n---\nA",
        );
        let beta = NotebookNote::parse(
            PathBuf::from("beta.md"),
            "---\ntitle: Beta\ntags: [rust]\n---\nB",
        );
        let mut document =
            NotebookDocument::from_notes(PathBuf::from("notes.notebook"), vec![alpha, beta]);
        let groups = document.grouped_notes();
        assert_eq!(
            groups
                .iter()
                .find(|(tag, _)| tag == "rust")
                .map(|(_, notes)| notes.len()),
            Some(2)
        );
        assert_eq!(
            groups
                .iter()
                .find(|(tag, _)| tag == "agent")
                .map(|(_, notes)| notes.len()),
            Some(1)
        );
        document.toggle_tag_group("rust");
        assert!(document.collapsed_tags.iter().any(|tag| tag == "rust"));
    }

    #[test]
    fn panel_frontmatter_and_static_html_preview_are_parsed() {
        let panel = PanelDocument::parse(
            "---\ntitle: Status\nreload: false\n---\n<h1>Pronto</h1><script>secret()</script>",
        );
        assert_eq!(panel.title.as_deref(), Some("Status"));
        assert!(!panel.reload);
        assert!(panel.static_text().contains("Pronto"));
        assert!(!panel.static_text().contains("secret"));
    }

    #[test]
    fn panel_static_preview_shows_the_html_title_once_and_separates_blocks() {
        let repeated = PanelDocument::parse(
            "<head><title>Painel de teste</title></head><body><h1>Painel de teste</h1><p>Pronto</p></body>",
        );
        assert_eq!(repeated.static_text(), "Painel de teste\nPronto");
        let distinct = PanelDocument::parse("<title>Painel</title><h1>Estado</h1>");
        assert_eq!(distinct.static_text(), "Painel\n\nEstado");
    }
}
