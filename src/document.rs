//! One .puml file, its applied model, source draft, history and saved baseline.
use crate::{
    canvas::CanvasState, commands::History, model::*, properties::PropertiesState,
    source_editor::Draft, storage,
};
use std::path::{Path, PathBuf};
struct RenderJob {
    source: String,
    check_only: bool,
    job: std::thread::JoinHandle<Result<crate::official::Render, crate::plantuml::Error>>,
}

pub struct Document {
    pending: Option<RenderJob>,
    pub official: Option<crate::official::Render>,
    pub jump_line: Option<usize>,
    native_applied: bool,
    pub workspace: Workspace,
    pub source: Draft,
    pub source_kind: Option<DiagramKind>,
    pub path: Option<PathBuf>,
    pub canvas: CanvasState,
    pub properties: PropertiesState,
    pub history: History,
    suggested_name: Option<String>,
    revision: Option<storage::FileRevision>,
    saved_model: Option<Workspace>,
    saved_source: String,
    transaction: Option<Workspace>,
    suppress_frame: bool,
}
impl Document {
    pub fn new(kind: DiagramKind) -> Self {
        Self::from_diagram(Diagram::new(kind, "Untitled"))
    }
    pub fn from_diagram(diagram: Diagram) -> Self {
        let source = Draft::from_diagram(&diagram);
        let mut canvas = CanvasState::new();
        canvas.navigation.fit(crate::viewport::Fit::Screen);
        let mut workspace = Workspace::new("session", diagram.kind, &diagram.name);
        workspace.diagrams = vec![diagram];
        let mut properties = PropertiesState::default();
        properties.puml_only = true;
        Self {
            workspace,
            official: None,
            pending: None,
            jump_line: None,
            native_applied: true,
            source,
            source_kind: None,
            path: None,
            canvas,
            properties,
            history: History::default(),
            suggested_name: None,
            revision: None,
            saved_model: None,
            saved_source: String::new(),
            transaction: None,
            suppress_frame: false,
        }
    }
    pub fn open(path: &Path) -> Result<Self, String> {
        let loaded = storage::load(path)?;
        let mut document = Self::from_diagram(loaded.diagram);
        document.source = Draft::from_text(loaded.source.clone(), document.diagram());
        document.native_applied = loaded.official.is_none();
        document.official = loaded.official;
        document.source_kind = loaded.source_kind;
        document.saved_source = loaded.source;
        document.saved_model = Some(document.workspace.clone());
        document.path = Some(path.to_owned());
        document.revision = Some(loaded.revision);
        Ok(document)
    }
    pub fn diagram(&self) -> &Diagram {
        &self.workspace.diagrams[0]
    }
    pub fn diagram_mut(&mut self) -> &mut Diagram {
        &mut self.workspace.diagrams[0]
    }
    pub fn title(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .map(str::to_owned)
            .or_else(|| self.suggested_name.clone())
            .unwrap_or_else(|| format!("{}.puml", self.diagram().name))
    }
    pub(crate) fn file_extension(&self) -> &str {
        self.path
            .as_deref()
            .and_then(Path::extension)
            .and_then(|s| s.to_str())
            .unwrap_or("puml")
    }
    pub fn rename(&mut self, stem: &str) -> Result<(), String> {
        let stem = stem.trim();
        if matches!(stem, "" | "." | "..")
            || stem.contains(['/', '\\', ':'])
            || stem.chars().any(char::is_control)
        {
            return Err("폴더 경로 없이 유효한 파일 이름을 입력하세요".into());
        }
        if let Some(old) = &self.path {
            let new = old.with_file_name(format!("{stem}.{}", self.file_extension()));
            if new != *old {
                storage::rename_file(
                    old,
                    &new,
                    self.revision
                        .as_ref()
                        .ok_or("원본 파일을 확인할 수 없습니다")?,
                )?;
                self.path = Some(new);
            }
        } else {
            self.suggested_name = Some(format!("{stem}.puml"));
        }
        Ok(())
    }
    pub fn dirty(&self) -> bool {
        self.saved_model
            .as_ref()
            .is_none_or(|saved| !saved.content_eq(&self.workspace))
            || self.saved_source != self.source.text
    }
    pub fn begin_frame(&mut self) {
        self.suppress_frame = false;
    }
    pub fn record_frame(&mut self, before: Workspace) {
        if !self.suppress_frame && !before.content_eq(&self.workspace) && self.transaction.is_none()
        {
            self.transaction = Some(before);
        }
        if self.native_applied {
            self.source.synchronize(&self.workspace.diagrams[0]);
        }
    }
    pub fn commit(&mut self) {
        if let Some(before) = self.transaction.take() {
            self.history.record(before, &self.workspace);
        }
    }
    pub(crate) fn rendering(&self) -> bool {
        self.pending.is_some()
    }
    // The editor stays responsive while Java starts. Never install a result
    // against a newer draft, a changed model, or another tab.
    pub(crate) fn request_render(
        &mut self,
        ctx: &eframe::egui::Context,
        force: bool,
        check_only: bool,
    ) -> bool {
        if self.rendering() {
            return false;
        }
        if !force && self.official.is_none() {
            let ok = if check_only {
                self.source.check_as(self.source_kind)
            } else {
                self.apply_native(false)
            };
            if ok {
                return true;
            }
        }
        if let Err(e) = crate::official::validate_block(&self.source.text) {
            self.source.error = Some(e);
            return false;
        }
        self.commit();
        let source = self.source.text.clone();
        let text = source.clone();
        let ctx = ctx.clone();
        self.source.error = None;
        let prefer_compact = !force && self.official.as_ref().is_none_or(|r| r.prefers_compact());
        self.pending = Some(RenderJob {
            source,
            check_only,
            job: std::thread::spawn(move || {
                let result = if prefer_compact {
                    crate::official::automatic(&text)
                } else {
                    crate::official::render(&text)
                };
                ctx.request_repaint();
                result
            }),
        });
        false
    }
    pub(crate) fn poll_render(&mut self) -> Option<&'static str> {
        if !self.pending.as_ref()?.job.is_finished() {
            return None;
        }
        let pending = self.pending.take()?;
        if pending.source != self.source.text || (!pending.check_only && self.source.conflict) {
            return Some("편집 내용이 바뀌었습니다. 다시 적용하세요");
        }
        let Ok(result) = pending.job.join() else {
            return Some("PlantUML 렌더링 작업 실패");
        };
        if pending.check_only {
            self.source.error = result.err();
            Some(if self.source.error.is_none() {
                "구문 검사 통과"
            } else {
                "구문 검사 실패"
            })
        } else if self.accept_render(result) {
            Some("공식 PlantUML 적용 완료")
        } else {
            Some("PlantUML 적용 실패")
        }
    }
    pub fn apply_official(&mut self) -> bool {
        self.pending = None;
        self.commit();
        let result = crate::official::render(&self.source.text);
        self.accept_render(result)
    }
    fn accept_render(
        &mut self,
        result: Result<crate::official::Render, crate::plantuml::Error>,
    ) -> bool {
        match result {
            Ok(mut render) => {
                if let Some(previous) = &self.official {
                    render.restore_navigation(previous);
                }
                // Keep matching object IDs and layout metadata for representable edits.
                if self.source.dirty() && !self.apply_native(false) {
                    self.native_applied = false;
                    self.source_kind = None;
                }
                self.source = Draft::from_text(self.source.text.clone(), self.diagram());
                self.official = Some(render);
                self.canvas.clear();
                true
            }
            Err(e) => {
                self.source.error = Some(e);
                false
            }
        }
    }
    pub fn apply(&mut self) -> bool {
        self.pending = None;
        if self.official.is_some() {
            if self.official.as_ref().is_some_and(|r| r.prefers_compact()) {
                let result = crate::official::automatic(&self.source.text);
                return self.accept_render(result);
            }
            return self.apply_official();
        }
        self.apply_native(true)
    }
    pub fn apply_native(&mut self, fallback: bool) -> bool {
        self.commit();
        self.pending = None;
        let before = self.workspace.clone();
        let parsed = match self.source_kind {
            Some(kind) => crate::plantuml::parse_as(&self.source.text, kind),
            None => crate::plantuml::parse(&self.source.text),
        };
        let parsed = match parsed {
            Ok(d) => d,
            Err(e) if fallback => {
                let result = crate::official::fallback(&self.source.text, e);
                return self.accept_render(result);
            }
            Err(e) => {
                self.source.error = Some(e);
                return false;
            }
        };
        if parsed.kind == self.diagram().kind {
            if !self.source.apply(&mut self.workspace.diagrams[0]) {
                return false;
            }
        } else {
            let text = self.source.text.clone();
            let mut parsed = parsed;
            parsed.id = self.diagram().id;
            self.workspace.diagrams[0] = parsed;
            self.source = Draft::from_text(text, self.diagram());
        }
        if self.native_applied {
            self.history.record(before, &self.workspace);
        } else {
            self.history = History::default();
        }
        self.native_applied = true;
        self.official = None;
        self.canvas.navigation.refresh();
        self.suppress_frame = true;
        self.canvas.clear();
        true
    }
    pub fn undo(&mut self) {
        if self.official.is_some() {
            return;
        }
        self.suppress_frame = true;
        self.commit();
        self.history.undo(&mut self.workspace);
        self.canvas.clear();
        if self.native_applied {
            self.source.synchronize(&self.workspace.diagrams[0]);
        }
    }
    pub fn redo(&mut self) {
        if self.official.is_some() {
            return;
        }
        self.suppress_frame = true;
        self.commit();
        self.history.redo(&mut self.workspace);
        self.canvas.clear();
        if self.native_applied {
            self.source.synchronize(&self.workspace.diagrams[0]);
        }
    }
    pub fn save_to(&mut self, path: &Path) -> Result<(), String> {
        self.commit();
        if self.native_applied {
            self.source.synchronize(&self.workspace.diagrams[0]);
        }
        if self.source.dirty() {
            if self.source.conflict {
                return Err(
                    "코드와 그래픽이 모두 변경되었습니다. 먼저 적용 또는 재생성을 확인하세요"
                        .into(),
                );
            }
            if !self.apply() {
                return Err(self
                    .source
                    .error
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "코드를 적용할 수 없습니다".into()));
            }
        }
        let expected = if self.path.as_deref() == Some(path) {
            self.revision.as_ref()
        } else {
            None
        };
        let revision = if self.native_applied {
            storage::save(path, &self.source.text, self.diagram(), expected)?
        } else {
            storage::save_source(path, &self.source.text, expected)?
        };
        self.path = Some(path.to_owned());
        self.revision = Some(revision);
        self.saved_model = Some(self.workspace.clone());
        self.saved_source = self.source.text.clone();
        Ok(())
    }
}
