use std::collections::HashSet;
use uml_studio::{commands::Clipboard, model::*, plantuml, source_editor::Draft, storage};
const VEHICLE: &str = include_str!("../example/sdv_vehicle_usecase.puml");
fn semantics(d: &Diagram) -> (Vec<String>, Vec<String>) {
    let key = |n: &Node| {
        format!(
            "{:?}|{}|{}",
            n.kind,
            n.name,
            n.boundary
                .map(|id| d.nodes.iter().find(|p| p.id == id).unwrap().name.clone())
                .unwrap_or_default()
        )
    };
    let mut nodes: Vec<_> = d.nodes.iter().map(key).collect();
    let mut relations: Vec<_> = d
        .relations
        .iter()
        .map(|r| {
            format!(
                "{}|{}|{:?}|{}|{:?}|{:?}",
                key(d.nodes.iter().find(|n| n.id == r.source).unwrap()),
                key(d.nodes.iter().find(|n| n.id == r.target).unwrap()),
                r.kind,
                r.name,
                r.source_navigation,
                r.target_navigation
            )
        })
        .collect();
    nodes.sort();
    relations.sort();
    (nodes, relations)
}
#[test]
fn vehicle_import_export_import_preserves_semantics() {
    let d = plantuml::parse(VEHICLE).unwrap();
    assert_eq!(
        d.nodes.iter().filter(|n| n.kind == NodeKind::Actor).count(),
        3
    );
    assert_eq!(
        d.nodes
            .iter()
            .filter(|n| n.kind == NodeKind::UseCase)
            .count(),
        13
    );
    assert_eq!(
        d.nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Boundary)
            .count(),
        1
    );
    assert_eq!(d.relations.len(), 18);
    assert!(
        d.relations
            .iter()
            .all(|r| r.kind == RelationKind::Association)
    );
    let boundary = d
        .nodes
        .iter()
        .find(|n| n.kind == NodeKind::Boundary)
        .unwrap();
    assert!(
        d.nodes
            .iter()
            .filter(|n| n.kind == NodeKind::UseCase)
            .all(|n| n.boundary == Some(boundary.id)
                && boundary.layout.contains(n.layout.pos)
                && boundary.layout.contains(Point::new(
                    n.layout.pos.x + n.layout.size.x,
                    n.layout.pos.y + n.layout.size.y
                )))
    );
    assert_eq!(
        d.nodes
            .iter()
            .find(|n| n.plantuml_alias.as_deref() == Some("UC01"))
            .unwrap()
            .name,
        "UC-01\n차량 시동 및 종료"
    );
    let mut project = Workspace::new("test", DiagramKind::UseCase, "test");
    project.diagrams = vec![d.clone()];
    project.validate().unwrap();
    let exported = plantuml::generate(&d).unwrap();
    assert_eq!(
        semantics(&d),
        semantics(&plantuml::parse(&exported).unwrap())
    );
}
#[test]
fn utf8_alias_comments_nested_packages_and_all_relationships() {
    let src = "\u{feff}@startuml\n' 한글 주석\n/' 여러\n줄 주석 '/\nactor \"운전자 \\\"A\\\"\" as 운전자\nactor Parent\npackage \"패키지\" as P {\nrectangle \"경계\" {\nusecase \"줄1\\n줄2\" as U\nusecase V\n}\n}\n운전자 --> U : \"이름: O'TA \\\\ 테스트\"\nU ..> V : <<include>> 확인\nV .> U : <<extend>>\nParent <|-- 운전자\n@enduml";
    let d = plantuml::parse(src).unwrap();
    assert_eq!(d.relations[0].name, "이름: O'TA \\ 테스트");
    assert_eq!(d.relations[1].name, "확인");
    assert_eq!(d.relations[2].kind, RelationKind::Extend);
    assert_eq!(
        d.nodes
            .iter()
            .find(|n| n.id == d.relations[3].source)
            .unwrap()
            .name,
        "운전자 \"A\""
    );
    assert_eq!(
        semantics(&d),
        semantics(&plantuml::parse(&plantuml::generate(&d).unwrap()).unwrap())
    );
}
#[test]
fn syntax_errors_are_located_and_never_change_good_model() {
    let mut good = plantuml::parse(VEHICLE).unwrap();
    for bad in [
        "",
        "@startuml\nactor A",
        "@startuml\nactor \"닫힘없음\n@enduml",
        "@startuml\nactor A\nactor A\n@enduml",
        "@startuml\nactor A\nA -- Missing\n@enduml",
        "@startuml\n}\n@enduml",
        "@startuml\n!include https://example.com/a\n@enduml",
        "@startuml\nskinparam foo\n@enduml",
        "@startuml\nusecase A\nusecase B\nA -- B\n@enduml",
        "@startuml\nactor A\n@enduml\nactor B",
        "@startuml\n/' bad",
        "@startuml\nactor A #red garbage\n@enduml",
    ] {
        let before = good.clone();
        let e = plantuml::apply(&mut good, bad).unwrap_err();
        assert!(e.line > 0 && e.column > 0 && !e.message.is_empty(), "{e:?}");
        assert_eq!(good, before);
    }
    let error = plantuml::parse("@startuml\nactor A\nA -- Missing\n@enduml").unwrap_err();
    assert_eq!((error.line, error.column), (3, 6));
}
#[test]
fn applying_source_preserves_ids_project_info_manual_layout_specs_and_routes() {
    let mut d = plantuml::parse(VEHICLE).unwrap();
    let node = d
        .nodes
        .iter_mut()
        .find(|n| n.plantuml_alias.as_deref() == Some("UC01"))
        .unwrap();
    node.layout = Layout::new(713., 449., 333., 120.);
    node.specification.goal = "보존할 명세".into();
    let before = node.clone();
    d.relations[0].waypoints = vec![Point::new(123., 456.)];
    let r = d.relations[0].clone();
    let d_id = d.id;
    let d_name = d.name.clone();
    plantuml::apply(&mut d, &VEHICLE.replace("차량 시동 및 종료", "수정된 시동")).unwrap();
    let after = d.nodes.iter().find(|n| n.id == before.id).unwrap();
    assert_eq!(after.layout, before.layout);
    assert_eq!(after.specification, before.specification);
    assert!(after.name.contains("수정된 시동"));
    assert_eq!(d.relations[0], r);
    assert_eq!((d.id, d.name.as_str()), (d_id, d_name.as_str()));
    assert!(
        d.nodes
            .iter()
            .filter_map(|n| n.boundary)
            .all(|parent| d.nodes.iter().any(|n| n.id == parent))
    );
}
#[test]
fn graphic_edit_and_copy_have_exportable_stable_identities() {
    let mut d = plantuml::parse(VEHICLE).unwrap();
    let id = d.nodes[0].id;
    d.nodes[0].name = "수정한 운전자".into();
    let clipboard = Clipboard::copy(&d, &HashSet::from([id]));
    clipboard.paste(&mut d);
    let exported = plantuml::generate(&d).unwrap();
    let imported = plantuml::parse(&exported).unwrap();
    assert_eq!(semantics(&d), semantics(&imported));
    assert_eq!(
        imported
            .nodes
            .iter()
            .filter(|n| n.name == "수정한 운전자")
            .count(),
        2
    );
    let old = d.clone();
    plantuml::apply(&mut d, &exported).unwrap();
    assert_eq!(
        d.nodes.iter().map(|n| n.id).collect::<Vec<_>>(),
        old.nodes.iter().map(|n| n.id).collect::<Vec<_>>()
    );
}

#[test]
fn draft_sync_protects_unapplied_text_and_failure_is_transactional() {
    let mut d = plantuml::parse(VEHICLE).unwrap();
    let mut draft = Draft::from_diagram(&d);
    d.nodes[0].name = "그래픽 변경".into();
    draft.synchronize(&d);
    assert!(draft.text.contains("그래픽 변경"));
    assert!(!draft.dirty());
    draft.text.push_str("bad\n");
    let text = draft.text.clone();
    d.nodes[0].name = "두 번째 변경".into();
    draft.synchronize(&d);
    assert_eq!(draft.text, text);
    assert!(draft.conflict);
    let before = d.clone();
    assert!(!draft.apply(&mut d));
    assert_eq!(d, before);
    assert!(draft.error.is_some());
    draft.refresh(&d);
    draft.text = draft.text.replace("두 번째 변경", "소스 변경");
    assert!(draft.apply(&mut d));
    assert!(!draft.dirty());
    assert_eq!(d.nodes[0].name, "소스 변경");
}
#[test]
fn export_refuses_unsupported_model_elements_or_relationship_metadata() {
    let mut d = plantuml::parse(VEHICLE).unwrap();
    d.relations[0].source_role = "role".into();
    assert!(plantuml::generate(&d).unwrap_err().contains("역할"));
    d.relations[0].source_role.clear();
    d.nodes.push(Node::new(NodeKind::Class, Point::default()));
    assert!(plantuml::generate(&d).unwrap_err().contains("미지원"));
}
#[test]
fn forward_references_reverse_arrows_and_generalization_cycles() {
    let d = plantuml::parse(
        "@startuml\nA <-- U : works\nU <.. V : <<extend>>\nactor A\nusecase U\nusecase V\n@enduml",
    )
    .unwrap();
    assert_eq!(d.relations[0].source_navigation, Navigability::Navigable);
    assert_eq!(
        d.nodes
            .iter()
            .find(|n| n.id == d.relations[1].source)
            .unwrap()
            .name,
        "V"
    );
    assert!(plantuml::parse("@startuml\nactor A\nactor B\nA --|> B\nB --|> A\n@enduml").is_err());
}

#[test]
fn class_subset_members_relationships_edit_and_roundtrip() {
    let src = "@startuml\ninterface 서비스 {\n+ run(x: int): bool\n}\nabstract class Base {\n- id: String = initial\n+ {static} count: int\n+ {abstract} run(x: int): bool\n}\nclass Impl\nenum Mode {\nREADY\nDONE\n}\nImpl --|> Base\nImpl ..|> 서비스 : 구현\nImpl o-- Mode\nBase *-- Mode\nImpl ..> Mode\n@enduml";
    let mut d = plantuml::parse(src).unwrap();
    assert_eq!(d.kind, DiagramKind::Class);
    assert_eq!(d.nodes.len(), 4);
    assert_eq!(d.relations.len(), 5);
    let base = d.nodes.iter().find(|n| n.name == "Base").unwrap();
    assert!(base.attributes[1].is_static);
    assert!(base.methods[0].is_abstract);
    let method_id = base.methods[0].id;
    let node_id = base.id;
    let exported = plantuml::generate(&d).unwrap();
    let imported = plantuml::parse(&exported).unwrap();
    assert_eq!(semantics(&d), semantics(&imported));
    let member_semantics = |d: &Diagram| {
        d.nodes
            .iter()
            .flat_map(|n| {
                n.attributes.iter().chain(&n.methods).map(|m| {
                    (
                        m.name.clone(),
                        m.type_name.clone(),
                        m.parameters.clone(),
                        m.is_static,
                        m.is_abstract,
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(member_semantics(&d), member_semantics(&imported));
    plantuml::apply(&mut d, &exported.replace("run", "execute")).unwrap();
    assert_eq!(
        d.nodes.iter().find(|n| n.id == node_id).unwrap().methods[0].id,
        method_id
    );
    assert_eq!(
        d.nodes.iter().find(|n| n.id == node_id).unwrap().methods[0].name,
        "execute"
    );
}
#[test]
fn sequence_subset_preserves_message_order_kinds_names_and_ids() {
    let src = "@startuml\nactor \"운전자\" as D\nparticipant \"차량\" as V\nD -> V : 시동\nV ->> V : 자기 호출\nV --> D : 완료\\n안내\n@enduml";
    let mut d = plantuml::parse(src).unwrap();
    assert_eq!(d.kind, DiagramKind::Sequence);
    assert_eq!(d.sequence.messages.len(), 3);
    let exported = plantuml::generate(&d).unwrap();
    let imported = plantuml::parse(&exported).unwrap();
    let semantics = |d: &Diagram| {
        d.sequence
            .messages
            .iter()
            .map(|m| {
                (
                    d.sequence
                        .participants
                        .iter()
                        .find(|p| p.id == m.source)
                        .unwrap()
                        .name
                        .clone(),
                    d.sequence
                        .participants
                        .iter()
                        .find(|p| p.id == m.target)
                        .unwrap()
                        .name
                        .clone(),
                    m.kind,
                    m.text.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(semantics(&d), semantics(&imported));
    let ids: Vec<_> = d.sequence.messages.iter().map(|m| m.id).collect();
    plantuml::apply(&mut d, &exported.replace("시동", "정지")).unwrap();
    assert_eq!(
        d.sequence.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
        ids
    );
    assert_eq!(d.sequence.messages[0].text, "정지");
    d.sequence
        .participants
        .iter_mut()
        .for_each(|p| p.actor = true);
    assert_eq!(
        plantuml::parse(&plantuml::generate(&d).unwrap())
            .unwrap()
            .kind,
        DiagramKind::Sequence
    );
}
#[test]
fn flat_state_machine_is_editable_valid_and_roundtrips() {
    let src = "@startuml\nstate \"대기\" as Idle\nstate \"운행\" as Running\n[*] --> Idle\nIdle --> Running : 시동 [배터리 정상] / 시작\nRunning --> Running : 주행\nRunning --> [*] : 종료\n@enduml";
    let mut d = plantuml::parse(src).unwrap();
    assert_eq!(d.kind, DiagramKind::StateMachine);
    assert_eq!(d.nodes.len(), 4);
    assert_eq!(d.relations.len(), 4);
    let exported = plantuml::generate(&d).unwrap();
    assert_eq!(
        semantics(&d),
        semantics(&plantuml::parse(&exported).unwrap())
    );
    let ids: HashSet<_> = d.nodes.iter().map(|n| n.id).collect();
    plantuml::apply(&mut d, &exported.replace("대기", "준비")).unwrap();
    assert_eq!(d.nodes.iter().map(|n| n.id).collect::<HashSet<_>>(), ids);
    let drawing = uml_studio::scene::build(&d);
    assert_eq!(drawing.boxes.len(), 4);
    let mut p = Workspace::new("states", DiagramKind::StateMachine, "states");
    p.diagrams = vec![d];
    p.validate().unwrap();
}
#[test]
fn extensions_reject_unsupported_constructs_without_partial_application() {
    for (kind, bad) in [
        (
            DiagramKind::Class,
            "@startuml\nclass A {\nmissing type\n}\n@enduml",
        ),
        (
            DiagramKind::Sequence,
            "@startuml\nparticipant A\nactivate A\n@enduml",
        ),
        (
            DiagramKind::StateMachine,
            "@startuml\nstate A {\nstate B\n}\n@enduml",
        ),
    ] {
        let mut d = Diagram::new(kind, "keep");
        let before = d.clone();
        assert!(plantuml::apply(&mut d, bad).is_err());
        assert_eq!(d, before);
    }
}

#[test]
fn standard_labels_unicode_escapes_and_literal_escape_text_roundtrip() {
    let mut d = plantuml::parse("@startuml\nactor A\nusecase U\nA -- U : hello\n@enduml").unwrap();
    d.nodes[0].name = "따옴표 \" <U+0022> \\n 한글".into();
    d.relations[0].name = "라벨 \" O'TA <U+0027> \\n\n다음 줄".into();
    let exported = plantuml::generate(&d).unwrap();
    assert!(exported.contains(": 라벨 <U+0022> O<U+0027>TA"));
    assert_eq!(
        semantics(&d),
        semantics(&plantuml::parse(&exported).unwrap())
    );
    let parsed =
        plantuml::parse("@startuml\nactor A\nusecase U\nA -- U : <U+D55C><U+AE00>\n@enduml")
            .unwrap();
    assert_eq!(parsed.relations[0].name, "한글");
    let parsed = plantuml::parse(
        "@startuml\nactor A\nusecase U\nA -- U : O'TA /' comment '/ update\n@enduml",
    )
    .unwrap();
    assert_eq!(parsed.relations[0].name, "O'TA  update");
    d.relations[0].name = "  앞뒤 공백  ".into();
    assert_eq!(
        semantics(&d),
        semantics(&plantuml::parse(&plantuml::generate(&d).unwrap()).unwrap())
    );
}
#[test]
fn adding_members_and_messages_does_not_steal_existing_reference_ids() {
    let mut d = plantuml::parse("@startuml\nclass A {\n+ original(): void\n}\n@enduml").unwrap();
    let original = d.nodes[0].methods[0].id;
    plantuml::apply(
        &mut d,
        "@startuml\nclass A {\n+ inserted(): void\n+ original(): void\n}\n@enduml",
    )
    .unwrap();
    assert_eq!(d.nodes[0].methods[1].id, original);
    assert_ne!(d.nodes[0].methods[0].id, original);
    let mut d =
        plantuml::parse("@startuml\nparticipant A\nparticipant B\nA -> B : original\n@enduml")
            .unwrap();
    let original = d.sequence.messages[0].id;
    plantuml::apply(
        &mut d,
        "@startuml\nparticipant A\nparticipant B\nA -> B : inserted\nA -> B : original\n@enduml",
    )
    .unwrap();
    assert_eq!(d.sequence.messages[1].id, original);
    assert_ne!(d.sequence.messages[0].id, original);
}
#[test]
fn puml_file_export_and_import_and_modifier_positions() {
    let d = plantuml::parse(VEHICLE).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vehicle.puml");
    storage::atomic_write(&path, plantuml::generate(&d).unwrap().as_bytes()).unwrap();
    let imported = plantuml::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(semantics(&d), semantics(&imported));
    let d = plantuml::parse(
        "@startuml\nclass A {\n{static} + first: int\n+ {abstract} run(): void\n}\n@enduml",
    )
    .unwrap();
    assert_eq!(d.nodes[0].attributes[0].name, "first");
    assert!(d.nodes[0].attributes[0].is_static);
    assert!(d.nodes[0].methods[0].is_abstract);
}
#[test]
fn source_dialect_selection_and_export_failure_can_be_discarded() {
    let source = "@startuml\nactor A\nactor B\nA -> B : message\n@enduml";
    assert_eq!(plantuml::parse(source).unwrap().kind, DiagramKind::Sequence);
    assert_eq!(
        plantuml::parse_as("@startuml\n@enduml", DiagramKind::Class)
            .unwrap()
            .kind,
        DiagramKind::Class
    );
    let mut d = plantuml::parse(VEHICLE).unwrap();
    let mut draft = Draft::from_diagram(&d);
    draft.text.push_str("' my draft");
    d.nodes.push(Node::new(NodeKind::Class, Point::default()));
    draft.synchronize(&d);
    assert!(draft.dirty() && draft.conflict);
    draft.refresh(&d);
    assert!(draft.dirty());
    assert!(draft.generation_error.is_some());
}
#[test]
fn every_bundled_puml_example_validates_and_can_be_saved_as_a_project() {
    for source in [
        include_str!("../example/basic_class.puml"),
        include_str!("../example/basic_sequence.puml"),
        include_str!("../example/basic_state.puml"),
    ] {
        let d = plantuml::parse(source).unwrap();
        let mut p = Workspace::new("example", d.kind, "example");
        p.diagrams = vec![d.clone()];
        p.validate().unwrap();
        assert_eq!(
            plantuml::parse(&plantuml::generate(&d).unwrap())
                .unwrap()
                .kind,
            d.kind
        );
    }
    let mut d = Diagram::new(DiagramKind::Class, "invalid member");
    let mut class = Node::new(NodeKind::Class, Point::default());
    class.methods.push(Member {
        name: String::new(),
        ..Member::default()
    });
    d.nodes.push(class);
    assert!(plantuml::generate(&d).is_err());
}
