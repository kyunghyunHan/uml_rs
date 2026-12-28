//! Local PlantUML renderer. Documents are sent over stdin, never as paths or shell arguments.
use crate::{
    model::{Layout, View},
    plantuml::Error,
    storage,
    viewport::{Fit, Navigation},
};
use eframe::egui;
use resvg::{tiny_skia, usvg};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn jar() -> PathBuf {
    if let Some(path) = std::env::var_os("PLANTUML_JAR") {
        return path.into();
    }
    if let Ok(exe) = std::env::current_exe() {
        let bundled = exe.with_file_name("../Resources/plantuml.jar");
        if bundled.is_file() {
            return bundled;
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plantuml.jar")
}

fn diagnostic(source: &str, line: usize, message: impl Into<String>) -> Error {
    let text = source.lines().nth(line.saturating_sub(1)).unwrap_or("");
    Error {
        line,
        column: text.chars().take_while(|c| c.is_whitespace()).count() + 1,
        message: message.into(),
    }
}

pub(crate) fn validate_block(source: &str) -> Result<(), Error> {
    if source.len() > 4 * 1024 * 1024 {
        return Err(diagnostic(
            source,
            1,
            "PlantUML 입력은 4 MiB 이하만 지원합니다",
        ));
    }
    let mut end = None;
    let mut block_comment = false;
    let mut finished = false;
    for (index, line) in source.lines().enumerate() {
        let s = line.trim_start_matches('\u{feff}').trim();
        if (end.is_none() || finished) && (block_comment || s.starts_with("/'")) {
            block_comment = !s.contains("'/");
            continue;
        }
        if s.is_empty() || s.starts_with('\'') {
            continue;
        }
        if finished {
            return Err(diagnostic(
                source,
                index + 1,
                "한 파일에 다이어그램 하나만 지원합니다. 종료 뒤의 내용을 확인하세요",
            ));
        }
        if end.is_none() {
            let Some(kind) = s
                .strip_prefix("@start")
                .and_then(|s| s.split_whitespace().next())
            else {
                return Err(diagnostic(source, index + 1, "@start… 선언이 필요합니다"));
            };
            end = Some(format!("@end{kind}"));
        } else if Some(s) == end.as_deref() {
            finished = true;
        } else if s.split_whitespace().next() == Some("newpage") {
            return Err(diagnostic(
                source,
                index + 1,
                "여러 페이지는 지원하지 않습니다. 페이지를 분리하세요",
            ));
        }
    }
    if !finished {
        return Err(diagnostic(
            source,
            source.lines().count().max(1),
            "다이어그램의 시작과 종료 선언을 확인하세요",
        ));
    }
    Ok(())
}

// The pipe protocol numbers source lines from @start... (zero based).
fn first_line(source: &str) -> usize {
    source
        .lines()
        .position(|s| {
            s.trim_start_matches('\u{feff}')
                .trim_start()
                .starts_with("@start")
        })
        .unwrap_or(0)
        + 1
}
fn invoke(source: &str) -> Result<Vec<u8>, Error> {
    validate_block(source)?;
    let fail = |s: String| diagnostic(source, 1, s);
    let jar = jar();
    if !jar.is_file() {
        return Err(fail("공식 엔진이 필요합니다. scripts/install-plantuml.sh를 실행하거나 PLANTUML_JAR를 설정하세요".into()));
    }
    let mut cmd = Command::new(std::env::var_os("PLANTUML_JAVA").unwrap_or_else(|| {
        #[cfg(target_os = "macos")]
        for path in [
            "/opt/homebrew/opt/openjdk@17/bin/java",
            "/usr/local/opt/openjdk@17/bin/java",
        ] {
            if Path::new(path).is_file() {
                return path.into();
            }
        }
        "java".into()
    }));
    cmd.args([
        "-Xmx384m",
        "-Djava.awt.headless=true",
        "-DPLANTUML_SECURITY_PROFILE=SANDBOX",
        "-jar",
    ])
    .arg(jar)
    .args(["-pipe", "-tsvg", "-charset", "UTF-8", "-nometadata"]);
    if std::env::var_os("GRAPHVIZ_DOT").is_none() {
        cmd.arg("-Playout=smetana");
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| fail(format!("Java 실행 실패 (PLANTUML_JAVA 확인): {e}")))?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let errors = child.stderr.take().unwrap();
    let bytes = source.trim_start_matches('\u{feff}').as_bytes().to_vec();
    let writer = thread::spawn(move || input.write_all(&bytes));
    const LIMIT: u64 = 24 * 1024 * 1024;
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        output.take(LIMIT + 1).read_to_end(&mut buf).map(|_| buf)
    });
    let stderr = thread::spawn(move || {
        let mut buf = Vec::new();
        errors.take(65536).read_to_end(&mut buf).map(|_| buf)
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < Duration::from_secs(25) => {
                thread::sleep(Duration::from_millis(15))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(fail("PlantUML 실행 중단 (25초 제한)".into()));
            }
        }
    };
    let read_err = |e: std::io::Error| fail(e.to_string());
    let svg = reader.join().unwrap().map_err(read_err)?;
    let errors = stderr.join().unwrap().map_err(read_err)?;
    let errors = String::from_utf8_lossy(&errors);
    if svg.len() as u64 > LIMIT {
        return Err(fail("SVG가 24 MiB 제한을 초과했습니다".into()));
    }
    if !status.success() {
        let mut lines = errors.lines().skip_while(|l| l.trim() != "ERROR").skip(1);
        if let Some(line) = lines.next().and_then(|s| s.trim().parse::<usize>().ok()) {
            let msg = lines.next().unwrap_or("구문 오류");
            return Err(diagnostic(
                source,
                line.saturating_add(first_line(source)),
                format!("PlantUML · {msg} (열은 문장 시작 위치)"),
            ));
        }
        return Err(fail(format!(
            "PlantUML 실행 실패: {}",
            errors.chars().take(500).collect::<String>()
        )));
    }
    writer.join().unwrap().map_err(read_err)?;
    Ok(svg)
}

struct Target {
    line: usize,
    bounds: egui::Rect,
}
pub struct Render {
    pub kind: String,
    compact: Option<Box<Render>>,
    use_compact: bool,
    svg: Vec<u8>,
    targets: Vec<Target>,
    tree: usvg::Tree,
    background: tiny_skia::Color,
    content: Layout,
    view: View,
    navigation: Navigation,
    tiles: Tiles,
    selected: Option<usize>,
}
impl Render {
    pub fn export(&self, path: &Path, svg: bool) -> Result<(), String> {
        if let Some(compact) = self.compact.as_ref().filter(|_| self.use_compact) {
            return compact.export(path, svg);
        }
        if svg {
            storage::atomic_write(path, &self.svg)
        } else {
            storage::atomic_write(
                path,
                &self
                    .export_pixels()?
                    .encode_png()
                    .map_err(|e| e.to_string())?,
            )
        }
    }
    fn export_pixels(&self) -> Result<tiny_skia::Pixmap, String> {
        let size = self.tree.size().to_int_size();
        if size.width().max(size.height()) > 8192
            || u64::from(size.width()) * u64::from(size.height()) > 16_777_216
        {
            return Err("PNG 크기 제한 초과 · SVG로 내보내거나 scale을 줄이세요".into());
        }
        let mut pixels =
            tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("이미지 메모리 부족")?;
        pixels.fill(self.background);
        resvg::render(
            &self.tree,
            tiny_skia::Transform::identity(),
            &mut pixels.as_mut(),
        );
        Ok(pixels)
    }
    pub fn select_compact(&mut self, enabled: bool) {
        self.use_compact = enabled && self.compact.is_some();
    }
    pub(crate) fn prefers_compact(&self) -> bool {
        self.compact.is_none() || self.use_compact
    }
    pub fn is_compact(&self) -> bool {
        self.use_compact
    }
    pub fn target_count(&self) -> usize {
        if let Some(compact) = self.compact.as_ref().filter(|_| self.use_compact) {
            return compact.target_count();
        }
        self.targets.len()
    }
    fn active(&mut self) -> &mut Self {
        if self.use_compact {
            return self.compact.as_deref_mut().unwrap();
        }
        self
    }
    pub fn fit(&mut self, mode: Fit) {
        self.active().navigation.fit(mode);
    }
    pub(crate) fn restore_navigation(&mut self, previous: &Self) {
        self.navigation = previous.navigation.clone();
        self.view = previous.view;
        self.navigation.refresh();
        if let (Some(next), Some(last)) = (&mut self.compact, &previous.compact) {
            next.restore_navigation(last);
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        dirty: bool,
        fullscreen: &mut bool,
    ) -> Option<usize> {
        ui.horizontal_wrapped(|ui| {
            crate::viewport::compact_spacing(ui);
            if self.compact.is_some() {
                ui.selectable_value(&mut self.use_compact, true, "방향 우선 배치")
                    .on_hover_text("방향과 숨김 관계를 우선하고 편집기 스타일로 표시합니다.");
                ui.selectable_value(&mut self.use_compact, false, "공식 배치")
                    .on_hover_text("PlantUML 엔진의 배치와 스타일을 표시합니다.");
                ui.separator();
            }
            let active = self.active();
            active.navigation.controls(ui, active.view.zoom, fullscreen);
            if dirty {
                ui.small("마지막 적용 결과");
            }
        });
        self.active().paint(ui, dirty)
    }
    fn paint(&mut self, ui: &mut egui::Ui, dirty: bool) -> Option<usize> {
        let (response, painter) =
            ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let rect = response.rect;
        self.navigation
            .resize(&mut self.view, rect.size(), || Some(self.content));
        self.navigation.interact(&response, &mut self.view, true);
        let origin = rect.min + egui::vec2(self.view.pan.x, self.view.pan.y);
        let zoom = self.view.zoom;
        painter.rect_filled(rect, 0., egui::Color32::WHITE);
        self.tiles
            .paint(&painter, &self.tree, self.background, origin, zoom);
        let mut jump = None;
        if !dirty
            && response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let p = ((pos - origin) / zoom).to_pos2();
            self.selected = self.targets.iter().position(|t| t.bounds.contains(p));
            jump = self.selected.map(|i| self.targets[i].line);
        }
        if let Some(i) = self.selected {
            let b = self.targets[i].bounds;
            painter.rect_stroke(
                egui::Rect::from_min_size(origin + b.min.to_vec2() * zoom, b.size() * zoom),
                2.,
                (2., egui::Color32::BLUE),
                egui::StrokeKind::Outside,
            );
        }
        jump
    }
}

// The export bitmap stays independent of the screen. Only visible tiles are
// rasterized from the SVG at the display's physical resolution. Panning reuses
// overlapping tiles instead of allocating a bitmap the size of a zoomed page.
#[derive(Default)]
struct Tiles {
    scale: f32,
    visible: std::collections::HashMap<(u32, u32), egui::TextureHandle>,
}
impl Tiles {
    fn paint(
        &mut self,
        painter: &egui::Painter,
        tree: &usvg::Tree,
        background: tiny_skia::Color,
        origin: egui::Pos2,
        zoom: f32,
    ) {
        const TILE: u32 = 512;
        let ppp = painter.ctx().pixels_per_point();
        let scale = zoom * ppp;
        if self.scale != scale {
            self.visible.clear();
            self.scale = scale;
        }
        let origin = (origin.to_vec2() * ppp).round().to_pos2() / ppp;
        let clip = painter.clip_rect();
        let start = ((clip.min - origin) * ppp).max(egui::Vec2::ZERO);
        let extent = egui::vec2(tree.size().width(), tree.size().height()) * scale;
        let end = ((clip.max - origin) * ppp).min(extent);
        let xs = (start.x as u32 / TILE)..(end.x.ceil() as u32).div_ceil(TILE);
        let ys = (start.y as u32 / TILE)..(end.y.ceil() as u32).div_ceil(TILE);
        self.visible
            .retain(|(x, y), _| xs.contains(x) && ys.contains(y));
        for y in ys {
            for x in xs.clone() {
                let left = x * TILE;
                let top = y * TILE;
                let w = (extent.x.ceil() as u32 - left).min(TILE);
                let h = (extent.y.ceil() as u32 - top).min(TILE);
                let texture = self.visible.entry((x, y)).or_insert_with(|| {
                    let mut pixels = tiny_skia::Pixmap::new(w, h).unwrap();
                    pixels.fill(background);
                    let transform = tiny_skia::Transform::from_row(
                        scale,
                        0.,
                        0.,
                        scale,
                        -(left as f32),
                        -(top as f32),
                    );
                    resvg::render(tree, transform, &mut pixels.as_mut());
                    let image = egui::ColorImage::from_rgba_premultiplied(
                        [w as usize, h as usize],
                        pixels.data(),
                    );
                    painter
                        .ctx()
                        .load_texture("plantuml-view", image, egui::TextureOptions::LINEAR)
                });
                let dest = egui::Rect::from_min_size(
                    origin + egui::vec2(left as f32, top as f32) / ppp,
                    egui::vec2(w as f32, h as f32) / ppp,
                );
                painter.image(
                    texture.id(),
                    dest,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    egui::Color32::WHITE,
                );
            }
        }
    }
}

// Smetana can place actors and curved links outside the advertised viewport.
// Expand only clipped edges, preserving the scale and all source metadata.
fn expanded_svg(xml: &roxmltree::Document<'_>, tree: &usvg::Tree) -> Option<Vec<u8>> {
    let root = xml.root_element();
    let bounds = tree.root().abs_stroke_bounding_box();
    let w = tree.size().width();
    let h = tree.size().height();
    let margin = |overflow: f32| {
        if overflow > 0. {
            overflow.ceil() + 10.
        } else {
            0.
        }
    };
    let left = margin(-bounds.left());
    let top = margin(-bounds.top());
    let width = w + left + margin(bounds.right() - w);
    let height = h + top + margin(bounds.bottom() - h);
    if width == w && height == h {
        return None;
    }
    let mut view = root
        .attribute("viewBox")?
        .split_whitespace()
        .map(|v| v.parse::<f32>().ok());
    let (x, y, vw, vh) = (view.next()??, view.next()??, view.next()??, view.next()??);
    let view_box = format!(
        "{} {} {} {}",
        x - left * vw / w,
        y - top * vh / h,
        width * vw / w,
        height * vh / h
    );
    let mut svg = xml.input_text().to_owned();
    let mut edits = Vec::new();
    for attr in root.attributes() {
        let value = match attr.name() {
            "width" => format!("{width}px"),
            "height" => format!("{height}px"),
            "viewBox" => view_box.clone(),
            "style" => attr
                .value()
                .split(';')
                .map(|item| match item.trim().split_once(':') {
                    Some(("width", _)) => format!("width:{width}px"),
                    Some(("height", _)) => format!("height:{height}px"),
                    _ => item.to_owned(),
                })
                .collect::<Vec<_>>()
                .join(";"),
            _ => continue,
        };
        edits.push((attr.range_value(), value));
    }
    for (range, value) in edits.into_iter().rev() {
        svg.replace_range(range, &value);
    }
    Some(svg.into_bytes())
}

pub fn render(source: &str) -> Result<Render, Error> {
    let mut result = render_svg(source, invoke(source)?)?;
    if result.kind == "DESCRIPTION" {
        result.compact = compact_view(source).map(Box::new);
    }
    Ok(result)
}

fn compact_view(source: &str) -> Option<Render> {
    let projection = crate::plantuml::usecase_layout::project(source)?;
    let scene = crate::scene::build_routed(&projection.diagram, Some(&projection.paths));
    let margin = 14;
    let options = crate::scene::ExportOptions {
        scale: 1,
        margin,
        transparent: false,
    };
    let (svg, _, _) = crate::scene::svg(&scene, &options).ok()?;
    let mut render = render_svg(source, svg.into_bytes()).ok()?;
    render.kind = "USECASE".into();
    let bounds = scene.bounds()?;
    render.content = Layout {
        pos: crate::model::Point::new(margin as f32, margin as f32),
        size: bounds.size,
    };
    let origin = bounds.pos;
    for (n, line) in projection.diagram.nodes.iter().zip(projection.lines) {
        let l = n.layout;
        render.targets.push(Target {
            line,
            bounds: egui::Rect::from_min_size(
                egui::pos2(
                    l.pos.x - origin.x + margin as f32,
                    l.pos.y - origin.y + margin as f32,
                ),
                egui::vec2(l.size.x, l.size.y),
            ),
        });
    }
    render
        .targets
        .sort_by(|a, b| a.bounds.area().total_cmp(&b.bounds.area()));
    Some(render)
}

pub(crate) fn automatic(source: &str) -> Result<Render, Error> {
    let mut result = render(source)?;
    result.select_compact(true);
    Ok(result)
}

fn render_svg(source: &str, svg: Vec<u8>) -> Result<Render, Error> {
    let fail = |s: String| diagnostic(source, 1, s);
    let text = std::str::from_utf8(&svg).map_err(|e| fail(e.to_string()))?;
    let xml =
        roxmltree::Document::parse(text).map_err(|e| fail(format!("PlantUML SVG 오류: {e}")))?;
    let kind = xml
        .root_element()
        .attribute("data-diagram-type")
        .unwrap_or("Diagram")
        .to_owned();
    let mut options = usvg::Options::default();
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    static FONTS: std::sync::OnceLock<std::sync::Arc<usvg::fontdb::Database>> =
        std::sync::OnceLock::new();
    options.fontdb = FONTS
        .get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_font_data(crate::scene::FONT.to_vec());
            db.set_sans_serif_family("NanumGothic");
            db.load_system_fonts();
            std::sync::Arc::new(db)
        })
        .clone();
    let tree = usvg::Tree::from_data(&svg, &options).map_err(|e| fail(e.to_string()))?;
    // Reparse the adjusted viewport so hit testing uses the same transform as export.
    let corrected = expanded_svg(&xml, &tree);
    let tree = match &corrected {
        Some(bytes) => usvg::Tree::from_data(bytes, &options).map_err(|e| fail(e.to_string()))?,
        None => tree,
    };
    // resvg draws SVG shapes, but the root CSS background belongs to the viewport.
    let mut background = tiny_skia::Color::TRANSPARENT;
    if let Some([r, g, b, a]) = xml
        .root_element()
        .attribute("style")
        .and_then(|style| {
            style
                .split(';')
                .find_map(|s| s.trim().strip_prefix("background:"))
        })
        .and_then(crate::plantuml::style::color)
    {
        background = tiny_skia::Color::from_rgba8(r, g, b, a);
    }
    let offset = first_line(source);
    let lines = source.lines().count();
    let mut targets: Vec<_> = xml
        .descendants()
        .filter_map(|n| {
            let line = n
                .attribute("data-source-line")?
                .parse::<usize>()
                .ok()?
                .checked_add(offset)?;
            if line > lines {
                return None;
            }
            let b = tree.node_by_id(n.attribute("id")?)?.abs_bounding_box();
            Some(Target {
                line,
                bounds: egui::Rect::from_min_size(
                    egui::pos2(b.x(), b.y()),
                    egui::vec2(b.width(), b.height()),
                ),
            })
        })
        .collect();
    targets.sort_by(|a, b| a.bounds.area().total_cmp(&b.bounds.area()));
    let b = tree.root().abs_stroke_bounding_box();
    let content = if b.width() > 0. && b.height() > 0. {
        Layout::new(b.x(), b.y(), b.width(), b.height())
    } else {
        Layout::new(0., 0., tree.size().width(), tree.size().height())
    };
    let mut navigation = Navigation::default();
    navigation.fit(Fit::Screen);
    Ok(Render {
        compact: None,
        use_compact: false,
        kind,
        svg: corrected.unwrap_or(svg),
        targets,
        tree,
        background,
        content,
        view: View::default(),
        navigation,
        tiles: Tiles::default(),
        selected: None,
    })
}

pub(crate) fn fallback(source: &str, native: Error) -> Result<Render, Error> {
    if !jar().is_file() {
        return Err(Error {
            message: format!(
                "{} · 공식 엔진이 필요합니다 (scripts/install-plantuml.sh 또는 PLANTUML_JAR)",
                native.message
            ),
            ..native
        });
    }
    automatic(source)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn svg_offsets_and_display_density_do_not_change_export() {
        let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200" viewBox="-50 -30 150 100"><g id="g" data-source-line="1"><rect x="-30" y="-10" width="50" height="40"/></g></svg>"#;
        let mut render = render_svg("@startuml\nactor A\n@enduml", svg.to_vec()).unwrap();
        let b = render.targets[0].bounds;
        assert_eq!(b.min, egui::pos2(40., 40.));
        assert_eq!(b.size(), egui::vec2(100., 80.));
        let ctx = egui::Context::default();
        let frame = |r: &mut Render, events| {
            let mut jump = None;

            let _ = ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600., 400.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            jump = r.paint(ui, false);
                        });
                },
            );
            jump
        };
        render.fit(Fit::Actual);
        frame(&mut render, vec![]);
        assert_eq!(render.tiles.scale, 1.);
        render.fit(Fit::Screen);
        frame(&mut render, vec![]);
        assert!(render.view.zoom > 1.);
        assert_eq!(render.tiles.scale, render.view.zoom);
        assert!(!render.tiles.visible.is_empty());
        let pos = egui::pos2(300., 200.);
        frame(&mut render, vec![egui::Event::PointerMoved(pos)]);
        let click = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut render, vec![click(true)]);
        assert_eq!(
            frame(&mut render, vec![click(false)]),
            Some(render.targets[0].line)
        );
        assert_eq!(render.svg, svg);
        assert_eq!(render.export_pixels().unwrap().width(), 300);
    }
    #[test]
    fn tall_svg_can_be_previewed_even_when_png_is_too_large() {
        let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="16000" viewBox="0 0 240 16000"><rect width="240" height="16000"/></svg>"#;
        let mut r = render_svg("", svg.to_vec()).unwrap();
        assert!(r.export_pixels().is_err());
        r.fit(Fit::Width);
        let ctx = egui::Context::default();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800., 600.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    r.paint(ui, false);
                });
            },
        );
        assert!(r.view.zoom > 3.);
        assert!((1..=4).contains(&r.tiles.visible.len()));
    }
    #[test]
    fn overflow_expands_svg_pixels_and_selection_together() {
        let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="100px" height="80px" style="width:100px;height:80px;background:white;" viewBox="0 0 100 80" preserveAspectRatio="none"><g id="actor" data-source-line="1"><circle cx="30" cy="-20" r="8"/></g><path stroke="black" fill="none" d="M-10 40 Q50 160 120 40"/></svg>"#;
        let render = render_svg("@startuml\nactor A\n@enduml", svg.to_vec()).unwrap();
        let b = render.targets[0].bounds;
        assert!(b.top() >= 9. && b.left() > 30.);
        let pixels = render.export_pixels().unwrap();
        assert!(pixels.height() > 140 && pixels.width() > 140);
        let center = b.center();
        assert_eq!(
            pixels
                .pixel(center.x as u32, center.y as u32)
                .unwrap()
                .red(),
            0
        );
        let text = std::str::from_utf8(&render.svg).unwrap();
        assert!(text.contains(&format!("height:{}px", pixels.height())));
        let tree = usvg::Tree::from_data(&render.svg, &Default::default()).unwrap();
        let bounds = tree.root().abs_stroke_bounding_box();
        assert!(
            bounds.left() > 0.
                && bounds.top() > 0.
                && bounds.bottom() < tree.size().height()
                && bounds.right() < tree.size().width()
        );
    }
}
