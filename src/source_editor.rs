//! Editable PlantUML text with an applied baseline and explicit conflict protection.
use crate::{model::*, plantuml};
#[derive(Clone, Debug)]
pub struct Draft {
    pub text: String,
    baseline: String,
    pub error: Option<plantuml::Error>,
    pub generation_error: Option<String>,
    pub conflict: bool,
    observed: Option<Diagram>,
    applied_model: Option<String>,
}
impl Draft {
    pub fn imported(text: String) -> Self {
        Self {
            text,
            baseline: String::new(),
            error: None,
            generation_error: None,
            conflict: false,
            observed: None,
            applied_model: None,
        }
    }
    pub fn from_diagram(diagram: &Diagram) -> Self {
        let mut draft = Self::imported(String::new());
        draft.refresh(diagram);
        draft
    }
    pub fn from_text(text: String, diagram: &Diagram) -> Self {
        let mut draft = Self::imported(text.clone());
        draft.adopt(text, diagram);
        draft
    }
    fn adopt(&mut self, text: String, diagram: &Diagram) {
        self.text = text.clone();
        self.baseline = text;
        self.observed = Some(diagram.clone());
        match plantuml::generate(diagram) {
            Ok(code) => {
                self.applied_model = Some(code);
                self.generation_error = None;
            }
            Err(e) => {
                self.applied_model = None;
                self.generation_error = Some(e);
            }
        }
        self.error = None;
        self.conflict = false;
    }
    pub fn dirty(&self) -> bool {
        self.text != self.baseline
    }
    pub fn refresh(&mut self, diagram: &Diagram) {
        match plantuml::generate(diagram) {
            Ok(code) => self.adopt(code, diagram),
            Err(e) => {
                self.observed = Some(diagram.clone());
                self.generation_error = Some(e);
                self.conflict = self.dirty();
            }
        }
    }
    pub fn synchronize(&mut self, diagram: &Diagram) {
        if let Some(observed) = &mut self.observed {
            // Viewport and node geometry are saved separately from PlantUML.
            // Update them in place so dragging, resizing and zooming do not
            // generate and parse the same source again.
            observed.view = diagram.view;
            for (old, node) in observed.nodes.iter_mut().zip(&diagram.nodes) {
                if old.id == node.id {
                    old.layout = node.layout;
                }
            }
            if observed == diagram {
                return;
            }
        }
        let generated = plantuml::generate(diagram);
        self.observed = Some(diagram.clone());
        if self.dirty() {
            self.conflict = generated.as_ref().ok() != self.applied_model.as_ref();
            self.generation_error = generated.err();
        } else if generated.as_ref().ok() != self.applied_model.as_ref() {
            match generated {
                Ok(code) => self.adopt(code, diagram),
                Err(e) => self.generation_error = Some(e),
            }
        }
    }
    pub fn check(&mut self) -> bool {
        self.check_as(None)
    }
    pub fn check_as(&mut self, kind: Option<DiagramKind>) -> bool {
        self.error = match kind {
            Some(kind) => plantuml::parse_as(&self.text, kind),
            None => plantuml::parse(&self.text),
        }
        .err();
        self.error.is_none()
    }
    pub fn apply(&mut self, diagram: &mut Diagram) -> bool {
        match plantuml::apply(diagram, &self.text) {
            Ok(()) => {
                self.adopt(self.text.clone(), diagram);
                true
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
    }
}
