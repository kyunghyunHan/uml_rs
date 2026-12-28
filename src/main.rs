use std::path::{Path, PathBuf};
use uml_studio::{app::UmlApp, scene, storage};
fn command(args: &[String]) -> Result<bool, String> {
    let force = args.first().is_some_and(|s| s == "--official");
    let args = if force { &args[1..] } else { args };
    if force
        && !matches!(
            args.first().map(String::as_str),
            Some("--check" | "--export" | "--export-svg")
        )
    {
        return Err("--official은 --check, --export, --export-svg와 함께 사용하세요".into());
    }
    let Some(flag) = args.first().map(String::as_str) else {
        return Ok(false);
    };
    match flag {
        "--help" | "-h" => {
            println!(
                "PlantUML Studio\n  uml-studio [file.puml]\n  uml-studio [--official] --check file.puml\n  uml-studio [--official] --export file.puml output.png\n  uml-studio [--official] --export-svg file.puml output.svg\n  uml-studio --example output.puml"
            );
        }
        "--example" => {
            let source = include_str!("../example/sdv_vehicle_usecase.puml");
            let d = uml_studio::plantuml::parse(source).map_err(|e| e.to_string())?;
            let output = Path::new(args.get(1).ok_or("출력 .puml 경로가 필요합니다")?);
            if output.exists() {
                return Err("예제 출력 파일이 이미 있습니다. 새 파일 이름을 선택하세요".into());
            }
            storage::save(output, source, &d, None)?;
        }
        "--check" | "--export" | "--export-svg" => {
            let path = Path::new(args.get(1).ok_or("입력 .puml 경로가 필요합니다")?);
            let mut file = storage::load(path)?;
            if force && file.official.is_none() {
                file.official =
                    Some(uml_studio::official::render(&file.source).map_err(|e| e.to_string())?);
            }
            if force && let Some(render) = &mut file.official {
                render.select_compact(false);
            }
            if flag == "--check"
                && let Some(render) = &file.official
            {
                println!("OK · {} · PlantUML · {}", path.display(), render.kind);
            } else if flag == "--check" {
                println!(
                    "OK · {} · {} · {} nodes · {} relations/messages",
                    path.display(),
                    file.diagram.kind.label(),
                    file.diagram.nodes.len() + file.diagram.sequence.participants.len(),
                    file.diagram.relations.len() + file.diagram.sequence.messages.len()
                );
            } else {
                let output = Path::new(args.get(2).ok_or("출력 이미지 파일 경로가 필요합니다")?);
                let extension = if flag == "--export-svg" { "svg" } else { "png" };
                if !output
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(extension))
                {
                    return Err(format!("출력 파일은 .{extension} 확장자를 사용하세요"));
                }
                if let Some(render) = file.official {
                    render.export(output, flag == "--export-svg")?;
                    println!("Saved {}", output.display());
                    return Ok(true);
                }
                let drawing = scene::build(&file.diagram);
                let options = scene::ExportOptions::default();
                if flag == "--export-svg" {
                    uml_studio::export::svg(&drawing, output, &options)?;
                } else {
                    scene::export_png(&drawing, output, &options)?;
                }
                println!("Saved {}", output.display());
            }
        }
        _ if flag.starts_with('-') => {
            return Err("알 수 없는 옵션입니다. --help로 사용법을 확인하세요".into());
        }
        _ => return Ok(false),
    }
    Ok(true)
}
fn main() -> eframe::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match command(&args) {
        Ok(true) => return Ok(()),
        Ok(false) => {}
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
    let initial = args.first().map(PathBuf::from);
    eframe::run_native(
        "PlantUML Studio",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                .with_inner_size([1440., 920.])
                .with_min_inner_size([540., 560.]),
            ..Default::default()
        },
        Box::new(move |cc| {
            let mut app = UmlApp::new(cc);
            if let Some(path) = &initial {
                app.open_path(path).map_err(std::io::Error::other)?;
            }
            Ok(Box::new(app))
        }),
    )
}
