//! UTF-8 PlantUML files, atomic writes and cooperative conflict protection.
use crate::{model::*, plantuml, presentation};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;
#[derive(Clone, Debug)]
pub struct FileRevision(Vec<u8>);
pub struct OpenedFile {
    pub official: Option<crate::official::Render>,
    pub source_kind: Option<DiagramKind>,
    pub diagram: Diagram,
    /// Editable source without the presentation comment.
    pub source: String,
    pub revision: FileRevision,
}
fn check_extension(path: &Path) -> Result<(), String> {
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("puml"))
    {
        return Err("PlantUML .puml 파일만 열고 저장할 수 있습니다".into());
    }
    Ok(())
}
fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take((MAX_FILE_BYTES + 1) as u64).read_to_end(&mut bytes))
        .map_err(|e| format!("파일 열기 실패: {e}"))?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err("파일이 8 MiB 제한을 초과했습니다".into());
    }
    Ok(bytes)
}
pub fn load(path: &Path) -> Result<OpenedFile, String> {
    check_extension(path)?;
    let bytes = read_bytes(path)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "UTF-8 PlantUML 파일이 필요합니다")?;
    let source = presentation::strip(text);
    let hint = presentation::kind_hint(text)?;
    let inferred = plantuml::parse(&source);
    let inferred_kind = inferred.as_ref().ok().map(|d| d.kind);
    let parsed = match inferred {
        Ok(d) if d.nodes.is_empty() && d.sequence.participants.is_empty() && hint.is_some() => {
            plantuml::parse_as(&source, hint.unwrap())
        }
        Ok(d) => Ok(d),
        Err(original) => match hint {
            Some(kind) => plantuml::parse_as(&source, kind),
            None => Err(original),
        },
    };
    let (mut diagram, official) = match parsed {
        Ok(mut diagram) => {
            presentation::restore(text, &mut diagram)?;
            plantuml::enclose_children(&mut diagram);
            (diagram, None)
        }
        Err(native) => {
            let render = crate::official::fallback(&source, native).map_err(|e| e.to_string())?;
            (Diagram::new(DiagramKind::UseCase, "Untitled"), Some(render))
        }
    };
    diagram.name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .into();
    validate_diagram(&diagram)?;
    Ok(OpenedFile {
        source_kind: (official.is_none() && inferred_kind != Some(diagram.kind))
            .then_some(diagram.kind),
        official,
        diagram,
        source,
        revision: FileRevision(bytes),
    })
}
pub fn validate_diagram(diagram: &Diagram) -> Result<(), String> {
    let mut workspace = Workspace::new("session", diagram.kind, &diagram.name);
    workspace.diagrams = vec![diagram.clone()];
    workspace.validate()
}
/// The source remains authoritative. Invalid or different text never overwrites a file.
pub fn save(
    path: &Path,
    source: &str,
    diagram: &Diagram,
    expected: Option<&FileRevision>,
) -> Result<FileRevision, String> {
    check_extension(path)?;
    validate_diagram(diagram)?;
    let parsed = plantuml::parse_as(source, diagram.kind).map_err(|e| e.to_string())?;
    let normalized = plantuml::parse_as(&plantuml::generate(diagram)?, diagram.kind)
        .map_err(|e| e.to_string())?;
    if plantuml::generate(&parsed)? != plantuml::generate(&normalized)? {
        return Err("소스와 그래픽 내용이 다릅니다. 먼저 코드를 적용하세요".into());
    }
    let content = presentation::attach(source, diagram)?;
    save_source(path, &content, expected)
}
pub(crate) fn save_source(
    path: &Path,
    content: &str,
    expected: Option<&FileRevision>,
) -> Result<FileRevision, String> {
    check_extension(path)?;
    if content.len() > MAX_FILE_BYTES {
        return Err("파일이 8 MiB 제한을 초과했습니다".into());
    }
    let _lock = SaveLock::acquire(path)?;
    if let Some(expected) = expected {
        let current = read_bytes(path).map_err(|e| {
            format!("원본 파일을 확인할 수 없습니다. 다른 이름으로 저장하세요: {e}")
        })?;
        if current != expected.0 {
            return Err("다른 프로그램이 파일을 변경했습니다. 덮어쓰지 않았습니다. 다른 이름으로 저장하거나 다시 여세요".into());
        }
    }
    atomic_write(path, content.as_bytes())?;
    Ok(FileRevision(content.as_bytes().to_vec()))
}
pub(crate) fn rename_file(old: &Path, new: &Path, expected: &FileRevision) -> Result<(), String> {
    check_extension(new)?;
    let _old_lock = SaveLock::acquire(old)?;
    let _new_lock = SaveLock::acquire(new)?;
    if read_bytes(old)? != expected.0 {
        return Err("다른 프로그램이 원본 파일을 변경했습니다. 파일을 다시 확인하세요".into());
    }
    rename_exclusive(old, new).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            "같은 이름의 파일이 이미 있습니다".into()
        } else {
            format!("파일 이름 변경 실패: {e}")
        }
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rename_exclusive(old: &Path, new: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(CWD, old, CWD, new, RenameFlags::NOREPLACE)?)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn rename_exclusive(old: &Path, new: &Path) -> std::io::Result<()> {
    fs::hard_link(old, new)?;
    if let Err(error) = fs::remove_file(old) {
        let _ = fs::remove_file(new);
        return Err(error);
    }
    Ok(())
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    atomic_write_using(path, |f| f.write_all(bytes))
}
fn atomic_write_using(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> std::io::Result<()>,
) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let tmp = parent.join(format!(".puml-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut f = options.open(&tmp)?;
        if let Ok(metadata) = fs::metadata(path) {
            f.set_permissions(metadata.permissions())?;
        }
        write(&mut f)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)?;
        // Persist the directory entry as well as the contents on Unix filesystems.
        #[cfg(unix)]
        fs::File::open(parent)?.sync_all()?;
        Ok::<_, std::io::Error>(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|e| format!("파일 저장 실패 (기존 파일을 확인하세요): {e}"))
}
struct SaveLock(PathBuf);
impl SaveLock {
    fn acquire(path: &Path) -> Result<Self, String> {
        let mut name = path.as_os_str().to_owned();
        name.push(".lock");
        let lock = PathBuf::from(name);
        let mut file = fs::OpenOptions::new()
            .write(true).create_new(true).open(&lock)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    format!("저장 잠금을 확보할 수 없습니다 · {}: {e}. 다른 인스턴스의 저장이 끝난 뒤 다시 시도하세요", lock.display())
                } else {
                    format!("저장 잠금 파일을 만들 수 없습니다 · {}: {e}. 폴더의 접근 권한과 여유 공간을 확인하세요", lock.display())
                }
            })?;
        let guard = Self(lock);
        writeln!(file, "pid={}", std::process::id()).map_err(|e| e.to_string())?;
        Ok(guard)
    }
}
impl Drop for SaveLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("UML_STUDIO_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".uml-studio")))
        .unwrap_or_else(|| std::env::temp_dir().join("uml-studio"));
    let _ = fs::create_dir_all(&base);
    base
}
#[derive(Default, Serialize, Deserialize)]
pub struct Preferences {
    pub recent: Vec<PathBuf>,
    #[serde(default)]
    pub dark_mode: bool,
}
impl Preferences {
    pub fn load() -> Self {
        let mut prefs: Self = fs::read(config_dir().join("preferences.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        prefs.recent.retain(|p| check_extension(p).is_ok());
        prefs
    }
    pub fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.into());
        self.recent.truncate(12);
        self.persist();
    }
    pub fn persist(&self) {
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = atomic_write(&config_dir().join("preferences.json"), &bytes);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_write_preserves_original_and_removes_temp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("drawing.puml");
        fs::write(&path, b"original").unwrap();
        assert!(
            atomic_write_using(&path, |f| {
                f.write_all(b"partial")?;
                Err(std::io::Error::other("disk full"))
            })
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
