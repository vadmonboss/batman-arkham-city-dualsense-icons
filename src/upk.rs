//! Unreal Engine 3 package reader for Arkham Asylum (v576) and Arkham City (v805).
use crate::lzo;
pub const TAG: u32 = 0x9E2A_83C1;
pub fn u32at(d: &[u8], p: usize) -> Result<u32, String> { d.get(p..p + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(|| "unexpected end of package".into()) }
#[derive(Clone, Debug)] pub struct Chunk { pub uo: usize, pub us: usize, pub co: usize, pub cs: usize }
pub struct Header { pub ver: u16, pub names: (usize, usize), pub exports: (usize, usize), pub imports: (usize, usize), pub chunk_table: usize, pub chunks: Vec<Chunk> }
pub struct Export { pub class: i32, pub outer: i32, pub name: String, pub size: usize, pub off: usize }
pub struct Tables { pub imports: Vec<(i32, String)>, pub exports: Vec<Export> }

fn fstring(d: &[u8], p: &mut usize) -> Result<String, String> {
    let n = u32at(d, *p)? as i32; *p += 4;
    let len = if n >= 0 { n as usize } else { (-(n as i64)) as usize * 2 };
    let b = d.get(*p..*p + len).ok_or("bad string")?; *p += len;
    Ok(if n >= 0 { b[..len.saturating_sub(1)].iter().map(|&c| c as char).collect() } else { String::from_utf16_lossy(&b[..len.saturating_sub(2)].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()) })
}
pub fn header(d: &[u8]) -> Result<Header, String> {
    if u32at(d, 0)? != TAG { return Err("not an Unreal package".into()); }
    let ver = u32at(d, 4)? as u16; if ver != 576 && ver != 805 { return Err(format!("unsupported package version {ver}")); }
    let mut p = 12; fstring(d, &mut p)?;
    let flags_pos = p; let g = |i: usize| u32at(d, flags_pos + 4 * i).map(|v| v as usize);
    let (nc, no, ec, eo, ic, io) = (g(1)?, g(2)?, g(3)?, g(4)?, g(5)?, g(6)?);
    p = flags_pos + 32; if ver >= 623 { p += 12; } if ver >= 584 { p += 4; }
    p += 16; let gens = u32at(d, p)? as usize; if gens > 64 { return Err("bad generation count".into()); } p += 4 + gens * 12 + 8;
    let cflags = u32at(d, p)?; let n = u32at(d, p + 4)? as usize; p += 8;
    if n > 100_000 { return Err("bad chunk count".into()); }
    let mut chunks = vec![]; for i in 0..n { let q = |k: usize| u32at(d, p + i * 16 + k * 4).map(|v| v as usize); chunks.push(Chunk { uo: q(0)?, us: q(1)?, co: q(2)?, cs: q(3)? }); }
    if n > 0 && cflags != 2 { return Err(format!("unsupported compression {cflags}")); }
    Ok(Header { ver, names: (nc, no), exports: (ec, eo), imports: (ic, io), chunk_table: p, chunks })
}
pub fn unpack_chunk(d: &[u8], want: usize) -> Result<Vec<u8>, String> {
    if u32at(d, 0)? != TAG { return Err("bad chunk tag".into()); }
    let (bs, us) = (u32at(d, 4)? as usize, u32at(d, 12)? as usize); if us != want || bs == 0 { return Err("bad chunk size".into()); }
    let n = us.div_ceil(bs); let mut p = 16 + n * 8; let mut out = vec![0u8; us]; let mut o = 0;
    for i in 0..n { let (c, u) = (u32at(d, 16 + i * 8)? as usize, u32at(d, 20 + i * 8)? as usize);
        let s = d.get(p..p + c).ok_or("chunk overrun")?; let t = out.get_mut(o..o + u).ok_or("chunk overrun")?;
        if lzo::decompress(s, t)? != u { return Err("short LZO block".into()); } p += c; o += u; }
    if o != us { return Err("short chunk".into()); } Ok(out)
}
pub fn pack_chunk(u: &[u8], bs: usize) -> Vec<u8> {
    let blocks: Vec<Vec<u8>> = u.chunks(bs).map(lzo::compress).collect(); let total: usize = blocks.iter().map(|b| b.len()).sum();
    let mut o = vec![]; for v in [TAG, bs as u32, total as u32, u.len() as u32] { o.extend(v.to_le_bytes()); }
    for (b, s) in blocks.iter().zip(u.chunks(bs)) { o.extend((b.len() as u32).to_le_bytes()); o.extend((s.len() as u32).to_le_bytes()); }
    for b in &blocks { o.extend_from_slice(b); } o
}
/// Uncompressed image of the package; object offsets in the tables index into it.
pub fn unpack(d: &[u8], h: &Header) -> Result<Vec<u8>, String> {
    if h.chunks.is_empty() { return Ok(d.to_vec()); }
    let end = h.chunks.iter().map(|c| c.uo + c.us).max().unwrap(); if end > 1 << 31 { return Err("package too large".into()); }
    let mut u = vec![0u8; end];
    for c in &h.chunks { let x = unpack_chunk(d.get(c.co..c.co + c.cs).ok_or("chunk outside file")?, c.us)?; u[c.uo..c.uo + c.us].copy_from_slice(&x); }
    Ok(u)
}
pub fn read_names(u: &[u8], h: &Header) -> Result<Vec<String>, String> { let mut p = h.names.1; let mut v = Vec::with_capacity(h.names.0); for _ in 0..h.names.0 { v.push(fstring(u, &mut p)?); p += 8; } Ok(v) }
pub fn tables(u: &[u8], h: &Header) -> Result<Tables, String> {
    let names = read_names(u, h)?;
    let nm = |p: usize| -> Result<String, String> { let (a, n) = (u32at(u, p)? as usize, u32at(u, p + 4)?); let s = names.get(a).ok_or("bad name index")?; Ok(if n == 0 { s.clone() } else { format!("{s}_{}", n - 1) }) };
    let mut imports = vec![]; for i in 0..h.imports.0 { let p = h.imports.1 + i * 28; imports.push((u32at(u, p + 16)? as i32, nm(p + 20)?)); }
    let mut exports = Vec::with_capacity(h.exports.0); let mut p = h.exports.1;
    for _ in 0..h.exports.0 {
        let x: usize = if h.ver >= 800 { 4 } else { 0 }; // Arkham City stores one extra field after the archetype
        let (class, outer, name) = (u32at(u, p)? as i32, u32at(u, p + 8)? as i32, nm(p + 12)?); let q = p + 24 + x + 8;
        let (size, off) = (u32at(u, q)? as usize, u32at(u, q + 4)? as usize); let nets = u32at(u, q + 12)? as usize; if nets > 100_000 { return Err("bad export".into()); }
        p = q + 16 + nets * 4 + 20; exports.push(Export { class, outer, name, size, off });
    }
    Ok(Tables { imports, exports })
}
impl Tables {
    pub fn class(&self, e: &Export) -> &str { match e.class { 0 => "Class", c if c > 0 => self.exports.get(c as usize - 1).map_or("", |e| &e.name), c => self.imports.get((-c) as usize - 1).map_or("", |i| &i.1) } }
    pub fn path(&self, e: &Export) -> String { let mut v = vec![e.name.clone()]; let mut o = e.outer; for _ in 0..16 { if o > 0 { let x = &self.exports[o as usize - 1]; v.push(x.name.clone()); o = x.outer; } else if o < 0 { let x = &self.imports[(-o) as usize - 1]; v.push(x.1.clone()); o = x.0; } else { break; } } v.reverse(); v.join(".") }
}
