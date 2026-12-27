use crate::{model::*, scene::segment_distance};
/// Fixed 14-unit actor label; geometric body stretches with the available layout.
pub fn actor_body(r: Layout, name: &str) -> (Layout, Vec<String>) {
    let lines = crate::text_layout::wrap(name, 14., (r.size.x - 8.).max(20.));
    let h = (r.size.y - lines.len() as f32 * 22. - 6.).max(20.);
    (Layout::new(r.pos.x, r.pos.y, r.size.x, h), lines)
}
pub fn actor_arms(r: Layout, name: &str) -> (Point, Point) {
    let (b, _) = actor_body(r, name);
    let c = b.center().x;
    let y = b.pos.y + b.size.y * 0.43;
    (
        Point::new(c - b.size.x * 25. / 90., y),
        Point::new(c + b.size.x * 25. / 90., y),
    )
}
pub fn anchor(n: &Node, toward: Point) -> Point {
    let r = n.layout;
    let c = r.center();
    let dx = toward.x - c.x;
    let dy = toward.y - c.y;
    if n.kind == NodeKind::Actor {
        let (a, b) = actor_arms(r, &n.name);
        if dy < 0. && dx.abs() <= dy.abs() * 0.5 {
            let (body, _) = actor_body(r, &n.name);
            return Point::new(c.x, body.pos.y + body.size.y * 0.03);
        }
        return if dx >= 0. { b } else { a };
    }
    if matches!(
        n.kind,
        NodeKind::UseCase | NodeKind::InitialState | NodeKind::FinalState
    ) {
        let t = 1.
            / ((dx / (r.size.x / 2.)).powi(2) + (dy / (r.size.y / 2.)).powi(2))
                .sqrt()
                .max(0.001);
        return Point::new(c.x + dx * t, c.y + dy * t);
    }
    if dx.abs() / r.size.x > dy.abs() / r.size.y {
        Point::new(
            if dx >= 0. {
                r.pos.x + r.size.x
            } else {
                r.pos.x
            },
            c.y,
        )
    } else {
        Point::new(
            c.x,
            if dy >= 0. {
                r.pos.y + r.size.y
            } else {
                r.pos.y
            },
        )
    }
}
pub fn simplify(points: Vec<Point>) -> Vec<Point> {
    let mut out = vec![];
    for p in points {
        if out.last() != Some(&p) {
            out.push(p);
        }
    }
    let mut i = 1;
    while i + 1 < out.len() {
        let a: Point = out[i - 1];
        let b: Point = out[i];
        let c: Point = out[i + 1];
        let u = Point::new(b.x - a.x, b.y - a.y);
        let v = Point::new(c.x - b.x, c.y - b.y);
        if (u.x * v.y - u.y * v.x).abs() < 0.001 && u.x * v.x + u.y * v.y >= 0. {
            out.remove(i);
        } else {
            i += 1;
        }
    }
    out
}
fn orthogonal(start: Point, end: Point, mid: f32, vertical: bool) -> Vec<Point> {
    if vertical {
        vec![start, Point::new(start.x, mid), Point::new(end.x, mid), end]
    } else {
        vec![start, Point::new(mid, start.y), Point::new(mid, end.y), end]
    }
}
fn legacy_path(d: &Diagram, r: &Relation) -> Vec<Point> {
    let (Some(a), Some(b)) = (
        d.nodes.iter().find(|n| n.id == r.source),
        d.nodes.iter().find(|n| n.id == r.target),
    ) else {
        return vec![];
    };
    if !r.waypoints.is_empty() {
        let start = anchor(a, r.waypoints[0]);
        let end = anchor(b, *r.waypoints.last().unwrap());
        let mut pts = vec![start];
        for &p in r.waypoints.iter().chain(std::iter::once(&end)) {
            let prev = *pts.last().unwrap();
            if prev.x != p.x && prev.y != p.y {
                pts.push(Point::new(p.x, prev.y));
            }
            pts.push(p);
        }
        return simplify(pts);
    }
    let ac = a.layout.center();
    let bc = b.layout.center();
    if a.id == b.id {
        let start = anchor(a, Point::new(ac.x + 10000., ac.y));
        let end = anchor(a, Point::new(ac.x, ac.y - 10000.));
        return vec![
            start,
            Point::new(start.x + 60., start.y),
            Point::new(start.x + 60., a.layout.pos.y - 45.),
            Point::new(end.x, a.layout.pos.y - 45.),
            end,
        ];
    }
    let horizontal = (ac.x - bc.x).abs() > a.layout.size.x / 2. + b.layout.size.x / 2. + 25.;
    let make = |vertical: bool, mid: f32| {
        let start = port_position(
            a,
            r.source_port,
            if vertical {
                Point::new(ac.x, mid)
            } else {
                Point::new(mid, ac.y)
            },
        );
        let end = port_position(
            b,
            r.target_port,
            if vertical {
                Point::new(bc.x, mid)
            } else {
                Point::new(mid, bc.y)
            },
        );
        if vertical && (a.kind == NodeKind::Actor || b.kind == NodeKind::Actor) {
            let outside = |n: &Node, anchor: Point| {
                if n.kind == NodeKind::Actor {
                    if anchor.x >= n.layout.center().x {
                        n.layout.pos.x + n.layout.size.x + 25.
                    } else {
                        n.layout.pos.x - 25.
                    }
                } else {
                    anchor.x
                }
            };
            let ax = outside(a, start);
            let bx = outside(b, end);
            simplify(vec![
                start,
                Point::new(ax, start.y),
                Point::new(ax, mid),
                Point::new(bx, mid),
                Point::new(bx, end.y),
                end,
            ])
        } else {
            simplify(orthogonal(start, end, mid, vertical))
        }
    };
    if let Some(mid) = r.bend {
        return make(!horizontal, mid);
    }
    let mut candidates = vec![make(
        !horizontal,
        if horizontal {
            (ac.x + bc.x) / 2.
        } else {
            (ac.y + bc.y) / 2.
        },
    )];
    for n in &d.nodes {
        if n.id == a.id || n.id == b.id || matches!(n.kind, NodeKind::Boundary | NodeKind::Package)
        {
            continue;
        }
        candidates.push(make(false, n.layout.pos.x - 35.));
        candidates.push(make(false, n.layout.pos.x + n.layout.size.x + 35.));
        candidates.push(make(true, n.layout.pos.y - 35.));
        candidates.push(make(true, n.layout.pos.y + n.layout.size.y + 35.));
    }
    best_path(candidates, |points, limit| score(d, r, points, limit))
        .map(|(_, points)| points)
        .unwrap_or_default()
}

// All routing penalties are nonnegative. Stop scoring a candidate as soon as
// it cannot beat the best complete score; retain the original first-on-tie order.
fn best_path(
    candidates: impl IntoIterator<Item = Vec<Point>>,
    mut score: impl FnMut(&[Point], f32) -> f32,
) -> Option<(f32, Vec<Point>)> {
    let mut best: Option<(f32, Vec<Point>)> = None;
    for points in candidates {
        let limit = best.as_ref().map_or(f32::INFINITY, |best| best.0);
        let cost = score(&points, limit);
        if best
            .as_ref()
            .is_none_or(|best| cost.total_cmp(&best.0).is_lt())
        {
            best = Some((cost, points));
        }
    }
    best
}

fn score(d: &Diagram, r: &Relation, pts: &[Point], limit: f32) -> f32 {
    let mut score = 0.;
    for w in pts.windows(2) {
        let len = (w[1].x - w[0].x).hypot(w[1].y - w[0].y);
        score += len;
        if score > limit {
            return score;
        }
        for n in &d.nodes {
            if n.id == r.source
                || n.id == r.target
                || matches!(n.kind, NodeKind::Boundary | NodeKind::Package)
            {
                continue;
            }
            let b = n.layout;
            let pad = 8.;
            let hit = if (w[0].x - w[1].x).abs() < 0.01 {
                w[0].x > b.pos.x - pad
                    && w[0].x < b.pos.x + b.size.x + pad
                    && w[0].y.min(w[1].y) < b.pos.y + b.size.y + pad
                    && w[0].y.max(w[1].y) > b.pos.y - pad
            } else {
                w[0].y > b.pos.y - pad
                    && w[0].y < b.pos.y + b.size.y + pad
                    && w[0].x.min(w[1].x) < b.pos.x + b.size.x + pad
                    && w[0].x.max(w[1].x) > b.pos.x - pad
            };
            if hit {
                score += 100_000.;
                if score > limit {
                    return score;
                }
            }
        }
    }
    score
}
pub fn closest_segment(points: &[Point], p: Point) -> Option<usize> {
    points
        .windows(2)
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            segment_distance(p, a[0], a[1]).total_cmp(&segment_distance(p, b[0], b[1]))
        })
        .map(|a| a.0)
}

/// Prefer labels in free space beside the longest segments; avoid covering classifiers.
pub fn label_position(d: &Diagram, points: &[Point], size: Point) -> Point {
    let mut candidates = vec![];
    for w in points.windows(2) {
        let c = Point::new((w[0].x + w[1].x) / 2., (w[0].y + w[1].y) / 2.);
        candidates.extend([
            Point::new(c.x - size.x / 2., c.y - size.y - 8.),
            Point::new(c.x - size.x / 2., c.y + 8.),
            Point::new(c.x + 12., c.y - size.y / 2.),
            Point::new(c.x - size.x - 12., c.y - size.y / 2.),
        ]);
    }
    candidates
        .into_iter()
        .min_by_key(|p| {
            d.nodes
                .iter()
                .filter(|n| !matches!(n.kind, NodeKind::Boundary | NodeKind::Package))
                .filter(|n| {
                    let r = n.layout;
                    p.x < r.pos.x + r.size.x
                        && p.x + size.x > r.pos.x
                        && p.y < r.pos.y + r.size.y
                        && p.y + size.y > r.pos.y
                })
                .count()
        })
        .unwrap_or_default()
}

pub fn port_position(node: &Node, port: ConnectionPoint, toward: Point) -> Point {
    let r = node.layout;
    let p = match port.side {
        PortSide::Auto => return anchor(node, toward),
        PortSide::Top => Point::new(r.pos.x + r.size.x * port.offset, r.pos.y),
        PortSide::Bottom => Point::new(r.pos.x + r.size.x * port.offset, r.pos.y + r.size.y),
        PortSide::Left => Point::new(r.pos.x, r.pos.y + r.size.y * port.offset),
        PortSide::Right => Point::new(r.pos.x + r.size.x, r.pos.y + r.size.y * port.offset),
    };
    if matches!(node.kind, NodeKind::UseCase | NodeKind::Actor) {
        anchor(node, p)
    } else {
        p
    }
}
pub fn port_at(node: &Node, p: Point) -> ConnectionPoint {
    let r = node.layout;
    let distances = [
        (PortSide::Top, (p.y - r.pos.y).abs()),
        (PortSide::Bottom, (p.y - r.pos.y - r.size.y).abs()),
        (PortSide::Left, (p.x - r.pos.x).abs()),
        (PortSide::Right, (p.x - r.pos.x - r.size.x).abs()),
    ];
    let side = distances
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
        .0;
    let offset = if matches!(side, PortSide::Top | PortSide::Bottom) {
        (p.x - r.pos.x) / r.size.x
    } else {
        (p.y - r.pos.y) / r.size.y
    };
    ConnectionPoint {
        side,
        offset: offset.clamp(0., 1.),
    }
}
fn outward(node: &Node, port: ConnectionPoint, p: Point, distance: f32) -> Point {
    let side = if port.side == PortSide::Auto {
        if node.kind == NodeKind::Actor && (p.x - node.layout.center().x).abs() > 1. {
            if p.x < node.layout.center().x {
                PortSide::Left
            } else {
                PortSide::Right
            }
        } else {
            port_at(node, p).side
        }
    } else {
        port.side
    };
    let (dx, dy) = match side {
        PortSide::Left => (-distance, 0.),
        PortSide::Right => (distance, 0.),
        PortSide::Bottom => (0., distance),
        _ => (0., -distance),
    };
    let mut out = Point::new(p.x + dx, p.y + dy);
    if node.kind == NodeKind::Actor {
        match side {
            PortSide::Left => out.x = out.x.min(node.layout.pos.x - 16.),
            PortSide::Right => out.x = out.x.max(node.layout.pos.x + node.layout.size.x + 16.),
            _ => {}
        }
    }
    out
}
/// Strict interior intersection: touching an edge does not count as crossing the node.
pub fn segment_hits(a: Point, b: Point, r: Layout) -> bool {
    let min = Point::new(r.pos.x + 0.05, r.pos.y + 0.05);
    let max = Point::new(r.pos.x + r.size.x - 0.05, r.pos.y + r.size.y - 0.05);
    let mut lo: f32 = 0.;
    let mut hi: f32 = 1.;
    for (start, delta, lower, upper) in [
        (a.x, b.x - a.x, min.x, max.x),
        (a.y, b.y - a.y, min.y, max.y),
    ] {
        if delta.abs() < 0.0001 {
            if start < lower || start > upper {
                return false;
            }
        } else {
            let t1 = (lower - start) / delta;
            let t2 = (upper - start) / delta;
            lo = lo.max(t1.min(t2));
            hi = hi.min(t1.max(t2));
            if lo > hi {
                return false;
            }
        }
    }
    hi > 0.0001 && lo < 0.9999
}
fn obstacles(d: &Diagram) -> impl Iterator<Item = &Node> {
    d.nodes
        .iter()
        .filter(|n| !matches!(n.kind, NodeKind::Package | NodeKind::Boundary))
}
fn route_score(d: &Diagram, r: &Relation, points: &[Point]) -> f32 {
    route_score_bounded(d, r, points, f32::INFINITY)
}
fn route_score_bounded(d: &Diagram, r: &Relation, points: &[Point], limit: f32) -> f32 {
    let mut cost = points.len().saturating_sub(2) as f32 * 40.;
    for w in points.windows(3) {
        let u = Point::new(w[1].x - w[0].x, w[1].y - w[0].y);
        let v = Point::new(w[2].x - w[1].x, w[2].y - w[1].y);
        if (u.x * v.y - u.y * v.x).abs() < 0.001 && u.x * v.x + u.y * v.y < 0. {
            cost += 10_000.;
        }
    }
    for (i, w) in points.windows(2).enumerate() {
        cost += (w[1].x - w[0].x).hypot(w[1].y - w[0].y);
        if cost > limit {
            return cost;
        }
        for n in obstacles(d) {
            // A limb is inside the actor's selection box. Permit only its
            // horizontal attachment segment, never a shortcut through its label.
            if n.kind == NodeKind::Actor
                && ((n.id == r.source && i == 0) || (n.id == r.target && i + 2 == points.len()))
                && (w[0].y - w[1].y).abs() < 0.01
            {
                continue;
            }
            // The attachment segment must leave its own border without entering it.
            if segment_hits(w[0], w[1], n.layout) {
                cost += 1_000_000.;
                if cost > limit {
                    return cost;
                }
            }
        }
        // Give overlapping existing relationships a small separation preference.
        if i > 0 {
            for other in d.relations.iter().filter(|other| other.id != r.id) {
                if other
                    .waypoints
                    .iter()
                    .any(|p| segment_distance(*p, w[0], w[1]) < 4.)
                {
                    cost += 25.;
                    if cost > limit {
                        return cost;
                    }
                }
            }
        }
    }
    cost
}
fn orthogonal_route(
    d: &Diagram,
    r: &Relation,
    a: &Node,
    b: &Node,
    start: Point,
    end: Point,
    allow_visibility: bool,
) -> Vec<Point> {
    // Give each actor its own rail in the gutters, including the approach to
    // a use case. Otherwise different actors collapse into the same long line.
    let actor = [a, b].into_iter().find(|n| n.kind == NodeKind::Actor);
    let lane = actor.map_or(0., |actor| {
        d.nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Actor)
            .position(|n| n.id == actor.id)
            .unwrap_or(0) as f32
            * 10.
    });
    let distance = |n: &Node| {
        if n.kind == NodeKind::Actor {
            64. + lane
        } else {
            32. + lane
        }
    };
    let sa = outward(a, r.source_port, start, distance(a));
    let tb = outward(b, r.target_port, end, distance(b));
    let mut candidates = vec![];
    if (start.x - end.x).abs() < 0.01 || (start.y - end.y).abs() < 0.01 {
        candidates.push(vec![start, end]);
    }
    if d.kind == DiagramKind::UseCase {
        for corner in [Point::new(start.x, end.y), Point::new(end.x, start.y)] {
            let follows_port = |p: Point, corner: Point, out: Point| {
                let u = Point::new(corner.x - p.x, corner.y - p.y);
                let v = Point::new(out.x - p.x, out.y - p.y);
                (u.x * v.y - u.y * v.x).abs() < 0.001 && u.x * v.x + u.y * v.y > 0.
            };
            if follows_port(start, corner, sa) && follows_port(end, corner, tb) {
                candidates.push(simplify(vec![start, corner, end]));
            }
        }
    }
    let mut xs = vec![(sa.x + tb.x) / 2., sa.x, tb.x];
    let mut ys = vec![(sa.y + tb.y) / 2., sa.y, tb.y];
    for n in obstacles(d) {
        xs.extend([
            n.layout.pos.x - 36. - lane,
            n.layout.pos.x + n.layout.size.x + 36. + lane,
        ]);
        ys.extend([
            n.layout.pos.y - 36. - lane,
            n.layout.pos.y + n.layout.size.y + 36. + lane,
        ]);
    }
    // Grid-aligned diagrams share many rails. Keep the first occurrence so
    // equal-cost routes keep the same shape without scoring duplicates.
    let mut seen = std::collections::HashSet::new();
    xs.retain(|x| seen.insert(x.to_bits()));
    seen.clear();
    ys.retain(|y| seen.insert(y.to_bits()));
    for x in xs {
        candidates.push(simplify(vec![
            start,
            sa,
            Point::new(x, sa.y),
            Point::new(x, tb.y),
            tb,
            end,
        ]));
    }
    for y in ys {
        candidates.push(simplify(vec![
            start,
            sa,
            Point::new(sa.x, y),
            Point::new(tb.x, y),
            tb,
            end,
        ]));
    }
    let best = best_path(candidates, |points, limit| {
        route_score_bounded(d, r, points, limit)
    })
    .unwrap();
    let (cost, best) = best;
    if cost < 1_000_000. || !allow_visibility {
        return best;
    }
    visibility_route(d, sa, tb)
        .map(|middle| simplify([vec![start], middle, vec![end]].concat()))
        .unwrap_or(best)
}
/// A sparse orthogonal visibility grid is only needed when simple doglegs are obstructed.
fn visibility_route(d: &Diagram, start: Point, end: Point) -> Option<Vec<Point>> {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let mut xs = vec![start.x, end.x];
    let mut ys = vec![start.y, end.y];
    for n in obstacles(d) {
        xs.extend([n.layout.pos.x - 16., n.layout.pos.x + n.layout.size.x + 16.]);
        ys.extend([n.layout.pos.y - 16., n.layout.pos.y + n.layout.size.y + 16.]);
    }
    xs.sort_by(f32::total_cmp);
    xs.dedup();
    ys.sort_by(f32::total_cmp);
    ys.dedup();
    // Bound interactive work in exceptionally large diagrams; retain the best scored route.
    if xs.len() * ys.len() > 40_000 {
        return None;
    }
    let width = xs.len();
    let count = width * ys.len();
    let at = |i: usize| Point::new(xs[i % width], ys[i / width]);
    let source =
        xs.iter().position(|x| *x == start.x)? + width * ys.iter().position(|y| *y == start.y)?;
    let target =
        xs.iter().position(|x| *x == end.x)? + width * ys.iter().position(|y| *y == end.y)?;
    // Track arrival direction so equally short paths prefer fewer elbows.
    // Charging per grid edge instead makes the result depend on unrelated nodes.
    let mut costs = vec![u64::MAX; count * 2];
    let mut previous = vec![usize::MAX; count * 2];
    let mut heap = BinaryHeap::new();
    for direction in 0..2 {
        let state = source * 2 + direction;
        costs[state] = 0;
        heap.push(Reverse((0_u64, state)));
    }
    while let Some(Reverse((cost, state))) = heap.pop() {
        if cost != costs[state] {
            continue;
        }
        let i = state / 2;
        if i == target {
            let mut points = vec![at(i)];
            let mut cur = state;
            while cur / 2 != source {
                cur = previous[cur];
                points.push(at(cur / 2));
            }
            points.reverse();
            return Some(simplify(points));
        }
        let (x, y) = (i % width, i / width);
        for next in [
            if x > 0 { Some(i - 1) } else { None },
            if x + 1 < width { Some(i + 1) } else { None },
            if y > 0 { Some(i - width) } else { None },
            if y + 1 < ys.len() {
                Some(i + width)
            } else {
                None
            },
        ]
        .into_iter()
        .flatten()
        {
            let a = at(i);
            let b = at(next);
            if obstacles(d).any(|n| segment_hits(a, b, n.layout)) {
                continue;
            }
            let direction = usize::from(i % width == next % width);
            let next_state = next * 2 + direction;
            let turn = if state % 2 == direction { 0 } else { 4_000 };
            let added = (((a.x - b.x).abs() + (a.y - b.y).abs()) * 100.).ceil() as u64 + turn;
            let new = cost.saturating_add(added);
            if new < costs[next_state] {
                costs[next_state] = new;
                previous[next_state] = state;
                heap.push(Reverse((new, next_state)));
            }
        }
    }
    None
}
pub fn path(d: &Diagram, r: &Relation) -> Vec<Point> {
    let (Some(a), Some(b)) = (
        d.nodes.iter().find(|n| n.id == r.source),
        d.nodes.iter().find(|n| n.id == r.target),
    ) else {
        return vec![];
    };
    if a.id == b.id || (a.layout.center() == b.layout.center() && r.waypoints.is_empty()) {
        let source = if r.source_port.side == PortSide::Auto {
            ConnectionPoint::centered(PortSide::Right)
        } else {
            r.source_port
        };
        let target = if r.target_port.side == PortSide::Auto {
            ConnectionPoint::centered(PortSide::Top)
        } else {
            r.target_port
        };
        if r.waypoints.is_empty() {
            let s = port_position(a, source, b.layout.center());
            let t = port_position(b, target, a.layout.center());
            let sa = outward(a, source, s, 64.);
            let tb = outward(b, target, t, 32.);
            let middle = if source.side == target.side {
                let corner = Point::new(
                    a.layout.pos.x + a.layout.size.x + 100.,
                    a.layout.pos.y - 80.,
                );
                match (
                    visibility_route(d, sa, corner),
                    visibility_route(d, corner, tb),
                ) {
                    (Some(first), Some(second)) => Some([first, second].concat()),
                    _ => None,
                }
            } else {
                visibility_route(d, sa, tb)
            };
            return middle
                .map(|middle| simplify([vec![s], middle, vec![t]].concat()))
                .unwrap_or_else(|| vec![s, sa, Point::new(sa.x, tb.y), tb, t]);
        }
    }
    if !r.waypoints.is_empty() {
        let start = port_position(a, r.source_port, r.waypoints[0]);
        let end = port_position(b, r.target_port, *r.waypoints.last().unwrap());
        let mut controls = vec![start];
        if r.source_port.side != PortSide::Auto {
            controls.push(outward(a, r.source_port, start, 32.));
        }
        controls.extend(r.waypoints.iter().copied());
        if r.target_port.side != PortSide::Auto {
            controls.push(outward(b, r.target_port, end, 32.));
        }
        controls.push(end);
        let mut pts = vec![controls[0]];
        for &p in &controls[1..] {
            let prev = *pts.last().unwrap();
            if prev.x != p.x && prev.y != p.y {
                pts.push(Point::new(p.x, prev.y));
            }
            pts.push(p);
        }
        return simplify(pts);
    }
    if r.bend.is_some() {
        return legacy_path(d, r);
    }
    let mut start = port_position(a, r.source_port, b.layout.center());
    let mut end = port_position(b, r.target_port, a.layout.center());
    if d.kind == DiagramKind::Class
        && r.source_port.side == PortSide::Auto
        && r.target_port.side == PortSide::Auto
    {
        let ac = a.layout.center();
        let bc = b.layout.center();
        let top = a.layout.pos.y.max(b.layout.pos.y);
        let bottom = (a.layout.pos.y + a.layout.size.y).min(b.layout.pos.y + b.layout.size.y);
        let left = a.layout.pos.x.max(b.layout.pos.x);
        let right = (a.layout.pos.x + a.layout.size.x).min(b.layout.pos.x + b.layout.size.x);
        if bottom - top >= 20. && (ac.x - bc.x).abs() > (a.layout.size.x + b.layout.size.x) / 2. {
            let y = ((ac.y + bc.y) / 2.).clamp(top + 10., bottom - 10.);
            start.y = y;
            end.y = y;
        } else if right - left >= 20.
            && (ac.y - bc.y).abs() > (a.layout.size.y + b.layout.size.y) / 2.
        {
            let x = ((ac.x + bc.x) / 2.).clamp(left + 10., right - 10.);
            start.x = x;
            end.x = x;
        }
    }
    if r.route_mode == RouteMode::Auto && d.kind == DiagramKind::Class {
        let parallel: Vec<_> = d
            .relations
            .iter()
            .filter(|other| {
                (other.source == r.source && other.target == r.target)
                    || (other.source == r.target && other.target == r.source)
            })
            .collect();
        if parallel.len() > 1
            && let Some(index) = parallel.iter().position(|other| other.id == r.id)
        {
            let shift = (index as f32 - (parallel.len() - 1) as f32 / 2.) * 18.;
            for (node, port, p) in [(a, r.source_port, &mut start), (b, r.target_port, &mut end)] {
                if port.side == PortSide::Auto {
                    let side = port_at(node, *p).side;
                    if matches!(side, PortSide::Left | PortSide::Right) {
                        p.y = (p.y + shift).clamp(
                            node.layout.pos.y + 8.,
                            node.layout.pos.y + node.layout.size.y - 8.,
                        );
                    } else {
                        p.x = (p.x + shift).clamp(
                            node.layout.pos.x + 8.,
                            node.layout.pos.x + node.layout.size.x - 8.,
                        );
                    }
                }
            }
        }
    }
    if (start.x - end.x).hypot(start.y - end.y) < 0.01 {
        return vec![
            start,
            Point::new(start.x + 64., start.y),
            Point::new(start.x + 64., start.y - 64.),
            Point::new(end.x, end.y - 64.),
            end,
        ];
    }
    if r.route_mode == RouteMode::Straight {
        return simplify(vec![start, end]);
    }
    // A direct segment must not run through an actor's label below its body.
    let crosses_actor_label = [a, b].iter().any(|n| {
        if n.kind != NodeKind::Actor {
            return false;
        }
        let (body, _) = actor_body(n.layout, &n.name);
        segment_hits(
            start,
            end,
            Layout::new(
                n.layout.pos.x,
                body.pos.y + body.size.y,
                n.layout.size.x,
                (n.layout.size.y - body.size.y).max(1.),
            ),
        )
    });
    if r.route_mode == RouteMode::Auto
        && d.kind == DiagramKind::UseCase
        && a.kind == NodeKind::Actor
        && b.kind == NodeKind::Actor
        && crosses_actor_label
    {
        return legacy_path(d, r);
    }
    if r.route_mode == RouteMode::Auto
        && !crosses_actor_label
        && !obstacles(d).any(|n| {
            // Ellipse/actor attachments are inside their rectangular selection bounds.
            let shaped_endpoint = (n.id == r.source || n.id == r.target)
                && matches!(n.kind, NodeKind::Actor | NodeKind::UseCase);
            !shaped_endpoint && segment_hits(start, end, n.layout)
        })
    {
        return simplify(vec![start, end]);
    }
    if r.route_mode == RouteMode::Auto && d.kind == DiagramKind::UseCase {
        // Once a direct line is blocked, use cardinal attachments rather than
        // introducing tiny elbows at the ellipse's diagonal anchor.
        let ports = |node: &Node, authored: ConnectionPoint, toward: Point| {
            if authored.side != PortSide::Auto {
                return vec![authored];
            }
            if node.kind == NodeKind::Actor {
                return vec![ConnectionPoint::centered(
                    if toward.x < node.layout.center().x {
                        PortSide::Left
                    } else {
                        PortSide::Right
                    },
                )];
            }
            [
                PortSide::Left,
                PortSide::Right,
                PortSide::Top,
                PortSide::Bottom,
            ]
            .map(ConnectionPoint::centered)
            .to_vec()
        };
        let mut best = None;
        let mut best_cost = f32::INFINITY;
        for source_port in ports(a, r.source_port, b.layout.center()) {
            for target_port in ports(b, r.target_port, a.layout.center()) {
                let mut candidate = r.clone();
                candidate.source_port = source_port;
                candidate.target_port = target_port;
                let s = port_position(a, source_port, b.layout.center());
                let t = port_position(b, target_port, a.layout.center());
                let points = orthogonal_route(d, &candidate, a, b, s, t, false);
                let cost = route_score(d, &candidate, &points);
                if cost < best_cost {
                    best_cost = cost;
                    best = Some((points, candidate, s, t));
                }
            }
        }
        if let Some((points, candidate, s, t)) = best {
            return if best_cost < 1_000_000. {
                points
            } else {
                orthogonal_route(d, &candidate, a, b, s, t, true)
            };
        }
    }
    orthogonal_route(d, r, a, b, start, end, true)
}

/// Snap a dragged boundary attachment along its edge; node geometry is never changed.
pub fn snap_port(
    d: &Diagram,
    relation: &Relation,
    source: bool,
    pointer: Point,
    tolerance: f32,
) -> (ConnectionPoint, Vec<(Point, Point)>) {
    let id = if source {
        relation.source
    } else {
        relation.target
    };
    let Some(node) = d.nodes.iter().find(|n| n.id == id) else {
        return (ConnectionPoint::default(), vec![]);
    };
    let mut port = port_at(node, pointer);
    let mut candidates = vec![node.layout.center()];
    for other in &d.relations {
        let points = path(d, other);
        if let (Some(first), Some(last)) = (points.first(), points.last()) {
            if other.id != relation.id || !source {
                candidates.push(*first);
            }
            if other.id != relation.id || source {
                candidates.push(*last);
            }
        }
    }
    let p = port_position(node, port, pointer);
    let horizontal = matches!(port.side, PortSide::Top | PortSide::Bottom);
    let nearest = candidates
        .into_iter()
        .filter(|c| {
            if horizontal {
                (c.x - p.x).abs() < tolerance
            } else {
                (c.y - p.y).abs() < tolerance
            }
        })
        .min_by(|a, b| {
            let distance = |c: &Point| {
                if horizontal {
                    (c.x - p.x).abs()
                } else {
                    (c.y - p.y).abs()
                }
            };
            distance(a).total_cmp(&distance(b))
        });
    let mut guides = vec![];
    if let Some(c) = nearest {
        port.offset = if horizontal {
            ((c.x - node.layout.pos.x) / node.layout.size.x).clamp(0., 1.)
        } else {
            ((c.y - node.layout.pos.y) / node.layout.size.y).clamp(0., 1.)
        };
        let p = port_position(node, port, pointer);
        guides.push((p, c));
    }
    (port, guides)
}

fn overlap(a: Layout, b: Layout) -> f32 {
    ((a.pos.x + a.size.x).min(b.pos.x + b.size.x) - (a.pos.x.max(b.pos.x))).max(0.)
        * ((a.pos.y + a.size.y).min(b.pos.y + b.size.y) - (a.pos.y.max(b.pos.y))).max(0.)
}
pub fn label_position_avoiding(
    d: &Diagram,
    points: &[Point],
    size: Point,
    occupied: &[Layout],
    segments: &[(Point, Point)],
) -> Point {
    let mut candidates = vec![];
    for w in points.windows(2) {
        for fraction in [0.5, 0.3, 0.7] {
            let c = Point::new(
                w[0].x + (w[1].x - w[0].x) * fraction,
                w[0].y + (w[1].y - w[0].y) * fraction,
            );
            for offset in [10., 28., 48., 72.] {
                candidates.extend([
                    Point::new(c.x - size.x / 2., c.y - size.y - offset),
                    Point::new(c.x - size.x / 2., c.y + offset),
                    Point::new(c.x + offset, c.y - size.y / 2.),
                    Point::new(c.x - size.x - offset, c.y - size.y / 2.),
                ]);
            }
        }
    }
    place_label(d, &candidates, size, occupied, segments)
}
fn place_label(
    d: &Diagram,
    candidates: &[Point],
    size: Point,
    occupied: &[Layout],
    segments: &[(Point, Point)],
) -> Point {
    candidates
        .iter()
        .enumerate()
        .min_by(|(ia, a), (ib, b)| {
            let score = |p: &&Point, i: usize| {
                let box_ = Layout::new(p.x - 3., p.y - 3., size.x + 6., size.y + 6.);
                obstacles(d)
                    .map(|n| overlap(box_, n.layout))
                    .chain(occupied.iter().map(|r| overlap(box_, *r)))
                    .sum::<f32>()
                    * 10000.
                    + segments
                        .iter()
                        .filter(|(a, b)| segment_hits(*a, *b, box_))
                        .count() as f32
                        * 10000.
                    + i as f32
            };
            score(a, *ia).total_cmp(&score(b, *ib))
        })
        .map(|(_, p)| *p)
        .unwrap_or_default()
}
pub fn endpoint_label_position(
    d: &Diagram,
    end: Point,
    toward: Point,
    size: Point,
    occupied: &[Layout],
    segments: &[(Point, Point)],
) -> Point {
    let len = (toward.x - end.x).hypot(toward.y - end.y).max(0.01);
    let u = Point::new((toward.x - end.x) / len, (toward.y - end.y) / len);
    let mut candidates = vec![];
    for distance in [42., 62., 88., 120.] {
        for side in [1., -1.] {
            for gap in [18., 34., 52.] {
                let c = Point::new(
                    end.x + u.x * distance - u.y * gap * side,
                    end.y + u.y * distance + u.x * gap * side,
                );
                candidates.push(Point::new(c.x - size.x / 2., c.y - size.y / 2.));
            }
        }
    }
    place_label(d, &candidates, size, occupied, segments)
}

pub fn path_obstructions(d: &Diagram, r: &Relation) -> Vec<Id> {
    let points = path(d, r);
    obstacles(d)
        .filter(|n| {
            points
                .windows(2)
                .any(|w| segment_hits(w[0], w[1], n.layout))
        })
        .map(|n| n.id)
        .collect()
}

#[cfg(test)]
mod performance_tests {
    use super::*;

    #[test]
    fn bounded_scoring_selects_the_same_route_as_exhaustive_scoring() {
        for seed in 0..24 {
            let mut d = Diagram::new(DiagramKind::Class, "routing regression");
            for i in 0..12 {
                let mut n = Node::new(
                    NodeKind::Class,
                    Point::new((i % 4) as f32 * 230., (i / 4) as f32 * 180.),
                );
                n.reflow();
                d.nodes.push(n);
            }
            let r = Relation::new(d.nodes[0].id, d.nodes[11].id, RelationKind::Association);
            let mut other = Relation::new(d.nodes[1].id, d.nodes[10].id, RelationKind::Association);
            other.waypoints = vec![Point::new(220., 150.), Point::new(500., 150.)];
            d.relations = vec![r.clone(), other];
            let start = Point::new(192., 40. + seed as f32);
            let end = Point::new(690., 400.);
            let mut candidates = vec![];
            for i in 0..30 {
                let rail = i as f32 * 45. - 180.;
                candidates.push(simplify(orthogonal(start, end, rail, true)));
                candidates.push(simplify(orthogonal(start, end, rail, false)));
            }
            // Include equal-cost candidates to exercise stable tie selection.
            candidates.extend(candidates.clone());
            for legacy in [false, true] {
                let evaluate = |points: &[Point], limit| {
                    if legacy {
                        score(&d, &r, points, limit)
                    } else {
                        route_score_bounded(&d, &r, points, limit)
                    }
                };
                let exhaustive = candidates
                    .iter()
                    .map(|points| (evaluate(points, f32::INFINITY), points.clone()))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                assert_eq!(best_path(candidates.clone(), evaluate), exhaustive);
            }
        }
    }
}
