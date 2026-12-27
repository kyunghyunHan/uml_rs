use uml_studio::{document::Document, model::*, plantuml, presentation, storage};
const VEHICLE: &str = include_str!("../example/sdv_vehicle_usecase.puml");
fn vehicle() -> Document {
    Document::from_diagram(plantuml::parse(VEHICLE).unwrap())
}
#[test]
fn one_puml_preserves_editable_semantics_layout_size_route_and_view() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("차량 설계.puml");
    let mut doc = vehicle();
    doc.diagram_mut().nodes[0].layout = Layout::new(813., 97., 360., 160.);
    doc.diagram_mut().relations[0].route_mode = RouteMode::Orthogonal;
    doc.diagram_mut().relations[0].waypoints = vec![Point::new(333., 444.)];
    doc.diagram_mut().relations[0].source_port = ConnectionPoint::centered(PortSide::Bottom);
    doc.diagram_mut().view = View {
        pan: Point::new(-31., 72.),
        zoom: 0.7,
    };
    let before = doc.workspace.clone();
    doc.save_to(&path).unwrap();
    assert!(!doc.dirty());
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("@startuml"));
    assert!(
        text.contains("actor")
            && text.contains("usecase")
            && text.contains("' @uml-studio-layout ")
    );
    assert!(plantuml::parse(&text).is_ok());
    let loaded = Document::open(&path).unwrap();
    assert!(!loaded.source.text.contains("@uml-studio-layout"));
    assert!(!loaded.dirty());
    assert_eq!(
        loaded.diagram().nodes[0].layout,
        before.diagrams[0].nodes[0].layout
    );
    assert_eq!(
        loaded.diagram().relations[0].waypoints,
        before.diagrams[0].relations[0].waypoints
    );
    assert_eq!(
        loaded.diagram().relations[0].source_port,
        before.diagrams[0].relations[0].source_port
    );
    assert_eq!(loaded.diagram().view, before.diagrams[0].view);
    assert_eq!(
        plantuml::generate(loaded.diagram()).unwrap(),
        plantuml::generate(&before.diagrams[0]).unwrap()
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
#[test]
fn all_bundled_examples_open_edit_save_and_reopen_as_native_files() {
    let dir = tempfile::tempdir().unwrap();
    for (i, source) in [
        VEHICLE,
        include_str!("../example/basic_class.puml"),
        include_str!("../example/basic_sequence.puml"),
        include_str!("../example/basic_state.puml"),
    ]
    .into_iter()
    .enumerate()
    {
        let path = dir.path().join(format!("{i}.puml"));
        std::fs::write(&path, source).unwrap();
        let mut doc = Document::open(&path).unwrap();
        let kind = doc.diagram().kind;
        doc.source.text.push_str("\n' A comment retained exactly\n");
        doc.save_to(&path).unwrap();
        let reopened = Document::open(&path).unwrap();
        assert_eq!(reopened.diagram().kind, kind);
        assert!(
            reopened
                .source
                .text
                .contains("' A comment retained exactly")
        );
        assert!(!reopened.dirty());
    }
}
#[test]
fn save_applies_valid_source_but_rejects_invalid_source_without_touching_file_or_good_model() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vehicle.puml");
    let mut doc = vehicle();
    doc.save_to(&path).unwrap();
    doc.source.text = doc.source.text.replace("차량 시동 및 종료", "수정한 시동");
    doc.save_to(&path).unwrap();
    assert!(
        doc.diagram()
            .nodes
            .iter()
            .any(|n| n.name.contains("수정한 시동"))
    );
    let bytes = std::fs::read(&path).unwrap();
    let before = doc.workspace.clone();
    doc.source.text.push_str("unsupported statement\n");
    assert!(doc.save_to(&path).is_err());
    assert_eq!(doc.workspace, before);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(doc.source.error.is_some() && doc.dirty());
}
#[test]
fn external_changes_and_missing_files_are_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vehicle.puml");
    let mut initial = vehicle();
    initial.save_to(&path).unwrap();
    let mut first = Document::open(&path).unwrap();
    let mut second = Document::open(&path).unwrap();
    first.source.text.push_str("\n' first\n");
    first.save_to(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    second.source.text.push_str("\n' second\n");
    assert!(second.save_to(&path).unwrap_err().contains("변경"));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(second.dirty());
    std::fs::remove_file(&path).unwrap();
    assert!(first.save_to(&path).is_err());
    assert!(!path.exists());
}
#[test]
fn lock_and_failed_export_do_not_replace_valid_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vehicle.puml");
    let mut doc = vehicle();
    doc.save_to(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let lock = dir.path().join("vehicle.puml.lock");
    std::fs::write(&lock, "other instance").unwrap();
    doc.source.text.push_str("\n' change\n");
    assert!(doc.save_to(&path).is_err());
    assert!(lock.exists());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    std::fs::remove_file(lock).unwrap();
    doc.source.text = plantuml::generate(doc.diagram()).unwrap();
    doc.diagram_mut()
        .nodes
        .push(Node::new(NodeKind::Class, Point::default()));
    assert!(doc.save_to(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
#[test]
fn source_graph_conflicts_require_explicit_resolution() {
    let mut doc = vehicle();
    let before = doc.diagram().clone();
    doc.source.text.push_str("\n' source change\n");
    doc.diagram_mut().nodes[0].name = "graphic change".into();
    doc.source.synchronize(&doc.workspace.diagrams[0]);
    assert!(doc.source.conflict);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("conflict.puml");
    assert!(doc.save_to(&path).is_err());
    assert!(!path.exists());
    doc.source.refresh(&doc.workspace.diagrams[0]);
    doc.save_to(&path).unwrap();
    assert!(doc.source.text.contains("graphic change"));
    assert_ne!(before.nodes[0].name, doc.diagram().nodes[0].name);
}
#[test]
fn layout_comment_is_optional_validated_and_contains_no_model_payload() {
    let d = plantuml::parse(VEHICLE).unwrap();
    let text = presentation::attach(VEHICLE, &d).unwrap();
    assert_eq!(presentation::strip(&text), VEHICLE);
    let record = text
        .lines()
        .find(|l| l.starts_with("' @uml-studio-layout "))
        .unwrap();
    assert!(
        !record.contains("차량 시동")
            && !record.contains("attributes")
            && !record.contains("methods")
    );
    let mut good = d.clone();
    let bad = text.replace("\"zoom\":1.0", "\"zoom\":0.0");
    assert!(presentation::restore(&bad, &mut good).is_err());
    assert_eq!(good, d);
    assert!(presentation::restore(&(text.clone() + record + "\n"), &mut good).is_err());
    let mut parsed = plantuml::parse(VEHICLE).unwrap();
    presentation::restore(VEHICLE, &mut parsed).unwrap();
}
#[test]
fn invalid_encoding_formats_size_and_source_model_mismatch_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.puml");
    std::fs::write(&path, [0xff, 0xfe]).unwrap();
    assert!(storage::load(&path).is_err());
    std::fs::write(&path, "{\"diagrams\":[]}").unwrap();
    assert!(storage::load(&path).is_err());
    std::fs::write(&path, vec![b' '; 8 * 1024 * 1024 + 1]).unwrap();
    assert!(storage::load(&path).is_err());
    let wrong = dir.path().join("test.json");
    std::fs::write(&wrong, VEHICLE).unwrap();
    assert!(storage::load(&wrong).is_err());
    let d = plantuml::parse(VEHICLE).unwrap();
    assert!(storage::save(&path, "@startuml\n@enduml", &d, None).is_err());
}
#[test]
fn source_only_changes_save_without_losing_comments_or_formatting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vehicle.puml");
    std::fs::write(&path, VEHICLE).unwrap();
    let mut doc = Document::open(&path).unwrap();
    doc.source.text = doc
        .source
        .text
        .replace("actor \"Driver\"", "' explanation\nactor    \"Driver\"");
    let expected = doc.source.text.clone();
    doc.save_to(&path).unwrap();
    assert_eq!(Document::open(&path).unwrap().source.text, expected);
}
#[test]
fn saved_return_only_actor_sequence_restores_its_explicit_kind() {
    let source = "@startuml\nactor A\nactor B\nA --> B : return\n@enduml\n";
    let mut doc = Document::new(DiagramKind::Sequence);
    doc.source.text = source.into();
    doc.source_kind = Some(DiagramKind::Sequence);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("return.puml");
    doc.save_to(&path).unwrap();
    assert_eq!(
        Document::open(&path).unwrap().diagram().kind,
        DiagramKind::Sequence
    );
}
#[test]
fn applying_and_undoing_once_restores_the_previous_graph() {
    let mut doc = vehicle();
    let name = doc.diagram().nodes[0].name.clone();
    doc.begin_frame();
    let before = doc.workspace.clone();
    doc.source.text = doc.source.text.replace("Driver\"", "Renamed Driver\"");
    assert!(doc.apply());
    doc.record_frame(before);
    doc.commit();
    assert_eq!(doc.diagram().nodes[0].name, "Renamed Driver");
    doc.undo();
    assert_eq!(doc.diagram().nodes[0].name, name);
    assert!(!doc.history.can_undo());
    doc.redo();
    assert_eq!(doc.diagram().nodes[0].name, "Renamed Driver");
}
#[test]
fn layout_marker_inside_a_multiline_name_is_preserved_as_text() {
    let source = "@startuml\nusecase \"first line\n' @uml-studio-layout this is a name, not data\nlast line\" as U\n@enduml\n";
    let d = plantuml::parse(source).unwrap();
    let serialized = presentation::attach(source, &d).unwrap();
    assert_eq!(presentation::strip(&serialized), source);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("multiline.puml");
    std::fs::write(&path, serialized).unwrap();
    let doc = Document::open(&path).unwrap();
    assert!(
        doc.diagram().nodes[0]
            .name
            .contains("this is a name, not data")
    );
    assert_eq!(doc.source.text, source);
}
#[test]
fn external_diagram_kind_change_ignores_stale_layout_without_changing_new_semantics() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("changed.puml");
    let mut doc = vehicle();
    doc.save_to(&path).unwrap();
    let content = std::fs::read_to_string(&path).unwrap();
    let metadata = content
        .lines()
        .find(|l| l.starts_with("' @uml-studio-layout "))
        .unwrap();
    let changed = format!(
        "{}\n{metadata}\n",
        include_str!("../example/basic_class.puml")
    );
    std::fs::write(&path, changed).unwrap();
    let doc = Document::open(&path).unwrap();
    assert_eq!(doc.diagram().kind, DiagramKind::Class);
    assert_eq!(doc.diagram().nodes.len(), 2);
}
