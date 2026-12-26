//! Generated glyph shapes (SWF DefineShape3 bodies) and DXT textures.
static DATA: &[u8] = include_bytes!("glyphs.bin");
pub type Glyphs = Vec<(String, Vec<u8>)>;
pub struct Texture { pub variant: u8, pub name: String, pub w: u32, pub h: u32, pub data: &'static [u8] }
/// `glyphs[0]` white symbols, `glyphs[1]` classic colours; texture variant 2 = used by both.
pub struct Assets { pub glyphs: Vec<Glyphs>, pub textures: Vec<Texture> }
pub const GLYPHS: usize = 21;
pub fn load() -> Assets {
    let mut p = 6; assert_eq!(&DATA[..6], b"DSIC1\0");
    fn take(p: &mut usize, n: usize) -> &'static [u8] { *p += n; &DATA[*p - n..*p] }
    fn num(p: &mut usize, n: usize) -> usize { take(p, n).iter().rev().fold(0, |a, &b| a << 8 | b as usize) }
    fn name(p: &mut usize) -> String { let n = num(p, 1); String::from_utf8_lossy(take(p, n)).into_owned() }
    let glyphs = (0..2).map(|_| (0..GLYPHS).map(|_| { let n = name(&mut p); let l = num(&mut p, 2); (n, take(&mut p, l).to_vec()) }).collect()).collect();
    let n = num(&mut p, 2);
    let textures = (0..n).map(|_| { let variant = num(&mut p, 1) as u8; let nm = name(&mut p); name(&mut p); let (w, h, l) = (num(&mut p, 2) as u32, num(&mut p, 2) as u32, num(&mut p, 4)); Texture { variant, name: nm, w, h, data: take(&mut p, l) } }).collect();
    Assets { glyphs, textures }
}
