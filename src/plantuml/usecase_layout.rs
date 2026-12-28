//! A disposable view of a constrained use-case document. Never serialize this
//! projection: hidden constraints and edge spelling belong to the original text.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Left,
    Right,
    Up,
    Down,
}
use Direction::*;
impl Direction {
    fn reverse(self) -> Self {
        match self {
            Left => Right,
            Right => Left,
            Up => Down,
            Down => Up,
        }
    }
    fn horizontal(self) -> bool {
        matches!(self, Left | Right)
    }
}

struct Constraint {
    from: String,
    to: String,
    direction: Direction,
}

pub(crate) struct Projection {
    pub diagram: Diagram,
    pub lines: Vec<usize>,
    pub paths: HashMap<Id, Vec<Point>>,
}
// Only project operators for which both the visible relationship and placement
// are known. Other syntax stays on the unmodified PlantUML rendering path.
fn operator(op: &str, flow: Direction) -> Option<(Direction, Option<String>)> {
    let hidden = op.contains("[hidden]");
    let clean = op.replace("[hidden]", "");
    let mut direction = hidden.then_some(flow);
    let mut plain = clean;
    for (word, dir) in [("left", Left), ("right", Right), ("up", Up), ("down", Down)] {
        if plain.contains(word) {
            direction = Some(dir);
            plain = plain.replacen(word, "", 1);
            break;
        }
    }
    if !matches!(plain.as_str(), "--" | "-->" | "<--" | "..>" | "<.." | "..") {
        return None;
    }
    Some((direction?, (!hidden).then_some(plain)))
}

pub(crate) fn project(source: &str) -> Option<Projection> {
    let prepared = common::prepare(source).ok()?;
    let mut lines: Vec<_> = prepared.source.lines().map(str::to_owned).collect();
    let mut constraints = Vec::new();
    let mut declarations = Vec::new();
    let flow = if prepared.preamble.direction.as_deref() == Some("left to right direction") {
        Right
    } else {
        Down
    };
    for tokens in lex(&prepared.source).ok()? {
        let Some(first) = tokens.first() else {
            continue;
        };
        match first.text.as_str() {
            "actor" | "usecase" | "rectangle" | "package" => {
                declarations.push(first.line);
                continue;
            }
            "@startuml" | "@enduml" | "}" | "left" | "top" => continue,
            _ => {}
        }
        let end = tokens
            .iter()
            .position(|t| !t.quoted && t.text == ":")
            .unwrap_or(tokens.len());
        if end < 3 {
            return None;
        }
        let last = &tokens[end - 1];
        if first.quoted || last.quoted || !identifier(&first.text) || !identifier(&last.text) {
            return None;
        }
        let op = tokens[1..end - 1]
            .iter()
            .map(|t| t.text.as_str())
            .collect::<String>();
        if let Some((direction, visible)) = operator(&op, flow) {
            constraints.push(Constraint {
                from: first.text.clone(),
                to: last.text.clone(),
                direction,
            });
            let line = lines.get_mut(first.line - 1)?;
            if let Some(plain) = visible {
                let tail = line
                    .split_once(':')
                    .map(|(_, s)| format!(" :{s}"))
                    .unwrap_or_default();
                *line = format!("{} {plain} {}{tail}", first.text, last.text);
            } else {
                line.clear();
            }
        }
    }
    if constraints.is_empty() {
        return None;
    }
    let mut d = parse_usecase(&lines.join("\n")).ok()?;
    prepared.finish(&mut d).ok()?;
    if d.nodes.len() != declarations.len() || d.nodes.len() > 256 || d.relations.len() > 512 {
        return None;
    }
    let paths = arrange(&mut d, &constraints, flow)?;
    Some(Projection {
        diagram: d,
        lines: declarations,
        paths,
    })
}

fn spacing(d: &Diagram, key: &str, default: f32) -> f32 {
    d.preamble
        .styles
        .iter()
        .rev()
        .find_map(|s| {
            let mut words = s.split_whitespace();
            if !words.next()?.eq_ignore_ascii_case("skinparam")
                || !words.next()?.eq_ignore_ascii_case(key)
            {
                return None;
            }
            words.next()?.parse::<f32>().ok().filter(|n| n.is_finite())
        })
        .unwrap_or(default)
        .clamp(12., 160.)
}

fn arrange(
    d: &mut Diagram,
    rules: &[Constraint],
    flow: Direction,
) -> Option<HashMap<Id, Vec<Point>>> {
    let mut cases = Vec::new();
    let mut actors = Vec::new();
    let mut boundary = None;
    let mut aliases = HashMap::new();
    let mut indices = HashMap::new();
    for (i, n) in d.nodes.iter().enumerate() {
        if let Some(alias) = &n.plantuml_alias {
            aliases.insert(alias.as_str(), i);
        }
        indices.insert(n.id, i);
        match n.kind {
            NodeKind::Actor if n.boundary.is_none() => actors.push(i),
            NodeKind::UseCase => cases.push(i),
            NodeKind::Boundary | NodeKind::Package if boundary.is_none() => boundary = Some(i),
            _ => return None,
        }
    }
    if cases.is_empty()
        || cases
            .iter()
            .any(|&i| d.nodes[i].boundary != boundary.map(|b| d.nodes[b].id))
    {
        return None;
    }
    let mut sides = HashMap::new();
    let mut axis = None;
    let mut order = Vec::new();
    let mut aligned = HashMap::new();
    for rule in rules {
        let a = *aliases.get(rule.from.as_str())?;
        let b = *aliases.get(rule.to.as_str())?;
        let dir = rule.direction;
        let (actor, case, side) = match (d.nodes[a].kind, d.nodes[b].kind) {
            (NodeKind::UseCase, NodeKind::UseCase) => {
                if axis
                    .replace(dir.horizontal())
                    .is_some_and(|old| old != dir.horizontal())
                {
                    return None;
                }
                order.push(if matches!(dir, Right | Down) {
                    (a, b)
                } else {
                    (b, a)
                });
                continue;
            }
            (NodeKind::Actor, NodeKind::UseCase) => (a, b, dir.reverse()),
            (NodeKind::UseCase, NodeKind::Actor) => (b, a, dir),
            _ => return None,
        };
        if sides.insert(actor, side).is_some_and(|old| old != side) {
            return None;
        }
        aligned.entry(actor).or_insert_with(Vec::new).push(case);
    }
    // Stable topological order, with source order as the tie breaker.
    let mut sorted = Vec::new();
    while !cases.is_empty() {
        let pos = cases
            .iter()
            .position(|i| !order.iter().any(|(_, b)| b == i))?;
        let index = cases.remove(pos);
        order.retain(|(a, _)| *a != index);
        sorted.push(index);
    }
    // Explicit case-to-case constraints use physical axes. For an actor
    // flow, stack cases across the flow instead of making an unbounded row.
    let horizontal = axis
        .unwrap_or(flow == Down && sorted.len() <= 4 && !sides.values().any(|s| s.horizontal()));
    let pad = spacing(d, "nodesep", 18.);
    let (w, h) = place_cases(d, &sorted, boundary, horizontal, pad, !rules.is_empty());
    let mut connected = HashMap::<usize, Vec<usize>>::new();
    for r in &d.relations {
        let a = *indices.get(&r.source)?;
        let b = *indices.get(&r.target)?;
        for (i, j) in [(a, b), (b, a)] {
            if d.nodes[i].kind == NodeKind::Actor {
                if d.nodes[j].kind != NodeKind::UseCase {
                    return None;
                }
                connected.entry(i).or_default().push(j);
                let side = if horizontal { Up } else { Left };
                sides
                    .entry(i)
                    .or_insert(if i == a { side } else { side.reverse() });
            }
        }
    }
    for side in [Left, Right, Up, Down] {
        let mut group = Vec::new();
        for &i in &actors {
            if sides.get(&i).copied().unwrap_or(Left) != side {
                continue;
            }
            let peers = aligned.get(&i).or_else(|| connected.get(&i));
            let mean = peers
                .map(|peers| {
                    peers
                        .iter()
                        .map(|&j| {
                            let c = d.nodes[j].layout.center();
                            if side.horizontal() { c.y } else { c.x }
                        })
                        .sum::<f32>()
                        / peers.len() as f32
                })
                .unwrap_or(if side.horizontal() { h / 2. } else { w / 2. });
            group.push((i, mean));
        }
        group.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut next = 0_f32;
        for (i, mean) in group {
            let n = &mut d.nodes[i];
            if !rules.is_empty() && text_width(&n.name, 14.) > 104. && !n.name.contains('\n') {
                n.name = n.name.split_whitespace().collect::<Vec<_>>().join("\n");
            }
            let width = (n
                .name
                .lines()
                .map(|l| text_width(l, 14.))
                .fold(0., f32::max)
                + 12.)
                .clamp(72., 128.);
            let rows = crate::text_layout::wrap(&n.name, 14., width - 8.).len() as f32;
            n.layout.size = Point::new(width, 74. + rows * 22.);
            n.reflow();
            let height = n.layout.size.y;
            let span = connected.get(&i).map_or(1, Vec::len) as f32;
            let gutter = pad + 24. + span.min(10.) * 8.;
            if side.horizontal() {
                let y = next.max((mean - 68. * 0.43).min(h - height));
                n.layout.pos = Point::new(
                    if side == Left {
                        -gutter - width
                    } else {
                        w + gutter
                    },
                    y,
                );
                next = y + height + 12.;
            } else {
                let x = next.max(mean - width / 2.);
                n.layout.pos = Point::new(
                    x,
                    if side == Up {
                        -gutter - height
                    } else {
                        h + gutter
                    },
                );
                next = x + width + 12.;
            }
        }
    }
    if rules.is_empty() {
        return Some(HashMap::new());
    }
    // Fan out in the gutter. Enter each ellipse at its side instead of crossing
    // the intervening cases, even when their label widths differ.
    let mut paths = HashMap::new();
    for r in &d.relations {
        let a = *indices.get(&r.source)?;
        let b = *indices.get(&r.target)?;
        let (i, j) = if sides.contains_key(&a) {
            (a, b)
        } else {
            (b, a)
        };
        let Some(&side) = sides.get(&i) else {
            continue;
        };
        if !side.horizontal() || horizontal {
            continue;
        }
        let actor = &d.nodes[i];
        let case = &d.nodes[j];
        let (left, right) = crate::routing::actor_arms(actor.layout, &actor.name);
        let y = case.layout.center().y;
        let mut path = if side == Left {
            vec![right, Point::new(-8., y), Point::new(case.layout.pos.x, y)]
        } else {
            vec![
                left,
                Point::new(w + 8., y),
                Point::new(case.layout.pos.x + case.layout.size.x, y),
            ]
        };
        if i == b {
            path.reverse();
        }
        paths.insert(r.id, path);
    }
    Some(paths)
}

fn place_cases(
    d: &mut Diagram,
    sorted: &[usize],
    boundary: Option<usize>,
    horizontal: bool,
    pad: f32,
    compact: bool,
) -> (f32, f32) {
    let gap = spacing(d, "ranksep", 22.);
    let mut cross = 0_f32;
    for &i in sorted {
        let n = &mut d.nodes[i];
        let width = n
            .name
            .lines()
            .map(|s| text_width(s, 15.))
            .fold(0., f32::max);
        n.layout.size = Point::new(((width + 10.) / 0.72).clamp(115., 360.), 52.);
        n.reflow();
        if compact {
            n.layout.size.y -= 12.;
        }
        cross = cross.max(if horizontal {
            n.layout.size.y
        } else {
            n.layout.size.x
        });
    }
    if !horizontal && let Some(b) = boundary {
        cross = cross.max(text_width(&d.nodes[b].name, 16.));
    }
    let mut cursor = if horizontal { pad } else { 38. };
    for (pos, &i) in sorted.iter().enumerate() {
        if pos > 0 {
            let prev = d.nodes[sorted[pos - 1]].id;
            let id = d.nodes[i].id;
            let label = d.relations.iter().any(|r| {
                ((r.source == prev && r.target == id) || (r.source == id && r.target == prev))
                    && matches!(r.kind, RelationKind::Extend | RelationKind::Include)
            });
            cursor += if label {
                gap.max(if horizontal { 110. } else { 50. })
            } else {
                gap
            };
        }
        let l = &mut d.nodes[i].layout;
        if horizontal {
            l.pos = Point::new(cursor, 38. + (cross - l.size.y) / 2.);
            cursor += l.size.x;
        } else {
            l.pos = Point::new(pad + (cross - l.size.x) / 2., cursor);
            cursor += l.size.y;
        }
    }
    let (mut w, h) = if horizontal {
        (cursor + pad, 38. + cross + pad)
    } else {
        (cross + 2. * pad, cursor + pad)
    };
    if let Some(i) = boundary {
        w = w.max(text_width(&d.nodes[i].name, 16.) + 24.);
        d.nodes[i].layout = Layout::new(0., 0., w, h);
    }
    (w, h)
}

// Native documents have no decoded edge constraints. Honor their global
// direction on initial layout and on explicit rearrangement, not on every edit.
pub(super) fn native(d: &mut Diagram) -> bool {
    if d.kind != DiagramKind::UseCase || d.nodes.len() > 256 {
        return false;
    }
    let flow = match d.preamble.direction.as_deref() {
        Some("left to right direction") => Right,
        Some("top to bottom direction") => Down,
        _ => return false,
    };
    let mut candidate = d.clone();
    if arrange(&mut candidate, &[], flow).is_none() {
        return false;
    }
    d.nodes = candidate.nodes;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene;
    const SOURCE: &str = r#"@startuml
top to bottom direction
actor Guest
rectangle Hub {
  usecase C
  usecase A
  usecase B
  A -[hidden]down- B
  B -[hidden]down- C
}
actor Backend
actor Support
B -[hidden]left- Guest
Guest -- A
Guest -- B
B -right- Backend
Support -left- C
C .up.> B : <<extend>>
A .down.> B : <<include>>
@enduml"#;

    fn get<'a>(d: &'a Diagram, name: &str) -> &'a Node {
        d.nodes.iter().find(|n| n.name == name).unwrap()
    }

    #[test]
    fn explicit_constraints_override_flow_and_declaration_order() {
        for flow in ["top to bottom", "left to right"] {
            let p = project(&SOURCE.replace("top to bottom", flow)).unwrap();
            let d = &p.diagram;
            let boundary = get(d, "Hub").layout;
            assert!(get(d, "Guest").layout.center().x < boundary.pos.x);
            for actor in ["Backend", "Support"] {
                assert!(get(d, actor).layout.pos.x > boundary.pos.x + boundary.size.x);
            }
            let mut bottom = boundary.pos.y;
            for case in ["A", "B", "C"] {
                let l = get(d, case).layout;
                assert!(l.pos.y > bottom);
                bottom = l.pos.y + l.size.y;
                assert!(
                    boundary.contains(l.pos)
                        && boundary.contains(Point::new(l.pos.x + l.size.x, bottom))
                );
                assert!((l.center().x - get(d, "A").layout.center().x).abs() < 0.01);
            }
            assert_eq!(d.relations.len(), 6);
            let scene = scene::build_routed(d, Some(&p.paths));
            for (kind, from) in [(RelationKind::Extend, "C"), (RelationKind::Include, "A")] {
                let edge = d.relations.iter().find(|r| r.kind == kind).unwrap();
                assert_eq!(
                    (edge.source, edge.target),
                    (get(d, from).id, get(d, "B").id)
                );
                let line = scene
                    .items
                    .iter()
                    .find_map(|item| match &item.primitive {
                        scene::Primitive::Path {
                            points, dash: true, ..
                        } if item.owner == edge.id => Some(points),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(
                    line.first().unwrap().y > line.last().unwrap().y,
                    kind == RelationKind::Extend
                );
            }
            for path in p.paths.values() {
                for node in d.nodes.iter().filter(|n| n.kind == NodeKind::UseCase) {
                    let l = node.layout;
                    let inner =
                        Layout::new(l.pos.x + 1., l.pos.y + 1., l.size.x - 2., l.size.y - 2.);
                    assert!(
                        !path
                            .windows(2)
                            .any(|pair| crate::routing::segment_hits(pair[0], pair[1], inner))
                    );
                }
            }
        }
    }

    #[test]
    fn both_axes_and_contradictory_constraints() {
        let s = "@startuml\nactor User\nactor Service\nusecase First\nusecase Second\nSecond -[hidden]left- First\nUser -down- First\nService -up- Second\n@enduml";
        let d = project(s).unwrap().diagram;
        assert!(get(&d, "First").layout.pos.x < get(&d, "Second").layout.pos.x);
        assert!(get(&d, "User").layout.pos.y < get(&d, "First").layout.pos.y);
        assert!(get(&d, "Service").layout.pos.y > get(&d, "Second").layout.pos.y);
        assert!(project(&s.replace("@enduml", "First -[hidden]left- Second\n@enduml")).is_none());
        assert!(project(&s.replace("@enduml", "First -[hidden]down- Second\n@enduml")).is_none());
    }

    #[test]
    fn native_direction_change_repositions_existing_ids() {
        let s = "@startuml\ntop to bottom direction\nactor Client\nusecase Read\nusecase Edit\nClient -- Edit\n@enduml";
        let mut d = parse(s).unwrap();
        let id = get(&d, "Read").id;
        assert_eq!(
            get(&d, "Read").layout.center().y,
            get(&d, "Edit").layout.center().y
        );
        apply(&mut d, &s.replace("top to bottom", "left to right")).unwrap();
        assert_eq!(id, get(&d, "Read").id);
        assert_eq!(
            get(&d, "Read").layout.center().x,
            get(&d, "Edit").layout.center().x
        );
    }
}
