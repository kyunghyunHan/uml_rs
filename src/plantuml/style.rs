//! Non-executing style compiler. Unrendered settings remain in the source/model.
use crate::model::*;
use std::collections::HashMap;
#[derive(Clone, Debug, Default)]
pub struct ShapeStyle {
    pub stroke: Option<[u8; 4]>,
    pub fill: Option<[u8; 4]>,
    pub text: Option<[u8; 4]>,
}
impl ShapeStyle {
    pub fn overlay(&mut self, other: &Self) {
        if other.stroke.is_some() {
            self.stroke = other.stroke;
        }
        if other.fill.is_some() {
            self.fill = other.fill;
        }
        if other.text.is_some() {
            self.text = other.text;
        }
    }
}
#[derive(Default)]
pub struct Styles {
    pub background: Option<[u8; 4]>,
    pub title_size: Option<f32>,
    pub warnings: Vec<String>,
    pub route: Option<RouteMode>,
    pub rules: HashMap<String, ShapeStyle>,
}
impl Styles {
    pub fn shape(&self, kind: &str) -> ShapeStyle {
        let mut style = self.rules.get("*").cloned().unwrap_or_default();
        if let Some(rule) = self.rules.get(kind) {
            style.overlay(rule);
        }
        style
    }
    fn property(&mut self, raw: &str, value: &str) {
        let key = raw.to_ascii_lowercase().replace('_', "");
        let key = key.strip_prefix("sequence").unwrap_or(&key);
        let value = value.trim();
        if key == "backgroundcolor" {
            if let Some(c) = color(value) {
                self.background = Some(c);
                return;
            }
        } else if key == "titlefontsize" {
            if let Ok(size) = value.parse::<f32>()
                && size.is_finite()
                && (6.0..=96.0).contains(&size)
            {
                self.title_size = Some(size);
                return;
            }
        } else if key == "linetype" {
            match value.to_ascii_lowercase().as_str() {
                "ortho" => {
                    self.route = Some(RouteMode::Orthogonal);
                    return;
                }
                "polyline" => {
                    self.route = Some(RouteMode::Straight);
                    return;
                }
                _ => {}
            }
        } else if key == "monochrome" && value.eq_ignore_ascii_case("true") {
            self.background = Some([255, 255, 255, 255]);
            self.rules.insert(
                "*".into(),
                ShapeStyle {
                    stroke: Some([0, 0, 0, 255]),
                    text: Some([0, 0, 0, 255]),
                    fill: Some([255, 255, 255, 255]),
                },
            );
            return;
        } else if (key == "shadowing" && value.eq_ignore_ascii_case("false"))
            || (key == "packagestyle" && value.eq_ignore_ascii_case("rectangle"))
        {
            return;
        } else {
            for (suffix, field) in [
                ("backgroundcolor", 0),
                ("bordercolor", 1),
                ("fontcolor", 2),
                ("color", 1),
            ] {
                if let Some(prefix) = key.strip_suffix(suffix) {
                    let kind = match prefix {
                        "default" | "" => "*",
                        "usecase" => "usecase",
                        "rectangle" => "boundary",
                        "participant" => "participant",
                        "lifeline" => "participant",
                        "actor" => "actor",
                        "class" => "class",
                        "interface" => "interface",
                        "enum" => "enum",
                        "package" => "package",
                        "note" => "note",
                        "state" => "state",
                        "arrow" => "arrow",
                        "title" => "title",
                        "header" => "header",
                        "footer" => "footer",
                        "caption" => "caption",
                        "legend" => "legend",
                        _ => continue,
                    };
                    if let Some(c) = color(value) {
                        let rule = self.rules.entry(kind.into()).or_default();
                        match field {
                            0 => rule.fill = Some(c),
                            1 => rule.stroke = Some(c),
                            _ => rule.text = Some(c),
                        }
                        return;
                    }
                }
            }
        }
        self.warnings.push(format!(
            "{raw} {value}: 원문/저장은 유지되며 미리보기에는 기본 표시를 사용합니다"
        ));
    }
}
pub fn resolve(preamble: &Preamble) -> Styles {
    let mut result = Styles::default();
    for statement in &preamble.styles {
        if statement.trim_start().starts_with("<style>") {
            result.warnings.push(
                "CSS <style> 원문을 보존합니다. CSS 미리보기 해석은 아직 지원하지 않습니다".into(),
            );
            continue;
        }
        if statement.trim_start().starts_with("hide ")
            || statement.trim_start().starts_with("show ")
        {
            let text = statement.trim();
            if !matches!(text, "hide empty members" | "show empty members") {
                result.warnings.push(format!(
                    "{text}: 원문/저장은 유지되며 미리보기에는 기본 표시를 사용합니다"
                ));
            }
            continue;
        }
        let expanded = statement.replace('{', "{\n").replace('}', "\n}\n");
        let mut prefixes = vec![];
        for line in expanded.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('\'') || line.starts_with("/'") {
                continue;
            }
            if line == "}" {
                prefixes.pop();
                continue;
            }
            let line = line
                .strip_prefix("skinparam")
                .filter(|s| s.starts_with(char::is_whitespace))
                .map(str::trim)
                .unwrap_or(line);
            if let Some(prefix) = line.strip_suffix('{') {
                prefixes.push(prefix.trim().to_string());
                continue;
            }
            let words: Vec<_> = line.split_whitespace().collect();
            if words.len() < 2 {
                continue;
            }
            let prefix = prefixes.join("");
            if words.len() > 2
                && words.len() % 2 == 0
                && words.iter().skip(1).step_by(2).all(|w| color(w).is_some())
            {
                for pair in words.as_chunks::<2>().0 {
                    result.property(&format!("{prefix}{}", pair[0]), pair[1]);
                }
            } else {
                result.property(&format!("{prefix}{}", words[0]), &words[1..].join(" "));
            }
        }
    }
    result.warnings.sort();
    result.warnings.dedup();
    result
}
pub fn color(text: &str) -> Option<[u8; 4]> {
    let value = text.trim().trim_start_matches('#').to_ascii_lowercase();
    let rgb = match value.as_str() {
        "transparent" => return Some([0, 0, 0, 0]),
        "black" => [0, 0, 0],
        "white" => [255, 255, 255],
        "red" => [255, 0, 0],
        "green" => [0, 128, 0],
        "blue" => [0, 0, 255],
        "yellow" => [255, 255, 0],
        "lightyellow" => [255, 255, 224],
        "lightblue" => [173, 216, 230],
        "lightgreen" => [144, 238, 144],
        "lightgray" | "lightgrey" => [211, 211, 211],
        "gray" | "grey" => [128, 128, 128],
        "darkgray" | "darkgrey" => [169, 169, 169],
        "orange" => [255, 165, 0],
        "pink" => [255, 192, 203],
        "purple" => [128, 0, 128],
        "violet" => [238, 130, 238],
        "lavender" => [230, 230, 250],
        "navy" => [0, 0, 128],
        "teal" => [0, 128, 128],
        "cyan" | "aqua" => [0, 255, 255],
        "magenta" | "fuchsia" => [255, 0, 255],
        "silver" => [192, 192, 192],
        "aliceblue" => [240, 248, 255],
        "whitesmoke" => [245, 245, 245],
        "ivory" => [255, 255, 240],
        "beige" => [245, 245, 220],
        "wheat" => [245, 222, 179],
        "gold" => [255, 215, 0],
        "coral" => [255, 127, 80],
        "salmon" => [250, 128, 114],
        "tomato" => [255, 99, 71],
        "brown" => [165, 42, 42],
        "maroon" => [128, 0, 0],
        "darkblue" => [0, 0, 139],
        "darkgreen" => [0, 100, 0],
        "darkred" => [139, 0, 0],
        "royalblue" => [65, 105, 225],
        "steelblue" => [70, 130, 180],
        "cadetblue" => [95, 158, 160],
        "lightsteelblue" => [176, 196, 222],
        "palegreen" => [152, 251, 152],
        _ => {
            let expanded = if value.len() == 3 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
                value.chars().flat_map(|c| [c, c]).collect::<String>()
            } else {
                value.clone()
            };
            if expanded.len() != 6 || !expanded.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let value = u32::from_str_radix(&expanded, 16).ok()?;
            [(value >> 16) as u8, (value >> 8) as u8, value as u8]
        }
    };
    Some([rgb[0], rgb[1], rgb[2], 255])
}
