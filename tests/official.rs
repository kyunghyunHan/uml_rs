//! Small adaptations of the examples at https://plantuml.com/ (see README).
use uml_studio::{document::Document, model::DiagramKind, official};

// Explicit opt-in keeps the native suite usable without a JVM.
#[test]
#[ignore = "requires Java and scripts/install-plantuml.sh"]
fn official_diagram_families() {
    let cases = [
        (
            "usecase",
            r#"@startuml
left to right direction
skinparam nodesep 50
actor Driver
rectangle Vehicle {
  rectangle Controls {
    usecase "Start" as A
    usecase "Check" as B
    usecase "Recover" as C
    A -[hidden]down- C
    A ..> B : <<include>>
    C ..> B : <<extend>>
  }
}
Driver -right-> A
Driver -up-> C
note right of B : Check battery
@enduml"#,
        ),
        (
            "class",
            r#"@startuml
namespace Core {
class A <<service>> {
  - id : int
  + run()
}
class B
class C
interface I
A "1" *-- "many" B
B o-- C
A ..|> I
B --|> A
C ..> I
}
@enduml"#,
        ),
        (
            "sequence",
            "@startuml\nAlice -> Bob : request\nactivate Bob\nalt OK\nBob --> Alice : yes\nelse error\nBob --> Alice : no\nend\ndeactivate Bob\n@enduml",
        ),
        (
            "activity",
            "@startuml\nstart\n:Read data;\nif (valid?) then (yes)\n:Save;\nendif\nstop\n@enduml",
        ),
        (
            "state",
            "@startuml\n[*] --> Active\nstate Active {\n[*] --> Ready\nReady --> Busy\n}\n@enduml",
        ),
        ("component", "@startuml\n[Browser] -left-> [API]\n@enduml"),
        (
            "deployment",
            "@startuml\nnode Server {\nartifact Web\n}\ndatabase DB\nWeb --> DB\n@enduml",
        ),
        (
            "object",
            "@startuml\nobject User {\n name = Kim\n}\nobject Car\nUser -- Car\n@enduml",
        ),
        (
            "package",
            "@startuml\npackage Client {\nclass Screen\n}\npackage Server {\nclass Service\n}\nScreen ..> Service\n@enduml",
        ),
        (
            "timing",
            "@startuml\nrobust \"Web Browser\" as WB\n@0\nWB is Idle\n@100\nWB is Busy\n@enduml",
        ),
        ("mindmap", "@startmindmap\n* Root\n** Branch\n@endmindmap"),
        ("json", "@startjson\n{\"key\": 1}\n@endjson"),
        (
            "macro",
            "@startuml\n!$who = \"Client\"\n!procedure $send($name)\n$name -> Server : hello\n!endprocedure\n$send($who)\n@enduml",
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for (name, source) in cases {
        match official::render(source) {
            Ok(r) => {
                eprintln!("{name}: {}, {} targets", r.kind, r.target_count());
                let svg = dir.path().join("out.svg");
                r.export(&svg, true).unwrap();
                let xml = std::fs::read_to_string(svg).unwrap();
                if xml.contains("An error has occurred")
                    || xml.contains("Syntax Error")
                    || !xml.contains("<text")
                {
                    failures.push(name);
                }
                if name == "usecase" && r.target_count() == 0 {
                    failures.push(name);
                }
                let png = dir.path().join("out.png");
                r.export(&png, false).unwrap();
                assert!(std::fs::metadata(png).unwrap().len() > 150);
            }
            Err(e) => {
                eprintln!("{name}: {e}");
                failures.push(name);
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
#[test]
#[ignore = "requires Java and scripts/install-plantuml.sh"]
fn automatic_fallback_preserves_source_and_detects_errors() {
    let mut doc = Document::new(DiagramKind::UseCase);
    let source = "@startuml\nstart\n:검증;\nstop\n@enduml\n";
    doc.source.text = source.into();
    assert!(doc.apply(), "{:?}", doc.source.error);
    assert!(doc.official.is_some());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flow.puml");
    doc.save_to(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    let mut reopened = Document::open(&path).unwrap();
    assert!(reopened.official.is_some());
    reopened.source.text = "\n' comment\n@startuml\nstart\n    invalid line\n@enduml".into();
    assert!(reopened.save_to(&path).is_err());
    let e = reopened.source.error.unwrap();
    assert_eq!((e.line, e.column), (5, 5), "{e}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    assert!(reopened.official.is_some());
}

#[test]
fn nested_boundaries_grow_after_reconciling_manual_layout() {
    use uml_studio::{
        model::{NodeKind, Point},
        plantuml,
    };
    let source = "@startuml\nactor Driver\nrectangle Vehicle {\nrectangle Safety {\nusecase Start\n}\n}\nDriver -- Start\n@enduml";
    let mut d = plantuml::parse(source).unwrap();
    let child = d
        .nodes
        .iter_mut()
        .find(|n| n.kind == NodeKind::UseCase)
        .unwrap();
    child.layout.pos = Point::new(1500., 900.);
    let id = child.id;
    plantuml::apply(
        &mut d,
        &source.replace("usecase Start", "usecase Start\nusecase Stop"),
    )
    .unwrap();
    assert_eq!(
        d.nodes.iter().find(|n| n.id == id).unwrap().layout.pos,
        Point::new(1500., 900.)
    );
    for _ in 0..2 {
        for n in &d.nodes {
            if let Some(parent) = n.boundary {
                let bounds = d.nodes.iter().find(|p| p.id == parent).unwrap().layout;
                assert!(bounds.contains(n.layout.pos));
                assert!(bounds.contains(Point::new(
                    n.layout.pos.x + n.layout.size.x,
                    n.layout.pos.y + n.layout.size.y
                )));
            }
        }
        plantuml::rearrange(&mut d);
    }
}

#[test]
#[ignore = "requires Java and scripts/install-plantuml.sh"]
fn hidden_direction_at_line_24_and_return_to_object_editing() {
    let native = "@startuml\nactor Driver\nrectangle Vehicle {\n    usecase Start\n    usecase Stop\n}\nDriver -- Start\n@enduml";
    let mut doc = Document::new(DiagramKind::UseCase);
    doc.source.text = native.into();
    assert!(doc.apply());
    let id = doc.diagram().nodes[0].id;
    let text = native.replace(
        "\n}",
        &format!(
            "\n{}    Start -[hidden]down- Stop\n}}",
            "    ' comment\n".repeat(18)
        ),
    );
    assert!(text.lines().nth(23).unwrap().starts_with("    Start"));
    assert!(uml_studio::plantuml::parse(&text).is_err());
    doc.source.text = text;
    assert!(doc.apply(), "{:?}", doc.source.error);
    assert!(doc.official.as_ref().unwrap().target_count() > 0);
    doc.source.text = native.into();
    assert!(doc.apply_native(false));
    assert!(doc.official.is_none());
    assert_eq!(doc.diagram().nodes[0].id, id);
}

#[test]
fn rejects_extra_pages_and_trailing_statements() {
    for text in [
        "@startuml\nA -> B\nnewpage\nB -> C\n@enduml",
        "@startuml\nA -> B\n@enduml\ninvalid",
    ] {
        assert!(official::render(text).is_err());
    }
}

#[test]
#[ignore = "requires Java and scripts/install-plantuml.sh"]
fn editor_switches_to_official_after_shortcut_and_back_to_objects() {
    use eframe::{App, egui};
    use std::time::{Duration, Instant};
    let ctx = egui::Context::default();
    let mut app = uml_studio::app::UmlApp::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.set_diagram(uml_studio::plantuml::parse("@startuml\nactor Driver\n@enduml").unwrap());
    let frame = |app: &mut uml_studio::app::UmlApp, pressed: Option<bool>| {
        let modifiers = egui::Modifiers::COMMAND;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440., 920.),
            )),
            modifiers,
            events: pressed
                .into_iter()
                .map(|pressed| egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                })
                .collect(),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            app.update(ctx, &mut eframe::Frame::_new_kittest())
        });
    };
    frame(&mut app, None);
    app.documents[0].source.text = "@startuml\nstart\n:Run;\nstop\n@enduml".into();
    frame(&mut app, Some(true));
    frame(&mut app, Some(false));
    let start = Instant::now();
    while app.documents[0].official.is_none() {
        assert!(
            app.documents[0].source.error.is_none(),
            "{:?}",
            app.documents[0].source.error
        );
        assert!(start.elapsed() < Duration::from_secs(35));
        std::thread::sleep(Duration::from_millis(50));
        frame(&mut app, None);
    }
    assert_eq!(app.documents[0].official.as_ref().unwrap().kind, "ACTIVITY");
    frame(&mut app, None);
    app.documents[0].source.text = "@startuml\nactor User\n@enduml".into();
    assert!(app.documents[0].apply_native(false));
    frame(&mut app, None);
    assert_eq!(app.documents[0].diagram().nodes[0].name, "User");
}

#[test]
#[ignore = "requires Java and scripts/install-plantuml.sh"]
fn constraint_view_rebuilds_svg_without_modifying_source() {
    let source = "@startuml\nleft to right direction\nactor User\nrectangle Hub {\nusecase First\nusecase Next\nFirst -[hidden]down- Next\n}\nUser -right- First\nNext .up.> First : <<extend>>\nNext ..> First : <<extend>>\n@enduml\n";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.puml");
    let svg = dir.path().join("test.svg");
    std::fs::write(&path, source).unwrap();
    let mut d = Document::open(&path).unwrap();
    fn x(svg: &str, label: &str) -> f32 {
        let dom = roxmltree::Document::parse(svg).unwrap();
        let node = dom
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(label))
            .unwrap();
        node.attribute("transform")
            .unwrap()
            .strip_prefix("translate(")
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap()
    }
    let r = d.official.as_mut().unwrap();
    assert!(r.is_compact());
    r.export(&svg, true).unwrap();
    let first = std::fs::read_to_string(&svg).unwrap();
    assert_eq!(first.matches("«extend»").count(), 1);
    assert_eq!(first.matches("stroke-dasharray=").count(), 1);
    assert!(x(&first, "User") < x(&first, "First"));
    r.select_compact(false);
    r.export(&svg, true).unwrap();
    assert!(
        std::fs::read_to_string(&svg)
            .unwrap()
            .contains("data-diagram-type=")
    );
    r.select_compact(true);
    d.save_to(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    d.source.text = source.replace("User -right- First", "User -left- First");
    assert!(d.apply(), "{:?}", d.source.error);
    d.official.as_ref().unwrap().export(&svg, true).unwrap();
    let second = std::fs::read_to_string(&svg).unwrap();
    assert!(x(&second, "User") > x(&second, "First"));
    assert_eq!(second.matches("«extend»").count(), 1);
}
