const ASSETS: &[&str] = &["data/document.json", "data/config-document.json"];

fn main() {
    for path in ASSETS {
        println!("cargo:rerun-if-changed={path}");
    }
}
