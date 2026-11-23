use gsh_core::workspace::{Workspace, WorkspaceList};

fn list() -> WorkspaceList {
    WorkspaceList::new(vec![
        Workspace::from_path("a", "/tmp/a"),
        Workspace::from_path("b", "/tmp/b"),
        Workspace::from_path("c", "/tmp/c"),
    ])
}

#[test]
fn rename_trims_and_rejects_empty() {
    let mut l = list();
    assert!(l.rename(1, "  Novo nome "));
    assert_eq!(l.items()[1].name, "Novo nome");
    assert!(!l.rename(1, "   "));
    assert!(!l.rename(9, "x"));
    assert_eq!(l.items()[1].name, "Novo nome");
}

#[test]
fn color_is_set_masked_and_cleared() {
    let mut l = list();
    assert!(l.set_color(0, Some(0xFF12_3456)));
    assert_eq!(l.items()[0].color, Some(0x12_3456));
    assert!(l.set_color(0, None));
    assert_eq!(l.items()[0].color, None);
    assert!(!l.set_color(9, Some(1)));
}

#[test]
fn remove_keeps_selection_on_the_same_workspace() {
    let mut l = list();
    l.select(2);
    assert_eq!(l.remove(0).unwrap().id, "a");
    assert_eq!(l.items().len(), 2);
    assert_eq!(l.active().unwrap().id, "c");
}

#[test]
fn removing_the_selected_one_moves_to_a_neighbour() {
    let mut l = list();
    l.select(2);
    l.remove(2);
    assert_eq!(l.active().unwrap().id, "b");
    l.select(0);
    l.remove(0);
    assert_eq!(l.active().unwrap().id, "b");
}

#[test]
fn the_last_workspace_cannot_be_removed() {
    let mut l = WorkspaceList::new(vec![Workspace::from_path("a", "/tmp/a")]);
    assert!(l.remove(0).is_none());
    assert_eq!(l.items().len(), 1);
    assert!(list().remove(9).is_none());
}
