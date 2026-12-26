//! Scaleform GFx (SWF) editing: swaps the vector glyphs behind the `mXbox_*` symbols.
use crate::assets::Glyphs;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};

const DEFINE_SHAPE3: u16 = 32; const DEFINE_SPRITE: u16 = 39; const EXPORT: u16 = 56; const PLACE: [u16; 2] = [26, 70];
#[derive(Clone)] struct Tag { code: u16, raw: (usize, usize), body: (usize, usize), new: Option<(u16, Vec<u8>)>, drop: bool }

pub fn fnv(d: &[u8]) -> u64 { d.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)) }
fn u16at(d: &[u8], p: usize) -> Result<u16, String> { d.get(p..p + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or_else(|| "SWF: truncated".into()) }
fn tags(b: &[u8], mut p: usize, end: usize) -> Result<(Vec<Tag>, usize), String> {
    let mut v = vec![];
    while p < end {
        let s = p; let h = u16at(b, p)?; p += 2; let mut l = (h & 63) as usize;
        if l == 63 { l = b.get(p..p + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize).ok_or("SWF: truncated")?; p += 4; }
        if p + l > end { return Err("SWF: tag overrun".into()); }
        v.push(Tag { code: h >> 6, raw: (s, p + l), body: (p, p + l), new: None, drop: false }); p += l; if h >> 6 == 0 { break; }
    }
    Ok((v, p))
}
fn emit(out: &mut Vec<u8>, code: u16, body: &[u8]) {
    if body.len() < 63 { out.extend((code << 6 | body.len() as u16).to_le_bytes()); } else { out.extend((code << 6 | 63).to_le_bytes()); out.extend((body.len() as u32).to_le_bytes()); }
    out.extend_from_slice(body);
}
struct Bits<'a> { d: &'a [u8], b: usize }
impl Bits<'_> { fn u(&mut self, n: usize) -> u32 { let mut v = 0; for _ in 0..n { v = v << 1 | (self.d.get(self.b >> 3).copied().unwrap_or(0) >> (7 - (self.b & 7)) & 1) as u32; self.b += 1; } v } fn byte(&self) -> usize { self.b.div_ceil(8) } }
fn skip_matrix(d: &[u8], p: usize) -> usize { let mut b = Bits { d, b: p * 8 }; for _ in 0..2 { if b.u(1) == 1 { let n = b.u(5) as usize; b.b += 2 * n; } } let n = b.u(5) as usize; b.b += 2 * n; b.byte() }
fn skip_cxform(d: &[u8], p: usize) -> usize { let mut b = Bits { d, b: p * 8 }; let a = b.u(1) as usize; let m = b.u(1) as usize; let n = b.u(4) as usize; b.b += 4 * n * (a + m); b.byte() }
fn matrix(sx: f64, sy: f64, tx: f64, ty: f64) -> Vec<u8> {
    let mut bits: Vec<u8> = vec![]; let mut w = |v: i64, n: usize| for i in (0..n).rev() { bits.push((v >> i & 1) as u8); };
    let need = |v: i64| (if v >= 0 { 64 - v.leading_zeros() } else { 64 - (!v).leading_zeros() }) as usize + 1;
    let (a, d) = ((sx * 65536.0) as i64, (sy * 65536.0) as i64); let n = need(a).max(need(d)); w(1, 1); w(n as i64, 5); w(a, n); w(d, n); w(0, 1);
    let (x, y) = ((tx * 20.0) as i64, (ty * 20.0) as i64); let n = need(x).max(need(y)); w(n as i64, 5); w(x, n); w(y, n);
    while bits.len() % 8 != 0 { bits.push(0); } bits.chunks(8).map(|c| c.iter().fold(0, |a, b| a << 1 | b)).collect()
}
/// Position of the character id inside a PlaceObject2/3 body, if it places a character.
fn char_pos(code: u16, d: &[u8]) -> Option<usize> {
    let f = *d.first()?; if f & 2 == 0 { return None; }
    if code == 26 { return Some(3); }
    let f2 = *d.get(1)?; let mut p = 4; if f2 & 8 != 0 || (f2 & 16 != 0) { while *d.get(p)? != 0 { p += 1; } p += 1; } Some(p)
}
/// Soft drop shadow (Arkham City): scale / offset of the round shadow for each glyph.
fn shadow(name: &str) -> (f64, f64, f64, f64) {
    match name { "A" | "B" | "X" | "Y" => (1.0, 1.0, 0.0, 0.0), n if n.starts_with("DPad") => (1.05, 1.05, 0.0, 0.0), n if n.starts_with("Shoulder") => (1.12, 0.8, 0.0, 0.0), n if n.starts_with("Trigger") => (1.03, 1.03, 0.0, 0.0),
        n if n.ends_with("_click") => (1.0, 1.12, 0.0, -1.0), n if n.starts_with("Analogue") => (1.1, 1.1, 0.0, 0.0), _ => (0.74, 1.08, 0.0, -1.0) }
}

/// Returns a replacement of exactly the same length, or None when the movie has no controller glyphs.
pub fn patch(raw: &[u8], glyphs: &Glyphs) -> Result<Option<(Vec<u8>, usize)>, String> {
    if raw.len() < 16 || !matches!(&raw[..3], b"GFX" | b"CFX" | b"FWS" | b"CWS") { return Err("not a GFx movie".into()); }
    let packed = raw[0] == b'C';
    let body: Vec<u8> = if packed { let mut v = vec![]; flate2::read::ZlibDecoder::new(&raw[8..]).read_to_end(&mut v).map_err(|e| e.to_string())?; v } else { raw[8..].to_vec() };
    if !contains(&body, b"mXbox_") { return Ok(None); }
    let first = { let mut b = Bits { d: &body, b: 0 }; let n = b.u(5) as usize; b.b += 4 * n; b.byte() + 4 };
    let (mut t, end) = tags(&body, first, body.len())?;
    // --- index
    let mut exp: HashMap<String, u16> = HashMap::new(); let mut def: HashMap<u16, usize> = HashMap::new(); let mut refs: HashMap<u16, usize> = HashMap::new(); let mut max_id = 0;
    let mut sprites: HashMap<usize, Vec<Tag>> = HashMap::new();
    for (i, g) in t.iter().enumerate() {
        let d = &body[g.body.0..g.body.1];
        match g.code {
            EXPORT => { let mut p = 2; for _ in 0..u16at(d, 0)? { let id = u16at(d, p)?; p += 2; let e = d[p..].iter().position(|&c| c == 0).ok_or("SWF: bad export")?; exp.insert(String::from_utf8_lossy(&d[p..p + e]).into_owned(), id); p += e + 1; } }
            2 | 6 | 7 | 10 | 11 | 14 | 20 | 21 | 22 | 32 | 33 | 34 | 35 | 36 | 37 | 39 | 46 | 48 | 60 | 75 | 83 | 84 | 87 | 90 | 1001..=1009 if d.len() >= 2 => { let id = u16at(d, 0)?; max_id = max_id.max(id); def.insert(id, i);
                if g.code == DEFINE_SPRITE { let (s, _) = tags(&body, g.body.0 + 4, g.body.1)?; for x in &s { if PLACE.contains(&x.code) { let b = &body[x.body.0..x.body.1]; if let Some(p) = char_pos(x.code, b) { *refs.entry(u16at(b, p)?).or_default() += 1; } } } sprites.insert(i, s); } }
            26 | 70 => if let Some(p) = char_pos(g.code, d) { *refs.entry(u16at(d, p)?).or_default() += 1; },
            _ => {}
        }
    }
    let exported: HashSet<u16> = exp.values().copied().collect();
    // a character may be edited in place only when this glyph is its single user
    let places = |s: &[Tag]| -> Vec<(usize, u16)> { s.iter().enumerate().filter(|(_, x)| PLACE.contains(&x.code)).filter_map(|(k, x)| { let b = &body[x.body.0..x.body.1]; char_pos(x.code, b).and_then(|p| u16at(b, p).ok()).map(|c| (k, c)) }).collect() };
    let round = exp.get("mXbox_A").and_then(|id| def.get(id)).and_then(|i| sprites.get(i)).map(|s| places(s)).filter(|p| p.len() > 1).map(|p| p[0].1);
    let mut inserts: Vec<(usize, u16, Vec<u8>)> = vec![]; let mut done = 0; let mut last: Option<usize> = None;
    for (name, shape) in glyphs {
        let Some(&si) = exp.get(&format!("mXbox_{name}")).and_then(|id| def.get(id)) else { continue };
        let Some(s) = sprites.get(&si) else { continue }; let pl = places(s); let Some(&(ik, icon)) = pl.last() else { continue };
        let own = refs.get(&icon) == Some(&1) && !exported.contains(&icon) && def.get(&icon).is_some_and(|&d| d < si);
        let new_id = if own {
            let di = def[&icon];
            if let Some(inner) = sprites.get(&di) { for (_, c) in places(inner) { if refs.get(&c) == Some(&1) && !exported.contains(&c) { if let Some(&k) = def.get(&c) { if matches!(t[k].code, 2 | 22 | 32 | 83) { t[k].drop = true; } } } } }
            t[di].new = Some((DEFINE_SHAPE3, [&icon.to_le_bytes()[..], shape].concat())); last = Some(di); icon
        } else { max_id += 1; inserts.push((si, max_id, shape.clone())); max_id };
        // rewrite the sprite when ids or shadows change
        if new_id != icon || (pl.len() > 1 && round.is_some()) {
            let sb = &body[t[si].body.0..t[si].body.1]; let mut o = sb[..4].to_vec(); let first_shadow = pl[0].0;
            for (k, x) in s.iter().enumerate() {
                let b = &body[x.body.0..x.body.1];
                if let (Some(r), true) = (round, pl.len() > 1 && x.code == 26 && k != ik && pl.iter().any(|q| q.0 == k)) {
                    if k != first_shadow { continue; }
                    let q = pl.iter().map(|q| q.0).filter(|&q| q != ik).find(|&q| body[s[q].body.0] & 8 != 0); // keep the original translucency
                    let cx = q.map(|q| { let c = &body[s[q].body.0..s[q].body.1]; let p = if c[0] & 4 != 0 { skip_matrix(c, 5) } else { 5 }; c[p..skip_cxform(c, p)].to_vec() });
                    let (a, d, e, f) = shadow(name); let mut n = vec![2 | 4 | if cx.is_some() { 8 } else { 0 }, b[1], b[2]]; n.extend(r.to_le_bytes()); n.extend(matrix(a, d, e, f)); n.extend(cx.unwrap_or_default()); emit(&mut o, 26, &n); continue;
                }
                if k == ik && new_id != icon { let mut n = b.to_vec(); let p = char_pos(x.code, b).unwrap(); n[p..p + 2].copy_from_slice(&new_id.to_le_bytes()); emit(&mut o, x.code, &n); continue; }
                o.extend_from_slice(&body[x.raw.0..x.raw.1]);
            }
            t[si].new = Some((DEFINE_SPRITE, o));
        }
        done += 1;
    }
    if done == 0 { return Ok(None); }
    let dpad = glyphs.iter().find(|g| g.0 == "DPad").map(|g| &g.1).ok_or("no d-pad glyph")?;
    for g in t.iter_mut() { if matches!(g.code, 2 | 22 | 32 | 83) && g.new.is_none() && g.body.1 - g.body.0 > 2 && fnv(&body[g.body.0 + 2..g.body.1]) == crate::game::ROUND_DPAD { g.new = Some((DEFINE_SHAPE3, [&body[g.body.0..g.body.0 + 2], &dpad[..]].concat())); done += 1; } }
    // --- reassemble; spare room goes behind the end of one glyph record, which players skip by tag length
    let build = |pad: usize| -> Vec<u8> { let mut o = body[..first].to_vec();
        for (i, g) in t.iter().enumerate() {
            for (_, id, sh) in inserts.iter().filter(|x| x.0 == i) { emit(&mut o, DEFINE_SHAPE3, &[&id.to_le_bytes()[..], sh].concat()); }
            if g.drop { continue; }
            match &g.new { Some((c, b)) if last == Some(i) => emit(&mut o, *c, &[&b[..], &vec![0; pad]].concat()), Some((c, b)) => emit(&mut o, *c, b), None => o.extend_from_slice(&body[g.raw.0..g.raw.1]) }
        }
        o.extend_from_slice(&body[end..]); o };
    let size = build(0).len(); if size > body.len() || (size < body.len() && last.is_none()) { return Err(format!("glyphs do not fit ({size} > {})", body.len())); }
    let new = build(body.len() - size); debug_assert_eq!(new.len(), body.len());
    let mut out = raw[..8].to_vec();
    if packed {
        let mut e = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::new(9)); e.write_all(&new).map_err(|e| e.to_string())?; let mut z = e.finish().map_err(|e| e.to_string())?;
        if z.len() + 8 > raw.len() { let mut b = vec![]; zopfli::compress(zopfli::Options::default(), zopfli::Format::Zlib, &new[..], &mut b).map_err(|e| e.to_string())?; z = b; }
        if z.len() + 8 > raw.len() { return Err(format!("compressed movie does not fit ({} > {})", z.len() + 8, raw.len())); }
        out.extend(z); out.resize(raw.len(), 0);
    } else { out.extend(new); }
    Ok(Some((out, done)))
}
pub fn contains(h: &[u8], n: &[u8]) -> bool { h.windows(n.len()).any(|w| w == n) }
