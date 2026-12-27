use std::sync::Arc;
use uml_studio::{model::*, plantuml, scene::SceneCache, source_editor::Draft};

#[test]
fn cached_layout_keeps_attached_notes_aligned_after_resize_move_and_reorder() {
    let mut d = Diagram::new(DiagramKind::Class, "notes");
    let target = Node::new(NodeKind::Class, Point::new(100., 80.));
    let mut note = Node::new(NodeKind::Note, Point::default());
    note.sizing = SizeMode::Auto;
    note.note_attachment = Some(NoteAttachment {
        side: NoteSide::Right,
        targets: vec![target.id],
        after: None,
    });
    // The note can precede its target in storage order.
    d.nodes = vec![note, target];
    let mut cache = SceneCache::default();
    for step in 0..4 {
        let target = d
            .nodes
            .iter_mut()
            .find(|n| n.kind == NodeKind::Class)
            .unwrap();
        target.name.push_str(" very long classifier name");
        target.layout.pos.x += 30.;
        target.layout.pos.y += 20.;
        if step % 2 == 0 {
            d.nodes.reverse();
        }
        cache.reflow_changed(&mut d);
        let target = d.nodes.iter().find(|n| n.kind == NodeKind::Class).unwrap();
        let note = d.nodes.iter().find(|n| n.kind == NodeKind::Note).unwrap();
        assert_eq!(
            note.layout.pos.x,
            target.layout.pos.x + target.layout.size.x + 50.
        );
        assert_eq!(note.layout.pos.y, target.layout.pos.y);
        let drawing = cache.get(&d);
        d.view.pan.x += 10.;
        d.view.zoom += 0.1;
        let before = d.nodes.clone();
        cache.reflow_changed(&mut d);
        assert_eq!(d.nodes, before);
        assert!(Arc::ptr_eq(&drawing, &cache.get(&d)));
    }
}

#[test]
fn viewport_changes_preserve_source_drafts_and_still_detect_model_conflicts() {
    let source = "@startuml\n' keep this comment\nclass Example\n@enduml\n";
    let mut d = plantuml::parse(source).unwrap();
    let mut draft = Draft::from_text(source.into(), &d);
    draft.text.push_str("' unapplied edit\n");
    let text = draft.text.clone();
    for i in 1..10 {
        d.view.pan = Point::new(i as f32 * 15., -20.);
        d.view.zoom = 0.5 + i as f32 * 0.1;
        let generated = plantuml::generate(&d).unwrap();
        d.nodes[0].layout.pos.x += 15.;
        d.nodes[0].layout.size.x += 5.;
        assert_eq!(plantuml::generate(&d).unwrap(), generated);
        draft.synchronize(&d);
        assert_eq!(draft.text, text);
        assert!(draft.dirty());
        assert!(!draft.conflict);
    }
    d.nodes[0].name = "Changed".into();
    draft.synchronize(&d);
    assert!(draft.conflict);
    assert_eq!(draft.text, text);
}
