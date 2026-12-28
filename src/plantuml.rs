//! Strict, local-only PlantUML interchange. No rendering or UI dependency.
pub(crate) mod common;
mod extended;
pub mod style;
pub(crate) mod usecase_layout;
use crate::model::*;
pub(crate) use extended::participant_alias;
use std::collections::{HashMap, HashSet};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub line: usize,
    pub column: usize,
    pub message: String,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}행 {}열: {}", self.line, self.column, self.message)
    }
}
impl std::error::Error for Error {}
#[derive(Clone, Debug)]
struct Token {
    text: String,
    quoted: bool,
    line: usize,
    column: usize,
}
impl Token {
    fn error(&self, message: impl Into<String>) -> Error {
        Error {
            line: self.line,
            column: self.column,
            message: message.into(),
        }
    }
}

/// Newlines delimit statements except within quoted names and block comments.
fn lex(source: &str) -> Result<Vec<Vec<Token>>, Error> {
    if source.len() > 4 * 1024 * 1024 {
        return Err(Error {
            line: 1,
            column: 1,
            message: "PlantUML 입력은 4 MiB 이하만 지원합니다".into(),
        });
    }
    let chars: Vec<char> = source.trim_start_matches('\u{feff}').chars().collect();
    let (mut i, mut line, mut column) = (0, 1, 1);
    let mut lines = vec![vec![]];
    let advance = |c: char, line: &mut usize, column: &mut usize| {
        if c == '\n' {
            *line += 1;
            *column = 1;
        } else {
            *column += 1;
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            lines.push(vec![]);
            advance(c, &mut line, &mut column);
            i += 1;
        } else if c.is_whitespace() {
            advance(c, &mut line, &mut column);
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'\'') {
            let start = Token {
                text: String::new(),
                quoted: false,
                line,
                column,
            };
            i += 2;
            column += 2;
            while i < chars.len() && !(chars[i] == '\'' && chars.get(i + 1) == Some(&'/')) {
                if chars[i] == '\n' {
                    lines.push(vec![]);
                }
                advance(chars[i], &mut line, &mut column);
                i += 1;
            }
            if i == chars.len() {
                return Err(start.error("닫히지 않은 블록 주석"));
            }
            i += 2;
            column += 2;
        } else if c == '\'' {
            if !lines.last().unwrap().is_empty() {
                return Err(Error {
                    line,
                    column,
                    message: "줄 주석은 별도 줄에 쓰거나 /' ... '/ 블록 주석을 사용하세요".into(),
                });
            }
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
                column += 1;
            }
        } else {
            let mut token = Token {
                text: String::new(),
                quoted: c == '"',
                line,
                column,
            };
            if c == '"' {
                i += 1;
                column += 1;
                while i < chars.len() && chars[i] != '"' {
                    let mut ch = chars[i];
                    if ch == '\\' {
                        i += 1;
                        column += 1;
                        ch =
                            match chars.get(i) {
                                Some('n') => '\n',
                                Some('"') => '"',
                                Some('\\') => '\\',
                                _ => return Err(token.error(
                                    "지원하지 않는 이스케이프 (줄바꿈, 따옴표, 역슬래시만 지원)",
                                )),
                            };
                    }
                    token.text.push(ch);
                    advance(chars[i], &mut line, &mut column);
                    i += 1;
                }
                if i == chars.len() {
                    return Err(token.error("닫히지 않은 따옴표"));
                }
                i += 1;
                column += 1;
                token.text = decode_unicode(&token.text).map_err(|e| token.error(e))?;
            } else if c == ':' {
                // The remainder is a relationship label, including spaces and colons.
                token.text.push(':');
                i += 1;
                column += 1;
                lines.last_mut().unwrap().push(token.clone());
                token.text.clear();
                token.column = column;
                let (mut in_quote, mut escaped) = (false, false);
                while i < chars.len() && chars[i] != '\n' {
                    let ch = chars[i];
                    if ch == '/' && chars.get(i + 1) == Some(&'\'') && !in_quote {
                        let comment = Token {
                            text: String::new(),
                            quoted: false,
                            line,
                            column,
                        };
                        i += 2;
                        column += 2;
                        while i < chars.len()
                            && !(chars[i] == '\'' && chars.get(i + 1) == Some(&'/'))
                        {
                            advance(chars[i], &mut line, &mut column);
                            i += 1;
                        }
                        if i == chars.len() {
                            return Err(comment.error("닫히지 않은 블록 주석"));
                        }
                        i += 2;
                        column += 2;
                        continue;
                    }
                    if ch == '"' && !escaped {
                        in_quote = !in_quote;
                    }
                    escaped = ch == '\\' && !escaped;
                    token.text.push(ch);
                    i += 1;
                    column += 1;
                }
                token.column += token.text.chars().take_while(|c| c.is_whitespace()).count();
                token.text = token.text.trim().to_string();
                if token.text.starts_with('"') {
                    let nested = lex(&token.text).map_err(|mut error| {
                        if error.line == 1 {
                            error.column += token.column - 1;
                        }
                        error.line += token.line - 1;
                        error
                    })?;
                    if nested.len() != 1 || nested[0].len() != 1 || !nested[0][0].quoted {
                        return Err(token.error("관계 이름의 따옴표를 확인하세요"));
                    }
                    token.text = nested[0][0].text.clone();
                } else {
                    token.text = decode_unicode(&token.text.replace("\\n", "\n"))
                        .map_err(|e| token.error(e))?;
                }
                token.quoted = true;
            } else if matches!(c, '{' | '}') {
                token.text.push(c);
                i += 1;
                column += 1;
            } else if (matches!(c, '-' | '.' | '<' | '>' | '*')
                || (c == 'o' && chars.get(i + 1) == Some(&'-')))
            {
                while i < chars.len() && matches!(chars[i], '-' | '.' | '<' | '>' | '|' | '*' | 'o')
                {
                    token.text.push(chars[i]);
                    i += 1;
                    column += 1;
                }
            } else {
                while i < chars.len()
                    && !chars[i].is_whitespace()
                    && !matches!(chars[i], '"' | '\'' | '{' | '}' | ':' | '-' | '<' | '>')
                {
                    token.text.push(chars[i]);
                    i += 1;
                    column += 1;
                }
                if token.text.is_empty() {
                    return Err(token.error("지원하지 않는 문자"));
                }
            }
            lines.last_mut().unwrap().push(token);
        }
    }
    Ok(lines)
}
fn word(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}
fn identifier(s: &str) -> bool {
    word(s)
        && !matches!(
            s,
            "actor"
                | "usecase"
                | "rectangle"
                | "package"
                | "class"
                | "interface"
                | "abstract"
                | "enum"
                | "participant"
                | "state"
                | "title"
                | "caption"
                | "header"
                | "footer"
                | "legend"
                | "skinparam"
                | "note"
                | "hide"
                | "show"
        )
}
fn alias(node: &Node) -> String {
    node.plantuml_alias
        .clone()
        .unwrap_or_else(|| format!("N_{}", node.id.simple()))
}
// Unicode text escapes avoid changing PlantUML labels into quoted display text.
fn encode_text(text: &str) -> String {
    let last = text.chars().count().saturating_sub(1);
    text.chars()
        .enumerate()
        .map(|(index, ch)| match ch {
            ' ' if index == 0 || index == last => "<U+0020>".into(),
            '\n' => "\\n".into(),
            '<' => "<U+003C>".into(),
            '"' => "<U+0022>".into(),
            '\'' => "<U+0027>".into(),
            '\\' => "<U+005C>".into(),
            c if c.is_control() => format!("<U+{:04X}>", c as u32),
            c => c.to_string(),
        })
        .collect()
}
fn decode_unicode(text: &str) -> Result<String, String> {
    let mut result = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<U+") {
        result.push_str(&rest[..start]);
        let encoded = &rest[start + 3..];
        let end = encoded
            .find('>')
            .ok_or("닫히지 않은 Unicode 텍스트 이스케이프")?;
        let hex = &encoded[..end];
        if !(4..=6).contains(&hex.len()) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("Unicode 텍스트 이스케이프는 <U+XXXX> 형식이어야 합니다".into());
        }
        let value = u32::from_str_radix(hex, 16)
            .ok()
            .and_then(char::from_u32)
            .ok_or("유효하지 않은 Unicode 코드 포인트")?;
        result.push(value);
        rest = &encoded[end + 1..];
    }
    result.push_str(rest);
    Ok(result)
}
fn quoted(s: &str) -> String {
    format!("\"{}\"", encode_text(s))
}

/// Parse a complete document transactionally. Unsupported syntax is an error.
pub fn parse(source: &str) -> Result<Diagram, Error> {
    let prepared = common::prepare(source)?;
    let lines = lex(&prepared.source)?;
    let hinted = prepared.source.lines().find_map(|l| match l.trim() {
        "' uml-studio diagram: class" => Some(DiagramKind::Class),
        "' uml-studio diagram: sequence" => Some(DiagramKind::Sequence),
        "' uml-studio diagram: state" => Some(DiagramKind::StateMachine),
        _ => None,
    });
    let keywords: HashSet<_> = lines
        .iter()
        .filter_map(|l| l.first())
        .filter(|t| !t.quoted)
        .map(|t| t.text.as_str())
        .collect();
    let inferred = if keywords.contains("usecase") {
        DiagramKind::UseCase
    } else if keywords
        .iter()
        .any(|s| matches!(*s, "class" | "interface" | "abstract" | "enum"))
    {
        DiagramKind::Class
    } else if keywords.contains("participant") {
        DiagramKind::Sequence
    } else if keywords.contains("state") || keywords.contains("[*]") {
        DiagramKind::StateMachine
    } else if keywords.contains("rectangle") || keywords.contains("package") {
        DiagramKind::UseCase
    } else if lines.iter().any(|l| {
        l.get(1).is_some_and(|t| {
            !t.quoted && matches!(t.text.as_str(), "->" | "->>" | "-->" | "<-" | "<<-" | "<--")
        })
    }) {
        DiagramKind::Sequence
    } else {
        DiagramKind::UseCase
    };
    parse_as(source, hinted.unwrap_or(inferred))
}
/// Explicit kind is useful for empty or actor-only sequence documents.
pub fn parse_as(source: &str, kind: DiagramKind) -> Result<Diagram, Error> {
    let prepared = common::prepare(source)?;
    let mut diagram = if kind != DiagramKind::UseCase {
        extended::parse(&prepared.source, kind)?
    } else {
        let mut d = parse_usecase(&prepared.source)?;
        // Layout needs the flow and spacing before note attachment resolution.
        d.preamble = prepared.preamble.clone();
        if !usecase_layout::native(&mut d) {
            auto_layout(&mut d);
        }
        d
    };
    prepared.finish(&mut diagram)?;
    enclose_children(&mut diagram);
    if diagram.nodes.iter().any(|n| {
        [
            n.layout.pos.x,
            n.layout.pos.y,
            n.layout.size.x,
            n.layout.size.y,
        ]
        .iter()
        .any(|v| !v.is_finite() || v.abs() > 1_000_000.)
    }) {
        return Err(Error {
            line: 1,
            column: 1,
            message: "자동 배치가 허용 좌표 범위를 초과했습니다".into(),
        });
    }
    Ok(diagram)
}
fn parse_usecase(source: &str) -> Result<Diagram, Error> {
    if source.len() > 4 * 1024 * 1024 {
        return Err(Error {
            line: 1,
            column: 1,
            message: "PlantUML 입력은 4 MiB 이하만 지원합니다".into(),
        });
    }
    let lines = lex(source)?;
    let mut diagram = Diagram::new(DiagramKind::UseCase, "PlantUML Use Case");
    let mut aliases = HashMap::new();
    let mut containers = vec![];
    let mut pending = vec![];
    let (mut started, mut ended) = (false, false);
    for tokens in lines.iter().filter(|line| !line.is_empty()) {
        let first = &tokens[0];
        let words: Vec<_> = tokens.iter().map(|t| t.text.as_str()).collect();
        if first.quoted {
            return Err(first.error("문장은 키워드 또는 Alias로 시작해야 합니다"));
        }
        if !started {
            if words != ["@startuml"] {
                return Err(first.error("@startuml로 시작하세요"));
            }
            started = true;
            continue;
        }
        if ended {
            return Err(first.error("@enduml 뒤에 문장이 있습니다"));
        }
        match words.as_slice() {
            ["@enduml"] => {
                if !containers.is_empty() {
                    return Err(first.error("닫히지 않은 시스템 경계/패키지"));
                }
                ended = true;
            }
            ["left", "to", "right", "direction"] | ["top", "to", "bottom", "direction"] => {}
            ["}"] => {
                if containers.pop().is_none() {
                    return Err(first.error("대응하는 여는 경계가 없습니다"));
                }
            }
            ["actor" | "usecase" | "rectangle" | "package" | "note", ..] => {
                let kind = match words[0] {
                    "actor" => NodeKind::Actor,
                    "usecase" => NodeKind::UseCase,
                    "rectangle" => NodeKind::Boundary,
                    "note" => NodeKind::Note,
                    _ => NodeKind::Package,
                };
                let container = matches!(kind, NodeKind::Boundary | NodeKind::Package);
                let end = tokens.len() - usize::from(container);
                if container
                    && (words.last() != Some(&"{") || tokens.last().is_some_and(|t| t.quoted))
                {
                    return Err(first.error("경계 선언은 {로 끝나야 합니다"));
                }
                let mut body = &tokens[1..end];
                let color = body
                    .last()
                    .filter(|t| !t.quoted && t.text.starts_with('#'))
                    .map(|t| t.text.clone());
                if color.is_some() {
                    body = &body[..body.len() - 1];
                }
                let (name, symbol) = match body {
                    [name] => (
                        name.text.clone(),
                        if container && !identifier(&name.text) {
                            format!("Boundary_{}", diagram.nodes.len())
                        } else {
                            name.text.clone()
                        },
                    ),
                    [symbol, keyword, name]
                        if keyword.text == "as"
                            && !keyword.quoted
                            && name.quoted
                            && !symbol.quoted =>
                    {
                        (name.text.clone(), symbol.text.clone())
                    }
                    [name, keyword, symbol]
                        if keyword.text == "as" && !keyword.quoted && !symbol.quoted =>
                    {
                        (name.text.clone(), symbol.text.clone())
                    }
                    _ => {
                        return Err(first.error(
                            "선언 형식: actor/usecase/rectangle/package \"이름\" as Alias",
                        ));
                    }
                };
                if !identifier(&symbol) {
                    return Err(
                        first.error("공백·기호가 있는 이름에는 영숫자/밑줄 Alias가 필요합니다")
                    );
                }
                if aliases.contains_key(&symbol) {
                    return Err(first.error(format!("중복 Alias: {symbol}")));
                }
                let mut node = Node::new(kind, Point::default());
                node.name = name;
                node.color = color;
                node.plantuml_alias = Some(symbol.clone());
                node.boundary = containers.last().copied();
                aliases.insert(symbol, node.id);
                if diagram.nodes.len() >= 4096 || containers.len() >= 64 {
                    return Err(first.error("요소 4096개 / 경계 중첩 64단계 제한을 초과했습니다"));
                }
                if container {
                    containers.push(node.id);
                }
                diagram.nodes.push(node);
            }
            _ => {
                if tokens.len() != 3 && !(tokens.len() == 5 && words[3] == ":") {
                    return Err(first
                        .error("지원하지 않는 문법 또는 잘못된 선언 (Use Case 부분집합만 지원)"));
                }
                if tokens[1].quoted
                    || tokens[2].quoted
                    || !identifier(words[0])
                    || !identifier(words[2])
                {
                    return Err(first.error("관계 양 끝에는 선언한 Alias를 사용하세요"));
                }
                if pending.len() >= 4096 {
                    return Err(first.error("관계 4096개 제한 초과"));
                }
                pending.push(tokens.clone());
            }
        }
    }
    if !started || !ended {
        return Err(Error {
            line: source.lines().count().max(1),
            column: 1,
            message: "@startuml과 @enduml이 필요합니다".into(),
        });
    }
    for tokens in pending {
        let get = |token: &Token| {
            aliases
                .get(&token.text)
                .copied()
                .ok_or_else(|| token.error(format!("선언되지 않은 Alias: {}", token.text)))
        };
        let (mut source, mut target) = (get(&tokens[0])?, get(&tokens[2])?);
        let label = tokens.get(4).map(|t| t.text.as_str()).unwrap_or("");
        let op = tokens[1].text.as_str();
        let mut name = label.to_string();
        let mut navigation = (Navigability::Unspecified, Navigability::Unspecified);
        let kind = match op {
            ".." => RelationKind::Comment,
            "--" | "-->" | "<--" | "<-->" | "->" | "<-" => {
                navigation = match op {
                    "-->" | "->" => (Navigability::Unspecified, Navigability::Navigable),
                    "<--" | "<-" => (Navigability::Navigable, Navigability::Unspecified),
                    "<-->" => (Navigability::Navigable, Navigability::Navigable),
                    _ => navigation,
                };
                RelationKind::Association
            }
            "--|>" | "<|--" => {
                if op == "<|--" {
                    std::mem::swap(&mut source, &mut target);
                }
                RelationKind::Generalization
            }
            "..>" | "<.." | ".>" | "<." => {
                if op.starts_with('<') {
                    std::mem::swap(&mut source, &mut target);
                }
                let (kind, rest) = if let Some(rest) = label.strip_prefix("<<include>>") {
                    (RelationKind::Include, rest)
                } else if let Some(rest) = label.strip_prefix("<<extend>>") {
                    (RelationKind::Extend, rest)
                } else if label == "include" {
                    (RelationKind::Include, "")
                } else if label == "extend" {
                    (RelationKind::Extend, "")
                } else {
                    return Err(
                        tokens[1].error("점선 관계에는 <<include>> 또는 <<extend>>가 필요합니다")
                    );
                };
                name = rest.trim_start().to_string();
                kind
            }
            _ => return Err(tokens[1].error(format!("지원하지 않는 관계 표기: {op}"))),
        };
        let mut relation = Relation::new(source, target, kind);
        relation.name = name;
        (relation.source_navigation, relation.target_navigation) = navigation;
        diagram
            .add_relation(relation)
            .map_err(|e| tokens[1].error(e))?;
    }
    Ok(diagram)
}

// Deterministic tree packing; manual layout is preserved separately by apply().
fn auto_layout(diagram: &mut Diagram) {
    fn pack(nodes: &mut [Node], parent: Option<Id>, origin: Point, actors_left: bool) -> Point {
        let children: Vec<_> = nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                n.boundary == parent
                    && !(parent.is_none() && n.kind == NodeKind::Note)
                    && !(actors_left && parent.is_none() && n.kind == NodeKind::Actor)
            })
            .map(|(i, _)| i)
            .collect();
        // Fewer columns leave unobstructed horizontal paths from actors.
        let columns = if actors_left {
            children.len().div_ceil(6).clamp(1, 3)
        } else {
            3
        };
        let gap = if actors_left { 70. } else { 45. };
        let mut y = origin.y + 50.;
        let mut width: f32 = 0.;
        let mut row_height: f32 = 0.;
        let mut x = origin.x + 40.;
        for (count, i) in children.into_iter().enumerate() {
            if count % columns == 0 && count > 0 {
                y += row_height + gap;
                x = origin.x + 40.;
                row_height = 0.;
            }
            nodes[i].layout.pos = Point::new(x, y);
            if matches!(nodes[i].kind, NodeKind::Boundary | NodeKind::Package) {
                nodes[i].layout.size =
                    pack(nodes, Some(nodes[i].id), Point::new(x, y), actors_left);
            } else {
                nodes[i].reflow();
            }
            let size = nodes[i].layout.size;
            x += size.x + gap;
            row_height = row_height.max(size.y);
            width = width.max(x - origin.x);
        }
        Point::new(width.max(300.), (y + row_height + 40. - origin.y).max(160.))
    }
    let actors_left = diagram.kind == DiagramKind::UseCase
        && diagram
            .nodes
            .iter()
            .any(|n| n.kind == NodeKind::Actor && n.boundary.is_none());
    if diagram.kind == DiagramKind::UseCase {
        for node in &mut diagram.nodes {
            if node.kind == NodeKind::UseCase {
                node.layout.size.x = 230.;
                node.layout.size.y = 92.;
            }
            if node.kind == NodeKind::Actor {
                node.layout.size.x = 160.;
                node.layout.size.y = 140.;
            }
        }
    }
    let size = pack(
        &mut diagram.nodes,
        None,
        Point::new(if actors_left { 230. } else { 0. }, 0.),
        actors_left,
    );
    for (index, note) in diagram
        .nodes
        .iter_mut()
        .filter(|n| n.kind == NodeKind::Note && n.boundary.is_none())
        .enumerate()
    {
        note.layout.pos = Point::new(
            if actors_left { 270. } else { 40. },
            size.y + 40. + index as f32 * 190.,
        );
    }
    if actors_left {
        let centers: HashMap<_, _> = diagram
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::UseCase)
            .map(|n| (n.id, n.layout.center().y))
            .collect();
        let mut destinations: HashMap<Id, Vec<f32>> = HashMap::new();
        for r in &diagram.relations {
            for (actor, target) in [(r.source, r.target), (r.target, r.source)] {
                if let Some(y) = centers.get(&target) {
                    destinations.entry(actor).or_default().push(*y);
                }
            }
        }
        let mut actors: Vec<_> = diagram
            .nodes
            .iter_mut()
            .filter(|n| n.kind == NodeKind::Actor && n.boundary.is_none())
            .collect();
        let spacing = (size.y / actors.len() as f32).max(180.);
        let center = |id: &Id| {
            destinations
                .get(id)
                .map(|ys| ys.iter().sum::<f32>() / ys.len() as f32)
        };
        actors.sort_by(|a, b| {
            center(&a.id)
                .unwrap_or(f32::MAX)
                .total_cmp(&center(&b.id).unwrap_or(f32::MAX))
        });
        let mut top = 30_f32;
        for (i, actor) in actors.into_iter().enumerate() {
            actor.reflow();
            let y = center(&actor.id).unwrap_or((i as f32 + 0.5) * spacing);
            actor.layout.pos = Point::new(20., top.max(y - actor.layout.size.y / 2.));
            top = actor.layout.pos.y + actor.layout.size.y + 40.;
        }
    }
}

/// Repack on explicit request only. Preserve manual layouts on normal edits.
pub fn rearrange(diagram: &mut Diagram) {
    if diagram.kind == DiagramKind::UseCase {
        if !usecase_layout::native(diagram) {
            auto_layout(diagram);
        }
        common::position_notes(diagram);
        enclose_children(diagram);
    }
}

/// Propagate bounds from leaves to roots, independently of declaration order.
pub fn enclose_children(d: &mut Diagram) {
    if d.kind != DiagramKind::UseCase || !d.nodes.iter().any(|n| n.boundary.is_some()) {
        return;
    }
    let indices: HashMap<_, _> = d.nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let mut remaining = vec![0usize; d.nodes.len()];
    for n in &d.nodes {
        if let Some(&p) = n.boundary.as_ref().and_then(|id| indices.get(id)) {
            remaining[p] += 1;
        }
    }
    let mut ready: Vec<_> = (0..d.nodes.len()).filter(|&i| remaining[i] == 0).collect();
    while let Some(i) = ready.pop() {
        let child = &d.nodes[i];
        let Some(&p) = child.boundary.as_ref().and_then(|id| indices.get(id)) else {
            continue;
        };
        let c = child.layout;
        let b = &mut d.nodes[p].layout;
        let right = (b.pos.x + b.size.x).max(c.pos.x + c.size.x + 20.);
        let bottom = (b.pos.y + b.size.y).max(c.pos.y + c.size.y + 20.);
        b.pos.x = b.pos.x.min(c.pos.x - 20.);
        b.pos.y = b.pos.y.min(c.pos.y - 40.);
        b.size = Point::new(right - b.pos.x, bottom - b.pos.y);
        remaining[p] -= 1;
        if remaining[p] == 0 {
            ready.push(p);
        }
    }
}

/// Generate supported semantics; refuse unrepresentable elements rather than silently drop them.
pub fn generate(diagram: &Diagram) -> Result<String, String> {
    let code = generate_model(diagram)?;
    let split = code.find('\n').map(|i| i + 1).unwrap_or(code.len());
    let mut output = if diagram.preamble.document_name.is_empty() {
        code[..split].to_string()
    } else {
        format!("@startuml {}\n", diagram.preamble.document_name)
    };
    if diagram.kind != DiagramKind::UseCase
        && let Some(direction) = &diagram.preamble.direction
    {
        output.push_str(direction);
        output.push('\n');
    }
    common::emit_preamble(&mut output, &diagram.preamble);
    output.push_str(&code[split..]);
    parse_as(&output, diagram.kind)
        .map_err(|e| format!("이 모델은 지원 문법으로 내보낼 수 없습니다: {e}"))?;
    Ok(output)
}
fn generate_model(diagram: &Diagram) -> Result<String, String> {
    if diagram.kind != DiagramKind::UseCase {
        return extended::generate(diagram);
    }
    let ids: HashSet<_> = diagram.nodes.iter().map(|n| n.id).collect();
    let mut aliases = HashSet::new();
    for node in &diagram.nodes {
        if !matches!(
            node.kind,
            NodeKind::Actor
                | NodeKind::UseCase
                | NodeKind::Boundary
                | NodeKind::Package
                | NodeKind::Note
        ) {
            return Err(format!(
                "PlantUML 미지원 요소: {} ({})",
                node.name,
                node.kind.label()
            ));
        }
        if !identifier(&alias(node)) || !aliases.insert(alias(node)) {
            return Err("잘못되거나 중복된 PlantUML Alias".into());
        }
        if let Some(parent) = node.boundary {
            if !diagram
                .nodes
                .iter()
                .any(|n| n.id == parent && matches!(n.kind, NodeKind::Boundary | NodeKind::Package))
            {
                return Err("경계 참조가 올바르지 않습니다".into());
            }
            let mut seen = HashSet::from([node.id]);
            let mut next = Some(parent);
            while let Some(id) = next {
                if !seen.insert(id) {
                    return Err("경계 포함 순환".into());
                }
                next = diagram
                    .nodes
                    .iter()
                    .find(|n| n.id == id)
                    .and_then(|n| n.boundary);
            }
        }
    }
    let mut out = "@startuml\n".to_string();
    if let Some(direction) = &diagram.preamble.direction {
        out.push_str(direction);
        out.push('\n');
    }
    out.push('\n');
    fn emit(
        diagram: &Diagram,
        parent: Option<Id>,
        depth: usize,
        out: &mut String,
    ) -> Result<(), String> {
        for node in diagram.nodes.iter().filter(|n| n.boundary == parent) {
            if node.kind == NodeKind::Note {
                continue;
            }
            let keyword = match node.kind {
                NodeKind::Actor => "actor",
                NodeKind::UseCase => "usecase",
                NodeKind::Boundary => "rectangle",
                _ => "package",
            };
            let container = matches!(node.kind, NodeKind::Boundary | NodeKind::Package);
            out.push_str(&format!(
                "{}{} {} as {}{}{}\n",
                "    ".repeat(depth),
                keyword,
                quoted(&node.name),
                alias(node),
                node.color
                    .as_ref()
                    .map(|s| format!(" {s}"))
                    .unwrap_or_default(),
                if container { " {" } else { "" }
            ));
            if container {
                emit(diagram, Some(node.id), depth + 1, out)?;
                out.push_str(&format!("{}}}\n", "    ".repeat(depth)));
            }
        }
        for note in diagram
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Note && n.boundary == parent)
        {
            common::emit_note(out, note, diagram)?;
        }
        Ok(())
    }
    emit(diagram, None, 0, &mut out)?;
    out.push('\n');
    for r in &diagram.relations {
        if !ids.contains(&r.source) || !ids.contains(&r.target) {
            return Err("관계 대상을 찾을 수 없습니다".into());
        }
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
            return Err(
                "PlantUML 부분집합은 관계 역할/다중성 내보내기를 아직 지원하지 않습니다".into(),
            );
        }
        if r.kind != RelationKind::Association
            && (r.source_navigation != Navigability::Unspecified
                || r.target_navigation != Navigability::Unspecified)
        {
            return Err("이 관계의 탐색 방향은 PlantUML 내보내기를 지원하지 않습니다".into());
        }
        let mut label = encode_text(&r.name);
        let op = match r.kind {
            RelationKind::Association => match (r.source_navigation, r.target_navigation) {
                (Navigability::Unspecified, Navigability::Unspecified) => "--",
                (Navigability::Unspecified, Navigability::Navigable) => "-->",
                (Navigability::Navigable, Navigability::Unspecified) => "<--",
                (Navigability::Navigable, Navigability::Navigable) => "<-->",
                _ => return Err("탐색 불가(x) PlantUML 내보내기는 아직 지원하지 않습니다".into()),
            },
            RelationKind::Generalization => "--|>",
            RelationKind::Comment => "..",
            RelationKind::Include | RelationKind::Extend => {
                label = format!(
                    "<<{}>>{}{}",
                    if r.kind == RelationKind::Include {
                        "include"
                    } else {
                        "extend"
                    },
                    if label.is_empty() { "" } else { " " },
                    label
                );
                "..>"
            }
            _ => return Err(format!("미지원 관계: {}", r.kind.label())),
        };
        let a = diagram.nodes.iter().find(|n| n.id == r.source).unwrap();
        let b = diagram.nodes.iter().find(|n| n.id == r.target).unwrap();
        out.push_str(&format!("{} {} {}", alias(a), op, alias(b)));
        if !label.is_empty() {
            out.push_str(&format!(" : {label}"));
        }
        out.push('\n');
    }
    out.push_str("@enduml\n");
    Ok(out)
}

/// Reconcile by stable alias (or a unique unchanged name for existing in-memory elements).
/// Existing IDs, layout, specifications, references and relation routing survive.
pub fn apply(current: &mut Diagram, source: &str) -> Result<(), Error> {
    let mut parsed = parse_as(source, current.kind)?;
    let fresh_events: HashMap<_, _> = parsed
        .sequence
        .messages
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, i))
        .collect();
    fn names(d: &Diagram) -> HashMap<Id, String> {
        let mut names: HashMap<_, _> = d.nodes.iter().map(|n| (n.id, alias(n))).collect();
        names.extend(
            d.sequence
                .participants
                .iter()
                .map(|p| (p.id, extended::participant_alias(p))),
        );
        names
    }
    fn attachment_key(n: &Node, names: &HashMap<Id, String>) -> Option<String> {
        n.note_attachment.as_ref().map(|a| {
            format!(
                "{:?}|{:?}",
                a.side,
                a.targets
                    .iter()
                    .filter_map(|id| names.get(id))
                    .collect::<Vec<_>>()
            )
        })
    }
    let new_names = names(&parsed);
    let old_names = names(current);
    let reserved_notes: HashSet<_> = current
        .nodes
        .iter()
        .filter(|old| {
            old.note_attachment.is_some()
                && parsed.nodes.iter().any(|new| {
                    new.name == old.name
                        && attachment_key(new, &new_names) == attachment_key(old, &old_names)
                })
        })
        .map(|old| old.id)
        .collect();
    let mut mapped = HashMap::new();
    let mut used = HashSet::new();
    for node in &mut parsed.nodes {
        let found = if node.note_attachment.is_some() {
            let expected = attachment_key(node, &new_names);
            let candidates: Vec<_> = current
                .nodes
                .iter()
                .filter(|old| {
                    !used.contains(&old.id)
                        && old.note_attachment.is_some()
                        && attachment_key(old, &old_names) == expected
                })
                .collect();
            candidates
                .iter()
                .copied()
                .find(|old| old.name == node.name)
                .or_else(|| {
                    if candidates.len() == 1 && !reserved_notes.contains(&candidates[0].id) {
                        candidates.first().copied()
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    let mut same = current.nodes.iter().filter(|old| {
                        !used.contains(&old.id)
                            && !reserved_notes.contains(&old.id)
                            && old.note_attachment.is_some()
                            && old.name == node.name
                    });
                    let first = same.next();
                    if same.next().is_none() { first } else { None }
                })
        } else {
            current
                .nodes
                .iter()
                .find(|old| alias(old) == alias(node) && old.kind == node.kind)
                .or_else(|| {
                    let mut candidates = current
                        .nodes
                        .iter()
                        .filter(|old| old.kind == node.kind && old.name == node.name);
                    let first = candidates.next();
                    if candidates.next().is_none() {
                        first
                    } else {
                        None
                    }
                })
        };
        if let Some(old) = found.filter(|old| used.insert(old.id)) {
            mapped.insert(node.id, old.id);
            let mut merged = old.clone();
            merged.name = node.name.clone();
            merged.boundary = node.boundary;
            merged.color = node.color.clone();
            if attachment_key(node, &new_names) != attachment_key(old, &old_names) {
                merged.sizing = SizeMode::Auto;
            }
            merged.note_attachment = node.note_attachment.clone();
            if current.kind == DiagramKind::Class {
                fn merge_members(new: &[Member], old: &[Member]) -> Vec<Member> {
                    let mut used = HashSet::new();
                    let mut matches = HashMap::new();
                    for m in new {
                        if let Some(previous) = old
                            .iter()
                            .find(|o| o.name == m.name && !used.contains(&o.id))
                        {
                            matches.insert(m.id, previous.id);
                            used.insert(previous.id);
                        }
                    }
                    new.iter()
                        .enumerate()
                        .map(|(i, m)| {
                            let mut m = m.clone();
                            if let Some(id) = matches.get(&m.id) {
                                m.id = *id;
                            } else if new.len() == old.len()
                                && let Some(previous) = old.get(i).filter(|o| !used.contains(&o.id))
                            {
                                m.id = previous.id;
                                used.insert(previous.id);
                            }
                            m
                        })
                        .collect()
                }
                merged.attributes = merge_members(&node.attributes, &old.attributes);
                merged.methods = merge_members(&node.methods, &old.methods);
            }
            merged.plantuml_alias = node.plantuml_alias.clone();
            *node = merged;
        }
    }
    for node in &mut parsed.nodes {
        node.boundary = node
            .boundary
            .map(|id| mapped.get(&id).copied().unwrap_or(id));
        if let Some(a) = &mut node.note_attachment {
            for target in &mut a.targets {
                *target = mapped.get(target).copied().unwrap_or(*target);
            }
        }
    }
    let mut used_relations = HashSet::new();
    let mut relation_matches = HashMap::new();
    for r in &mut parsed.relations {
        r.source = mapped.get(&r.source).copied().unwrap_or(r.source);
        r.target = mapped.get(&r.target).copied().unwrap_or(r.target);
        if let Some(old) = current.relations.iter().find(|old| {
            old.source == r.source
                && old.target == r.target
                && old.kind == r.kind
                && old.name == r.name
                && !used_relations.contains(&old.id)
        }) {
            used_relations.insert(old.id);
            relation_matches.insert(r.id, old);
        }
    }
    for r in &mut parsed.relations {
        let previous = relation_matches.get(&r.id).copied().or_else(|| {
            current.relations.iter().find(|old| {
                old.source == r.source
                    && old.target == r.target
                    && old.kind == r.kind
                    && !used_relations.contains(&old.id)
            })
        });
        if let Some(old) = previous {
            used_relations.insert(old.id);
            let mut merged = old.clone();
            merged.name = r.name.clone();
            merged.source_navigation = r.source_navigation;
            merged.target_navigation = r.target_navigation;
            *r = merged;
        }
    }
    if current.kind == DiagramKind::Sequence {
        let mut participant_map = HashMap::new();
        let mut used = HashSet::new();
        for p in &mut parsed.sequence.participants {
            if let Some(old) = current
                .sequence
                .participants
                .iter()
                .find(|old| extended::participant_alias(old) == extended::participant_alias(p))
                .or_else(|| {
                    let mut found = current
                        .sequence
                        .participants
                        .iter()
                        .filter(|old| old.name == p.name);
                    let first = found.next();
                    if found.next().is_none() { first } else { None }
                })
                .filter(|old| used.insert(old.id))
            {
                participant_map.insert(p.id, old.id);
                p.id = old.id;
                p.type_ref = old.type_ref;
            }
        }
        let mut used = HashSet::new();
        let mut message_matches = HashMap::new();
        for m in &mut parsed.sequence.messages {
            m.source = participant_map.get(&m.source).copied().unwrap_or(m.source);
            m.target = participant_map.get(&m.target).copied().unwrap_or(m.target);
            if let Some(old) = current.sequence.messages.iter().find(|old| {
                old.source == m.source
                    && old.target == m.target
                    && old.kind == m.kind
                    && old.text == m.text
                    && !used.contains(&old.id)
            }) {
                used.insert(old.id);
                message_matches.insert(m.id, old);
            }
        }
        for (index, m) in parsed.sequence.messages.iter_mut().enumerate() {
            let previous = message_matches.get(&m.id).copied().or_else(|| {
                current.sequence.messages.get(index).filter(|old| {
                    old.source == m.source
                        && old.target == m.target
                        && old.kind == m.kind
                        && !used.contains(&old.id)
                })
            });
            if let Some(old) = previous {
                used.insert(old.id);
                m.id = old.id;
                m.method_ref = old.method_ref;
            }
        }
        let message_map: HashMap<_, _> = parsed
            .sequence
            .messages
            .iter()
            .enumerate()
            .map(|(i, m)| (i, m.id))
            .collect();
        // Attachments still refer to fresh parsed IDs; resolve by event order after reconciliation.
        for node in &mut parsed.nodes {
            if let Some(a) = &mut node.note_attachment {
                for target in &mut a.targets {
                    *target = participant_map.get(target).copied().unwrap_or(*target);
                }
                if let Some(after) = a.after
                    && let Some(index) = fresh_events.get(&after).copied()
                {
                    a.after = message_map.get(&index).copied();
                }
            }
        }
        parsed.sequence.activations = current.sequence.activations.clone();
        parsed.sequence.fragments = current.sequence.fragments.clone();
        parsed.sequence.auto_activate = current.sequence.auto_activate;
        parsed.sequence.normalize();
        current.sequence = parsed.sequence;
    }
    let changed_flow = current.preamble.direction != parsed.preamble.direction;
    current.preamble = parsed.preamble;
    current.nodes = parsed.nodes;
    current.relations = parsed.relations;
    if changed_flow && current.kind == DiagramKind::UseCase {
        rearrange(current);
    }
    common::position_notes(current);
    enclose_children(current);
    Ok(())
}
