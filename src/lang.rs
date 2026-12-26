//! Interface language: English by default, Russian on request (link in the window or `--lang ru`).
use std::sync::atomic::{AtomicBool, Ordering};
#[link(name = "kernel32")] extern "system" { fn SetThreadUILanguage(l: u16) -> u16; }
static RU: AtomicBool = AtomicBool::new(false);
pub fn ru() -> bool { RU.load(Ordering::Relaxed) }
pub fn set(ru: bool) { RU.store(ru, Ordering::Relaxed); }
/// Makes the system buttons (Close, Cancel) follow the chosen language when Windows has it.
pub fn apply_to_thread() { unsafe { SetThreadUILanguage(if ru() { 0x419 } else { 0x409 }); } }
pub fn tr(ru_text: &'static str, en_text: &'static str) -> &'static str { if ru() { ru_text } else { en_text } }
/// `format!` with a Russian and an English template.
#[macro_export] macro_rules! say { ($ru:literal, $en:literal $(, $a:expr)* $(,)?) => { if $crate::lang::ru() { format!($ru $(, $a)*) } else { format!($en $(, $a)*) } } }
