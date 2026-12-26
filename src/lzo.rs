//! LZO1X codec (the compression Unreal Engine 3 uses for cooked packages).
pub fn decompress(src: &[u8], dst: &mut [u8]) -> Result<usize, String> {
    let (mut ip, mut op) = (0usize, 0usize);
    let err = |s: &str| Err(format!("LZO: {s}"));
    macro_rules! rb { () => {{ if ip >= src.len() { return err("input overrun"); } let b = src[ip]; ip += 1; b as usize }}; }
    macro_rules! lit { ($n:expr) => {{ let n = $n; if ip + n > src.len() || op + n > dst.len() { return err("literal overrun"); }
        dst[op..op + n].copy_from_slice(&src[ip..ip + n]); ip += n; op += n; }}; }
    macro_rules! cpy { ($d:expr,$n:expr) => {{ let d = $d; let n = $n; if d > op || op + n > dst.len() { return err("bad match"); }
        for i in 0..n { dst[op + i] = dst[op - d + i]; } op += n; }}; }
    macro_rules! ext { ($base:expr) => {{ let mut l = 0usize; loop { let b = rb!(); if b == 0 { l += 255 } else { l += b; break; } } l + $base }}; }
    if src.is_empty() { return err("empty"); }
    let mut state = 0usize; // literals copied by the last instruction; 4 = long run
    if src[0] > 17 { ip = 1; let t = src[0] as usize - 17; lit!(t); state = t.min(4); }
    loop {
        let t = rb!();
        if t < 16 {
            if state == 0 { let n = if t == 0 { ext!(15) + 3 } else { t + 3 }; lit!(n); state = 4; continue; }
            let h = rb!();
            if state == 4 { cpy!(0x801 + (t >> 2) + (h << 2), 3); } else { cpy!(1 + (t >> 2) + (h << 2), 2); }
            state = t & 3; lit!(state);
        } else if t >= 64 {
            let h = rb!(); cpy!(1 + ((t >> 2) & 7) + (h << 3), (t >> 5) + 1); state = t & 3; lit!(state);
        } else if t >= 32 {
            let n = if t & 31 == 0 { ext!(31) + 2 } else { (t & 31) + 2 };
            let w = rb!(); let w = w | rb!() << 8; cpy!(1 + (w >> 2), n); state = w & 3; lit!(state);
        } else {
            let n = if t & 7 == 0 { ext!(7) + 2 } else { (t & 7) + 2 };
            let w = rb!(); let w = w | rb!() << 8; let d = ((t & 8) << 11) + (w >> 2);
            if d == 0 { return if ip == src.len() { Ok(op) } else { err("trailing data") }; }
            cpy!(d + 0x4000, n); state = w & 3; lit!(state);
        }
    }
}

pub fn compress(src: &[u8]) -> Vec<u8> {
    const BITS: usize = 15;
    let n = src.len();
    let mut out: Vec<u8> = Vec::with_capacity(n / 2 + 64);
    let mut head = vec![u32::MAX; 1 << BITS];
    let mut prev = vec![u32::MAX; n];
    let hash = |p: usize| ((src[p] as u32 | (src[p + 1] as u32) << 8 | (src[p + 2] as u32) << 16).wrapping_mul(0x9E37_79B1) >> (32 - BITS)) as usize;
    let run = |out: &mut Vec<u8>, mut v: usize| { while v > 255 { out.push(0); v -= 255; } out.push(v as u8); };
    let literals = |out: &mut Vec<u8>, a: usize, b: usize| {
        let t = b - a; if t == 0 { return; }
        if out.is_empty() && t <= 238 { out.push(17 + t as u8); }
        else if !out.is_empty() && t <= 3 { let k = out.len() - 2; out[k] |= t as u8; }
        else if t <= 18 { out.push(t as u8 - 3); }
        else { out.push(0); run(out, t - 18); }
        out.extend_from_slice(&src[a..b]);
    };
    let (mut p, mut lit) = (0usize, 0usize);
    while p + 3 <= n {
        let h = hash(p); let mut c = head[h]; let (mut bl, mut bo) = (0usize, 0usize); let mut depth = 48;
        let max = n - p;
        while c != u32::MAX && depth > 0 {
            let q = c as usize; let off = p - q; if off > 0xBFFF { break; }
            if bl == 0 || (bl < max && src[q + bl] == src[p + bl]) {
                let mut l = 0; while l < max && src[q + l] == src[p + l] { l += 1; }
                let need = if off <= 0x800 { 3 } else if off <= 0x4000 { 4 } else { 5 };
                if l >= need && l > bl { bl = l; bo = off; if l >= 512 { break; } }
            }
            c = prev[q]; depth -= 1;
        }
        if bl == 0 { prev[p] = head[h]; head[h] = p as u32; p += 1; continue; }
        literals(&mut out, lit, p);
        if bl <= 8 && bo <= 0x800 { let o = bo - 1; out.push((((bl - 1) << 5) | ((o & 7) << 2)) as u8); out.push((o >> 3) as u8); }
        else if bo <= 0x4000 {
            let o = bo - 1; if bl <= 33 { out.push(32 | (bl - 2) as u8); } else { out.push(32); run(&mut out, bl - 33); }
            out.push((o << 2) as u8); out.push((o >> 6) as u8);
        } else {
            let o = bo - 0x4000; let m = 16 | ((o >> 11) & 8) as u8; if bl <= 9 { out.push(m | (bl - 2) as u8); } else { out.push(m); run(&mut out, bl - 9); }
            out.push((o << 2) as u8); out.push((o >> 6) as u8);
        }
        let e = p + bl; while p < e { if p + 3 <= n { let h = hash(p); prev[p] = head[h]; head[h] = p as u32; } p += 1; }
        lit = p;
    }
    literals(&mut out, lit, n);
    out.extend_from_slice(&[17, 0, 0]); out
}
