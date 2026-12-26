#![windows_subsystem = "windows"]
mod assets; mod game; mod gfx; mod lang; mod lzo; mod patch; mod ui; mod upk;
use patch::{Progress, Report};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;

pub struct Found { pub root: PathBuf }
fn check(p: &Path) -> Option<Found> { p.join(game::MARKER).is_file().then(|| Found { root: p.to_path_buf() }) }
/// The folder itself, its parents, or their direct children.
pub fn search(p: &Path, out: &mut Vec<Found>) {
    let mut add = |x: &Path| if let Some(f) = check(x) { let c = f.root.canonicalize().ok(); if !out.iter().any(|o| o.root.canonicalize().ok() == c) { out.push(f); } };
    add(p); if let Ok(r) = std::fs::read_dir(p) { for e in r.flatten() { if e.path().is_dir() { add(&e.path()); } } }
}
pub fn detect() -> Vec<Found> {
    let mut v = vec![];
    if let Ok(e) = std::env::current_exe() { for a in e.ancestors().skip(1).take(4) { if a.parent().is_some() { search(a, &mut v); } } }
    if let Some(s) = ui::steam_path() {
        let mut libs = vec![PathBuf::from(&s)];
        if let Ok(t) = std::fs::read_to_string(Path::new(&s).join("steamapps/libraryfolders.vdf")) { for l in t.lines() { let q: Vec<&str> = l.split('"').collect(); if q.len() >= 4 && q[1] == "path" { libs.push(PathBuf::from(q[3].replace("\\\\", "\\"))); } } }
        for l in libs { search(&l.join("steamapps/common"), &mut v); }
    }
    v
}
pub fn run(found: &[Found], remove: bool, variant: usize, pr: &Progress, dry: Option<&Path>) -> Vec<Report> {
    let a = assets::load();
    found.iter().map(|f| if remove { patch::uninstall(&f.root, pr) } else { patch::install(&f.root, variant, &a, pr, dry) }).collect()
}
pub fn describe(r: &[Report], remove: bool) -> (String, bool) {
    let mut s = String::new(); let mut ok = true;
    for q in r {
        s += &if remove { say!("{}: восстановлено файлов — {}\n", "{}: files restored: {}\n", game::TITLE, q.files) } else { say!("{}: файлов — {}, экранов — {}, иконок — {}, текстур — {}\n", "{}: {} files, {} screens, {} icons, {} textures\n", game::TITLE, q.files, q.movies, q.glyphs, q.textures) };
        if !q.skipped.is_empty() { s += &say!("  не тронуто (файлы уже заменены Steam или другим модом): {}\n", "  left alone (already replaced by Steam or another mod): {}\n", q.skipped.len()); }
        for e in q.errors.iter().take(6) { s += &say!("  ОШИБКА: {e}\n", "  ERROR: {e}\n"); } if q.errors.len() > 6 { s += &say!("  …и ещё {}\n", "  …and {} more\n", q.errors.len() - 6); }
        ok &= q.errors.is_empty() && (remove || q.files > 0);
    }
    (s.trim_end().into(), ok)
}
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() { ui::main(detect()); return; }
    ui::attach_console();
    let mut found = vec![]; let (mut cmd, mut variant, mut dry) = (String::new(), 0, None); let mut i = 0;
    while i < args.len() { match args[i].as_str() { "install" | "uninstall" | "status" | "gui" => cmd = args[i].clone(), "--color" => variant = 1, "--lang" => { i += 1; match args.get(i).map(|s| s.as_str()) { Some("ru") => lang::set(true), Some("en") => lang::set(false), _ => { println!("--lang ru | en"); std::process::exit(2) } } } "--game" => { i += 1; if let Some(p) = args.get(i) { search(Path::new(p), &mut found); } } "--out" => { i += 1; dry = args.get(i).map(PathBuf::from); } x => { println!("{}", say!("неизвестный параметр {x}", "unknown option {x}")); std::process::exit(2) } } i += 1; }
    if found.is_empty() { found = detect(); }
    if cmd == "gui" { ui::main(found); return; }
    if cmd.is_empty() || found.is_empty() { println!("{}", say!("Иконки DualSense для {}\nКоманды: install [--color] | uninstall | status   [--game ПАПКА] [--lang ru|en]\nНайдено копий игры: {}", "DualSense icons for {}\nCommands: install [--color] | uninstall | status   [--game FOLDER] [--lang ru|en]\nCopies of the game found: {}", game::TITLE, found.len())); std::process::exit(2); }
    if cmd == "status" { for f in &found { println!("{} — {} — {}", game::TITLE, f.root.display(), if patch::installed(&f.root) { lang::tr("мод установлен", "mod installed") } else { lang::tr("оригинал", "original files") }); } return; }
    let pr = Progress { done: AtomicUsize::new(0), total: AtomicUsize::new(0) };
    let (s, ok) = describe(&run(&found, cmd == "uninstall", variant, &pr, dry.as_deref()), cmd == "uninstall"); println!("{s}"); std::process::exit(if ok { 0 } else { 1 });
}
