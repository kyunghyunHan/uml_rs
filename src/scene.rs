use crate::model::*;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use std::{collections::HashMap, fmt::Write, path::Path};
pub const FONT: &[u8] = include_bytes!("../assets/NanumGothic.ttf");
#[derive(Clone)]
pub enum Primitive {
    Rect {
        rect: Layout,
        fill: bool,
    },
    Ellipse(Layout),
    Path {
        points: Vec<Point>,
        dash: bool,
        closed: bool,
        fill: u8,
    },
    Text {
        pos: Point,
        text: String,
        size: f32,
        italic: bool,
        underline: bool,
    },
}
#[derive(Clone)]
pub struct Item {
    pub owner: Id,
    pub primitive: Primitive,
}
#[derive(Default)]
pub struct Scene {
    pub items: Vec<Item>,
    pub boxes: HashMap<Id, Layout>,
    pub event_y: HashMap<Id, f32>,
    pub background: Option<[u8; 4]>,
    pub styles: HashMap<Id, crate::plantuml::style::ShapeStyle>,
}
/// Cache only world geometry. View changes, selection and theme do not invalidate it.
#[derive(Default)]
pub struct SceneCache {
    diagram: Option<Diagram>,
    scene: std::sync::Arc<Scene>,
}
impl SceneCache {
    pub fn reflow_changed(&self, d: &mut Diagram) {
        let previous = self.diagram.as_ref().filter(|old| old.id == d.id);
        for (i, n) in d.nodes.iter_mut().enumerate() {
            if previous.and_then(|old| old.nodes.get(i)) != Some(n) {
                n.reflow();
            }
        }
        if previous.is_none_or(|old| old.nodes != d.nodes || old.sequence != d.sequence) {
            crate::plantuml::common::position_notes_reflowed(d);
        }
    }

    pub fn get(&mut self, d: &Diagram) -> std::sync::Arc<Scene> {
        let unchanged = self.diagram.as_ref().is_some_and(|old| {
            old.id == d.id
                && old.kind == d.kind
                && old.nodes == d.nodes
                && old.relations == d.relations
                && old.sequence == d.sequence
                && old.preamble == d.preamble
        });
        if !unchanged {
            self.scene = std::sync::Arc::new(build(d));
            self.diagram = Some(d.clone());
        }
        self.scene.clone()
    }
}
impl Scene {
    fn push(&mut self, owner: Id, p: Primitive) {
        self.items.push(Item {
            owner,
            primitive: p,
        });
    }
    fn rect(&mut self, id: Id, r: Layout, fill: bool) {
        self.push(id, Primitive::Rect { rect: r, fill });
    }
    fn line(&mut self, id: Id, pts: Vec<Point>, dash: bool) {
        self.push(
            id,
            Primitive::Path {
                points: pts,
                dash,
                closed: false,
                fill: 0,
            },
        );
    }
    fn text(&mut self, id: Id, x: f32, y: f32, s: impl Into<String>, size: f32) {
        self.push(
            id,
            Primitive::Text {
                pos: Point::new(x, y),
                text: s.into(),
                size,
                italic: false,
                underline: false,
            },
        );
    }
    pub fn bounds(&self) -> Option<Layout> {
        let mut min = Point::new(f32::INFINITY, f32::INFINITY);
        let mut max = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        for item in &self.items {
            let r = primitive_bounds(&item.primitive);
            min.x = min.x.min(r.pos.x);
            min.y = min.y.min(r.pos.y);
            max.x = max.x.max(r.pos.x + r.size.x);
            max.y = max.y.max(r.pos.y + r.size.y);
        }
        if !min.x.is_finite() {
            None
        } else {
            Some(Layout::new(
                min.x - 3.,
                min.y - 3.,
                max.x - min.x + 6.,
                max.y - min.y + 6.,
            ))
        }
    }
    pub fn selection_boxes(&self) -> HashMap<Id, Layout> {
        let mut boxes = self.boxes.clone();
        for item in &self.items {
            if self.boxes.contains_key(&item.owner) {
                continue;
            }
            let r = primitive_bounds(&item.primitive);
            boxes
                .entry(item.owner)
                .and_modify(|b| {
                    let x = b.pos.x.min(r.pos.x);
                    let y = b.pos.y.min(r.pos.y);
                    let right = (b.pos.x + b.size.x).max(r.pos.x + r.size.x);
                    let bottom = (b.pos.y + b.size.y).max(r.pos.y + r.size.y);
                    *b = Layout::new(x, y, right - x, bottom - y);
                })
                .or_insert(r);
        }
        boxes
    }
    pub fn hit(&self, p: Point, tolerance: f32) -> Option<Id> {
        self.hits(p, tolerance).first().copied()
    }
    pub fn hits(&self, p: Point, tolerance: f32) -> Vec<Id> {
        let mut out = vec![];
        for item in self.items.iter().rev() {
            let yes = match &item.primitive {
                Primitive::Path { points, .. } => points
                    .windows(2)
                    .any(|w| segment_distance(p, w[0], w[1]) < tolerance),
                Primitive::Rect { rect, fill: false } => {
                    let l = *rect;
                    let a = l.pos;
                    let b = Point::new(a.x + l.size.x, a.y);
                    let c = Point::new(b.x, a.y + l.size.y);
                    let d = Point::new(a.x, c.y);
                    [(a, b), (b, c), (c, d), (d, a)]
                        .iter()
                        .any(|(a, b)| segment_distance(p, *a, *b) < tolerance)
                        || Layout::new(a.x, a.y, l.size.x, 28.).contains(p)
                }
                _ => primitive_bounds(&item.primitive).contains(p),
            };
            if yes && !out.contains(&item.owner) {
                out.push(item.owner);
            }
        }
        out
    }
}
pub fn segment_distance(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy).max(0.0001)).clamp(0., 1.);
    ((p.x - a.x - t * dx).powi(2) + (p.y - a.y - t * dy).powi(2)).sqrt()
}
pub fn primitive_bounds(p: &Primitive) -> Layout {
    match p {
        Primitive::Rect { rect, .. } | Primitive::Ellipse(rect) => *rect,
        Primitive::Text {
            pos,
            text,
            size,
            italic,
            ..
        } => Layout::new(
            pos.x - 2.,
            pos.y - 2.,
            text_width(text, *size) + 4. + if *italic { size * 0.3 } else { 0. },
            size * 1.7,
        ),
        Primitive::Path { points, .. } => {
            let x = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
            let y = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
            let r = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
            let b = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
            Layout::new(x - 2., y - 2., r - x + 4., b - y + 4.)
        }
    }
}
fn arrow(s: &mut Scene, id: Id, end: Point, previous: Point, kind: u8) {
    let dx = end.x - previous.x;
    let dy = end.y - previous.y;
    let len = dx.hypot(dy).max(0.01);
    let ux = dx / len;
    let uy = dy / len;
    let back = Point::new(end.x - ux * 13., end.y - uy * 13.);
    let a = Point::new(back.x - uy * 6., back.y + ux * 6.);
    let b = Point::new(back.x + uy * 6., back.y - ux * 6.);
    let points = if kind >= 3 {
        vec![end, a, Point::new(end.x - ux * 26., end.y - uy * 26.), b]
    } else {
        vec![a, end, b]
    };
    s.push(
        id,
        Primitive::Path {
            points,
            dash: false,
            closed: kind != 0,
            fill: if kind == 2 || kind == 4 {
                2
            } else if kind == 0 {
                0
            } else {
                1
            },
        },
    );
}
fn navigation(s: &mut Scene, id: Id, end: Point, previous: Point, state: Navigability, gap: f32) {
    let len = (previous.x - end.x).hypot(previous.y - end.y).max(0.01);
    let u = Point::new((previous.x - end.x) / len, (previous.y - end.y) / len);
    let tip = Point::new(end.x + u.x * gap, end.y + u.y * gap);
    match state {
        Navigability::Unspecified => {}
        Navigability::Navigable => arrow(
            s,
            id,
            tip,
            Point::new(tip.x + u.x * 16., tip.y + u.y * 16.),
            0,
        ),
        Navigability::NonNavigable => {
            let c = Point::new(tip.x + u.x * 9., tip.y + u.y * 9.);
            for (a, b) in [((-4., -4.), (4., 4.)), ((-4., 4.), (4., -4.))] {
                s.line(
                    id,
                    vec![
                        Point::new(c.x + a.0, c.y + a.1),
                        Point::new(c.x + b.0, c.y + b.1),
                    ],
                    false,
                );
            }
        }
    }
}
/// The palette, canvas, SVG and PNG all use these same line/decoration primitives.
pub fn relation_line(
    s: &mut Scene,
    id: Id,
    kind: RelationKind,
    source_navigation: Navigability,
    target_navigation: Navigability,
    pts: &[Point],
) {
    if pts.len() < 2 {
        return;
    }
    let end = *pts.last().unwrap();
    let start = pts[0];
    s.line(
        id,
        pts.to_vec(),
        matches!(
            kind,
            RelationKind::Dependency
                | RelationKind::Realization
                | RelationKind::Include
                | RelationKind::Extend
                | RelationKind::Comment
        ),
    );
    match kind {
        RelationKind::Generalization | RelationKind::Realization => {
            arrow(s, id, end, pts[pts.len() - 2], 1)
        }
        RelationKind::Aggregation | RelationKind::Composition => arrow(
            s,
            id,
            start,
            pts[1],
            if kind == RelationKind::Composition {
                4
            } else {
                3
            },
        ),
        RelationKind::Association | RelationKind::Comment => {}
        _ => arrow(s, id, end, pts[pts.len() - 2], 0),
    }
    if kind.has_navigation() {
        navigation(
            s,
            id,
            start,
            pts[1],
            source_navigation,
            if matches!(kind, RelationKind::Aggregation | RelationKind::Composition) {
                26.
            } else {
                0.
            },
        );
        navigation(s, id, end, pts[pts.len() - 2], target_navigation, 0.);
    }
}
pub fn relation_preview(
    kind: RelationKind,
    source_navigation: Navigability,
    target_navigation: Navigability,
) -> Scene {
    let mut s = Scene::default();
    relation_line(
        &mut s,
        uuid::Uuid::nil(),
        kind,
        source_navigation,
        target_navigation,
        &[Point::new(0., 0.), Point::new(88., 0.)],
    );
    s
}
fn actor(s: &mut Scene, id: Id, r: Layout, name: &str) {
    let (body, lines) = crate::routing::actor_body(r, name);
    let map = |x: f32, y: f32| {
        Point::new(
            body.pos.x + x / 90. * body.size.x,
            body.pos.y + y / 100. * body.size.y,
        )
    };
    let h = map(33., 3.);
    s.push(
        id,
        Primitive::Ellipse(Layout::new(
            h.x,
            h.y,
            body.size.x * 24. / 90.,
            body.size.y * 24. / 100.,
        )),
    );
    for coords in [
        vec![(45., 27.), (45., 70.)],
        vec![(20., 43.), (70., 43.)],
        vec![(22., 96.), (45., 70.), (68., 96.)],
    ] {
        s.line(
            id,
            coords.into_iter().map(|(x, y)| map(x, y)).collect(),
            false,
        );
    }
    for (i, line) in lines.iter().enumerate() {
        s.text(
            id,
            r.center().x - text_width(line, 14.) / 2.,
            r.pos.y + body.size.y + 4. + i as f32 * 22.,
            line,
            14.,
        );
    }
}
fn draw_note(s: &mut Scene, n: &Node) {
    let r = n.layout;
    let x = r.pos.x;
    let y = r.pos.y;

    s.rect(n.id, r, true);
    s.line(
        n.id,
        vec![
            Point::new(x + r.size.x - 18., y),
            Point::new(x + r.size.x - 18., y + 18.),
            Point::new(x + r.size.x, y + 18.),
        ],
        false,
    );
    for (i, line) in crate::text_layout::wrap(&n.name, 14., r.size.x - 28.)
        .iter()
        .enumerate()
    {
        s.text(n.id, x + 10., y + 25. + i as f32 * 23., line, 14.);
    }
}

pub fn build(d: &Diagram) -> Scene {
    build_routed(d, None)
}
pub(crate) fn build_routed(d: &Diagram, paths: Option<&HashMap<Id, Vec<Point>>>) -> Scene {
    let mut scene = if d.kind == DiagramKind::Sequence {
        sequence_scene(&d.sequence)
    } else {
        graph_scene(d, paths)
    };
    if d.kind == DiagramKind::Sequence {
        for n in d.nodes.iter().filter(|n| n.kind == NodeKind::Note) {
            scene.boxes.insert(n.id, n.layout);
            draw_note(&mut scene, n);
        }
    }
    decorate(&mut scene, d);
    scene
}
fn decorate(scene: &mut Scene, d: &Diagram) {
    let styles = crate::plantuml::style::resolve(&d.preamble);
    scene.background = styles.background;
    for n in &d.nodes {
        let kind = match n.kind {
            NodeKind::Actor => "actor",
            NodeKind::UseCase => "usecase",
            NodeKind::Boundary => "boundary",
            NodeKind::Package => "package",
            NodeKind::Note => "note",
            NodeKind::Interface => "interface",
            NodeKind::Enumeration => "enum",
            NodeKind::State | NodeKind::InitialState | NodeKind::FinalState => "state",
            _ => "class",
        };
        let mut rule = styles.shape(kind);
        if n.kind == NodeKind::Note && rule.fill.is_none() {
            rule.fill = Some([255, 255, 224, 255]);
        }
        if let Some(color) = &n.color
            && let Some(color) = crate::plantuml::style::color(color)
        {
            rule.fill = Some(color);
        }
        scene.styles.insert(n.id, rule);
    }
    for p in &d.sequence.participants {
        scene.styles.insert(
            p.id,
            styles.shape(if p.actor { "actor" } else { "participant" }),
        );
    }
    for id in d
        .relations
        .iter()
        .map(|r| r.id)
        .chain(d.sequence.messages.iter().map(|m| m.id))
    {
        scene.styles.insert(id, styles.shape("arrow"));
    }
    let bounds = scene.bounds().unwrap_or(Layout::new(0., 0., 500., 100.));
    let width = bounds.size.x.max(300.);
    let mut top = bounds.pos.y - 18.;
    for (index, (word, text, size)) in [
        ("title", &d.preamble.title, styles.title_size.unwrap_or(22.)),
        ("header", &d.preamble.header, 13.),
    ]
    .into_iter()
    .enumerate()
    {
        if text.is_empty() {
            continue;
        }
        let lines = crate::text_layout::wrap(text, size, width.max(700.));
        top -= lines.len() as f32 * (size + 8.);
        let owner = uuid::Uuid::from_u128(d.id.as_u128() ^ (index as u128 + 1));
        scene.styles.insert(owner, styles.shape(word));
        for (i, line) in lines.iter().enumerate() {
            let x = aligned_x(d, word, bounds, text_width(line, size));
            scene.text(owner, x, top + i as f32 * (size + 8.), line, size);
        }
        top -= 12.;
    }
    let mut bottom = bounds.pos.y + bounds.size.y + 20.;
    for (index, (word, text)) in [
        ("caption", &d.preamble.caption),
        ("legend", &d.preamble.legend),
        ("footer", &d.preamble.footer),
    ]
    .into_iter()
    .enumerate()
    {
        if text.is_empty() {
            continue;
        }
        let owner = uuid::Uuid::from_u128(d.id.as_u128() ^ (index as u128 + 3));
        scene.styles.insert(owner, styles.shape(word));
        for line in crate::text_layout::wrap(text, 14., width.max(700.)) {
            let x = aligned_x(d, word, bounds, text_width(&line, 14.));
            scene.text(owner, x, bottom, line, 14.);
            bottom += 23.;
        }
        bottom += 12.;
    }
}
fn aligned_x(d: &Diagram, word: &str, bounds: Layout, text_width: f32) -> f32 {
    match d
        .preamble
        .alignments
        .get(word)
        .map(String::as_str)
        .unwrap_or("center")
    {
        "left" => bounds.pos.x,
        "right" => bounds.pos.x + bounds.size.x - text_width,
        _ => bounds.pos.x + (bounds.size.x - text_width) / 2.,
    }
}
fn graph_scene(d: &Diagram, paths: Option<&HashMap<Id, Vec<Point>>>) -> Scene {
    let mut prepared = d.clone();
    if d.kind == DiagramKind::UseCase {
        // Keep the source and model intact. Only coalesce identical dependency
        // glyphs, never a reverse edge or an association with the same ends.
        let mut seen = std::collections::HashSet::new();
        prepared.relations.retain(|r| {
            !matches!(r.kind, RelationKind::Include | RelationKind::Extend)
                || seen.insert((
                    r.source,
                    r.target,
                    r.kind == RelationKind::Extend,
                    r.name.clone(),
                ))
        });
    }
    if paths.is_none() {
        for n in &mut prepared.nodes {
            n.reflow();
        }
    }
    let d = &prepared;
    let mut s = Scene::default();
    for n in d
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, NodeKind::Boundary | NodeKind::Package))
    {
        s.boxes.insert(n.id, n.layout);
        s.rect(n.id, n.layout, false);
        s.text(
            n.id,
            n.layout.pos.x + 10.,
            n.layout.pos.y + 5.,
            &n.name,
            16.,
        );
    }
    let mut relation_labels = Vec::new();
    let relation_paths: Vec<_> = d
        .relations
        .iter()
        .map(|r| {
            paths
                .and_then(|map| map.get(&r.id))
                .cloned()
                .unwrap_or_else(|| crate::routing::path(d, r))
        })
        .collect();
    let segments: Vec<_> = relation_paths
        .iter()
        .flat_map(|p| p.windows(2).map(|w| (w[0], w[1])))
        .collect();
    let mut occupied: Vec<Layout> = relation_paths
        .iter()
        .flat_map(|p| {
            [p.first(), p.last()]
                .into_iter()
                .flatten()
                .map(|p| Layout::new(p.x - 30., p.y - 30., 60., 60.))
        })
        .collect();
    // Relations are rendered behind nodes; endpoints are attached to current geometry.
    for (r, pts) in d.relations.iter().zip(&relation_paths) {
        if pts.len() < 2 {
            continue;
        }
        relation_line(
            &mut s,
            r.id,
            r.kind,
            r.source_navigation,
            if d.kind == DiagramKind::StateMachine {
                Navigability::Navigable
            } else {
                r.target_navigation
            },
            pts,
        );
        let end = *pts.last().unwrap();
        let start = pts[0];
        let label = match r.kind {
            RelationKind::Include => format!("«include» {}", r.name),
            RelationKind::Extend => format!("«extend» {}", r.name),
            _ => r.name.clone(),
        };
        if !label.trim().is_empty() {
            let lines = crate::text_layout::wrap(&label, 13., 220.);
            let size = Point::new(
                lines.iter().map(|s| text_width(s, 13.)).fold(0., f32::max),
                lines.len() as f32 * 22.,
            );
            let origin = if paths.is_some()
                && pts.len() == 2
                && (start.x - end.x).abs() < 0.1
                && matches!(r.kind, RelationKind::Extend | RelationKind::Include)
                && (start.y - end.y).abs() > size.y + 16.
            {
                Point::new(start.x + 10., (start.y + end.y - size.y) / 2.)
            } else {
                crate::routing::label_position_avoiding(d, pts, size, &occupied, &segments)
            };
            occupied.push(Layout::new(origin.x, origin.y, size.x, size.y));
            for (i, line) in lines.into_iter().enumerate() {
                relation_labels.push((
                    r.id,
                    Point::new(origin.x, origin.y + i as f32 * 22.),
                    line,
                    13.,
                ));
            }
        }

        for (endpoint, toward, text) in [
            (
                start,
                pts[1],
                format!("{} {}", r.source_role, r.source_multiplicity),
            ),
            (
                end,
                pts[pts.len() - 2],
                format!("{} {}", r.target_role, r.target_multiplicity),
            ),
        ] {
            if text.trim().is_empty() {
                continue;
            }
            let lines = crate::text_layout::wrap(text.trim(), 12., 160.);
            let size = Point::new(
                lines.iter().map(|s| text_width(s, 12.)).fold(0., f32::max),
                lines.len() as f32 * 22.,
            );
            let pos = crate::routing::endpoint_label_position(
                d, endpoint, toward, size, &occupied, &segments,
            );
            occupied.push(Layout::new(pos.x, pos.y, size.x, size.y));
            for (i, line) in lines.into_iter().enumerate() {
                relation_labels.push((r.id, Point::new(pos.x, pos.y + i as f32 * 22.), line, 12.));
            }
        }
    }
    for n in d
        .nodes
        .iter()
        .filter(|n| !matches!(n.kind, NodeKind::Boundary | NodeKind::Package))
    {
        let r = n.layout;
        let x = r.pos.x;
        let y = r.pos.y;
        s.boxes.insert(n.id, r);
        match n.kind {
            NodeKind::Actor => actor(&mut s, n.id, r, &n.name),
            NodeKind::InitialState | NodeKind::FinalState => {
                if n.kind == NodeKind::FinalState {
                    s.push(n.id, Primitive::Ellipse(r));
                }
                let radius = if n.kind == NodeKind::FinalState {
                    0.3
                } else {
                    0.48
                };
                let center = r.center();
                let points = (0..32)
                    .map(|i| {
                        let angle = i as f32 * std::f32::consts::TAU / 32.;
                        Point::new(
                            center.x + angle.cos() * r.size.x * radius,
                            center.y + angle.sin() * r.size.y * radius,
                        )
                    })
                    .collect();
                s.push(
                    n.id,
                    Primitive::Path {
                        points,
                        dash: false,
                        closed: true,
                        fill: 2,
                    },
                );
            }
            NodeKind::State => {
                let radius = 12_f32.min(r.size.x / 2.).min(r.size.y / 2.);
                let mut points = Vec::new();
                for (cx, cy, start) in [
                    (x + r.size.x - radius, y + radius, -90.),
                    (x + r.size.x - radius, y + r.size.y - radius, 0.),
                    (x + radius, y + r.size.y - radius, 90.),
                    (x + radius, y + radius, 180.),
                ] {
                    for i in 0..=6 {
                        let angle = (start + i as f32 * 15.).to_radians();
                        points.push(Point::new(
                            cx + radius * angle.cos(),
                            cy + radius * angle.sin(),
                        ));
                    }
                }
                s.push(
                    n.id,
                    Primitive::Path {
                        points,
                        dash: false,
                        closed: true,
                        fill: 1,
                    },
                );
                for (i, line) in crate::text_layout::wrap(&n.name, 15., r.size.x - 20.)
                    .iter()
                    .enumerate()
                {
                    s.text(n.id, x + 10., y + 20. + i as f32 * 23., line, 15.);
                }
            }
            NodeKind::UseCase => {
                s.push(n.id, Primitive::Ellipse(r));
                let lines = crate::text_layout::wrap(&n.name, 15., r.size.x * 0.72);
                for (i, line) in lines.iter().enumerate() {
                    s.text(
                        n.id,
                        x + (r.size.x - text_width(line, 15.)) / 2.,
                        y + (r.size.y - lines.len() as f32 * 23.) / 2. + i as f32 * 23.,
                        line,
                        15.,
                    );
                }
            }
            NodeKind::Note => draw_note(&mut s, n),
            _ => {
                let layout = crate::text_layout::class_layout(
                    n,
                    if n.sizing == SizeMode::Manual {
                        Some(r.size.x)
                    } else {
                        None
                    },
                );
                s.rect(n.id, r, true);
                for yy in layout.separators {
                    s.line(
                        n.id,
                        vec![Point::new(x, y + yy), Point::new(x + r.size.x, y + yy)],
                        false,
                    );
                }
                for line in layout.lines {
                    s.push(
                        n.id,
                        Primitive::Text {
                            pos: Point::new(x + line.pos.x, y + line.pos.y),
                            text: line.text,
                            size: line.size,
                            italic: line.italic,
                            underline: line.underline,
                        },
                    );
                }
            }
        }
    }
    for (id, pos, text, size) in relation_labels {
        s.text(id, pos.x, pos.y, text, size);
    }

    s
}
fn sequence_scene(seq: &Sequence) -> Scene {
    let layout = crate::sequence_layout::layout(seq);
    let mut s = Scene {
        event_y: layout.events.clone(),
        ..Default::default()
    };
    for f in &layout.fragments {
        s.rect(f.id, f.rect, false);
        s.boxes.insert(f.id, f.rect);
        for (i, line) in f.title.iter().enumerate() {
            s.text(
                f.id,
                f.rect.pos.x + 10.,
                f.rect.pos.y + 6. + i as f32 * 23.,
                line,
                14.,
            );
        }
        if let Some((y, lines)) = &f.split {
            s.line(
                f.id,
                vec![
                    Point::new(f.rect.pos.x, *y),
                    Point::new(f.rect.pos.x + f.rect.size.x, *y),
                ],
                true,
            );
            for (i, line) in lines.iter().enumerate() {
                s.text(f.id, f.rect.pos.x + 12., y + 5. + i as f32 * 22., line, 13.);
            }
        }
    }
    for p in &seq.participants {
        let r = layout.participants[&p.id];
        s.boxes.insert(p.id, r);
        if p.actor {
            actor(&mut s, p.id, r, &p.name);
        } else {
            s.rect(p.id, r, true);
            let lines = crate::text_layout::wrap(&p.name, 15., r.size.x - 20.);
            for (i, line) in lines.iter().enumerate() {
                s.text(
                    p.id,
                    r.center().x - text_width(line, 15.) / 2.,
                    r.pos.y + 12. + i as f32 * 23.,
                    line,
                    15.,
                );
            }
        }
        let (start, end) = layout.lifelines[&p.id];
        s.line(
            p.id,
            vec![
                Point::new(r.center().x, start),
                Point::new(r.center().x, end),
            ],
            true,
        );
    }
    let mut bars: Vec<_> = layout.activations.iter().collect();
    bars.sort_by(|a, b| a.1.pos.x.total_cmp(&b.1.pos.x));
    for (&id, &rect) in bars {
        s.rect(id, rect, true);
        s.boxes.insert(id, rect);
    }
    for m in &layout.messages {
        s.line(
            m.id,
            m.points.clone(),
            matches!(m.kind, MessageKind::Return | MessageKind::Create),
        );
        arrow(
            &mut s,
            m.id,
            *m.points.last().unwrap(),
            m.points[m.points.len() - 2],
            if m.kind == MessageKind::Sync { 2 } else { 0 },
        );
        for (pos, line) in &m.labels {
            s.text(m.id, pos.x, pos.y, line, 14.);
        }
    }
    for (&id, &point) in &layout.destroyed {
        for sign in [-1., 1.] {
            s.line(
                id,
                vec![
                    Point::new(point.x - 10., point.y - 10. * sign),
                    Point::new(point.x + 10., point.y + 10. * sign),
                ],
                false,
            );
        }
    }
    s
}
fn rgba(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}
fn css(c: [u8; 4]) -> String {
    if c[3] == 0 {
        "none".into()
    } else {
        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
    }
}
fn color() -> Color32 {
    Color32::from_rgb(36, 48, 68)
}
pub fn paint(scene: &Scene, painter: &egui::Painter, origin: Pos2, pan: Point, zoom: f32) {
    let map = |p: Point| Pos2::new(origin.x + pan.x + p.x * zoom, origin.y + pan.y + p.y * zoom);
    if let Some(background) = scene.background {
        painter.rect_filled(
            painter.clip_rect(),
            0.,
            Color32::from_rgba_unmultiplied(
                background[0],
                background[1],
                background[2],
                background[3],
            ),
        );
    }
    for item in &scene.items {
        let bounds = primitive_bounds(&item.primitive);
        let screen = Rect::from_min_size(
            map(bounds.pos),
            egui::vec2(bounds.size.x * zoom, bounds.size.y * zoom),
        );
        if !painter.clip_rect().intersects(screen.expand(2. * zoom)) {
            continue;
        }

        let rule = scene.styles.get(&item.owner).cloned().unwrap_or_default();
        let stroke_color = rule.stroke.map(rgba).unwrap_or_else(color);
        let text_color = rule.text.map(rgba).unwrap_or_else(color);
        let fill_color = rule.fill.map(rgba).unwrap_or(Color32::WHITE);
        let stroke = Stroke::new(1.5 * zoom, stroke_color);
        match &item.primitive {
            Primitive::Rect { rect, fill } => {
                let r = Rect::from_min_size(
                    map(rect.pos),
                    egui::vec2(rect.size.x * zoom, rect.size.y * zoom),
                );
                painter.rect(
                    r,
                    0.,
                    if *fill || rule.fill.is_some() {
                        fill_color
                    } else {
                        Color32::TRANSPARENT
                    },
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
            Primitive::Ellipse(r) => {
                painter.add(egui::epaint::EllipseShape {
                    center: map(r.center()),
                    radius: egui::vec2(r.size.x * zoom / 2., r.size.y * zoom / 2.),
                    fill: fill_color,
                    stroke,
                });
            }
            Primitive::Path {
                points,
                dash,
                closed,
                fill,
            } => {
                let p: Vec<_> = points.iter().map(|p| map(*p)).collect();
                if *closed {
                    painter.add(egui::Shape::convex_polygon(
                        p,
                        if *fill == 2 { stroke_color } else { fill_color },
                        stroke,
                    ));
                } else {
                    for w in p.windows(2) {
                        if *dash {
                            let v = w[1] - w[0];
                            let len = v.length();
                            let dir = v.normalized();
                            let mut at = 0.;
                            while at < len {
                                painter.line_segment(
                                    [w[0] + dir * at, w[0] + dir * (at + 6. * zoom).min(len)],
                                    stroke,
                                );
                                at += 11. * zoom;
                            }
                        } else {
                            painter.line_segment([w[0], w[1]], stroke);
                        }
                    }
                }
            }
            Primitive::Text {
                pos,
                text,
                size,
                italic,
                underline,
            } => {
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    text,
                    0.,
                    egui::TextFormat {
                        font_id: egui::FontId::proportional(size * zoom),
                        color: text_color,
                        italics: *italic,
                        underline: if *underline {
                            Stroke::new(zoom, text_color)
                        } else {
                            Stroke::NONE
                        },
                        ..Default::default()
                    },
                );
                let galley = painter.layout_job(job);
                painter.galley(map(*pos), galley, text_color);
            }
        }
    }
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
#[derive(Clone)]
pub struct ExportOptions {
    pub scale: u32,
    pub margin: u32,
    pub transparent: bool,
}
impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            scale: 2,
            margin: 32,
            transparent: false,
        }
    }
}
pub fn svg(scene: &Scene, options: &ExportOptions) -> Result<(String, u32, u32), String> {
    let r = scene.bounds().ok_or("빈 다이어그램은 내보낼 수 없습니다")?;
    if !(1..=3).contains(&options.scale) || options.margin > 1000 {
        return Err("배율 또는 여백이 올바르지 않습니다".into());
    }
    let w = (r.size.x.ceil() + options.margin as f32 * 2.) * options.scale as f32;
    let h = (r.size.y.ceil() + options.margin as f32 * 2.) * options.scale as f32;
    if !w.is_finite() || !h.is_finite() || w > 16384. || h > 16384. || w * h > 40_000_000. {
        return Err("PNG 최대 크기(16,384px / 4천만 픽셀)를 초과했습니다. 배율을 낮추세요".into());
    }
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{} {} {} {}\">",
        r.pos.x - options.margin as f32,
        r.pos.y - options.margin as f32,
        w / options.scale as f32,
        h / options.scale as f32
    );
    if !options.transparent {
        let _ = write!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
            r.pos.x - options.margin as f32,
            r.pos.y - options.margin as f32,
            w / options.scale as f32,
            h / options.scale as f32,
            scene.background.map(css).unwrap_or_else(|| "white".into())
        );
    }
    out.push_str(
        "<g stroke=\"#243044\" stroke-width=\"1.5\" fill=\"none\" stroke-linejoin=\"round\">",
    );
    for item in &scene.items {
        let rule = scene.styles.get(&item.owner).cloned().unwrap_or_default();
        let stroke_color = rule.stroke.map(css).unwrap_or_else(|| "#243044".into());
        let fill_color = rule.fill.map(css).unwrap_or_else(|| "white".into());
        let text_color = rule.text.map(css).unwrap_or_else(|| "#243044".into());
        let _ = write!(out, "<g stroke=\"{stroke_color}\">");
        match &item.primitive {
            Primitive::Rect { rect: r, fill } => {
                let _ = write!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
                    r.pos.x,
                    r.pos.y,
                    r.size.x,
                    r.size.y,
                    if *fill || rule.fill.is_some() {
                        fill_color.as_str()
                    } else {
                        "none"
                    }
                );
            }
            Primitive::Ellipse(r) => {
                let c = r.center();
                let _ = write!(
                    out,
                    "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{}\"/>",
                    c.x,
                    c.y,
                    r.size.x / 2.,
                    r.size.y / 2.,
                    fill_color
                );
            }
            Primitive::Path {
                points,
                dash,
                closed,
                fill,
            } => {
                let pts = points
                    .iter()
                    .map(|p| format!("{},{}", p.x, p.y))
                    .collect::<Vec<_>>()
                    .join(" ");
                let _ = write!(
                    out,
                    "<{} points=\"{}\" fill=\"{}\" {}/>",
                    if *closed { "polygon" } else { "polyline" },
                    pts,
                    match fill {
                        1 => fill_color.as_str(),
                        2 => stroke_color.as_str(),
                        _ => "none",
                    },
                    if *dash {
                        "stroke-dasharray=\"6 5\""
                    } else {
                        ""
                    }
                );
            }
            Primitive::Text {
                pos,
                text,
                size,
                italic,
                underline,
            } => {
                let baseline = pos.y + size * 1.05;
                // The bundled font has no italic face; apply the same synthetic slant as the UI.
                let transform = if *italic {
                    format!("translate({} {}) skewX(-12)", pos.x, baseline)
                } else {
                    format!("translate({} {})", pos.x, baseline)
                };
                let _ = write!(
                    out,
                    "<text x=\"0\" y=\"0\" transform=\"{}\" font-family=\"NanumGothic\" font-size=\"{}\" fill=\"{}\" stroke=\"none\" text-decoration=\"{}\">{}</text>",
                    transform,
                    size,
                    text_color,
                    if *underline { "underline" } else { "none" },
                    escape(text)
                );
            }
        }
        out.push_str("</g>");
    }
    out.push_str("</g></svg>");
    Ok((out, w as u32, h as u32))
}
pub fn export_png(
    scene: &Scene,
    path: &Path,
    options: &ExportOptions,
) -> Result<(u32, u32), String> {
    crate::export::png(scene, path, options)
}
