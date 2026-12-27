use std::collections::HashSet;
use uml_studio::{
    commands::Clipboard,
    document::Document,
    model::*,
    plantuml,
    scene::{self, Primitive},
    storage,
};
const STYLED: &str = include_str!("../example/styled_vehicle_usecase.puml");
fn note(d: &Diagram) -> &Node {
    d.nodes
        .iter()
        .find(|n| n.note_attachment.is_some())
        .unwrap()
}
fn key(d: &Diagram, id: Id) -> String {
    d.nodes
        .iter()
        .find(|n| n.id == id)
        .map(|n| {
            if n.note_attachment.is_some() {
                n.name.clone()
            } else {
                n.plantuml_alias.clone().unwrap_or_else(|| n.name.clone())
            }
        })
        .or_else(|| {
            d.sequence
                .participants
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.plantuml_alias.clone().unwrap_or_else(|| p.name.clone()))
        })
        .unwrap()
}
fn notes(d: &Diagram) -> Vec<String> {
    let mut result: Vec<_> = d
        .nodes
        .iter()
        .filter(|n| n.kind == NodeKind::Note)
        .map(|n| {
            format!(
                "{}|{:?}|{}|{:?}",
                n.name,
                n.note_attachment.as_ref().map(|a| a.side),
                n.note_attachment
                    .as_ref()
                    .map(|a| a
                        .targets
                        .iter()
                        .map(|id| key(d, *id))
                        .collect::<Vec<_>>()
                        .join(","))
                    .unwrap_or_default(),
                n.color
            )
        })
        .collect();
    result.sort();
    result
}
#[test]
fn reported_third_line_title_with_styles_package_and_notes_is_editable() {
    let d = plantuml::parse(STYLED).unwrap();
    assert_eq!(d.kind, DiagramKind::UseCase);
    assert_eq!(d.preamble.title, "SDV-OTA 차량 시스템 Use Case");
    assert_eq!(
        d.nodes.iter().filter(|n| n.kind == NodeKind::Actor).count(),
        2
    );
    assert_eq!(
        d.nodes.iter().filter(|n| n.kind == NodeKind::Note).count(),
        2
    );
    assert_eq!(
        d.nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Package)
            .count(),
        1
    );
    assert_eq!(d.relations.len(), 5);
    assert_eq!(note(&d).note_attachment.as_ref().unwrap().targets.len(), 1);
    assert!(note(&d).name.contains("업데이트 실패"));
    storage::validate_diagram(&d).unwrap();
    let generated = plantuml::generate(&d).unwrap();
    assert!(generated.contains("title SDV-OTA 차량 시스템 Use Case"));
    let reloaded = plantuml::parse(&generated).unwrap();
    assert_eq!(notes(&d), notes(&reloaded));
    assert_eq!(d.preamble, reloaded.preamble);
    let drawing = scene::build(&d);
    assert!(drawing.items.iter().any(
        |i| matches!(&i.primitive, Primitive::Text { text, .. } if text == &d.preamble.title)
    ));
    assert!(drawing.boxes.contains_key(&note(&d).id));
}
#[test]
fn styles_and_notes_survive_graphic_edit_save_and_reopen_in_the_same_puml() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("styled.puml");
    std::fs::write(&path, STYLED).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let styles = doc.diagram().preamble.styles.clone();
    let old_note = note(doc.diagram()).clone();
    doc.diagram_mut()
        .nodes
        .iter_mut()
        .find(|n| n.plantuml_alias.as_deref() == Some("Update"))
        .unwrap()
        .name = "안전한 업데이트".into();
    doc.diagram_mut()
        .nodes
        .iter_mut()
        .find(|n| n.id == old_note.id)
        .unwrap()
        .name = "그래픽에서 수정한 노트".into();
    let n = doc
        .diagram_mut()
        .nodes
        .iter_mut()
        .find(|n| n.id == old_note.id)
        .unwrap();
    n.sizing = SizeMode::Manual;
    n.layout = Layout::new(713., 337., 310., 130.);
    doc.save_to(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    for statement in &styles {
        assert!(text.contains(statement), "lost style: {statement}");
    }
    assert!(text.contains("title SDV-OTA"));
    assert!(text.contains("note right of Update"));
    let loaded = Document::open(&path).unwrap();
    assert_eq!(loaded.diagram().preamble.styles, styles);
    assert_eq!(note(loaded.diagram()).name, "그래픽에서 수정한 노트");
    assert_eq!(
        note(loaded.diagram()).layout,
        Layout::new(713., 337., 310., 130.)
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
#[test]
fn shared_headings_and_notes_work_for_all_four_diagram_types() {
    for (kind, body) in [
        (
            DiagramKind::UseCase,
            "actor A\nusecase U\nA -- U\nnote right of U : 유스케이스 노트\n",
        ),
        (DiagramKind::Class, "class A\nnote top of A : 클래스 노트\n"),
        (
            DiagramKind::Sequence,
            "participant A\nparticipant B\nA -> B : 실행\nnote right : 메시지 노트\n",
        ),
        (
            DiagramKind::StateMachine,
            "state A\n[*] --> A\nnote left of A : 상태 노트\n",
        ),
    ] {
        let source = format!(
            "@startuml\ntitle 테스트 제목\\n두 번째 줄\nskinparam backgroundColor #fafafa\n{body}@enduml\n"
        );
        let d = plantuml::parse(&source).unwrap();
        assert_eq!(d.kind, kind);
        assert_eq!(d.preamble.title, "테스트 제목\n두 번째 줄");
        storage::validate_diagram(&d).unwrap();
        let code = plantuml::generate(&d).unwrap();
        let second = plantuml::parse(&code).unwrap();
        assert_eq!(notes(&d), notes(&second));
        assert_eq!(d.preamble.title, second.preamble.title);
    }
}
#[test]
fn multiline_title_headers_legend_and_note_text_keep_utf8_and_reserved_words() {
    let source = "@startuml\ntitle\n차량 제목\nclass is only title text\nend title\nheader right\n검토 문서\nendheader\ncaption 한글 캡션\nfooter left 작성자\nlegend center\n안내\n클래스 아님\nendlegend\nactor A\nusecase U\nA -- U\nnote as N\nDon't remove this note.\n' this line is note content\nend note\nN .. U\n@enduml\n";
    let d = plantuml::parse(source).unwrap();
    assert_eq!(d.kind, DiagramKind::UseCase);
    assert!(d.preamble.title.contains("class is only title text"));
    let exported = plantuml::generate(&d).unwrap();
    let again = plantuml::parse(&exported).unwrap();
    assert_eq!(d.preamble, again.preamble);
    assert_eq!(notes(&d), notes(&again));
}
#[test]
fn nested_class_packages_and_note_links_preserve_structure_and_aliases() {
    let source = "@startuml\ntitle Class package\npackage \"서비스\" as P {\npackage \"내부\" as Q {\nclass A {\n+ run(): void\n}\nnote \"설명\" as N #LightBlue\n}\n}\nclass B\nA --> B : 호출\nN .. A\n@enduml\n";
    let d = plantuml::parse(source).unwrap();
    assert_eq!(d.kind, DiagramKind::Class);
    storage::validate_diagram(&d).unwrap();
    let a = d.nodes.iter().find(|n| n.name == "A").unwrap();
    let q = d
        .nodes
        .iter()
        .find(|n| n.plantuml_alias.as_deref() == Some("Q"))
        .unwrap();
    assert_eq!(a.boundary, Some(q.id));
    let output = plantuml::generate(&d).unwrap();
    let next = plantuml::parse(&output).unwrap();
    assert_eq!(
        next.nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Package)
            .count(),
        2
    );
    assert_eq!(notes(&d), notes(&next));
    storage::validate_diagram(&next).unwrap();
}
#[test]
fn sequence_message_notes_over_notes_and_implicit_participants_keep_event_references() {
    let source = "@startuml\ntitle 시퀀스\nAlice -> Bob : 요청\nnote right\n확인 중\nend note\nAlice <-- Bob : 완료\nnote over Alice, Bob #LightYellow : 전체 안내\n@enduml\n";
    let mut d = plantuml::parse(source).unwrap();
    assert_eq!(d.kind, DiagramKind::Sequence);
    assert_eq!(d.sequence.participants.len(), 2);
    assert_eq!(d.sequence.messages.len(), 2);
    assert_eq!(
        note(&d).note_attachment.as_ref().unwrap().after,
        Some(d.sequence.messages[0].id)
    );
    let before_notes: HashSet<_> = d.nodes.iter().map(|n| n.id).collect();
    let output = plantuml::generate(&d).unwrap();
    plantuml::apply(&mut d, &output.replace("요청", "새 요청")).unwrap();
    assert_eq!(before_notes, d.nodes.iter().map(|n| n.id).collect());
    for node in &d.nodes {
        let attachment = node.note_attachment.as_ref().unwrap();
        assert!(
            attachment
                .after
                .is_some_and(|id| d.sequence.messages.iter().any(|m| m.id == id))
        );
        assert!(
            attachment
                .targets
                .iter()
                .all(|id| d.sequence.participants.iter().any(|p| p.id == *id))
        );
    }
    let next = plantuml::parse(&plantuml::generate(&d).unwrap()).unwrap();
    assert_eq!(notes(&d), notes(&next));
    storage::validate_diagram(&d).unwrap();
}
#[test]
fn bad_common_syntax_has_original_locations_and_never_changes_good_model_or_file() {
    let mut d = plantuml::parse(STYLED).unwrap();
    for (source, line) in [
        ("@startuml\ntitle\nmissing end\n@enduml", 2),
        (
            "@startuml\nskinparam usecase {\nBackgroundColor red\n@enduml",
            4,
        ),
        (
            "@startuml\nactor A\nusecase U\nnote right of Missing : text\n@enduml",
            4,
        ),
        (
            "@startuml\nactor A\nnote right of A\nmissing end\n@enduml",
            3,
        ),
        ("@startuml\nactor A\nnote right of : bad\n@enduml", 3),
        ("@startuml\npackage {\n}\n@enduml", 2),
        ("@startuml\n!include https://example.com/remote\n@enduml", 2),
    ] {
        let before = d.clone();
        let error = plantuml::apply(&mut d, source).unwrap_err();
        assert_eq!(error.line, line, "{source}: {error}");
        assert_eq!(d, before);
    }
}
#[test]
fn unknown_styles_and_css_are_preserved_with_explicit_preview_warnings() {
    let source = "@startuml\ntitle 스타일\nskinparam SomeFutureSetting retained\n<style>\nroot {\n  FontName SomeFont\n}\n</style>\nactor A\nusecase U\nA -- U\n@enduml\n";
    let mut d = plantuml::parse(source).unwrap();
    let styles = d.preamble.styles.clone();
    assert_eq!(styles.len(), 2);
    assert!(!plantuml::style::resolve(&d.preamble).warnings.is_empty());
    d.nodes[0].name = "수정".into();
    let output = plantuml::generate(&d).unwrap();
    for style in styles {
        assert!(output.contains(&style));
    }
}
#[test]
fn supported_colors_and_title_size_are_used_by_scene_and_image_exports() {
    let source = "@startuml\ntitle Styled\nskinparam backgroundColor #f0f9ff\nskinparam titleFontSize 30\nskinparam ArrowColor #123456\nskinparam usecase {\nBackgroundColor #abcdef\nBorderColor #112233\nFontColor #445566\n}\nactor A\nusecase U\nA -- U\nnote right of U #LightYellow : Note\n@enduml\n";
    let d = plantuml::parse(source).unwrap();
    let drawing = scene::build(&d);
    assert_eq!(drawing.background, Some([240, 249, 255, 255]));
    let uc = d
        .nodes
        .iter()
        .find(|n| n.kind == NodeKind::UseCase)
        .unwrap();
    assert_eq!(drawing.styles[&uc.id].fill, Some([171, 205, 239, 255]));
    assert!(drawing.items.iter().any(|i| matches!(&i.primitive, Primitive::Text { text, size, .. } if text == "Styled" && *size == 30.)));
    let (svg, _, _) = scene::svg(&drawing, &scene::ExportOptions::default()).unwrap();
    for color in ["#f0f9ff", "#abcdef", "#112233", "#445566", "#123456"] {
        assert!(svg.contains(color), "missing {color}");
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("styled.png");
    scene::export_png(&drawing, &path, &scene::ExportOptions::default()).unwrap();
    assert!(std::fs::metadata(path).unwrap().len() > 100);
}
#[test]
fn quoted_multiline_names_are_not_misread_as_common_commands() {
    let source = "@startuml\nactor A\nusecase \"first\ntitle literal\nskinparam literal\nnote literal\nlast\" as U\nA -- U\n@enduml\n";
    let d = plantuml::parse(source).unwrap();
    assert!(d.preamble.title.is_empty());
    assert!(d.preamble.styles.is_empty());
    assert!(d.nodes.iter().any(|n| {
        n.name
            .contains("title literal\nskinparam literal\nnote literal")
    }));
}
#[test]
fn notes_copy_and_delete_with_valid_sequence_and_graph_attachment_references() {
    let mut d = plantuml::parse(
        "@startuml\nparticipant A\nparticipant B\nA -> B : hello\nnote over A, B : note\n@enduml",
    )
    .unwrap();
    let selected: HashSet<_> = d
        .nodes
        .iter()
        .map(|n| n.id)
        .chain(d.sequence.participants.iter().map(|p| p.id))
        .collect();
    Clipboard::copy(&d, &selected).paste(&mut d);
    storage::validate_diagram(&d).unwrap();
    assert_eq!(d.nodes.len(), 2);
    let id = d.sequence.participants[0].id;
    d.delete(&HashSet::from([id]));
    storage::validate_diagram(&d).unwrap();
}
#[test]
fn adding_an_attached_note_keeps_existing_note_identity_and_manual_layout() {
    let mut d = plantuml::parse(
        "@startuml\nactor A\nusecase U\nA -- U\nnote right of U : original\n@enduml",
    )
    .unwrap();
    let n = d
        .nodes
        .iter_mut()
        .find(|n| n.kind == NodeKind::Note)
        .unwrap();
    let id = n.id;
    n.sizing = SizeMode::Manual;
    n.layout.pos = Point::new(901., 123.);
    plantuml::apply(&mut d, "@startuml\nactor A\nusecase U\nA -- U\nnote right of U : inserted\nnote right of U : original\n@enduml").unwrap();
    let original = d.nodes.iter().find(|n| n.name == "original").unwrap();
    assert_eq!(original.id, id);
    assert_eq!(original.layout.pos, Point::new(901., 123.));
    assert_ne!(
        d.nodes.iter().find(|n| n.name == "inserted").unwrap().id,
        id
    );
}
#[test]
fn quoted_note_targets_named_start_and_whitespace_are_supported() {
    let source = "@startuml vehicle_review\ntitle 차량\nskinparam\tusecaseBackgroundColor\t#abcdef\nrectangle \"차량 시스템\" {\nusecase \"차량 운행\" as Drive\n}\nactor \"운전자\" as Driver\nDriver -- Drive\nnote right of \"차량 시스템\" : 시스템 노트\n@enduml\n";
    let d = plantuml::parse(source).unwrap();
    assert_eq!(d.preamble.document_name, "vehicle_review");
    let code = plantuml::generate(&d).unwrap();
    assert!(code.starts_with("@startuml vehicle_review\n"));
    let next = plantuml::parse(&code).unwrap();
    assert_eq!(d.preamble, next.preamble);
    assert_eq!(notes(&d), notes(&next));
    assert_eq!(
        plantuml::style::resolve(&d.preamble).shape("usecase").fill,
        Some([171, 205, 239, 255])
    );
}
#[test]
fn classifier_members_named_like_commands_are_not_stripped_and_quoted_arrows_are_not_events() {
    let source =
        "@startuml\nclass A {\ntitle description: String\nnote description: String\n}\n@enduml\n";
    let d = plantuml::parse(source).unwrap();
    assert!(d.preamble.title.is_empty());
    assert_eq!(d.nodes[0].attributes.len(), 2);
    let sequence = "@startuml\nparticipant \"->\" as A\nparticipant B\nA -> B : hello\nnote right of B : event\n@enduml\n";
    let d = plantuml::parse(sequence).unwrap();
    assert_eq!(
        note(&d).note_attachment.as_ref().unwrap().after,
        Some(d.sequence.messages[0].id)
    );
}
