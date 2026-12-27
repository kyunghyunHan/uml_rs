//! Deliberately bounded class, sequence and flat-state syntax.
use super::*;

fn declaration(tokens: &[Token]) -> Result<(String, String), Error> {
    let (name, symbol) = match tokens {
        [name] => (&name.text, &name.text),
        [symbol, keyword, name]
            if keyword.text == "as" && !keyword.quoted && name.quoted && !symbol.quoted =>
        {
            (&name.text, &symbol.text)
        }
        [name, keyword, symbol] if keyword.text == "as" && !keyword.quoted && !symbol.quoted => {
            (&name.text, &symbol.text)
        }
        _ => {
            return Err(tokens
                .first()
                .map(|t| t.error("선언 형식: keyword \"이름\" as Alias"))
                .unwrap_or_else(|| Error {
                    line: 1,
                    column: 1,
                    message: "선언 이름이 필요합니다".into(),
                }));
        }
    };
    if !identifier(symbol) {
        return Err(tokens[0].error("영숫자/밑줄 Alias가 필요합니다"));
    }
    Ok((name.clone(), symbol.clone()))
}
fn body(source: &str) -> Result<Vec<Vec<Token>>, Error> {
    let mut lines: Vec<_> = lex(source)?.into_iter().filter(|l| !l.is_empty()).collect();
    if lines
        .first()
        .is_none_or(|l| l.len() != 1 || l[0].quoted || l[0].text != "@startuml")
        || lines
            .last()
            .is_none_or(|l| l.len() != 1 || l[0].quoted || l[0].text != "@enduml")
    {
        return Err(Error {
            line: 1,
            column: 1,
            message: "문서는 @startuml로 시작하고 @enduml로 끝나야 합니다".into(),
        });
    }
    lines.pop();
    lines.remove(0);
    Ok(lines)
}
pub(super) fn parse(source: &str, kind: DiagramKind) -> Result<Diagram, Error> {
    let lines = body(source)?;
    let mut diagram = Diagram::new(kind, format!("PlantUML {}", kind.label()));
    let mut aliases = HashMap::new();
    let mut pending = vec![];
    let mut classifier: Option<usize> = None;
    let mut containers: Vec<Id> = vec![];
    for mut tokens in lines {
        let first = tokens[0].clone();
        if first.quoted {
            return Err(first.error("키워드 또는 Alias가 필요합니다"));
        }
        if let Some(index) = classifier {
            if tokens.len() == 1 && first.text == "}" {
                classifier = None;
                continue;
            }
            let node = &mut diagram.nodes[index];
            let text = tokens
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
                .replace("{ static }", "static")
                .replace("{ abstract }", "abstract");
            if node.kind == NodeKind::Enumeration {
                if tokens.len() != 1 || !word(&text) {
                    return Err(first.error("열거형 본문에는 한 줄에 리터럴 하나를 입력하세요"));
                }
                node.attributes.push(Member {
                    name: text,
                    type_name: String::new(),
                    ..Member::default()
                });
            } else {
                let mut text = text;
                // PlantUML permits modifiers before or after the visibility marker.
                if text.starts_with("static ") || text.starts_with("abstract ") {
                    let mut flags = String::new();
                    loop {
                        if let Some(rest) = text.strip_prefix("static ") {
                            flags.push_str("static ");
                            text = rest.trim_start().into();
                        } else if let Some(rest) = text.strip_prefix("abstract ") {
                            flags.push_str("abstract ");
                            text = rest.trim_start().into();
                        } else {
                            break;
                        }
                    }
                    let visibility = if text.starts_with(['+', '-', '#', '~']) {
                        text.remove(0)
                    } else {
                        '+'
                    };
                    text = format!("{} {}{}", visibility, flags, text.trim_start());
                }
                let method = text
                    .split(':')
                    .next()
                    .is_some_and(|left| left.contains('('));
                let member = Member::parse(&text, method).map_err(|e| first.error(e))?;
                if method {
                    node.methods.push(member);
                } else {
                    node.attributes.push(member);
                }
            }
            continue;
        }
        if first.text == "}" && tokens.len() == 1 {
            if containers.pop().is_none() {
                return Err(first.error("대응하는 package 경계가 없습니다"));
            }
            continue;
        }
        if first.text == "package" && kind == DiagramKind::Class {
            if tokens.last().is_none_or(|t| t.text != "{" || t.quoted) {
                return Err(first.error("package 선언은 {로 끝나야 합니다"));
            }
            let mut body = &tokens[1..tokens.len() - 1];
            if body.is_empty() {
                return Err(first.error("package 이름이 필요합니다"));
            }
            let color = body
                .last()
                .filter(|t| !t.quoted && t.text.starts_with('#'))
                .map(|t| t.text.clone());
            if color.is_some() {
                body = &body[..body.len() - 1];
            }
            let (name, symbol) = if let [name] = body
                && !identifier(&name.text)
            {
                (
                    name.text.clone(),
                    format!("Package_{}", diagram.nodes.len()),
                )
            } else {
                declaration(body)?
            };
            if aliases.contains_key(&symbol) {
                return Err(first.error("중복 Alias"));
            }
            let mut node = Node::new(NodeKind::Package, Point::default());
            node.name = name;
            node.plantuml_alias = Some(symbol.clone());
            node.boundary = containers.last().copied();
            node.color = color;
            aliases.insert(symbol, node.id);
            containers.push(node.id);
            diagram.nodes.push(node);
            if containers.len() > 64 {
                return Err(first.error("패키지 중첩 64단계 제한 초과"));
            }
            continue;
        }
        if tokens
            .iter()
            .map(|t| t.text.as_str())
            .eq(["left", "to", "right", "direction"])
            || tokens
                .iter()
                .map(|t| t.text.as_str())
                .eq(["top", "to", "bottom", "direction"])
        {
            if kind == DiagramKind::Sequence {
                return Err(first.error("시퀀스 방향 지시는 지원하지 않습니다"));
            }
            continue;
        }
        if kind == DiagramKind::Class
            && first.text == "abstract"
            && tokens
                .get(1)
                .is_some_and(|t| t.text == "class" && !t.quoted)
        {
            tokens.remove(1);
        } else if kind == DiagramKind::Class && first.text == "abstract" {
            return Err(first.error("abstract class 선언이 필요합니다"));
        }
        let node_kind = match (kind, first.text.as_str()) {
            (DiagramKind::Class, "class") => Some(NodeKind::Class),
            (DiagramKind::Class, "abstract") => Some(NodeKind::AbstractClass),
            (DiagramKind::Class, "interface") => Some(NodeKind::Interface),
            (DiagramKind::Class, "enum") => Some(NodeKind::Enumeration),
            (DiagramKind::StateMachine, "state") => Some(NodeKind::State),
            (_, "note") => Some(NodeKind::Note),
            _ => None,
        };
        if let Some(node_kind) = node_kind {
            let has_body = tokens.last().is_some_and(|t| t.text == "{" && !t.quoted);
            if has_body && kind != DiagramKind::Class {
                return Err(first.error("복합 상태는 아직 지원하지 않습니다"));
            }
            let end = tokens.len() - usize::from(has_body);
            if end < 2 {
                return Err(first.error("이름이 필요합니다"));
            }
            let mut body = &tokens[1..end];
            let color = body
                .last()
                .filter(|t| !t.quoted && t.text.starts_with('#'))
                .map(|t| t.text.clone());
            if color.is_some() {
                body = &body[..body.len() - 1];
            }
            let (name, symbol) = declaration(body)?;
            if aliases.contains_key(&symbol) {
                return Err(first.error("중복 Alias"));
            }
            let mut node = Node::new(node_kind, Point::default());
            node.name = name;
            node.boundary = containers.last().copied();
            node.color = color;
            node.plantuml_alias = Some(symbol.clone());
            aliases.insert(symbol, node.id);
            if has_body {
                classifier = Some(diagram.nodes.len());
            }
            diagram.nodes.push(node);
        } else if kind == DiagramKind::Sequence
            && matches!(first.text.as_str(), "participant" | "actor")
        {
            if tokens.len() < 2 {
                return Err(first.error("참여자 이름이 필요합니다"));
            }
            let (name, symbol) = declaration(&tokens[1..])?;
            if aliases.contains_key(&symbol) {
                return Err(first.error("중복 참여자 Alias"));
            }
            let participant = Participant {
                id: id(),
                name,
                actor: first.text == "actor",
                type_ref: None,
                plantuml_alias: Some(symbol.clone()),
            };
            aliases.insert(symbol, participant.id);
            diagram.sequence.participants.push(participant);
        } else {
            if tokens.len() != 3 && !(tokens.len() == 5 && tokens[3].text == ":") {
                return Err(first.error("지원하지 않는 문법 또는 잘못된 관계/메시지"));
            }
            if tokens[..3].iter().any(|t| t.quoted) {
                return Err(first.error("관계 양 끝에는 Alias를 사용하세요"));
            }
            pending.push(tokens);
        }
        if diagram.nodes.len() + diagram.sequence.participants.len() + pending.len() > 4096 {
            return Err(first.error("요소/관계 4096개 제한 초과"));
        }
    }
    if classifier.is_some() || !containers.is_empty() {
        return Err(Error {
            line: source.lines().count(),
            column: 1,
            message: "닫히지 않은 클래스 본문".into(),
        });
    }
    for tokens in pending {
        if kind == DiagramKind::Sequence {
            for token in [&tokens[0], &tokens[2]] {
                if !aliases.contains_key(&token.text) {
                    if !identifier(&token.text) {
                        return Err(token.error("참여자 Alias가 올바르지 않습니다"));
                    }
                    let participant = Participant {
                        id: id(),
                        name: token.text.clone(),
                        actor: false,
                        type_ref: None,
                        plantuml_alias: Some(token.text.clone()),
                    };
                    aliases.insert(token.text.clone(), participant.id);
                    diagram.sequence.participants.push(participant);
                }
            }
        }
        let endpoint = |token: &Token, diagram: &mut Diagram, initial: bool| -> Result<Id, Error> {
            if kind == DiagramKind::StateMachine && token.text == "[*]" {
                let nk = if initial {
                    NodeKind::InitialState
                } else {
                    NodeKind::FinalState
                };
                if let Some(node) = diagram.nodes.iter().find(|n| n.kind == nk) {
                    return Ok(node.id);
                }
                let node = Node::new(nk, Point::default());
                let id = node.id;
                diagram.nodes.push(node);
                return Ok(id);
            }
            aliases
                .get(&token.text)
                .copied()
                .ok_or_else(|| token.error(format!("선언되지 않은 Alias: {}", token.text)))
        };
        let mut source = endpoint(&tokens[0], &mut diagram, true)?;
        let mut target = endpoint(&tokens[2], &mut diagram, false)?;
        let name = tokens.get(4).map(|t| t.text.clone()).unwrap_or_default();
        let op = tokens[1].text.as_str();
        if kind == DiagramKind::Sequence {
            let message_kind = match op {
                "->" | "<-" => MessageKind::Sync,
                "->>" | "<<-" => MessageKind::Async,
                "-->" | "<--" => MessageKind::Return,
                _ => return Err(tokens[1].error("시퀀스 지원 화살표: ->, ->>, -->")),
            };
            if op.starts_with('<') {
                std::mem::swap(&mut source, &mut target);
            }
            diagram.sequence.messages.push(Message {
                id: id(),
                source,
                target,
                kind: message_kind,
                text: name,
                method_ref: None,
            });
        } else {
            let (relation_kind, reverse) = if kind == DiagramKind::StateMachine {
                if op == ".." {
                    (RelationKind::Comment, false)
                } else {
                    if op != "-->" {
                        return Err(tokens[1].error("상태 전이에는 -->를 사용하세요"));
                    }
                    (RelationKind::Association, false)
                }
            } else {
                match op {
                    "--" | "-->" | "<--" | "<-->" => (RelationKind::Association, false),
                    "..>" => (RelationKind::Dependency, false),
                    ".." => (RelationKind::Comment, false),
                    "--|>" => (RelationKind::Generalization, false),
                    "<|--" => (RelationKind::Generalization, true),
                    "..|>" => (RelationKind::Realization, false),
                    "<|.." => (RelationKind::Realization, true),
                    "o--" => (RelationKind::Aggregation, false),
                    "*--" => (RelationKind::Composition, false),
                    _ => return Err(tokens[1].error("미지원 클래스 관계 표기")),
                }
            };
            let mut r = if reverse {
                Relation::new(target, source, relation_kind)
            } else {
                Relation::new(source, target, relation_kind)
            };
            r.name = name;
            if matches!(op, "<--" | "<-->") {
                r.source_navigation = Navigability::Navigable;
            }
            if matches!(op, "-->" | "<-->") {
                r.target_navigation = Navigability::Navigable;
            }
            diagram.add_relation(r).map_err(|e| tokens[1].error(e))?;
        }
    }
    auto_layout(&mut diagram);
    Ok(diagram)
}

pub(crate) fn participant_alias(p: &Participant) -> String {
    p.plantuml_alias
        .clone()
        .unwrap_or_else(|| format!("P_{}", p.id.simple()))
}
pub(super) fn generate(diagram: &Diagram) -> Result<String, String> {
    let kind = diagram.kind;
    let mut out = format!(
        "@startuml\n' uml-studio diagram: {}\n",
        match kind {
            DiagramKind::Class => "class",
            DiagramKind::Sequence => "sequence",
            _ => "state",
        }
    );
    if kind == DiagramKind::Sequence {
        let s = &diagram.sequence;
        if diagram.nodes.iter().any(|n| n.kind != NodeKind::Note)
            || !diagram.relations.is_empty()
            || !s.activations.is_empty()
            || !s.fragments.is_empty()
        {
            return Err("시퀀스 PlantUML 부분집합은 참여자와 동기/비동기/반환 메시지만 지원합니다 (활성/프래그먼트 미지원)".into());
        }
        let mut seen = HashSet::new();
        for p in &s.participants {
            let alias = participant_alias(p);
            if !identifier(&alias) || !seen.insert(alias.clone()) {
                return Err("잘못되거나 중복된 참여자 Alias".into());
            }
            out.push_str(&format!(
                "{} {} as {}\n",
                if p.actor { "actor" } else { "participant" },
                quoted(&p.name),
                alias
            ));
        }
        for note in diagram.nodes.iter().filter(|n| {
            n.kind == NodeKind::Note
                && n.note_attachment
                    .as_ref()
                    .is_some_and(|a| a.after.is_none())
        }) {
            common::emit_note(&mut out, note, diagram)?;
        }
        for m in &s.messages {
            let a = s
                .participants
                .iter()
                .find(|p| p.id == m.source)
                .ok_or("메시지 시작 참여자 없음")?;
            let b = s
                .participants
                .iter()
                .find(|p| p.id == m.target)
                .ok_or("메시지 도착 참여자 없음")?;
            let op = match m.kind {
                MessageKind::Sync => "->",
                MessageKind::Async => "->>",
                MessageKind::Return => "-->",
                _ => return Err("생성/소멸 메시지 PlantUML 내보내기는 미지원입니다".into()),
            };
            out.push_str(&format!(
                "{} {} {} : {}\n",
                participant_alias(a),
                op,
                participant_alias(b),
                encode_text(&m.text)
            ));
            for note in diagram.nodes.iter().filter(|n| {
                n.kind == NodeKind::Note
                    && n.note_attachment
                        .as_ref()
                        .is_some_and(|a| a.after == Some(m.id))
            }) {
                common::emit_note(&mut out, note, diagram)?;
            }
        }
    } else {
        let mut seen = HashSet::new();
        fn order<'a>(
            d: &'a Diagram,
            parent: Option<Id>,
            depth: usize,
            ordered: &mut Vec<(Option<&'a Node>, usize)>,
        ) -> Result<(), String> {
            if depth > 64 {
                return Err("패키지 중첩 64단계 제한 초과".into());
            }
            for n in d.nodes.iter().filter(|n| n.boundary == parent) {
                ordered.push((Some(n), depth));
                if n.kind == NodeKind::Package {
                    order(d, Some(n.id), depth + 1, ordered)?;
                    ordered.push((None, depth));
                }
            }
            Ok(())
        }
        let mut ordered = vec![];
        order(diagram, None, 0, &mut ordered)?;
        if ordered.iter().filter(|(n, _)| n.is_some()).count() != diagram.nodes.len() {
            return Err("패키지 참조/순환을 확인하세요".into());
        }
        for (entry, depth) in ordered {
            let Some(n) = entry else {
                out.push_str(&format!("{}}}\n", "    ".repeat(depth)));
                continue;
            };
            if n.kind == NodeKind::Note {
                common::emit_note(&mut out, n, diagram)?;
                continue;
            }
            let keyword = match (kind, n.kind) {
                (DiagramKind::Class, NodeKind::Class) => "class",
                (DiagramKind::Class, NodeKind::AbstractClass) => "abstract class",
                (DiagramKind::Class, NodeKind::Interface) => "interface",
                (DiagramKind::Class, NodeKind::Enumeration) => "enum",
                (DiagramKind::Class, NodeKind::Package) => "package",
                (DiagramKind::StateMachine, NodeKind::State) => "state",
                (DiagramKind::StateMachine, NodeKind::InitialState | NodeKind::FinalState) => {
                    continue;
                }
                _ => return Err(format!("PlantUML 미지원 요소: {}", n.kind.label())),
            };
            if !identifier(&alias(n)) || !seen.insert(alias(n)) {
                return Err("잘못되거나 중복된 Alias".into());
            }
            out.push_str(&format!(
                "{}{} {} as {}{}",
                "    ".repeat(depth),
                keyword,
                quoted(&n.name),
                alias(n),
                n.color
                    .as_ref()
                    .map(|s| format!(" {s}"))
                    .unwrap_or_default()
            ));
            if n.kind == NodeKind::Package {
                out.push_str(" {\n");
                continue;
            }
            if kind == DiagramKind::Class {
                out.push_str(" {\n");
                for (method, members) in [(false, &n.attributes), (true, &n.methods)] {
                    for m in members {
                        let text = if n.kind == NodeKind::Enumeration {
                            if method
                                || !word(&m.name)
                                || !m.type_name.is_empty()
                                || !m.value.is_empty()
                                || m.is_static
                                || m.is_abstract
                            {
                                return Err("이 열거형 멤버는 리터럴로 표현할 수 없습니다".into());
                            }
                            m.name.clone()
                        } else {
                            format!(
                                "{} {}{}{}",
                                m.visibility,
                                if m.is_static { "{static} " } else { "" },
                                if m.is_abstract { "{abstract} " } else { "" },
                                m.text(method)
                                    .strip_prefix(&m.visibility)
                                    .unwrap_or("")
                                    .trim_start()
                            )
                        };
                        if text
                            .replace("{static}", "")
                            .replace("{abstract}", "")
                            .contains(['\n', '\r', '\'', '"', '{', '}'])
                        {
                            return Err(
                                "클래스 멤버에 미지원 줄바꿈/따옴표/중괄호가 있습니다".into()
                            );
                        }
                        out.push_str(&format!("    {text}\n"));
                    }
                }
                out.push_str("}\n");
            } else {
                out.push('\n');
            }
        }
        if kind == DiagramKind::StateMachine {
            for nk in [NodeKind::InitialState, NodeKind::FinalState] {
                let nodes: Vec<_> = diagram.nodes.iter().filter(|n| n.kind == nk).collect();
                if nodes.len() > 1
                    || nodes.iter().any(|n| {
                        !diagram
                            .relations
                            .iter()
                            .any(|r| r.source == n.id || r.target == n.id)
                    })
                {
                    return Err("평면 PlantUML 상태 머신은 연결된 시작/종료 상태 각각 최대 1개를 지원합니다".into());
                }
            }
        }
        for r in &diagram.relations {
            crate::validation::relation(diagram, r)?;
            if [
                &r.source_role,
                &r.target_role,
                &r.source_multiplicity,
                &r.target_multiplicity,
            ]
            .iter()
            .any(|s| !s.is_empty())
            {
                return Err("관계 역할/다중성 PlantUML 내보내기 미지원".into());
            }
            let a = diagram
                .nodes
                .iter()
                .find(|n| n.id == r.source)
                .ok_or("시작 요소 없음")?;
            let b = diagram
                .nodes
                .iter()
                .find(|n| n.id == r.target)
                .ok_or("도착 요소 없음")?;
            let op = if kind == DiagramKind::StateMachine {
                if r.kind == RelationKind::Comment {
                    ".."
                } else {
                    "-->"
                }
            } else {
                match r.kind {
                    RelationKind::Association => match (r.source_navigation, r.target_navigation) {
                        (Navigability::Unspecified, Navigability::Unspecified) => "--",
                        (Navigability::Unspecified, Navigability::Navigable) => "-->",
                        (Navigability::Navigable, Navigability::Unspecified) => "<--",
                        (Navigability::Navigable, Navigability::Navigable) => "<-->",
                        _ => return Err("탐색 불가(x) PlantUML 내보내기 미지원".into()),
                    },
                    RelationKind::Generalization => "--|>",
                    RelationKind::Realization => "..|>",
                    RelationKind::Dependency => "..>",
                    RelationKind::Comment => "..",
                    RelationKind::Aggregation => "o--",
                    RelationKind::Composition => "*--",
                    _ => return Err("미지원 클래스 관계".into()),
                }
            };
            if kind == DiagramKind::Class
                && r.kind != RelationKind::Association
                && (r.source_navigation != Navigability::Unspecified
                    || r.target_navigation != Navigability::Unspecified)
            {
                return Err("이 클래스 관계의 탐색 방향 PlantUML 내보내기 미지원".into());
            }
            let end = |n: &Node| {
                if matches!(n.kind, NodeKind::InitialState | NodeKind::FinalState) {
                    "[*]".into()
                } else {
                    alias(n)
                }
            };
            out.push_str(&format!("{} {} {}", end(a), op, end(b)));
            if !r.name.is_empty() {
                out.push_str(&format!(" : {}", encode_text(&r.name)));
            }
            out.push('\n');
        }
    }
    out.push_str("@enduml\n");
    Ok(out)
}
