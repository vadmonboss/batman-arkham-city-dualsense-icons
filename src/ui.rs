//! Tiny Win32 front end (task dialogs, folder picker) without extra dependencies.
use crate::{describe, game, lang::{self, tr}, patch, say, run, search, Found};
use patch::Progress;
use std::ffi::c_void;
use std::sync::{atomic::{AtomicBool, AtomicUsize, Ordering}, Arc};
type P = *mut c_void;
#[repr(C, packed)] struct Button { id: i32, text: *const u16 }
#[repr(C, packed)] struct Config { size: u32, parent: P, inst: P, flags: i32, common: i32, title: *const u16, icon: *const u16, main: *const u16, content: *const u16, nbtn: u32, btn: *const Button, defbtn: i32, nradio: u32, radio: *const Button, defradio: i32,
    verify: *const u16, expanded: *const u16, expctl: *const u16, colctl: *const u16, footicon: *const u16, footer: *const u16, cb: Option<unsafe extern "system" fn(P, u32, usize, isize, isize) -> i32>, data: isize, width: u32 }
#[repr(C)] struct BrowseInfo { owner: P, root: P, name: *mut u16, title: *const u16, flags: u32, cb: P, param: isize, image: i32 }
#[link(name = "comctl32")] extern "system" { fn TaskDialogIndirect(c: *const Config, btn: *mut i32, radio: *mut i32, ver: *mut i32) -> i32; }
#[link(name = "user32")] extern "system" { fn SendMessageW(h: P, m: u32, w: usize, l: isize) -> isize; }
#[link(name = "kernel32")] extern "system" { fn AttachConsole(p: u32) -> i32; fn SetConsoleOutputCP(c: u32) -> i32; }
#[link(name = "shell32")] extern "system" { fn SHBrowseForFolderW(b: *const BrowseInfo) -> P; fn SHGetPathFromIDListW(p: P, s: *mut u16) -> i32; }
#[link(name = "ole32")] extern "system" { fn CoTaskMemFree(p: P); fn CoInitializeEx(r: P, f: u32) -> i32; }
#[link(name = "advapi32")] extern "system" { fn RegGetValueW(k: isize, sub: *const u16, val: *const u16, fl: u32, ty: *mut u32, d: *mut c_void, n: *mut u32) -> i32; }
fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
pub fn attach_console() { unsafe { AttachConsole(u32::MAX); SetConsoleOutputCP(65001); } }
pub fn steam_path() -> Option<String> {
    for (k, s, v) in [(0xFFFF_FFFF_8000_0001u64 as isize, "Software\\Valve\\Steam", "SteamPath"), (0xFFFF_FFFF_8000_0002u64 as isize, "SOFTWARE\\WOW6432Node\\Valve\\Steam", "InstallPath")] {
        let mut b = [0u16; 520]; let mut n = 1040u32; if unsafe { RegGetValueW(k, w(s).as_ptr(), w(v).as_ptr(), 2, std::ptr::null_mut(), b.as_mut_ptr() as _, &mut n) } == 0 { return Some(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)])); } } None
}
const WARN: usize = 0xFFFF; const ERR: usize = 0xFFFE; const INFO: usize = 0xFFFD;
struct Dlg<'a> { main: &'a str, text: &'a str, icon: usize, links: &'a [(i32, &'a str)], radios: &'a [(i32, &'a str)], close: bool, footer: &'a str, flags: i32, cb: Option<unsafe extern "system" fn(P, u32, usize, isize, isize) -> i32>, data: isize }
fn show(d: &Dlg) -> (i32, i32) {
    lang::apply_to_thread();
    let title = w(&say!("Иконки DualSense — {}", "DualSense icons — {}", game::TITLE)); let (m, t, f) = (w(d.main), w(d.text), w(d.footer));
    let ls: Vec<Vec<u16>> = d.links.iter().map(|x| w(x.1)).collect(); let rs: Vec<Vec<u16>> = d.radios.iter().map(|x| w(x.1)).collect();
    let lb: Vec<Button> = d.links.iter().zip(&ls).map(|(x, s)| Button { id: x.0, text: s.as_ptr() }).collect(); let rb: Vec<Button> = d.radios.iter().zip(&rs).map(|(x, s)| Button { id: x.0, text: s.as_ptr() }).collect();
    let nul = std::ptr::null();
    let c = Config { size: std::mem::size_of::<Config>() as u32, parent: std::ptr::null_mut(), inst: std::ptr::null_mut(), flags: 0x8 | if lb.is_empty() { 0 } else { 0x10 } | d.flags, common: if d.close { 0x20 } else { 0x8 }, title: title.as_ptr(), icon: d.icon as *const u16, main: m.as_ptr(), content: t.as_ptr(),
        nbtn: lb.len() as u32, btn: if lb.is_empty() { std::ptr::null() } else { lb.as_ptr() }, defbtn: 0, nradio: rb.len() as u32, radio: if rb.is_empty() { std::ptr::null() } else { rb.as_ptr() }, defradio: d.radios.first().map_or(0, |r| r.0),
        verify: nul, expanded: nul, expctl: nul, colctl: nul, footicon: if d.footer.is_empty() { nul } else { INFO as *const u16 }, footer: if d.footer.is_empty() { nul } else { f.as_ptr() }, cb: d.cb, data: d.data, width: 300 };
    let (mut b, mut r) = (0, 0); unsafe { TaskDialogIndirect(&c, &mut b, &mut r, std::ptr::null_mut()); } (b, r)
}
struct Job { pr: Progress, done: AtomicBool }
unsafe extern "system" fn tick(h: P, n: u32, wp: usize, _l: isize, data: isize) -> i32 {
    let j = &*(data as *const Job); let fin = j.done.load(Ordering::Acquire);
    match n { 4 => { let (d, t) = (j.pr.done.load(Ordering::Relaxed), j.pr.total.load(Ordering::Relaxed).max(1)); SendMessageW(h, 0x400 + 106, d * 100 / t, 0); if fin { SendMessageW(h, 0x400 + 102, 2, 0); } 0 } 2 if wp == 2 && !fin => 1, _ => 0 }
}
fn work(found: Vec<Found>, remove: bool, variant: usize) -> Vec<Found> {
    let job = Arc::new(Job { pr: Progress { done: AtomicUsize::new(0), total: AtomicUsize::new(0) }, done: AtomicBool::new(false) }); let j = job.clone();
    let th = std::thread::spawn(move || { let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&found, remove, variant, &j.pr, None))); j.done.store(true, Ordering::Release); (found, r) });
    show(&Dlg { main: if remove { tr("Возвращаю оригинальные файлы…", "Restoring the original files…") } else { tr("Ставлю иконки DualSense…", "Installing the DualSense icons…") }, text: tr("Не запускайте игру, пока окно не закроется.", "Do not start the game until this window closes."), icon: 0, links: &[], radios: &[], close: false, footer: "", flags: 0x200 | 0x800, cb: Some(tick), data: Arc::as_ptr(&job) as isize });
    let (found, r) = th.join().unwrap();
    let (text, ok) = match r { Ok(r) => describe(&r, remove), Err(_) => (tr("Внутренняя ошибка.", "Internal error.").into(), false) };
    show(&Dlg { main: if !ok { tr("Готово, но не всё получилось", "Finished, but with problems") } else if remove { tr("Мод удалён", "The mod is removed") } else { tr("Готово, иконки заменены", "Done, the icons are replaced") }, text: &text, icon: if ok { INFO } else { WARN }, links: &[], radios: &[], close: true, footer: if remove { "" } else { tr("После проверки целостности файлов в Steam мод нужно поставить заново.", "If you verify the game files in Steam, install the mod again afterwards.") }, flags: 0x100_0000, cb: None, data: 0 });
    found
}
fn browse(v: &mut Vec<Found>) {
    let t = w(tr("Укажите папку с игрой (в ней лежат BmGame и Binaries)", "Choose the game folder (the one with BmGame and Binaries)")); let mut n = [0u16; 260]; let b = BrowseInfo { owner: std::ptr::null_mut(), root: std::ptr::null_mut(), name: n.as_mut_ptr(), title: t.as_ptr(), flags: 0x41, cb: std::ptr::null_mut(), param: 0, image: 0 };
    let mut s = [0u16; 1024]; let ok = unsafe { CoInitializeEx(std::ptr::null_mut(), 2); let p = SHBrowseForFolderW(&b); let ok = !p.is_null() && SHGetPathFromIDListW(p, s.as_mut_ptr()) != 0; if !p.is_null() { CoTaskMemFree(p); } ok };
    if ok { let e = s.iter().position(|&c| c == 0).unwrap_or(0); let k = v.len(); search(std::path::Path::new(&String::from_utf16_lossy(&s[..e])), v); if v.len() == k { show(&Dlg { main: tr("В этой папке игра не найдена", "The game is not in this folder"), text: &say!("Нужна корневая папка {}: в ней лежат BmGame и Binaries.", "Choose the main folder of {}: it contains BmGame and Binaries.", game::TITLE), icon: ERR, links: &[], radios: &[], close: true, footer: "", flags: 0, cb: None, data: 0 }); } }
}
pub fn main(mut v: Vec<Found>) {
    loop {
        let list = if v.is_empty() { say!("{} не найдена автоматически. Укажите папку вручную.", "{} was not found automatically. Choose its folder yourself.", game::TITLE) } else { v.iter().map(|f| format!("•  {}  —  {}\n    {}", game::TITLE, if patch::installed(&f.root) { tr("мод установлен", "mod installed") } else { tr("мода нет", "not installed") }, f.root.display())).collect::<Vec<_>>().join("\n") };
        let any = v.iter().any(|f| patch::installed(&f.root)); let mut l = vec![]; if !v.is_empty() { l.push((101, tr("Установить\nЗаменить все иконки Xbox 360 на DualSense. Оригиналы можно вернуть в любой момент.", "Install\nReplace every Xbox 360 icon with DualSense. You can restore the originals at any time."))); } if any { l.push((102, tr("Удалить мод\nВернуть оригинальные файлы байт в байт.", "Remove the mod\nRestore the original files byte for byte."))); } l.push((103, tr("Указать папку с игрой…", "Choose the game folder…"))); l.push((104, tr("English", "Русский")));
        let r: &[(i32, &str)] = if v.is_empty() { &[] } else { &[(201, tr("Белые символы, как на самом DualSense", "White symbols, like on the real DualSense")), (202, tr("Цветные символы, классика PlayStation", "Colored symbols, classic PlayStation"))] };
        let (b, rb) = show(&Dlg { main: tr("Иконки DualSense вместо Xbox 360", "DualSense icons instead of Xbox 360"), text: &list, icon: 0, links: &l, radios: r, close: true, footer: "", flags: 0x100_0000, cb: None, data: 0 });
        match b { 101 => v = work(v, false, (rb == 202) as usize), 102 => v = work(v, true, 0), 103 => browse(&mut v), 104 => lang::set(!lang::ru()), _ => return }
    }
}
