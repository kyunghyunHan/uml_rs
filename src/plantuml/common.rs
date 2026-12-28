//! Shared text, style and annotation syntax. Stripped lines retain their source positions.
use super::*;
#[derive(Clone, Debug)]
struct Note {
    alias: String,
    side: NoteSide,
    targets: Vec<Reference>,
    attached: bool,
    line: usize,
}
#[derive(Clone, Debug)]
struct Reference {
    text: String,
    by_name: bool,
}
fn references(text: &str, line: usize) -> Result<Vec<Reference>, Error> {
    if text.is_empty() {
        return Ok(vec![]);
    }
    let mut quote = false;
    let mut escape = false;
    let mut start = 0;
    let mut pieces = vec![];
    for (index, ch) in text.char_indices() {
        if ch == '"' && !escape {
            quote = !quote;
        }
        if ch == ',' && !quote {
            pieces.push(text[start..index].trim());
            start = index + 1;
        }
        escape = ch == '\\' && !escape;
    }
    pieces.push(text[start..].trim());
    pieces
        .into_iter()
        .map(|piece| {
            if piece.starts_with('"') {
                let tokens =
                    lex(piece).map_err(|_| error(line, "노트 대상의 따옴표를 확인하세요"))?;
                if tokens.len() == 1 && tokens[0].len() == 1 && tokens[0][0].quoted {
                    return Ok(Reference {
                        text: tokens[0][0].text.clone(),
                        by_name: true,
                    });
                }
            } else if piece.starts_with('(') && piece.ends_with(')') {
                return Ok(Reference {
                    text: decode(&piece[1..piece.len() - 1], line)?,
                    by_name: true,
                });
            } else if identifier(piece) {
                return Ok(Reference {
                    text: piece.into(),
                    by_name: false,
                });
            }
            Err(error(
                line,
                "노트 대상에는 Alias 또는 따옴표로 묶은 표시 이름을 사용하세요",
            ))
        })
        .collect()
}
pub(super) struct Prepared {
    pub source: String,
    pub(super) preamble: Preamble,
    notes: Vec<Note>,
}
fn error(line: usize, message: impl Into<String>) -> Error {
    Error {
        line,
        column: 1,
        message: message.into(),
    }
}
fn keyword<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    line.strip_prefix(word)
        .filter(|s| s.is_empty() || s.starts_with(char::is_whitespace))
        .map(str::trim)
}
fn decode(text: &str, line: usize) -> Result<String, Error> {
    decode_unicode(&text.replace("\\n", "\n")).map_err(|e| error(line, e))
}
// A scanner is needed here: title/note-looking lines inside quoted names and
// comments are text, not commands. Raw note/title blocks are consumed separately.
fn code(line: &str, quoted: &mut bool, block: &mut bool) -> String {
    let chars: Vec<_> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut escaped = false;
    while i < chars.len() {
        let c = chars[i];
        if *block {
            if c == '\'' && chars.get(i + 1) == Some(&'/') {
                *block = false;
                out.push_str("  ");
                i += 2;
            } else {
                out.push(' ');
                i += 1;
            }
        } else if !*quoted && c == '/' && chars.get(i + 1) == Some(&'\'') {
            *block = true;
            out.push_str("  ");
            i += 2;
        } else if !*quoted && c == '\'' && out.trim().is_empty() {
            break;
        } else {
            if c == '"' && !escaped {
                *quoted = !*quoted;
            }
            escaped = c == '\\' && !escaped;
            out.push(c);
            i += 1;
        }
    }
    out
}
fn blank(line: &str) -> String {
    if line.ends_with('\n') {
        "\n".into()
    } else {
        String::new()
    }
}
fn body(lines: &[&str], start: usize, word: &str) -> Result<(String, usize), Error> {
    let mut content = vec![];
    for (i, line) in lines.iter().enumerate().skip(start + 1) {
        let trimmed = line.trim();
        if trimmed == format!("end {word}") || trimmed == format!("end{word}") {
            return Ok((content.join("\n"), i));
        }
        if trimmed == "@enduml" {
            return Err(error(
                start + 1,
                format!("닫히지 않은 {word} 블록: end {word}가 필요합니다"),
            ));
        }
        if trimmed.starts_with('!') {
            return Err(error(
                i + 1,
                "전처리기/include/외부 명령은 지원하지 않습니다",
            ));
        }
        content.push(line.trim_end_matches(['\r', '\n']).to_string());
    }
    Err(error(start + 1, format!("닫히지 않은 {word} 블록")))
}
fn colon(text: &str) -> Option<usize> {
    let mut quote = false;
    let mut escape = false;
    for (i, ch) in text.char_indices() {
        if ch == '"' && !escape {
            quote = !quote;
        }
        if ch == ':' && !quote {
            return Some(i);
        }
        escape = ch == '\\' && !escape;
    }
    None
}
fn braces(text: &str) -> i32 {
    let mut quote = false;
    let mut escape = false;
    let mut n = 0;
    for ch in text.chars() {
        if ch == '"' && !escape {
            quote = !quote;
        }
        if !quote {
            if ch == '{' {
                n += 1;
            } else if ch == '}' {
                n -= 1;
            }
        }
        escape = ch == '\\' && !escape;
    }
    n
}
pub(super) fn prepare(source: &str) -> Result<Prepared, Error> {
    if source.len() > 4 * 1024 * 1024 {
        return Err(error(1, "PlantUML 입력은 4 MiB 이하만 지원합니다"));
    }
    let lines: Vec<_> = source.split_inclusive('\n').collect();
    let mut output: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let mut result = Prepared {
        source: String::new(),
        preamble: Preamble::default(),
        notes: vec![],
    };
    let used: HashSet<_> = source
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .collect();
    let (mut quoted, mut comment, mut started, mut ended) = (false, false, false, false);
    let (mut i, mut note_number) = (0, 0);
    let (mut classifier_depth, mut classifier_header) = (0i32, false);
    while i < lines.len() {
        let was_quoted = quoted;
        let cleaned = code(lines[i], &mut quoted, &mut comment);
        let text = cleaned.trim().trim_start_matches('\u{feff}').trim_start();
        if classifier_header && !quoted {
            classifier_depth = braces(&cleaned).max(0);
            classifier_header = false;
            i += 1;
            continue;
        }
        if classifier_depth > 0 {
            classifier_depth += braces(&cleaned);
            i += 1;
            continue;
        }
        if !was_quoted
            && ["class ", "abstract class ", "interface ", "enum "]
                .iter()
                .any(|p| text.starts_with(p))
        {
            classifier_depth = braces(&cleaned).max(0);
            classifier_header = quoted;
            i += 1;
            continue;
        }
        if was_quoted || comment || text.is_empty() {
            i += 1;
            continue;
        }
        if let Some(name) = keyword(text, "@startuml") {
            result.preamble.document_name = name.into();
            output[i] = "@startuml\n".into();
            started = true;
            i += 1;
            continue;
        }
        if text == "@enduml" {
            ended = true;
            i += 1;
            continue;
        }
        if !started || ended {
            i += 1;
            continue;
        }
        let mut handled = false;
        for word in ["title", "caption", "header", "footer", "legend"] {
            if let Some(rest) = keyword(text, word) {
                let (rest, alignment) = if matches!(word, "header" | "footer" | "legend") {
                    if let Some((first, remain)) = rest.split_once(char::is_whitespace) {
                        if matches!(first, "left" | "right" | "center" | "top" | "bottom") {
                            (remain.trim(), Some(first))
                        } else {
                            (rest, None)
                        }
                    } else if matches!(rest, "left" | "right" | "center" | "top" | "bottom") {
                        ("", Some(rest))
                    } else {
                        (rest, None)
                    }
                } else {
                    (rest, None)
                };
                let (value, last) = if rest.is_empty() {
                    body(&lines, i, word)?
                } else {
                    (rest.into(), i)
                };
                let value = decode(&value, i + 1)?;
                let target = match word {
                    "title" => &mut result.preamble.title,
                    "caption" => &mut result.preamble.caption,
                    "header" => &mut result.preamble.header,
                    "footer" => &mut result.preamble.footer,
                    _ => &mut result.preamble.legend,
                };
                if !target.is_empty() {
                    return Err(error(i + 1, format!("중복된 {word} 선언")));
                }
                *target = value;
                if let Some(alignment) = alignment {
                    result
                        .preamble
                        .alignments
                        .insert(word.into(), alignment.into());
                }
                for j in i..=last {
                    output[j] = blank(lines[j]);
                }
                quoted = false;
                i = last + 1;
                handled = true;
                break;
            }
        }
        if handled {
            continue;
        }
        if keyword(text, "skinparam").is_some()
            || text == "<style>"
            || keyword(text, "hide").is_some()
            || keyword(text, "show").is_some()
        {
            let start = i;
            let css = text == "<style>";
            if text == "skinparam" {
                return Err(error(i + 1, "skinparam 이름과 값 또는 블록이 필요합니다"));
            }
            let mut depth = braces(text);
            if depth < 0 {
                return Err(error(i + 1, "skinparam의 닫는 괄호가 잘못되었습니다"));
            }
            if !css
                && depth == 0
                && keyword(text, "skinparam").is_some()
                && text.split_whitespace().count() < 3
            {
                return Err(error(i + 1, "skinparam 이름 뒤에 값을 입력하세요"));
            }
            if css || depth > 0 {
                let mut closed = false;
                let (mut q, mut c) = (false, false);
                while i + 1 < lines.len() {
                    i += 1;
                    let visible = code(lines[i], &mut q, &mut c);
                    let inner = visible.trim();
                    if inner == "@enduml" || inner.starts_with('!') {
                        return Err(error(
                            i + 1,
                            "닫히지 않은 스타일 블록 또는 지원하지 않는 전처리기입니다",
                        ));
                    }
                    if css && inner == "</style>" {
                        closed = true;
                        break;
                    }
                    depth += braces(&visible);
                    if !css && depth == 0 {
                        closed = true;
                        break;
                    }
                    if !(0..=64).contains(&depth) {
                        return Err(error(i + 1, "스타일 블록의 괄호/중첩을 확인하세요"));
                    }
                }
                if !closed || depth != 0 {
                    return Err(error(start + 1, "닫히지 않은 스타일 블록"));
                }
            }
            result.preamble.styles.push(
                lines[start..=i]
                    .concat()
                    .trim_end_matches(['\n', '\r'])
                    .to_string(),
            );
            for j in start..=i {
                output[j] = blank(lines[j]);
            }
            quoted = false;
            i += 1;
            continue;
        }
        if matches!(text, "left to right direction" | "top to bottom direction") {
            result.preamble.direction = Some(text.into());
            output[i] = blank(lines[i]);
            i += 1;
            continue;
        }
        // Quoted standalone notes are ordinary declarations, handled by the core lexer.
        if let Some(rest) = keyword(text, "note")
            && !rest.starts_with('"')
        {
            let (head, inline) = if let Some(colon) = colon(rest) {
                (&rest[..colon], Some(rest[colon + 1..].trim()))
            } else {
                (rest, None)
            };
            let mut words: Vec<_> = head.split_whitespace().collect();
            let color = words
                .last()
                .filter(|w| w.starts_with('#'))
                .map(|s| s.to_string());
            if color.is_some() {
                words.pop();
            }
            let explicit = words.first() == Some(&"as");
            let (side, targets, attached, alias) = if explicit {
                if words.len() != 2 || !identifier(words[1]) {
                    return Err(error(i + 1, "note as Alias 형식을 사용하세요"));
                }
                (NoteSide::Right, vec![], false, words[1].to_string())
            } else {
                let side = match words.first().copied() {
                    Some("left") => NoteSide::Left,
                    Some("right") => NoteSide::Right,
                    Some("top") => NoteSide::Top,
                    Some("bottom") => NoteSide::Bottom,
                    Some("over" | "across") => NoteSide::Over,
                    _ => {
                        return Err(error(
                            i + 1,
                            "note left/right/top/bottom of Alias, note over Alias 또는 note as Alias 형식을 사용하세요",
                        ));
                    }
                };
                let tail = if words.first() == Some(&"across") {
                    &[][..]
                } else if side == NoteSide::Over {
                    &words[1..]
                } else if words.get(1) == Some(&"of") {
                    &words[2..]
                } else if words.len() == 1 {
                    &[][..]
                } else {
                    return Err(error(i + 1, "노트 위치 뒤에 of Alias가 필요합니다"));
                };
                let targets = references(&tail.join(" "), i + 1)?;
                if ((words.get(1) == Some(&"of") || words.first() == Some(&"over"))
                    && targets.is_empty())
                    || (words.first() == Some(&"across") && words.len() != 1)
                {
                    return Err(error(
                        i + 1,
                        "노트의 대상 Alias가 필요하거나 위치 문법이 잘못되었습니다",
                    ));
                }
                if side != NoteSide::Over && targets.len() > 1 {
                    return Err(error(i + 1, "이 노트 위치에는 대상 하나를 지정하세요"));
                }
                loop {
                    note_number += 1;
                    if !used.contains(format!("AutoNote_{note_number}").as_str()) {
                        break;
                    }
                }
                (side, targets, true, format!("AutoNote_{note_number}"))
            };
            let start = i;
            let (value, last) = match inline {
                Some(value) => (value.to_string(), i),
                None => body(&lines, i, "note")?,
            };
            let body = decode(&value, i + 1)?;
            output[i] = format!(
                "note {} as {}{}\n",
                super::quoted(&body),
                alias,
                color.map(|c| format!(" {c}")).unwrap_or_default()
            );
            for j in i + 1..=last {
                output[j] = blank(lines[j]);
            }
            result.notes.push(Note {
                alias,
                side,
                targets,
                attached,
                line: start + 1,
            });
            quoted = false;
            i = last + 1;
            continue;
        }
        i += 1;
    }
    result.source = output.concat();
    Ok(result)
}
impl Prepared {
    pub(super) fn finish(self, diagram: &mut Diagram) -> Result<(), Error> {
        diagram.preamble = self.preamble;
        let mut lookup: HashMap<_, _> = diagram
            .nodes
            .iter()
            .filter_map(|n| n.plantuml_alias.clone().map(|a| (a, n.id)))
            .collect();
        lookup.extend(
            diagram
                .sequence
                .participants
                .iter()
                .map(|p| (super::extended::participant_alias(p), p.id)),
        );
        let message_lines: Vec<_> = if diagram.kind == DiagramKind::Sequence {
            lex(&self.source)?
                .iter()
                .filter(|l| {
                    l.get(1).is_some_and(|t| {
                        !t.quoted
                            && matches!(
                                t.text.as_str(),
                                "->" | "->>" | "-->" | "<-" | "<<-" | "<--"
                            )
                    })
                })
                .map(|l| l[0].line)
                .collect()
        } else {
            vec![]
        };
        for note in self.notes {
            let index = diagram
                .nodes
                .iter()
                .position(|n| n.plantuml_alias.as_deref() == Some(&note.alias))
                .ok_or_else(|| error(note.line, "노트를 찾을 수 없습니다"))?;
            if !note.attached {
                if diagram.kind == DiagramKind::Sequence {
                    return Err(error(
                        note.line,
                        "시퀀스 노트는 left/right of 또는 over로 연결하세요",
                    ));
                }
                continue;
            }
            let before = message_lines
                .iter()
                .filter(|line| **line < note.line)
                .count();
            let after = before
                .checked_sub(1)
                .and_then(|i| diagram.sequence.messages.get(i))
                .map(|m| m.id);
            let mut targets: Vec<Id> = note
                .targets
                .iter()
                .map(|reference| {
                    if !reference.by_name
                        && let Some(id) = lookup.get(&reference.text)
                    {
                        return Ok(*id);
                    }
                    let matches: Vec<_> = diagram
                        .nodes
                        .iter()
                        .filter(|n| n.name == reference.text)
                        .map(|n| n.id)
                        .chain(
                            diagram
                                .sequence
                                .participants
                                .iter()
                                .filter(|p| p.name == reference.text)
                                .map(|p| p.id),
                        )
                        .collect();
                    if matches.len() == 1 {
                        Ok(matches[0])
                    } else {
                        Err(error(
                            note.line,
                            format!("선언되지 않았거나 중복된 노트 대상: {}", reference.text),
                        ))
                    }
                })
                .collect::<Result<_, _>>()?;
            if targets.is_empty() {
                if diagram.kind == DiagramKind::Sequence {
                    if note.side == NoteSide::Over {
                        targets = diagram.sequence.participants.iter().map(|p| p.id).collect();
                    } else if let Some(message) = before
                        .checked_sub(1)
                        .and_then(|i| diagram.sequence.messages.get(i))
                    {
                        targets.push(if note.side == NoteSide::Left {
                            message.source
                        } else {
                            message.target
                        });
                    }
                } else if let Some(node) = diagram.nodes[..index]
                    .iter()
                    .rev()
                    .find(|n| n.kind != NodeKind::Note)
                {
                    targets.push(node.id);
                }
            }
            if targets.is_empty() {
                return Err(error(note.line, "노트에 연결할 대상이 필요합니다"));
            }
            if diagram.kind == DiagramKind::Sequence
                && targets
                    .iter()
                    .any(|id| !diagram.sequence.participants.iter().any(|p| p.id == *id))
            {
                return Err(error(note.line, "시퀀스 노트의 대상은 참여자여야 합니다"));
            }
            if targets.contains(&diagram.nodes[index].id) {
                return Err(error(note.line, "노트는 자기 자신에 연결할 수 없습니다"));
            }
            diagram.nodes[index].sizing = SizeMode::Auto;
            diagram.nodes[index].note_attachment = Some(NoteAttachment {
                side: note.side,
                targets,
                after,
            });
        }
        let styles = super::style::resolve(&diagram.preamble);
        if let Some(mode) = styles.route {
            for relation in &mut diagram.relations {
                relation.route_mode = mode;
            }
        }
        if let Some(setting) = diagram
            .preamble
            .styles
            .iter()
            .rev()
            .find(|s| matches!(s.trim(), "hide empty members" | "show empty members"))
        {
            for node in &mut diagram.nodes {
                if node.is_classifier() {
                    node.hide_empty = setting.trim() == "hide empty members";
                }
            }
        }
        position_notes(diagram);
        Ok(())
    }
}
pub(crate) fn position_notes(diagram: &mut Diagram) {
    for node in &mut diagram.nodes {
        node.reflow();
    }
    position_notes_reflowed(diagram);
}

/// Position attachments after their targets and notes have their final sizes.
pub(crate) fn position_notes_reflowed(diagram: &mut Diagram) {
    if !diagram
        .nodes
        .iter()
        .any(|node| node.sizing != SizeMode::Manual && node.note_attachment.is_some())
    {
        return;
    }
    let mut boxes: HashMap<_, _> = diagram
        .nodes
        .iter()
        .filter(|n| n.kind != NodeKind::Note)
        .map(|n| (n.id, n.layout))
        .collect();
    let sequence = crate::sequence_layout::layout(&diagram.sequence);
    boxes.extend(sequence.participants.iter().map(|(id, rect)| (*id, *rect)));
    let mut count = HashMap::new();
    for node in &mut diagram.nodes {
        if node.sizing == SizeMode::Manual {
            continue;
        }
        let Some(attachment) = &node.note_attachment else {
            continue;
        };
        let selected: Vec<_> = attachment
            .targets
            .iter()
            .filter_map(|id| boxes.get(id))
            .collect();
        if selected.is_empty() {
            continue;
        }
        let left = selected
            .iter()
            .map(|r| r.pos.x)
            .fold(f32::INFINITY, f32::min);
        let right = selected
            .iter()
            .map(|r| r.pos.x + r.size.x)
            .fold(f32::NEG_INFINITY, f32::max);
        let top = selected
            .iter()
            .map(|r| r.pos.y)
            .fold(f32::INFINITY, f32::min);
        let bottom = selected
            .iter()
            .map(|r| r.pos.y + r.size.y)
            .fold(f32::NEG_INFINITY, f32::max);
        let key = format!(
            "{:?}|{:?}|{:?}",
            attachment.side, attachment.targets, attachment.after
        );
        let offset = count.entry(key).or_insert(0usize);
        let y = attachment
            .after
            .and_then(|id| sequence.events.get(&id).copied())
            .map(|y| y + 22.)
            .unwrap_or(top);
        node.layout.pos = match attachment.side {
            NoteSide::Left => Point::new(left - node.layout.size.x - 50., y),
            NoteSide::Right => Point::new(right + 50., y),
            NoteSide::Top => Point::new(
                (left + right - node.layout.size.x) / 2.,
                top - node.layout.size.y - 40.,
            ),
            NoteSide::Bottom => Point::new((left + right - node.layout.size.x) / 2., bottom + 40.),
            NoteSide::Over => Point::new((left + right - node.layout.size.x) / 2., y + 50.),
        };
        node.layout.pos.y += *offset as f32 * (node.layout.size.y + 20.);
        *offset += 1;
    }
}
fn display_text(text: &str) -> String {
    let mut out = String::new();
    for (index, ch) in text.char_indices() {
        if (ch == '<' && !text[index..].starts_with("<U+"))
            || (ch == ' ' && index > 0 && index + 1 < text.len())
        {
            out.push(ch);
        } else {
            out.push_str(&encode_text(&ch.to_string()));
        }
    }
    out
}
fn block_text(text: &str, word: &str) -> String {
    display_text(text)
        .replace("\\n", "\n")
        .lines()
        .map(|line| {
            if line.trim() == format!("end{word}") || line.trim() == format!("end {word}") {
                line.replacen('e', "<U+0065>", 1)
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
pub(super) fn emit_preamble(out: &mut String, preamble: &Preamble) {
    for style in &preamble.styles {
        out.push_str(style);
        out.push('\n');
    }
    for (word, text) in [
        ("title", &preamble.title),
        ("header", &preamble.header),
        ("caption", &preamble.caption),
        ("footer", &preamble.footer),
        ("legend", &preamble.legend),
    ] {
        if text.is_empty() {
            continue;
        }
        if matches!(word, "legend" | "header" | "footer") {
            out.push_str(&format!(
                "{word}{}\n{}\nend {word}\n",
                preamble
                    .alignments
                    .get(word)
                    .map(|s| format!(" {s}"))
                    .unwrap_or_default(),
                block_text(text, word)
            ));
        } else {
            out.push_str(&format!("{word} {}\n", display_text(text)));
        }
    }
}
pub(super) fn emit_note(out: &mut String, node: &Node, diagram: &Diagram) -> Result<(), String> {
    let color = node
        .color
        .as_ref()
        .map(|c| format!(" {c}"))
        .unwrap_or_default();
    if let Some(attachment) = &node.note_attachment {
        let names: Vec<_> = attachment
            .targets
            .iter()
            .map(|id| {
                if diagram.kind == DiagramKind::Sequence {
                    diagram
                        .sequence
                        .participants
                        .iter()
                        .find(|p| p.id == *id)
                        .map(super::extended::participant_alias)
                } else {
                    diagram.nodes.iter().find(|n| n.id == *id).map(alias)
                }
                .ok_or_else(|| "노트 연결 대상을 찾을 수 없습니다".to_string())
            })
            .collect::<Result<_, _>>()?;
        if names.is_empty() {
            return Err("노트 연결 대상이 없습니다".into());
        }
        let target = if attachment.side == NoteSide::Over {
            format!("over {}", names.join(", "))
        } else {
            format!("{} of {}", attachment.side.keyword(), names.join(", "))
        };
        out.push_str(&format!(
            "note {target}{color} : {}\n",
            display_text(&node.name)
        ));
    } else {
        if diagram.kind == DiagramKind::Sequence {
            return Err("시퀀스 노트를 참여자에 연결하세요".into());
        }
        out.push_str(&format!(
            "note \"{}\" as {}{color}\n",
            display_text(&node.name),
            alias(node)
        ));
    }
    Ok(())
}
