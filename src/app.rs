use crate::{
    canvas::Tool,
    commands::Clipboard,
    document::Document,
    model::*,
    properties::{self, Catalog},
    scene::{self, ExportOptions},
    storage::Preferences,
    viewport::Fit,
};
use eframe::egui::{self, Key, RichText};
use std::path::Path;
#[derive(Clone, Copy, PartialEq)]
enum ViewMode {
    Split,
    Source,
    Diagram,
}
#[derive(Clone, Copy)]
enum SourceAction {
    Apply,
    Regenerate,
}
#[derive(Clone, Copy)]
enum Pending {
    Close(usize),
    Quit,
}
struct RenameDialog {
    stem: String,
    focus: bool,
    error: Option<String>,
}
pub struct UmlApp {
    rename_dialog: Option<RenameDialog>,
    pub documents: Vec<Document>,
    active: usize,
    view: ViewMode,
    tool: Tool,
    clipboard: Clipboard,
    prefs: Preferences,
    status: String,
    error: Option<String>,
    new_dialog: bool,
    new_kind: DiagramKind,
    pending: Option<Pending>,
    source_action: Option<SourceAction>,
    show_properties: bool,
    show_export: bool,
    export_svg: bool,
    export_options: ExportOptions,
    allow_close: bool,
    canvas_size: egui::Vec2,
    fullscreen: bool,
    previous_fullscreen: bool,
    blocked: bool,
    next_untitled: usize,
    focus_source: bool,
}
impl UmlApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "korean".into(),
            egui::FontData::from_static(scene::FONT).into(),
        );
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, "korean".into());
        }
        cc.egui_ctx.set_fonts(fonts);
        let prefs = Preferences::load();
        crate::theme::apply_mode(&cc.egui_ctx, prefs.dark_mode);
        Self {
            documents: vec![],
            active: 0,
            view: ViewMode::Split,
            tool: Tool::Select,
            clipboard: Clipboard::default(),
            prefs,
            status: "PlantUML 파일을 열거나 새로 만드세요".into(),
            error: None,
            rename_dialog: None,
            new_dialog: false,
            new_kind: DiagramKind::UseCase,
            pending: None,
            source_action: None,
            show_properties: false,
            show_export: false,
            export_svg: false,
            export_options: ExportOptions::default(),
            allow_close: false,
            canvas_size: egui::vec2(800., 600.),
            fullscreen: false,
            previous_fullscreen: false,
            blocked: false,
            next_untitled: 1,
            focus_source: false,
        }
    }
    pub fn set_diagram(&mut self, mut diagram: Diagram) {
        diagram.name = format!("Untitled {}", self.next_untitled);
        self.next_untitled += 1;
        self.focus_source = true;
        self.status = "코드를 편집하고 Apply하거나, 캔버스에서 도형을 수정하세요".into();
        self.documents.push(Document::from_diagram(diagram));
        self.active = self.documents.len() - 1;
        self.tool = Tool::Select;
    }
    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        let resolved = path.canonicalize().unwrap_or_else(|_| path.into());
        if let Some(index) = self.documents.iter().position(|d| {
            d.path
                .as_ref()
                .is_some_and(|p| p.canonicalize().unwrap_or_else(|_| p.clone()) == resolved)
        }) {
            self.active = index;
            return Ok(());
        }
        let doc = Document::open(path)?;
        self.documents.push(doc);
        self.active = self.documents.len() - 1;
        self.prefs.remember(path);
        self.tool = Tool::Select;
        self.status = format!("열림 · {}", path.display());
        Ok(())
    }
    pub fn inspect_element(&mut self, id: Id) {
        if let Some(doc) = self.documents.get_mut(self.active) {
            doc.canvas.selection.clear();
            doc.canvas.selection.insert(id);
            doc.properties.focus_name = Some(id);
            self.show_properties = true;
        }
    }
    pub fn fit_active(&mut self) {
        if let Some(doc) = self.documents.get_mut(self.active) {
            if let Some(render) = &mut doc.official {
                render.fit(Fit::Screen);
            } else {
                doc.canvas.navigation.fit(Fit::Screen);
            }
        }
    }
    fn open(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PlantUML", &["puml"])
            .pick_file()
            && let Err(e) = self.open_path(&path)
        {
            self.error = Some(e);
        }
    }
    fn save(&mut self, index: usize, save_as: bool) -> bool {
        let Some(doc) = self.documents.get_mut(index) else {
            return false;
        };
        let path = if save_as || doc.path.is_none() {
            rfd::FileDialog::new()
                .add_filter("PlantUML", &["puml"])
                .set_file_name(doc.title())
                .save_file()
                .map(|p| p.with_extension("puml"))
        } else {
            doc.path.clone()
        };
        let Some(path) = path else {
            return false;
        };
        if self.documents.iter().enumerate().any(|(i, d)| {
            i != index
                && d.path.as_ref().is_some_and(|p| {
                    p.canonicalize().unwrap_or_else(|_| p.clone())
                        == path.canonicalize().unwrap_or_else(|_| path.clone())
                })
        }) {
            self.error =
                Some("이 파일은 다른 탭에 열려 있습니다. 다른 파일 이름을 선택하세요".into());
            return false;
        }
        match self.documents[index].save_to(&path) {
            Ok(()) => {
                self.prefs.remember(&path);
                self.status = format!("저장됨 · {}", path.display());
                true
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
    }
    fn close(&mut self, index: usize) {
        if self.documents.get(index).is_some_and(Document::dirty) {
            self.pending = Some(Pending::Close(index));
        } else {
            self.remove(index);
        }
    }
    fn remove(&mut self, index: usize) {
        self.documents.remove(index);
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.documents.len().saturating_sub(1));
        self.tool = Tool::Select;
        self.source_action = None;
    }
    fn quit(&mut self, ctx: &egui::Context) {
        self.rename_dialog = None;
        if let Some(index) = self.documents.iter().position(Document::dirty) {
            self.active = index;
            self.pending = Some(Pending::Quit);
        } else {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    fn toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("main-toolbar").frame(crate::theme::toolbar_frame(ctx)).show(ctx, |ui| {
            if self.blocked { ui.disable(); }
            if ui.available_width()<1010.{crate::viewport::compact_spacing(ui);}
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("PLANTUML STUDIO").strong().color(crate::theme::ui_color(ui, crate::theme::BLUE_TEXT)));
                if ui.available_width()>900.{ui.label(RichText::new("PlantUML Editor").small().color(ui.visuals().weak_text_color()));}
                ui.separator();
                ui.menu_button("파일", |ui| {
                    if ui.button("새 .puml 파일    ⌘N").clicked() { self.new_dialog = true; ui.close(); }
                    if ui.button(".puml 열기    ⌘O").clicked() { self.open(); ui.close(); }
                    ui.separator();
                    if ui.add_enabled(!self.documents.is_empty(), egui::Button::new("저장    ⌘S")).clicked() { self.save(self.active, false); ui.close(); }
                    if ui.add_enabled(!self.documents.is_empty(), egui::Button::new("다른 이름으로 저장    ⇧⌘S")).clicked() { self.save(self.active, true); ui.close(); }
                    if ui.add_enabled(!self.documents.is_empty(), egui::Button::new("파일 이름 변경…")).clicked() { self.begin_rename(); ui.close(); }
                    if ui.add_enabled(!self.documents.is_empty(), egui::Button::new("파일 닫기    ⌘W")).clicked() { self.close(self.active); ui.close(); }
                });
                if ui.button("열기").clicked() { self.open(); }
                if ui.add_enabled(!self.documents.is_empty(), egui::Button::new("저장")).clicked() { self.save(self.active, false); }
                if let Some(doc) = self.documents.get_mut(self.active) {
                    if doc.official.is_none() {
                    if ui.add_enabled(doc.history.can_undo(), egui::Button::new("실행 취소")).clicked() { doc.undo(); }
                    if ui.add_enabled(doc.history.can_redo(), egui::Button::new("다시 실행")).clicked() { doc.redo(); }
                    }
                    ui.separator();
                    ui.selectable_value(&mut self.view, ViewMode::Split, "분할");
                    ui.selectable_value(&mut self.view, ViewMode::Source, "코드");
                    ui.selectable_value(&mut self.view, ViewMode::Diagram, "그래픽");
                    if doc.official.is_none(){ui.toggle_value(&mut self.show_properties, "속성");}
                    if ui.button("이미지 내보내기").clicked() { self.show_export = true; }
                }
                ui.menu_button("보기", |ui| {
                    if ui.add_enabled(!self.documents.is_empty(),egui::Button::new("전체 화면    F11")).clicked(){self.fullscreen=true;ui.close();}
                    if ui.checkbox(&mut self.prefs.dark_mode, "다크 테마").changed() { crate::theme::apply_mode(ctx, self.prefs.dark_mode); self.prefs.persist(); }
                    if ui.button("지원 문법").clicked() { self.error = Some("객체 편집은 Use Case, Class, 기본 Sequence, 평면 State Machine을 지원합니다. 그 밖의 문법은 로컬 공식 PlantUML 엔진으로 자동 전환합니다. 공식 모드에서는 소스를 편집하고 Apply하세요. 외부 파일과 네트워크 접근은 제한됩니다.".into()); ui.close(); }
                });
            });
        });
        egui::TopBottomPanel::bottom("status")
            .frame(crate::theme::toolbar_frame(ctx))
            .show(ctx, |ui| {
                if self.blocked {
                    ui.disable();
                }
                ui.horizontal_wrapped(|ui| {
                    ui.small(".puml");
                    ui.separator();
                    if let Some(doc) = self.documents.get(self.active) {
                        ui.small(if doc.dirty() {
                            "● 저장하지 않은 변경"
                        } else {
                            "저장됨"
                        });
                        if let Some(render) = &doc.official {
                            ui.small(format!("PlantUML · {}", render.kind));
                        } else {
                            ui.small(doc.diagram().kind.label());
                            ui.small(format!(
                                "요소 {} · 연결 {} · {:.0}%",
                                doc.diagram().nodes.len()
                                    + doc.diagram().sequence.participants.len(),
                                doc.diagram().relations.len()
                                    + doc.diagram().sequence.messages.len(),
                                doc.diagram().view.zoom * 100.
                            ));
                        }
                    }
                    ui.label(egui::RichText::new(&self.status).small())
                        .on_hover_text(&self.status);
                });
            });
    }
    fn tabs(&mut self, ctx: &egui::Context) {
        if self.documents.is_empty() {
            return;
        }
        let mut close = None;
        let mut rename = false;
        egui::TopBottomPanel::top("file-tabs")
            .frame(crate::theme::toolbar_frame(ctx))
            .show(ctx, |ui| {
                if self.blocked {
                    ui.disable();
                }
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (index, doc) in self.documents.iter().enumerate() {
                            let title =
                                format!("{}{}", doc.title(), if doc.dirty() { " •" } else { "" });
                            let response = crate::components::diagram_tab(
                                ui,
                                egui::Id::new(("puml-file", doc.diagram().id)),
                                doc.diagram().kind,
                                &title,
                                index == self.active,
                            );
                            if response.select.clicked() {
                                rename = response.select.double_clicked();
                                self.active = index;
                                self.tool = Tool::Select;
                                self.source_action = None;
                            }
                            if response.close.clicked() {
                                close = Some(index);
                            }
                        }
                        if ui.button("+").on_hover_text("새 .puml 파일").clicked() {
                            self.new_dialog = true;
                        }
                    });
                });
            });
        if let Some(index) = close {
            self.close(index);
        } else if rename {
            self.begin_rename();
        }
    }
    fn home(&mut self, ctx: &egui::Context) {
        let mut example = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.blocked { ui.disable(); }
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(50.);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("PLANTUML WORKSPACE").strong().color(crate::theme::ui_color(ui, crate::theme::BLUE_TEXT)));
                    ui.add_space(15.);
                    ui.heading(RichText::new("코드로 설계하고, 도형으로 다듬으세요.").size(30.));
                    ui.add_space(12.);
                    ui.label("AI가 만든 PlantUML을 붙여넣고 편집하세요. 열기부터 저장까지 .puml 파일 하나로 이어집니다.");
                    ui.add_space(25.);
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_sized([170., 48.], egui::Button::new(".puml 파일 열기")).clicked() { self.open(); }
                        if ui.add_sized([170., 48.], egui::Button::new("새 다이어그램")).clicked() { self.new_dialog = true; }
                        if ui.add_sized([170., 48.], egui::Button::new("코드 붙여넣기")).clicked() { self.set_diagram(Diagram::new(DiagramKind::UseCase, "Untitled")); self.documents[self.active].source.text.clear(); }
                    });
                    ui.add_space(30.);
                    ui.separator(); ui.add_space(12.);
                    ui.strong("예제로 시작");
                    ui.horizontal_wrapped(|ui| {
                        for (name, source) in [("차량 Use Case", include_str!("../example/sdv_vehicle_usecase.puml")), ("Class", include_str!("../example/basic_class.puml")), ("Sequence", include_str!("../example/basic_sequence.puml")), ("State", include_str!("../example/basic_state.puml"))] {
                            if ui.button(name).clicked() { example = Some(source); }
                        }
                    });
                    ui.small("차량 예제는 검토용 설계 초안이며 확정된 자동차 요구사항이 아닙니다.");
                    ui.add_space(22.);
                    if !self.prefs.recent.is_empty() {
                        ui.strong("최근 .puml 파일");
                        let mut selected = None;
                        for path in self.prefs.recent.iter().filter(|p| p.is_file()) {
                            if ui.button(path.file_name().unwrap_or_default().to_string_lossy()).on_hover_text(path.display().to_string()).clicked() { selected = Some(path.clone()); }
                        }
                        if let Some(path) = selected && let Err(e) = self.open_path(&path) { self.error = Some(e); }
                    }
                });
            });
        });
        if let Some(source) = example {
            match crate::plantuml::parse(source) {
                Ok(d) => {
                    self.set_diagram(d);
                    self.documents[self.active].source = crate::source_editor::Draft::from_text(
                        source.into(),
                        self.documents[self.active].diagram(),
                    );
                    self.fit_active();
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
    }
    fn source_panel(&mut self, ctx: &egui::Context) {
        let index = self.active;
        let Some(doc) = self.documents.get_mut(index) else {
            return;
        };
        let mut apply = false;
        let mut refresh = false;
        let document_id = doc.diagram().id;
        let mut render = |ui: &mut egui::Ui| {
            if self.blocked {
                ui.disable();
            }
            crate::viewport::compact_spacing(ui);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("SOURCE")
                        .strong()
                        .color(crate::theme::ui_color(ui, crate::theme::BLUE_TEXT)),
                );
                ui.label(RichText::new("PlantUML").small());
                if doc.rendering() {
                    ui.spinner();
                    ui.small("렌더링 중");
                }
                if doc.source.dirty() {
                    ui.label(
                        RichText::new("미적용")
                            .small()
                            .color(ui.visuals().warn_fg_color),
                    );
                }
                egui::ComboBox::from_id_salt(("source-kind", document_id))
                    .selected_text(
                        doc.source_kind
                            .map(DiagramKind::label)
                            .unwrap_or("종류 자동 감지"),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut doc.source_kind, None, "종류 자동 감지");
                        for kind in DiagramKind::ALL {
                            ui.selectable_value(&mut doc.source_kind, Some(kind), kind.label());
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("Apply")
                    .on_hover_text("코드를 그래픽에 적용 · Ctrl/⌘ Enter")
                    .clicked()
                {
                    apply = true;
                }
                if ui.button("검사").clicked() && doc.request_render(ctx, false, true) {
                    self.status = "구문 검사 통과".into();
                }
                if ui.button("복사").clicked() {
                    ctx.copy_text(doc.source.text.clone());
                    self.status = "PlantUML 코드 복사됨".into();
                }
                if doc.official.is_some() {
                    if ui.button("객체 편집으로 전환").clicked() {
                        doc.apply_native(false);
                    }
                } else if ui
                    .add_enabled(!doc.source.conflict, egui::Button::new("공식 렌더링"))
                    .clicked()
                {
                    doc.request_render(ctx, true, false);
                }
                if doc.official.is_none()
                    && ui
                        .button("재생성")
                        .on_hover_text("현재 그래픽에서 코드를 다시 생성")
                        .clicked()
                {
                    refresh = true;
                }
            });
            if doc.source.conflict {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "코드와 그래픽이 모두 변경되었습니다. 적용할 쪽을 확인하세요.",
                );
            }
            if let Some(error) = &doc.source.error {
                ui.colored_label(ui.visuals().error_fg_color, error.to_string());
            }
            let mut style_warnings =
                crate::plantuml::style::resolve(&doc.diagram().preamble).warnings;
            for node in &doc.diagram().nodes {
                if let Some(color) = &node.color
                    && crate::plantuml::style::color(color).is_none()
                {
                    style_warnings.push(format!(
                        "{color}: 색상 원문을 보존하며 미리보기는 기본 색상을 사용합니다"
                    ));
                }
            }
            if doc.official.is_none() && !style_warnings.is_empty() {
                ui.collapsing(
                    format!("스타일 안내 {}개 · 원문 보존", style_warnings.len()),
                    |ui| {
                        for warning in style_warnings.iter().take(8) {
                            ui.small(warning);
                        }
                    },
                );
            }
            if let Some(error) = &doc.source.generation_error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            let lines = doc.source.text.lines().count().max(1);
            let numbers = (1..=lines).map(|i| format!("{i:>3}\n")).collect::<String>();
            egui::ScrollArea::both()
                .id_salt(("source-scroll", document_id))
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.label(
                            RichText::new(numbers)
                                .monospace()
                                .color(ui.visuals().weak_text_color()),
                        );
                        let mut layouter =
                            |ui: &egui::Ui, text: &dyn egui::TextBuffer, _width: f32| {
                                ui.fonts_mut(|fonts| {
                                    fonts.layout_job(highlight(
                                        text.as_str(),
                                        ui.visuals().dark_mode,
                                    ))
                                })
                            };
                        let response = ui.add(
                            egui::TextEdit::multiline(&mut doc.source.text)
                                .id(egui::Id::new(("puml-source", document_id)))
                                .font(egui::TextStyle::Monospace)
                                .code_editor()
                                .desired_width(ui.available_width().max(400.))
                                .desired_rows(40)
                                .layouter(&mut layouter),
                        );
                        if let Some(line) = doc.jump_line.take() {
                            let start = doc
                                .source
                                .text
                                .split_inclusive('\n')
                                .take(line - 1)
                                .map(|s| s.chars().count())
                                .sum::<usize>();
                            let end = start
                                + doc
                                    .source
                                    .text
                                    .lines()
                                    .nth(line - 1)
                                    .unwrap_or("")
                                    .chars()
                                    .count();
                            if let Some(mut state) = egui::TextEdit::load_state(ctx, response.id) {
                                state
                                    .cursor
                                    .set_char_range(Some(egui::text::CCursorRange::two(
                                        egui::text::CCursor::new(start),
                                        egui::text::CCursor::new(end),
                                    )));
                                state.store(ctx, response.id);
                                response.request_focus();
                                let h = ui.text_style_height(&egui::TextStyle::Monospace);
                                ui.scroll_to_rect(
                                    egui::Rect::from_min_size(
                                        response.rect.min + egui::vec2(0., h * (line - 1) as f32),
                                        egui::vec2(10., h),
                                    ),
                                    Some(egui::Align::Center),
                                );
                            }
                        }
                        if self.focus_source {
                            response.request_focus();
                            self.focus_source = false;
                        }
                    });
                });
        };
        if self.view == ViewMode::Source {
            egui::CentralPanel::default()
                .frame(crate::theme::panel_frame(ctx))
                .show(ctx, &mut render);
        } else {
            let width = ctx.available_rect().width();
            let height = ctx.available_rect().height();
            let stacked = width < 700. || height > width * 1.2;
            let panel = if stacked {
                egui::TopBottomPanel::top("source-stacked")
                    .resizable(true)
                    .default_height(height * 0.38)
                    .height_range(120.0..=(height - 195.).max(120.))
                    .frame(crate::theme::panel_frame(ctx).inner_margin(6))
                    .show(ctx, &mut render)
            } else {
                egui::SidePanel::left("source-panel")
                    .resizable(true)
                    .default_width((width * 0.34).clamp(250., 580.))
                    .min_width(240.)
                    .max_width((width - 320.).max(240.))
                    .frame(crate::theme::panel_frame(ctx))
                    .show(ctx, &mut render)
            };
            let edge = panel.response.rect;
            let (center, size) = if stacked {
                (edge.center_bottom(), egui::vec2(44., 3.))
            } else {
                (edge.right_center(), egui::vec2(3., 44.))
            };
            ctx.layer_painter(egui::LayerId::background()).rect_filled(
                egui::Rect::from_center_size(center, size),
                2.,
                crate::theme::BLUE,
            );
        }
        if apply {
            if doc.source.conflict {
                self.source_action = Some(SourceAction::Apply);
            } else if doc.request_render(ctx, false, false) {
                self.status = "코드 적용 완료".into();
            }
        }
        if refresh {
            if doc.source.dirty() {
                self.source_action = Some(SourceAction::Regenerate);
            } else {
                doc.source.refresh(&doc.workspace.diagrams[0]);
            }
        }
    }
    fn inspector(&mut self, ctx: &egui::Context) {
        if !self.show_properties || self.view == ViewMode::Source {
            return;
        }
        let Some(doc) = self.documents.get_mut(self.active) else {
            return;
        };
        if doc.official.is_some() {
            return;
        }
        let catalog = Catalog::default();
        let max = (ctx.available_rect().width()
            - if self.view == ViewMode::Split {
                600.
            } else {
                320.
            })
        .clamp(200., 340.);
        egui::SidePanel::right("properties")
            .default_width(285_f32.min(max))
            .min_width(200.)
            .max_width(max)
            .resizable(true)
            .frame(crate::theme::panel_frame(ctx))
            .show(ctx, |ui| {
                if self.blocked {
                    ui.disable();
                }
                ui.horizontal(|ui| {
                    ui.strong("속성");
                    if ui.small_button("닫기").clicked() {
                        self.show_properties = false;
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.collapsing("다이어그램 제목·설명", |ui| {
                        let id = doc.workspace.diagrams[0].id;
                        let preamble = &mut doc.workspace.diagrams[0].preamble;
                        ui.label("제목");
                        ui.add(
                            egui::TextEdit::multiline(&mut preamble.title)
                                .id(egui::Id::new(("diagram-title", id)))
                                .desired_rows(2)
                                .desired_width(ui.available_width()),
                        );
                        ui.label("캡션");
                        ui.add(
                            egui::TextEdit::multiline(&mut preamble.caption)
                                .desired_rows(2)
                                .desired_width(ui.available_width()),
                        );
                    });
                    properties::properties(
                        ui,
                        &mut doc.workspace.diagrams[0],
                        &mut doc.canvas.selection,
                        &catalog,
                        &mut doc.properties,
                    );
                });
            });
    }
    fn diagram_panel(&mut self, ctx: &egui::Context) {
        let Some(doc) = self.documents.get_mut(self.active) else {
            return;
        };
        egui::CentralPanel::default()
            .frame(crate::theme::panel_frame(ctx).inner_margin(5))
            .show(ctx, |ui| {
                if self.blocked {
                    ui.disable();
                }
                if let Some(render) = &mut doc.official {
                    if let Some(line) = render.show(ui, doc.source.dirty(), &mut self.fullscreen) {
                        self.fullscreen = false;
                        doc.jump_line = Some(line);
                        self.view = ViewMode::Split;
                    }
                    return;
                }
                let d = &mut doc.workspace.diagrams[0];
                ui.horizontal_wrapped(|ui| {
                    crate::viewport::compact_spacing(ui);
                    ui.label(
                        RichText::new("CANVAS")
                            .strong()
                            .color(crate::theme::ui_color(ui, crate::theme::BLUE_TEXT)),
                    );
                    ui.small(d.kind.label());
                    ui.separator();
                    ui.selectable_value(&mut self.tool, Tool::Select, "선택");
                    let nodes: &[NodeKind] = match d.kind {
                        DiagramKind::UseCase => &[
                            NodeKind::Actor,
                            NodeKind::UseCase,
                            NodeKind::Boundary,
                            NodeKind::Package,
                            NodeKind::Note,
                        ],
                        DiagramKind::Class => &[
                            NodeKind::Class,
                            NodeKind::Interface,
                            NodeKind::AbstractClass,
                            NodeKind::Enumeration,
                            NodeKind::Package,
                            NodeKind::Note,
                        ],
                        DiagramKind::StateMachine => &[
                            NodeKind::State,
                            NodeKind::InitialState,
                            NodeKind::FinalState,
                            NodeKind::Note,
                        ],
                        DiagramKind::Sequence => &[],
                    };
                    if !nodes.is_empty() {
                        ui.menu_button("요소 추가", |ui| {
                            for &kind in nodes {
                                crate::palette::node_tool(ui, &mut self.tool, kind);
                            }
                        });
                    }
                    if d.kind != DiagramKind::Sequence {
                        ui.menu_button("관계 연결", |ui| {
                            for choice in crate::palette::relation_choices(d.kind).into_iter() {
                                if crate::palette::relation_option(
                                    ui,
                                    &choice.label,
                                    choice.kind,
                                    choice.preset,
                                    self.tool == Tool::Connect(choice.kind),
                                )
                                .clicked()
                                {
                                    self.tool = Tool::Connect(choice.kind);
                                    doc.canvas.connection_navigation = choice.preset;
                                    ui.close();
                                }
                            }
                        });
                    } else {
                        if ui
                            .add_enabled(
                                !d.sequence.participants.is_empty(),
                                egui::Button::new("노트 추가"),
                            )
                            .clicked()
                        {
                            let mut note = Node::new(NodeKind::Note, Point::new(250., 150.));
                            note.name = "노트 내용을 입력하세요".into();
                            note.sizing = SizeMode::Auto;
                            note.note_attachment = Some(NoteAttachment {
                                side: NoteSide::Over,
                                targets: d.sequence.participants.iter().map(|p| p.id).collect(),
                                after: d.sequence.messages.last().map(|m| m.id),
                            });
                            doc.canvas.selection = std::collections::HashSet::from([note.id]);
                            d.nodes.push(note);
                            self.show_properties = true;
                            crate::plantuml::common::position_notes(d);
                        }
                        if ui.button("참여자 추가").clicked() {
                            let p = Participant {
                                id: id(),
                                name: format!("Participant{}", d.sequence.participants.len() + 1),
                                actor: false,
                                type_ref: None,
                                plantuml_alias: None,
                            };
                            doc.canvas.selection = std::collections::HashSet::from([p.id]);
                            d.sequence.participants.push(p);
                        }
                        if ui
                            .add_enabled(
                                !d.sequence.participants.is_empty(),
                                egui::Button::new("메시지 추가"),
                            )
                            .clicked()
                        {
                            let source = d.sequence.participants[0].id;
                            let target = d.sequence.participants.last().unwrap().id;
                            let m = Message {
                                id: id(),
                                source,
                                target,
                                kind: MessageKind::Sync,
                                text: "message".into(),
                                method_ref: None,
                            };
                            doc.canvas.selection = std::collections::HashSet::from([m.id]);
                            d.sequence.messages.push(m);
                            self.show_properties = true;
                        }
                    }
                    if d.kind == DiagramKind::UseCase && ui.button("자동 배치").clicked() {
                        crate::plantuml::rearrange(d);
                        doc.canvas.navigation.fit(Fit::Screen);
                    }
                    if ui.button("속성 열기").clicked() {
                        self.show_properties = true;
                        self.fullscreen = false;
                    }
                    doc.canvas
                        .navigation
                        .controls(ui, d.view.zoom, &mut self.fullscreen);
                });
                if d.kind == DiagramKind::Sequence {
                    ui.collapsing("메시지 순서", |ui| {
                        properties::sequence_list(
                            ui,
                            &mut d.sequence,
                            &mut doc.canvas.selection,
                            "",
                        );
                    });
                }
                ui.separator();
                self.canvas_size = ui.available_size();
                doc.canvas.ui(ui, d, &mut self.tool);
                if let Some(action) = doc.canvas.context_action.take() {
                    use crate::canvas::ContextAction;
                    match action {
                        ContextAction::Delete => {
                            d.delete(&doc.canvas.selection);
                            doc.canvas.selection.clear();
                        }
                        ContextAction::Copy => {
                            self.clipboard = Clipboard::copy(d, &doc.canvas.selection)
                        }
                        ContextAction::Paste => doc.canvas.selection = self.clipboard.paste(d),
                        ContextAction::Duplicate => {
                            self.clipboard = Clipboard::copy(d, &doc.canvas.selection);
                            doc.canvas.selection = self.clipboard.paste(d);
                        }
                    }
                }
                if let Some(notice) = &doc.canvas.notice {
                    self.status = notice.clone();
                }
                if let Some(id) = doc.canvas.edit_name.take() {
                    doc.properties.focus_name = Some(id);
                    self.show_properties = true;
                    self.fullscreen = false;
                }
            });
    }
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| {
            i.consume_key(
                egui::Modifiers {
                    shift: true,
                    ..egui::Modifiers::COMMAND
                },
                Key::S,
            )
        }) {
            self.save(self.active, true);
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S)) {
            self.save(self.active, false);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::O)) {
            self.open();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::N)) {
            self.new_dialog = true;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::W))
            && !self.documents.is_empty()
        {
            self.close(self.active);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter))
            && let Some(doc) = self.documents.get_mut(self.active)
        {
            if doc.source.conflict {
                self.source_action = Some(SourceAction::Apply);
            } else {
                doc.request_render(ctx, false, false);
            }
        }
        if !self.documents.is_empty()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F11))
        {
            self.fullscreen = !self.fullscreen;
        }
        if self.fullscreen && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.fullscreen = false;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        if (self.fullscreen || self.view != ViewMode::Source)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F))
        {
            self.fit_active();
        }
        let Some(doc) = self.documents.get_mut(self.active) else {
            return;
        };
        if doc.official.is_some() {
            return;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Z)) {
            if ctx.input(|i| i.modifiers.shift) {
                doc.redo();
            } else {
                doc.undo();
            }
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Y)) {
            doc.redo();
        }
        if !self.fullscreen && self.view == ViewMode::Source {
            return;
        }
        let d = &mut doc.workspace.diagrams[0];
        if ctx.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
            d.delete(&doc.canvas.selection);
            doc.canvas.selection.clear();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::C)) {
            self.clipboard = Clipboard::copy(d, &doc.canvas.selection);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::V)) {
            doc.canvas.selection = self.clipboard.paste(d);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::D)) {
            self.clipboard = Clipboard::copy(d, &doc.canvas.selection);
            doc.canvas.selection = self.clipboard.paste(d);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::A)) {
            doc.canvas.selection = d
                .nodes
                .iter()
                .map(|n| n.id)
                .chain(d.sequence.participants.iter().map(|p| p.id))
                .collect();
        }
    }
    fn begin_rename(&mut self) {
        let title = self.documents[self.active].title();
        self.rename_dialog = Some(RenameDialog {
            stem: Path::new(&title)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            focus: true,
            error: None,
        });
    }
    fn show_rename(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.rename_dialog.take() else {
            return;
        };
        let doc = &mut self.documents[self.active];
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut confirm = false;
        egui::Modal::new("rename-file".into()).show(ctx, |ui| {
            ui.heading("파일 이름 변경");
            ui.label(if doc.path.is_some() {
                "같은 폴더에서 파일 이름만 변경합니다."
            } else {
                "처음 저장할 때 사용할 이름을 입력하세요."
            });
            ui.horizontal(|ui| {
                let mut field = egui::TextEdit::singleline(&mut dialog.stem)
                    .desired_width(260.)
                    .show(ui);
                if dialog.focus {
                    field.response.request_focus();
                    field
                        .state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(dialog.stem.chars().count()),
                        )));
                    field.state.store(ctx, field.response.id);
                    dialog.focus = false;
                }
                if field.response.changed() {
                    dialog.error = None;
                }
                confirm = field.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.label(format!(".{}", doc.file_extension()));
            });
            if let Some(error) = &dialog.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.horizontal(|ui| {
                confirm |= ui.button("변경").clicked();
                cancel |= ui.button("취소").clicked();
            });
        });
        if cancel {
            return;
        }
        if confirm {
            let old = doc.path.clone();
            match doc.rename(&dialog.stem) {
                Ok(()) => {
                    if let (Some(old), Some(new)) = (old, &doc.path) {
                        self.prefs.recent.retain(|p| p != &old);
                        self.prefs.remember(new);
                    }
                    self.status = format!("파일 이름 변경 · {}", doc.title());
                    return;
                }
                Err(error) => {
                    dialog.error = Some(error);
                    dialog.focus = true;
                }
            }
        }
        self.rename_dialog = Some(dialog);
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        self.show_rename(ctx);
        if self.new_dialog {
            egui::Window::new("새 PlantUML 파일")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label("만들 다이어그램 종류를 선택하세요.");
                    for kind in DiagramKind::ALL {
                        ui.radio_value(&mut self.new_kind, kind, kind.label());
                    }
                    ui.horizontal(|ui| {
                        if ui.button("만들기").clicked() {
                            self.set_diagram(Diagram::new(self.new_kind, "Untitled"));
                            self.new_dialog = false;
                            self.tool = Tool::Select;
                        }
                        if ui.button("취소").clicked() {
                            self.new_dialog = false;
                        }
                    });
                });
        }
        if let Some(action) = self.source_action {
            egui::Window::new("코드와 그래픽 동기화")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(match action {
                        SourceAction::Apply => "현재 코드로 변경된 그래픽을 갱신할까요?",
                        SourceAction::Regenerate => {
                            "미적용 코드를 버리고 그래픽에서 다시 생성할까요?"
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("확인").clicked() {
                            if let Some(doc) = self.documents.get_mut(self.active) {
                                match action {
                                    SourceAction::Apply => {
                                        doc.request_render(ctx, false, false);
                                    }
                                    SourceAction::Regenerate => {
                                        doc.source.refresh(&doc.workspace.diagrams[0])
                                    }
                                }
                            }
                            self.source_action = None;
                        }
                        if ui.button("취소").clicked() {
                            self.source_action = None;
                        }
                    });
                });
        }
        if let Some(pending) = self.pending {
            let index = match pending {
                Pending::Close(index) => index,
                Pending::Quit => self.active,
            };
            let title = self
                .documents
                .get(index)
                .map(Document::title)
                .unwrap_or_default();
            egui::Window::new("저장하지 않은 파일")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(format!("{title}의 변경을 저장할까요?"));
                    ui.label("저장은 코드를 검사·적용한 뒤 같은 .puml 파일에 기록합니다.");
                    ui.horizontal(|ui| {
                        if ui.button("저장하고 계속").clicked() && self.save(index, false) {
                            self.pending = None;
                            match pending {
                                Pending::Close(i) => self.remove(i),
                                Pending::Quit => self.quit(ctx),
                            }
                        }
                        if ui.button("변경 버리기").clicked() {
                            self.pending = None;
                            self.remove(index);
                            if matches!(pending, Pending::Quit) {
                                self.quit(ctx);
                            }
                        }
                        if ui.button("취소").clicked() {
                            self.pending = None;
                        }
                    });
                });
        }
        if self.show_export {
            egui::Window::new("이미지 내보내기")
                .collapsible(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(
                        "현재 적용된 그래픽을 이미지로 저장합니다. 편집 원본은 .puml로 저장하세요.",
                    );
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.export_svg, false, "PNG");
                        ui.radio_value(&mut self.export_svg, true, "SVG");
                    });
                    ui.horizontal(|ui| {
                        if ui.button("이미지 저장").clicked()
                            && let Some(doc) = self.documents.get(self.active)
                        {
                            let ext = if self.export_svg { "svg" } else { "png" };
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter(ext, &[ext])
                                .set_file_name(format!("diagram.{ext}"))
                                .save_file()
                            {
                                let result = if let Some(render) = &doc.official {
                                    render.export(&path.with_extension(ext), self.export_svg)
                                } else {
                                    let drawing = scene::build(doc.diagram());
                                    if self.export_svg {
                                        crate::export::svg(
                                            &drawing,
                                            &path.with_extension(ext),
                                            &self.export_options,
                                        )
                                    } else {
                                        scene::export_png(
                                            &drawing,
                                            &path.with_extension(ext),
                                            &self.export_options,
                                        )
                                    }
                                    .map(|_| ())
                                };
                                match result {
                                    Ok(_) => {
                                        self.status = "이미지 저장 완료".into();
                                        self.show_export = false;
                                    }
                                    Err(e) => self.error = Some(e),
                                }
                            }
                        }
                        if ui.button("취소").clicked() {
                            self.show_export = false;
                        }
                    });
                });
        }
        if let Some(error) = self.error.clone() {
            egui::Window::new("안내")
                .collapsible(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(error);
                    if ui.button("확인").clicked() {
                        self.error = None;
                    }
                });
        }
    }
}
impl eframe::App for UmlApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.quit(ctx);
        }
        for (i, doc) in self.documents.iter_mut().enumerate() {
            if let Some(status) = doc.poll_render()
                && i == self.active
            {
                self.status = status.into();
            }
            doc.begin_frame();
        }
        if ctx.input(|i| i.pointer.primary_pressed()) {
            for doc in &mut self.documents {
                doc.commit();
            }
        }
        let before = self
            .documents
            .get(self.active)
            .map(|d| (d.diagram().id, d.workspace.clone()));
        let blocked = self.pending.is_some()
            || self.rename_dialog.is_some()
            || self.new_dialog
            || self.source_action.is_some()
            || self.error.is_some()
            || self.show_export;
        let was_fullscreen = self.fullscreen;
        if !blocked {
            self.shortcuts(ctx);
            let dropped: Vec<_> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect()
            });
            for path in dropped {
                if let Err(e) = self.open_path(&path) {
                    self.error = Some(e);
                }
            }
        }
        let window_title = self
            .documents
            .get(self.active)
            .map(|d| {
                format!(
                    "{}{} · PlantUML Studio",
                    d.title(),
                    if d.dirty() { " •" } else { "" }
                )
            })
            .unwrap_or_else(|| "PlantUML Studio".into());
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(window_title));
        self.blocked = blocked;
        if self.documents.is_empty() {
            self.fullscreen = false;
        }
        if !self.fullscreen {
            self.toolbar(ctx);
            self.tabs(ctx);
        }
        if self.documents.is_empty() {
            self.home(ctx);
        } else {
            if !self.fullscreen {
                self.inspector(ctx);
            }
            if !self.fullscreen && self.view != ViewMode::Diagram {
                self.source_panel(ctx);
            }
            if self.fullscreen || self.view != ViewMode::Source {
                self.diagram_panel(ctx);
            }
        }
        if self.fullscreen != was_fullscreen {
            if self.fullscreen {
                self.previous_fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.memory_mut(|m| m.stop_text_input());
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(
                self.fullscreen || self.previous_fullscreen,
            ));
            ctx.request_repaint();
        }
        self.dialogs(ctx);
        if let Some(doc) = self.documents.get_mut(self.active) {
            if let Some((id, before)) = before
                && id == doc.diagram().id
            {
                for (i, node) in doc.workspace.diagrams[0].nodes.iter_mut().enumerate() {
                    if before.diagrams[0].nodes.get(i) != Some(node) {
                        node.reflow();
                    }
                }
                if doc.official.is_none() && before.diagrams[0].nodes != doc.diagram().nodes {
                    crate::plantuml::enclose_children(doc.diagram_mut());
                }
                doc.record_frame(before);
            }
            if !ctx.input(|i| i.pointer.primary_down()) && !ctx.wants_keyboard_input() {
                doc.commit();
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
}
fn highlight(source: &str, dark: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    for line in source.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let color = if trimmed.starts_with(['\'', '/']) {
            egui::Color32::from_rgb(116, 137, 145)
        } else if trimmed.starts_with('@') {
            egui::Color32::from_rgb(157, 95, 194)
        } else if [
            "actor ",
            "usecase ",
            "rectangle ",
            "package ",
            "class ",
            "interface ",
            "abstract ",
            "enum ",
            "participant ",
            "state ",
            "title ",
            "caption ",
            "skinparam ",
            "note ",
            "legend",
            "end note",
            "end title",
        ]
        .iter()
        .any(|s| trimmed.starts_with(s))
        {
            if dark {
                egui::Color32::from_rgb(112, 204, 211)
            } else {
                egui::Color32::from_rgb(17, 112, 128)
            }
        } else if dark {
            egui::Color32::from_rgb(217, 225, 237)
        } else {
            egui::Color32::from_rgb(49, 62, 79)
        };
        job.append(
            line,
            0.,
            egui::TextFormat {
                font_id: egui::FontId::monospace(14.),
                color,
                ..Default::default()
            },
        );
    }
    job
}
pub fn example_workspace() -> Workspace {
    let mut p = Workspace::new("정렬 프로그램", DiagramKind::UseCase, "정렬 기능");
    let d = &mut p.diagrams[0];
    let mut boundary = Node::new(NodeKind::Boundary, Point::new(230., 20.));
    boundary.name = "정렬 프로그램".into();
    boundary.layout.size = Point::new(580., 390.);
    let mut actor = Node::new(NodeKind::Actor, Point::new(40., 140.));
    actor.name = "사용자".into();
    let mut sort = Node::new(NodeKind::UseCase, Point::new(300., 100.));
    sort.name = "정렬 실행".into();
    let mut policy = Node::new(NodeKind::UseCase, Point::new(540., 240.));
    policy.name = "정렬 정책 선택".into();
    d.relations = vec![
        Relation::new(actor.id, sort.id, RelationKind::Association),
        Relation::new(sort.id, policy.id, RelationKind::Include),
    ];
    d.nodes = vec![boundary, actor, sort, policy];
    let mut d = Diagram::new(DiagramKind::Class, "정렬 프로그램 구조");
    let mut service = Node::new(NodeKind::Class, Point::new(40., 80.));
    service.name = "SortService".into();
    service.attributes.push(Member {
        visibility: "-".into(),
        name: "policy".into(),
        type_name: "SortPolicy".into(),
        ..Default::default()
    });
    service.methods.push(Member {
        name: "sort".into(),
        parameters: "values: List<int>".into(),
        ..Default::default()
    });
    service.fit();
    let mut policy = Node::new(NodeKind::Interface, Point::new(560., 80.));
    policy.name = "SortPolicy".into();
    policy.methods.push(Member {
        name: "sort".into(),
        parameters: "values: List<int>".into(),
        is_abstract: true,
        ..Default::default()
    });
    policy.fit();
    let mut bubble = Node::new(NodeKind::Class, Point::new(560., 370.));
    bubble.name = "BubbleSort".into();
    bubble.methods.push(Member {
        name: "sort".into(),
        parameters: "values: List<int>".into(),
        ..Default::default()
    });
    bubble.fit();
    let mut r = Relation::new(service.id, policy.id, RelationKind::Association);
    r.target_navigation = Navigability::Navigable;
    r.target_multiplicity = "1".into();
    r.target_role = "policy".into();
    d.relations = vec![
        r,
        Relation::new(bubble.id, policy.id, RelationKind::Realization),
    ];
    d.nodes = vec![service, policy, bubble];
    p.diagrams.push(d);
    let mut d = Diagram::new(DiagramKind::Sequence, "정렬 실행");
    let user = Participant {
        plantuml_alias: None,
        type_ref: None,
        id: id(),
        name: "사용자".into(),
        actor: true,
    };
    let svc = Participant {
        plantuml_alias: None,
        type_ref: None,
        id: id(),
        name: "service: SortService".into(),
        actor: false,
    };
    let bubble = Participant {
        plantuml_alias: None,
        type_ref: None,
        id: id(),
        name: "policy: BubbleSort".into(),
        actor: false,
    };
    let m1 = Message {
        method_ref: None,
        id: id(),
        source: user.id,
        target: svc.id,
        kind: MessageKind::Sync,
        text: "sort(values)".into(),
    };
    let m2 = Message {
        method_ref: None,
        id: id(),
        source: svc.id,
        target: bubble.id,
        kind: MessageKind::Sync,
        text: "sort(values)".into(),
    };
    let m3 = Message {
        method_ref: None,
        id: id(),
        source: bubble.id,
        target: bubble.id,
        kind: MessageKind::Sync,
        text: "인접 원소 비교 및 교환".into(),
    };
    let m4 = Message {
        method_ref: None,
        id: id(),
        source: bubble.id,
        target: svc.id,
        kind: MessageKind::Return,
        text: "정렬 완료".into(),
    };
    let m5 = Message {
        method_ref: None,
        id: id(),
        source: svc.id,
        target: user.id,
        kind: MessageKind::Return,
        text: "정렬된 결과".into(),
    };
    d.sequence.activations = vec![
        Activation {
            automatic: false,
            id: id(),
            participant: svc.id,
            start: m1.id,
            end: m5.id,
        },
        Activation {
            automatic: false,
            id: id(),
            participant: bubble.id,
            start: m2.id,
            end: m4.id,
        },
    ];
    d.sequence.fragments.push(Fragment {
        participant_start: None,
        participant_end: None,
        id: id(),
        kind: FragmentKind::Loop,
        condition: "교환이 발생하는 동안".into(),
        else_condition: String::new(),
        start: m3.id,
        end: m3.id,
        split: None,
    });
    d.sequence.participants = vec![user, svc, bubble];
    d.sequence.messages = vec![m1, m2, m3, m4, m5];
    p.diagrams.push(d);
    let boundary = p.diagrams[0].nodes[0].id;
    for n in &mut p.diagrams[0].nodes {
        if n.kind == NodeKind::UseCase {
            n.boundary = Some(boundary);
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;
    fn app(ctx: &egui::Context) -> UmlApp {
        let mut app = UmlApp::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        app.set_diagram(
            crate::plantuml::parse(include_str!("../example/basic_class.puml")).unwrap(),
        );
        app
    }
    fn frame(
        ctx: &egui::Context,
        app: &mut UmlApp,
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let time = ctx.input(|i| i.time) + 0.05;
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                time: Some(time),
                ..Default::default()
            },
            |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
        )
    }
    fn label(output: &egui::FullOutput, text: &str) -> egui::Rect {
        fn find(shape: &egui::Shape, text: &str) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Text(t) if t.galley.job.text == text => {
                    Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, text)),
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|s| find(&s.shape, text))
            .unwrap_or_else(|| panic!("missing label: {text}"))
    }
    fn click(ctx: &egui::Context, app: &mut UmlApp, size: egui::Vec2, pos: egui::Pos2) {
        frame(ctx, app, size, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                size,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
    }
    #[test]
    fn fullscreen_shortcut_expands_canvas_and_escape_restores_split() {
        let size = egui::vec2(1200., 820.);
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        for _ in 0..3 {
            frame(&ctx, &mut app, size, vec![]);
        }
        let split = app.canvas_size;
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let output = frame(&ctx, &mut app, size, vec![key(Key::F11)]);
        assert!(app.fullscreen);
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|v| matches!(v, egui::ViewportCommand::Fullscreen(true)))
        );
        assert!(app.canvas_size.x > split.x && app.canvas_size.y > split.y);
        frame(&ctx, &mut app, size, vec![key(Key::Escape)]);
        assert!(!app.fullscreen);
        assert_eq!(app.canvas_size, split);
    }
    #[test]
    fn split_source_canvas_controls_fit_large_and_small_windows() {
        for size in [egui::vec2(1440., 920.), egui::vec2(800., 600.)] {
            let ctx = egui::Context::default();
            let mut app = app(&ctx);
            frame(&ctx, &mut app, size, vec![]);
            let output = frame(&ctx, &mut app, size, vec![]);
            for name in [
                "SOURCE",
                "CANVAS",
                "Apply",
                "재생성",
                "파일",
                "저장",
                "분할",
                "코드",
                "그래픽",
                "이미지 내보내기",
            ] {
                let rect = label(&output, name);
                assert!(
                    rect.left() >= 0. && rect.right() <= size.x,
                    "{name} {rect:?}"
                );
                assert!(rect.bottom() <= size.y, "{name} {rect:?}");
            }
            assert!(app.canvas_size.x > 280., "canvas: {:?}", app.canvas_size);
        }
    }
    #[test]
    fn applying_source_from_ui_is_one_undoable_edit_and_failed_apply_keeps_model() {
        let size = egui::vec2(1440., 920.);
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        let original = app.documents[0].workspace.clone();
        app.documents[0].source.text = app.documents[0]
            .source
            .text
            .replace("VehicleService", "VehiclePort");
        frame(&ctx, &mut app, size, vec![]);
        let output = frame(&ctx, &mut app, size, vec![]);
        click(&ctx, &mut app, size, label(&output, "Apply").center());
        assert!(
            app.documents[0]
                .diagram()
                .nodes
                .iter()
                .any(|n| n.name == "VehiclePort")
        );
        app.documents[0].undo();
        assert!(app.documents[0].workspace.content_eq(&original));
        assert!(!app.documents[0].history.can_undo());
        app.documents[0].source.text.push_str("invalid line\n");
        let output = frame(&ctx, &mut app, size, vec![]);
        click(&ctx, &mut app, size, label(&output, "Apply").center());
        assert!(app.documents[0].workspace.content_eq(&original));
        assert!(app.documents[0].source.error.is_some());
    }
    #[test]
    fn unapplied_source_regeneration_requires_confirmation_and_modal_disables_background() {
        let size = egui::vec2(1440., 920.);
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        app.documents[0].source.text.push_str("\n' keep my draft\n");
        let text = app.documents[0].source.text.clone();
        frame(&ctx, &mut app, size, vec![]);
        let output = frame(&ctx, &mut app, size, vec![]);
        click(&ctx, &mut app, size, label(&output, "재생성").center());
        assert!(app.source_action.is_some());
        assert_eq!(app.documents[0].source.text, text);
        let output = frame(&ctx, &mut app, size, vec![]);
        let before = app.view;
        click(&ctx, &mut app, size, label(&output, "그래픽").center());
        assert!(app.view == before);
        let output = frame(&ctx, &mut app, size, vec![]);
        click(&ctx, &mut app, size, label(&output, "취소").center());
        assert!(app.source_action.is_none());
        assert_eq!(app.documents[0].source.text, text);
    }
    #[test]
    fn file_tabs_are_independent_duplicate_open_focuses_tab_and_close_can_cancel() {
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("drawing.puml");
        app.documents[0].save_to(&path).unwrap();
        app.set_diagram(Diagram::new(DiagramKind::UseCase, "another"));
        app.documents[1].source.text.push_str("\n' independent\n");
        app.open_path(&path).unwrap();
        assert_eq!(app.active, 0);
        assert_eq!(app.documents.len(), 2);
        assert!(app.documents[1].source.text.contains("independent"));
        app.close(1);
        assert!(app.pending.is_some());
        assert_eq!(app.documents.len(), 2);
        app.pending = None;
        app.close(0);
        assert_eq!(app.documents.len(), 1);
        assert!(app.documents[0].source.text.contains("independent"));
    }
    #[test]
    fn rename_dialog_accepts_enter_and_cancels_with_escape() {
        let size = egui::vec2(1440., 920.);
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        frame(&ctx, &mut app, size, vec![]);
        for (text, key) in [("설계.v2", Key::Enter), ("취소", Key::Escape)] {
            app.begin_rename();
            frame(&ctx, &mut app, size, vec![]);
            frame(&ctx, &mut app, size, vec![egui::Event::Text(text.into())]);
            frame(
                &ctx,
                &mut app,
                size,
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
            );
            assert!(app.rename_dialog.is_none());
            assert_eq!(app.documents[0].title(), "설계.v2.puml");
            assert!(app.documents[0].path.is_none());
        }
    }
    #[test]
    fn rename_preserves_draft_and_rejects_conflicts() {
        let mut app = app(&egui::Context::default());
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("before.puml");
        let new = dir.path().join("after.puml");
        let taken = dir.path().join("taken.puml");
        std::fs::write(&taken, "existing").unwrap();
        let doc = &mut app.documents[0];
        doc.save_to(&old).unwrap();
        let original = std::fs::read(&old).unwrap();
        for invalid in [" ", "../outside", "taken"] {
            assert!(doc.rename(invalid).is_err());
            assert_eq!(doc.path.as_ref(), Some(&old));
        }
        assert_eq!(std::fs::read(&taken).unwrap(), b"existing");
        doc.source.text.push_str("\n' pending edit\n");
        doc.rename("after").unwrap();
        assert!(doc.dirty());
        assert!(!old.exists());
        assert_eq!(std::fs::read(&new).unwrap(), original);
        assert!(app.save(0, false));
        assert!(
            std::fs::read_to_string(&new)
                .unwrap()
                .contains("pending edit")
        );
        std::fs::write(&new, "external").unwrap();
        assert!(app.documents[0].rename("before").is_err());
        assert!(!old.exists());
    }
    #[test]
    fn document_save_shortcut_works_while_typing_source() {
        let size = egui::vec2(1440., 920.);
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shortcut.puml");
        app.documents[0].save_to(&path).unwrap();
        app.documents[0]
            .source
            .text
            .push_str("\n' saved from source editor\n");
        let output = frame(&ctx, &mut app, size, vec![]);
        let _ = output;
        ctx.memory_mut(|m| {
            m.request_focus(egui::Id::new((
                "puml-source",
                app.documents[0].diagram().id,
            )))
        });
        let modifiers = egui::Modifiers::COMMAND;
        let time = ctx.input(|i| i.time) + 0.05;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                modifiers,
                events: vec![egui::Event::Key {
                    key: Key::S,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                time: Some(time),
                ..Default::default()
            },
            |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
        );
        assert!(
            std::fs::read_to_string(path)
                .unwrap()
                .contains("saved from source editor")
        );
        assert!(!app.documents[0].dirty());
    }
    #[test]
    fn title_and_note_can_be_edited_in_the_inspector_without_losing_styles() {
        let size = egui::vec2(1440., 920.);
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        app.set_diagram(
            crate::plantuml::parse(include_str!("../example/styled_vehicle_usecase.puml")).unwrap(),
        );
        let index = app.active;
        let diagram_id = app.documents[index].diagram().id;
        let note_id = app.documents[index]
            .diagram()
            .nodes
            .iter()
            .find(|n| n.note_attachment.is_some())
            .unwrap()
            .id;
        let styles = app.documents[index].diagram().preamble.styles.clone();
        app.show_properties = true;
        frame(&ctx, &mut app, size, vec![]);
        let output = frame(&ctx, &mut app, size, vec![]);
        click(
            &ctx,
            &mut app,
            size,
            label(&output, "다이어그램 제목·설명").center(),
        );
        for _ in 0..5 {
            frame(&ctx, &mut app, size, vec![]);
        }
        ctx.memory_mut(|m| m.request_focus(egui::Id::new(("diagram-title", diagram_id))));
        fn replace(ctx: &egui::Context, app: &mut UmlApp, size: egui::Vec2, text: &str) {
            let modifiers = egui::Modifiers::COMMAND;
            let time = ctx.input(|i| i.time) + 0.05;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    modifiers,
                    events: vec![egui::Event::Key {
                        key: Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
            frame(ctx, app, size, vec![egui::Event::Text(text.into())]);
            frame(ctx, app, size, vec![]);
        }
        replace(&ctx, &mut app, size, "속성에서 수정한 제목");
        assert_eq!(
            app.documents[index].diagram().preamble.title,
            "속성에서 수정한 제목"
        );
        app.inspect_element(note_id);
        frame(&ctx, &mut app, size, vec![]);
        replace(&ctx, &mut app, size, "속성에서 수정한 노트");
        let doc = &mut app.documents[index];
        assert_eq!(
            doc.diagram()
                .nodes
                .iter()
                .find(|n| n.id == note_id)
                .unwrap()
                .name,
            "속성에서 수정한 노트"
        );
        assert_eq!(doc.diagram().preamble.styles, styles);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("inspector.puml");
        doc.save_to(&path).unwrap();
        let opened = Document::open(&path).unwrap();
        assert_eq!(opened.diagram().preamble.title, "속성에서 수정한 제목");
        assert!(
            opened
                .diagram()
                .nodes
                .iter()
                .any(|n| n.name == "속성에서 수정한 노트")
        );
        assert_eq!(opened.diagram().preamble.styles, styles);
    }
}
