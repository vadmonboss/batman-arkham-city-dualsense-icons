fn main() {
    // comctl32 v6 (task dialogs) needs an embedded manifest
    println!("cargo:rerun-if-changed=app.manifest");
    let m = std::env::current_dir().unwrap().join("app.manifest");
    for a in ["/MANIFEST:EMBED".to_string(), format!("/MANIFESTINPUT:{}", m.display()), "/MANIFESTUAC:NO".into()] { println!("cargo:rustc-link-arg-bins={a}"); }
}
