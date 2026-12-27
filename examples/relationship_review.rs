//! Reproducible diagram artifacts, independent of the viewport zoom.
use std::path::Path;
use uml_studio::{demo, export, scene};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let root = Path::new(args.get(1).expect("output directory"));
    std::fs::create_dir_all(root).unwrap();
    let p = demo::relationship_review_workspace();
    p.validate().unwrap();
    let sc = scene::build(&p.diagrams[0]);
    let options = scene::ExportOptions::default();
    export::png(&sc, &root.join("relationships.png"), &options).unwrap();
    export::svg(&sc, &root.join("relationships.svg"), &options).unwrap();
    println!("Wrote relationship PNG and SVG to {}", root.display());
}
