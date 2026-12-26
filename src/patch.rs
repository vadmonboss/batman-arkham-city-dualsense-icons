//! Package patching, backups and restore.
use crate::{assets::Assets, game, gfx, lang::tr, say, upk};
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicUsize, Ordering}, Mutex};
use std::io::Read;

/// How to rebuild the original from the patched file: copy (from, len) or literal bytes.
pub enum Seg { Copy(usize, usize), Lit(Vec<u8>) }
pub struct Patched { pub data: Vec<u8>, pub segs: Vec<Seg>, pub glyphs: usize, pub movies: usize, pub textures: usize }

pub fn patch_package(d: &[u8], variant: usize, a: &Assets) -> Result<Option<Patched>, String> {
    let h = upk::header(d)?; let mut u = upk::unpack(d, &h)?; let t = upk::tables(&u, &h)?;
    let glyphs = &a.glyphs[variant];
    let mut edits: Vec<(usize, Vec<u8>)> = vec![]; let (mut ng, mut nm, mut nt) = (0, 0, 0);
    for e in &t.exports {
        let end = e.off + e.size; if e.size == 0 || end > u.len() { continue; }
        match t.class(e) {
            "GFxMovieInfo" | "SwfMovie" => {
                let o = &u[e.off..end];
                let hit = (4..o.len().saturating_sub(16)).find(|&i| matches!(&o[i..i + 3], b"GFX" | b"CFX") && { let n = upk::u32at(o, i - 4).unwrap() as usize; n > 16 && i + n <= o.len() });
                if let Some(i) = hit { let n = upk::u32at(o, i - 4)? as usize; if let Some((new, c)) = gfx::patch(&o[i..i + n], glyphs).map_err(|x| format!("{}: {x}", t.path(e)))? { edits.push((e.off + i, new)); ng += c; nm += 1; } }
            }
            "Texture2D" => {
                let path = t.path(e);
                let Some(x) = a.textures.iter().find(|x| (x.variant == 2 || x.variant as usize == variant) && x.name == path) else { continue };
                let n = x.data.len(); let v = |p: usize| upk::u32at(&u, p).unwrap_or(0);
                // inline mip: flags 0, count, size, absolute offset, data, width, height
                let hit = (e.off..end.saturating_sub(n + 23)).find(|&p| v(p) == 0 && v(p + 4) as usize == n && v(p + 8) as usize == n && v(p + 12) as usize == p + 16 && v(p + 16 + n) == x.w && v(p + 20 + n) == x.h);
                if let Some(p) = hit { edits.push((p + 16, x.data.to_vec())); nt += 1; }
            }
            _ => {}
        }
    }
    if edits.is_empty() { return Ok(None); }
    let ranges: Vec<(usize, usize)> = edits.iter().map(|(p, b)| (*p, p + b.len())).collect();
    let old_u = if h.chunks.is_empty() { Some(u.clone()) } else { None };
    for (p, b) in edits { u[p..p + b.len()].copy_from_slice(&b); }
    let mut segs = vec![];
    if let Some(old) = old_u {
        let mut r = ranges; r.sort(); let mut p = 0; for (s, e) in r { segs.push(Seg::Copy(p, s - p)); segs.push(Seg::Lit(old[s..e].to_vec())); p = e; } segs.push(Seg::Copy(p, old.len() - p));
        return Ok(Some(Patched { data: u, segs, glyphs: ng, movies: nm, textures: nt }));
    }
    // compressed package: only the touched chunks are recompressed, everything else is copied verbatim
    let mut order: Vec<usize> = (0..h.chunks.len()).collect(); order.sort_by_key(|&i| h.chunks[i].co);
    let first = h.chunks[order[0]].co; let mut out = d[..first].to_vec(); segs.push(Seg::Lit(d[..first].to_vec())); let mut pos = first;
    for i in order {
        let c = &h.chunks[i]; if c.co < pos { return Err("overlapping chunks".into()); }
        if c.co > pos { segs.push(Seg::Copy(out.len(), c.co - pos)); out.extend_from_slice(&d[pos..c.co]); }
        let at = out.len(); let old = &d[c.co..c.co + c.cs];
        if ranges.iter().any(|&(s, e)| s < c.uo + c.us && e > c.uo) { out.extend(upk::pack_chunk(&u[c.uo..c.uo + c.us], upk::u32at(old, 4)? as usize)); segs.push(Seg::Lit(old.to_vec())); }
        else { out.extend_from_slice(old); segs.push(Seg::Copy(at, c.cs)); }
        let n = out.len() - at; let p = h.chunk_table + i * 16; out[p + 8..p + 12].copy_from_slice(&(at as u32).to_le_bytes()); out[p + 12..p + 16].copy_from_slice(&(n as u32).to_le_bytes());
        pos = c.co + c.cs;
    }
    if pos < d.len() { segs.push(Seg::Copy(out.len(), d.len() - pos)); out.extend_from_slice(&d[pos..]); }
    // self-check: the result must unpack to exactly the edited image
    let h2 = upk::header(&out)?; if upk::unpack(&out, &h2)? != u { return Err("self-check failed".into()); }
    Ok(Some(Patched { data: out, segs, glyphs: ng, movies: nm, textures: nt }))
}
pub fn rebuild(p: &[u8], segs: &[Seg]) -> Result<Vec<u8>, String> { let mut o = vec![]; for s in segs { match s { Seg::Copy(a, n) => o.extend_from_slice(p.get(*a..a + n).ok_or("backup does not match")?), Seg::Lit(b) => o.extend_from_slice(b) } } Ok(o) }

// ---------------------------------------------------------------- backup files (only the replaced bytes are stored)
const MAGIC: &[u8; 8] = b"DSBAK01\0";
pub struct Backup { pub orig: (u64, u64), pub patched: (u64, u64), pub segs: Vec<Seg> }
fn id(d: &[u8]) -> (u64, u64) { // length + 64-bit hash, eight bytes at a time
    let mut h = 0x9E37_79B9_7F4A_7C15u64 ^ d.len() as u64; let mut c = d.chunks_exact(8);
    for b in &mut c { h = (h ^ u64::from_le_bytes(b.try_into().unwrap())).wrapping_mul(0xff51_afd7_ed55_8ccd).rotate_left(29); } (d.len() as u64, gfx::fnv(c.remainder()) ^ h ^ h >> 32)
}
impl Backup {
    fn save(&self, f: &Path) -> Result<(), String> {
        let mut o = MAGIC.to_vec(); for v in [self.orig.0, self.orig.1, self.patched.0, self.patched.1, self.segs.len() as u64] { o.extend(v.to_le_bytes()); }
        for s in &self.segs { match s { Seg::Copy(a, n) => { o.push(0); o.extend((*a as u64).to_le_bytes()); o.extend((*n as u64).to_le_bytes()); } Seg::Lit(b) => { o.push(1); o.extend((b.len() as u64).to_le_bytes()); o.extend_from_slice(b); } } }
        if let Some(d) = f.parent() { std::fs::create_dir_all(d).map_err(|e| io(d, e))?; } std::fs::write(f, o).map_err(|e| io(f, e))
    }
    fn load(f: &Path) -> Result<Backup, String> {
        let d = std::fs::read(f).map_err(|e| io(f, e))?; let bad = || say!("повреждён файл отката {}", "damaged restore file {}", f.display()); if d.get(..8) != Some(&MAGIC[..]) { return Err(bad()); }
        let mut p = 8; let mut n = || -> Result<u64, String> { p += 8; d.get(p - 8..p).map(|b| u64::from_le_bytes(b.try_into().unwrap())).ok_or_else(bad) };
        let (orig, patched, k) = ((n()?, n()?), (n()?, n()?), n()?); let mut segs = vec![];
        let q = |p: usize| d.get(p..p + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()) as usize).ok_or_else(bad);
        for _ in 0..k { let t = *d.get(p).ok_or_else(bad)?; p += 1; if t == 0 { segs.push(Seg::Copy(q(p)?, q(p + 8)?)); p += 16; } else { let l = q(p)?; p += 8; segs.push(Seg::Lit(d.get(p..p + l).ok_or_else(bad)?.to_vec())); p += l; } }
        Ok(Backup { orig, patched, segs })
    }
}
fn io(p: &Path, e: std::io::Error) -> String { match e.raw_os_error() { Some(32) | Some(33) => say!("файл занят (закройте игру и лаунчер): {}", "file is in use (close the game and its launcher): {}", p.display()), Some(5) => say!("нет прав на запись: {}", "no permission to write: {}", p.display()), _ => format!("{}: {e}", p.display()) } }
fn replace(f: &Path, d: &[u8]) -> Result<(), String> { let mut t = f.as_os_str().to_owned(); t.push(".dstmp"); let t = PathBuf::from(t); std::fs::write(&t, d).map_err(|e| io(&t, e))?; std::fs::rename(&t, f).map_err(|e| { let _ = std::fs::remove_file(&t); io(f, e) }) }

pub fn backup_dir(root: &Path) -> PathBuf { root.join("DualSenseIcons_Backup") }
fn walk(d: &Path, o: &mut Vec<PathBuf>, ok: &dyn Fn(&Path) -> bool) { if let Ok(r) = std::fs::read_dir(d) { for e in r.flatten() { let p = e.path(); if p.is_dir() { walk(&p, o, ok) } else if ok(&p) { o.push(p) } } } }
fn is_pkg(p: &Path) -> bool { p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["u", "upk", "umap"].contains(&e.to_ascii_lowercase().as_str())) }
/// Cheap filter: looks only at the name table.
fn interesting(f: &Path) -> Result<bool, String> {
    use std::io::{Seek, SeekFrom}; let mut r = std::fs::File::open(f).map_err(|e| io(f, e))?; let len = r.metadata().map_err(|e| io(f, e))?.len() as usize;
    let mut d = vec![0u8; len.min(1 << 20)]; r.read_exact(&mut d).map_err(|e| io(f, e))?;
    let Ok(h) = upk::header(&d) else { return Ok(false) };
    let u = if h.chunks.is_empty() { std::fs::read(f).map_err(|e| io(f, e))? } else {
        let last = h.names.1.max(h.imports.1).max(h.exports.1); let mut u = vec![];
        for c in h.chunks.iter().take_while(|c| c.uo <= last) { let mut b = vec![0u8; c.cs]; r.seek(SeekFrom::Start(c.co as u64)).map_err(|e| io(f, e))?; r.read_exact(&mut b).map_err(|e| io(f, e))?; u.resize(c.uo, 0); u.extend(upk::unpack_chunk(&b, c.us)?); } u };
    Ok(upk::read_names(&u, &h)?.iter().any(|n| matches!(n.as_str(), "GFxMovieInfo" | "SwfMovie" | "Xbox_BButton")))
}

#[derive(Default)] pub struct Report { pub files: usize, pub movies: usize, pub glyphs: usize, pub textures: usize, pub skipped: Vec<String>, pub errors: Vec<String> }
pub struct Progress { pub done: AtomicUsize, pub total: AtomicUsize }

fn parallel<T: Sync>(items: &[T], pr: &Progress, f: impl Fn(&T) + Sync) {
    let n = AtomicUsize::new(0); let w = std::thread::available_parallelism().map_or(4, |x| x.get()).clamp(1, 8);
    std::thread::scope(|s| for _ in 0..w { s.spawn(|| loop { let i = n.fetch_add(1, Ordering::Relaxed); let Some(x) = items.get(i) else { break }; f(x); pr.done.fetch_add(1, Ordering::Relaxed); }); });
}
fn guard<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> { std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(tr("внутренняя ошибка", "internal error").into())) }

pub fn install(root: &Path, variant: usize, a: &Assets, pr: &Progress, dry: Option<&Path>) -> Report {
    let mut files = vec![]; walk(&root.join(game::COOKED), &mut files, &is_pkg); files.sort_by_key(|f| std::cmp::Reverse(f.metadata().map_or(0, |m| m.len())));
    pr.total.fetch_add(files.len(), Ordering::Relaxed); let rep = Mutex::new(Report::default()); let bdir = backup_dir(root);
    parallel(&files, pr, |f| {
        let rel = f.strip_prefix(root).unwrap(); let bf = bdir.join(format!("{}.dsb", rel.display()));
        let r = guard(|| {
            if !interesting(f)? { return Ok(None); }
            let mut d = std::fs::read(f).map_err(|e| io(f, e))?;
            if bf.exists() { let b = Backup::load(&bf)?; if id(&d) == b.patched { d = rebuild(&d, &b.segs)?; if id(&d) != b.orig { return Err(tr("файл отката не подходит", "restore file does not match").into()); } } }
            let Some(p) = patch_package(&d, variant, a)? else { return Ok(None) };
            let b = Backup { orig: id(&d), patched: id(&p.data), segs: p.segs };
            if rebuild(&p.data, &b.segs)? != d { return Err(tr("проверка отката не прошла", "restore self-check failed").into()); }
            if let Some(out) = dry { let o = out.join(rel); std::fs::create_dir_all(o.parent().unwrap()).map_err(|e| io(&o, e))?; std::fs::write(&o, &p.data).map_err(|e| io(&o, e))?; } else { b.save(&bf)?; replace(f, &p.data)?; }
            Ok(Some((p.movies, p.glyphs, p.textures)))
        });
        let mut q = rep.lock().unwrap();
        match r { Ok(Some((m, g, t))) => { q.files += 1; q.movies += m; q.glyphs += g; q.textures += t; } Ok(None) => {} Err(e) => q.errors.push(format!("{}: {e}", rel.display())) }
    });
    rep.into_inner().unwrap()
}
pub fn uninstall(root: &Path, pr: &Progress) -> Report {
    let bdir = backup_dir(root); let mut files = vec![]; walk(&bdir, &mut files, &|p| p.extension().is_some_and(|e| e == "dsb"));
    pr.total.fetch_add(files.len(), Ordering::Relaxed); let rep = Mutex::new(Report::default());
    parallel(&files, pr, |bf| {
        let rel = bf.strip_prefix(&bdir).unwrap().with_extension(""); let f = root.join(&rel);
        let r = guard(|| {
            let b = Backup::load(bf)?; let restored = if f.exists() { let d = std::fs::read(&f).map_err(|e| io(&f, e))?; let i = id(&d);
                if i == b.patched { let o = rebuild(&d, &b.segs)?; if id(&o) != b.orig { return Err(tr("файл отката не подходит", "restore file does not match").into()); } replace(&f, &o)?; true } else { i == b.orig } } else { false };
            std::fs::remove_file(bf).map_err(|e| io(bf, e))?; Ok(restored)
        });
        let mut q = rep.lock().unwrap(); match r { Ok(true) => q.files += 1, Ok(false) => q.skipped.push(rel.display().to_string()), Err(e) => q.errors.push(format!("{}: {e}", rel.display())) }
    });
    let r = rep.into_inner().unwrap(); if r.errors.is_empty() { prune(&bdir); } r
}
fn prune(d: &Path) { if let Ok(r) = std::fs::read_dir(d) { for e in r.flatten() { if e.path().is_dir() { prune(&e.path()); } } } let _ = std::fs::remove_dir(d); }
pub fn installed(root: &Path) -> bool { let mut v = vec![]; walk(&backup_dir(root), &mut v, &|p| p.extension().is_some_and(|e| e == "dsb")); !v.is_empty() }
