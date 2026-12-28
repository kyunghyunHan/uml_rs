//! One .puml file, its applied model, source draft, history and saved baseline.
use crate::{
    canvas::CanvasState, commands::History, model::*, properties::PropertiesState,
    source_editor::Draft, storage,
};
use std::path::{Path, PathBuf};
pub struct Document {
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
        let mut workspace = Workspace::new("session", diagram.kind, &diagram.name);
        workspace.diagrams = vec![diagram];
        let mut properties = PropertiesState::default();
        properties.puml_only = true;
        Self {
            workspace,
            source,
            source_kind: None,
            path: None,
            canvas: CanvasState::new(),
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
        document.source_kind = Some(document.diagram().kind);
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
        self.source.synchronize(&self.workspace.diagrams[0]);
    }
    pub fn commit(&mut self) {
        if let Some(before) = self.transaction.take() {
            self.history.record(before, &self.workspace);
        }
    }
    pub fn apply(&mut self) -> bool {
        self.commit();
        let before = self.workspace.clone();
        let parsed = match self.source_kind {
            Some(kind) => crate::plantuml::parse_as(&self.source.text, kind),
            None => crate::plantuml::parse(&self.source.text),
        };
        let parsed = match parsed {
            Ok(d) => d,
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
        self.history.record(before, &self.workspace);
        self.suppress_frame = true;
        self.canvas.clear();
        true
    }
    pub fn undo(&mut self) {
        self.suppress_frame = true;
        self.commit();
        self.history.undo(&mut self.workspace);
        self.canvas.clear();
        self.source.synchronize(&self.workspace.diagrams[0]);
    }
    pub fn redo(&mut self) {
        self.suppress_frame = true;
        self.commit();
        self.history.redo(&mut self.workspace);
        self.canvas.clear();
        self.source.synchronize(&self.workspace.diagrams[0]);
    }
    pub fn save_to(&mut self, path: &Path) -> Result<(), String> {
        self.commit();
        self.source.synchronize(&self.workspace.diagrams[0]);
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
        let revision = storage::save(path, &self.source.text, self.diagram(), expected)?;
        self.path = Some(path.to_owned());
        self.revision = Some(revision);
        self.saved_model = Some(self.workspace.clone());
        self.saved_source = self.source.text.clone();
        Ok(())
    }
}
