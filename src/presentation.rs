//! Optional presentation data in a standard PlantUML line comment; never a second file.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
const MARKER: &str = "' @uml-studio-layout ";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Presentation {
    version: u32,
    kind: DiagramKind,
    view: View,
    nodes: Vec<NodeView>,
    relations: Vec<EdgeView>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeView {
    alias: String,
    layout: Layout,
    sizing: SizeMode,
    hide_empty: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EdgeView {
    source: String,
    target: String,
    kind: RelationKind,
    ordinal: usize,
    mode: RouteMode,
    source_port: ConnectionPoint,
    target_port: ConnectionPoint,
    bend: Option<f32>,
    waypoints: Vec<Point>,
}
fn alias(n: &Node) -> String {
    match n.kind {
        NodeKind::InitialState => "[*]:initial".into(),
        NodeKind::FinalState => "[*]:final".into(),
        _ => n
            .plantuml_alias
            .clone()
            .unwrap_or_else(|| format!("N_{}", n.id.simple())),
    }
}
fn aliases(d: &Diagram) -> HashMap<Id, String> {
    let mut result: HashMap<_, _> = d.nodes.iter().map(|n| (n.id, alias(n))).collect();
    result.extend(
        d.sequence
            .participants
            .iter()
            .map(|p| (p.id, crate::plantuml::participant_alias(p))),
    );
    let mut count = HashMap::new();
    for n in &d.nodes {
        if let Some(a) = &n.note_attachment {
            let targets: Vec<_> = a
                .targets
                .iter()
                .filter_map(|id| result.get(id).cloned())
                .collect();
            let after = a
                .after
                .and_then(|id| d.sequence.messages.iter().position(|m| m.id == id));
            let key = format!("@note:{:?}:{targets:?}:{after:?}", a.side);
            let ordinal = count.entry(key.clone()).or_insert(0usize);
            result.insert(n.id, format!("{key}:{ordinal}"));
            *ordinal += 1;
        }
    }
    result
}
// Only our footer is presentation metadata. Identical text inside a quoted
// multi-line name or an ordinary source comment must remain editable source.
fn footer_start(source: &str) -> usize {
    let mut offset = 0;
    let mut end = source.len();
    for line in source.split_inclusive('\n') {
        offset += line.len();
        if line.trim() == "@enduml" {
            end = offset;
        }
    }
    end
}
fn records(source: &str) -> Vec<&str> {
    source[footer_start(source)..]
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix(MARKER))
        .collect()
}
pub fn strip(source: &str) -> String {
    let start = footer_start(source);
    let mut out = source[..start].to_string();
    out.extend(
        source[start..]
            .split_inclusive('\n')
            .filter(|l| !l.trim_start().starts_with(MARKER)),
    );
    out
}
pub fn attach(source: &str, d: &Diagram) -> Result<String, String> {
    let lookup = aliases(d);
    let mut ordinals = HashMap::new();
    let mut relations = vec![];
    for r in &d.relations {
        let source = lookup
            .get(&r.source)
            .ok_or("연결선 시작 요소가 없습니다")?
            .clone();
        let target = lookup
            .get(&r.target)
            .ok_or("연결선 도착 요소가 없습니다")?
            .clone();
        let key = format!("{source}|{target}|{:?}", r.kind);
        let ordinal = ordinals.entry(key).or_insert(0usize);
        relations.push(EdgeView {
            source,
            target,
            kind: r.kind,
            ordinal: *ordinal,
            mode: r.route_mode,
            source_port: r.source_port,
            target_port: r.target_port,
            bend: r.bend,
            waypoints: r.waypoints.clone(),
        });
        *ordinal += 1;
    }
    let presentation = Presentation {
        version: 1,
        kind: d.kind,
        view: d.view,
        nodes: d
            .nodes
            .iter()
            .map(|n| NodeView {
                alias: lookup[&n.id].clone(),
                layout: n.layout,
                sizing: n.sizing,
                hide_empty: n.hide_empty,
            })
            .collect(),
        relations,
    };
    let json = serde_json::to_string(&presentation).map_err(|e| e.to_string())?;
    let mut out = strip(source);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(MARKER);
    out.push_str(&json);
    out.push('\n');
    Ok(out)
}
pub fn restore(source: &str, d: &mut Diagram) -> Result<(), String> {
    let records = records(source);
    if records.is_empty() {
        return Ok(());
    }
    if records.len() != 1 {
        return Err("중복된 배치 주석이 있습니다".into());
    }
    let data: Presentation = serde_json::from_str(records[0])
        .map_err(|e| format!("배치 주석을 읽을 수 없습니다: {e}"))?;
    if data.version != 1 {
        return Err("지원하지 않는 배치 주석 버전입니다".into());
    }
    if data.kind != d.kind {
        return Ok(());
    }
    let mut candidate = d.clone();
    let stable_aliases = aliases(&candidate);
    let mut seen = HashSet::new();
    for saved in data.nodes {
        if !seen.insert(saved.alias.clone()) {
            return Err("배치 주석의 Alias가 중복됩니다".into());
        }
        if let Some(node) = candidate
            .nodes
            .iter_mut()
            .find(|n| stable_aliases.get(&n.id) == Some(&saved.alias))
        {
            node.layout = saved.layout;
            node.sizing = saved.sizing;
            node.hide_empty = saved.hide_empty;
        }
    }
    let lookup = aliases(&candidate);
    let mut seen = HashSet::new();
    for saved in data.relations {
        let key = format!(
            "{}|{}|{:?}|{}",
            saved.source, saved.target, saved.kind, saved.ordinal
        );
        if !seen.insert(key) {
            return Err("중복된 연결선 배치 주석입니다".into());
        }
        if let Some(r) = candidate
            .relations
            .iter_mut()
            .filter(|r| {
                lookup.get(&r.source) == Some(&saved.source)
                    && lookup.get(&r.target) == Some(&saved.target)
                    && r.kind == saved.kind
            })
            .nth(saved.ordinal)
        {
            r.route_mode = saved.mode;
            r.source_port = saved.source_port;
            r.target_port = saved.target_port;
            r.bend = saved.bend;
            r.waypoints = saved.waypoints;
        }
    }
    candidate.view = data.view;
    crate::storage::validate_diagram(&candidate)?;
    *d = candidate;
    Ok(())
}

pub fn kind_hint(source: &str) -> Result<Option<DiagramKind>, String> {
    let lines = records(source);
    if lines.is_empty() {
        return Ok(None);
    }
    if lines.len() != 1 {
        return Err("중복된 배치 주석이 있습니다".into());
    }
    let data: Presentation =
        serde_json::from_str(lines[0]).map_err(|e| format!("잘못된 배치 주석: {e}"))?;
    if data.version != 1 {
        return Err("지원하지 않는 배치 주석 버전입니다".into());
    }
    Ok(Some(data.kind))
}
