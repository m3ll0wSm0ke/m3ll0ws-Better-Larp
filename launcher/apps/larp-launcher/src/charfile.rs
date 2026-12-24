//! A character as it travels between players (`.vchar`): points, triangles, weights, bone names and colour numbers,
//! ready to be built. It holds nothing of the game's and nothing that runs. The files for the game are built from it on
//! each PC with a part from that PC's own game (`build`), without Blender.
//!
//! It may come from anybody, so `parse` takes nothing on trust: every count, number, name and index is checked first.
use anyhow::{Result, bail, ensure};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

pub const MAX_BYTES: usize = 24 << 20;
const MAGIC: &[u8; 6] = b"VCHR\x01\0";
const MOST_PIECES: usize = 7;
const MOST: usize = 65_535;
const SYS: u64 = 0x5000_0000;
const GPU: u64 = 0x6000_0000;
/// Where the cloth's three detail levels lie in packs.rpf of game 1.0.2.1 (checked by name before use).
const CLOTH: &str = "shortsswim_mr1_004_regular_mw_mid_full";
const LEVELS: [(&str, u64); 3] = [("", 3_716_554_768), ("+hi", 3_716_714_512), ("+lo", 3_716_866_064)];
/// The colour tables the converter chooses from, and a spot in each of the cloth's three areas.
const TABLES: [&str; 5] = ["ped_tint_generic_vibrant", "ped_tint_generic_clean", "ped_tint_garment_clean", "ped_tint_vstation_generic", "ped_tint_hair"];
const AREAS: [[f64; 2]; 3] = [[0.7, 0.225], [0.625, 0.5], [0.475, 0.875]];

type V3 = [f64; 3];
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    p: V3,
    n: V3,
    area: u8,
    /// Weights in 255ths and places in `Character::bones`; a weight of 0 is not used.
    w: [u8; 4],
    b: [u8; 4],
}
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    table: u32,
    rows: u32,
    points: Vec<Point>,
    tris: Vec<[u16; 3]>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    pub name: String,
    bones: Vec<String>,
    pieces: Vec<Piece>,
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(n <= self.0.len(), "The character file is cut short");
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn v3(&mut self) -> Result<V3> {
        let mut v = [0.; 3];
        for x in &mut v {
            *x = f64::from(f32::from_le_bytes(self.take(4)?.try_into()?));
        }
        ensure!(v.iter().all(|x| x.is_finite()), "The character file has a number that is none");
        Ok(v)
    }
    fn text(&mut self) -> Result<&'a str> {
        let n = self.u8()?;
        Ok(std::str::from_utf8(self.take(n.into())?)?)
    }
}

pub fn parse(raw: &[u8]) -> Result<Character> {
    ensure!(raw.len() <= MAX_BYTES, "The character file is too big");
    let mut r = Reader(raw);
    ensure!(r.take(6)? == MAGIC, "This is not a character file, or it is of a newer version");
    let name = r.text()?.trim().to_owned();
    ensure!(!name.is_empty() && name.chars().count() <= 32 && name.chars().all(|c| c.is_alphanumeric() || " _'-".contains(c)), "The character has a name that is not taken");
    let known: serde_json::Map<String, serde_json::Value> = serde_json::from_str(include_str!("../character-import/game_joints.json"))?;
    let mut bones = vec![];
    for _ in 0..r.u8()? {
        let b = r.text()?;
        let face = b.starts_with("FB_") && b.len() <= 40 && b.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
        ensure!((known.contains_key(b) || face) && !bones.iter().any(|x| x == b), "The character has a bone the game does not know");
        bones.push(b.to_owned());
    }
    let count = usize::from(r.u8()?);
    ensure!(!bones.is_empty() && (1..=MOST_PIECES).contains(&count), "The character file is damaged");
    let mut pieces = vec![];
    for _ in 0..count {
        let (table, rows, np, nt) = (r.u32()?, r.u32()?, r.u32()? as usize, r.u32()? as usize);
        ensure!(TABLES.iter().any(|t| joaat(t) == table) && rows >> 24 == 3, "The character has colours the game does not know");
        ensure!((3..=MOST).contains(&np) && (1..=MOST).contains(&nt), "The character is too heavy for the game");
        ensure!(r.0.len() >= np * 33 + nt * 6, "The character file is cut short");
        let mut points = Vec::with_capacity(np);
        for _ in 0..np {
            let (p, n, area) = (r.v3()?, r.v3()?, r.u8()?);
            let (w, b): ([u8; 4], [u8; 4]) = (r.take(4)?.try_into()?, r.take(4)?.try_into()?);
            ensure!(p.iter().all(|x| x.abs() < 3.) && (0.9..1.1).contains(&dot(n, n).sqrt()) && area < 3, "The character has a point that cannot be");
            ensure!(w.iter().map(|x| u32::from(*x)).sum::<u32>() == 255 && w.iter().zip(b).all(|(w, b)| *w == 0 || usize::from(b) < bones.len()), "The character has a point on no bone");
            points.push(Point { p, n, area, w, b });
        }
        let mut tris = Vec::with_capacity(nt);
        for _ in 0..nt {
            let t = [r.u16()?, r.u16()?, r.u16()?];
            ensure!(t.iter().all(|x| usize::from(*x) < np), "The character has a triangle without points");
            tris.push(t);
        }
        let piece = Piece { table, rows, points, tris };
        groups(&piece)?;
        pieces.push(piece);
    }
    ensure!(r.0.is_empty(), "The character file has something after its end");
    Ok(Character { name, bones, pieces })
}

impl Character {
    /// The menu's line for each piece: colour table and rows.
    pub fn dyes(&self) -> Vec<String> {
        self.pieces.iter().map(|p| format!("{:08X} {:08X}", p.table, p.rows)).collect()
    }
    /// The game's files: ("up_ID_PIECE+LEVEL.zdd", bytes). They hold pieces of this PC's own game: never sent anywhere.
    pub fn build(&self, game: &Path, id: &str) -> Result<Vec<(String, Vec<u8>)>> {
        let mut packs = File::open(game.join("packs.rpf"))?;
        let mut out = vec![];
        for (level, at) in LEVELS {
            let part = template(&mut packs, at)?;
            for (i, piece) in self.pieces.iter().enumerate() {
                out.push((format!("up_{id}_{i}{level}.zdd"), one(&part, piece, &self.bones)?));
            }
        }
        Ok(out)
    }
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn joaat(s: &str) -> u32 {
    let mut h = 0u32;
    for c in s.bytes() {
        h = h.wrapping_add(c.to_ascii_lowercase().into());
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}
/// The bone a mesh hangs on: the game's clothes use the BM_ body bones, SKEL_ only from the wrist on.
fn skin_bone(b: &str) -> String {
    match b.strip_prefix("SKEL_") {
        Some(n) if !n.ends_with("Hand") && !n.contains("Finger") => format!("BM_{}", n.replace("Toe0", "Toe")),
        _ => b.to_owned(),
    }
}

/// Groups of at most 120 triangles and 120 points, each with points of its own, numbered in drawing order (the game draws
/// others wrong): (first point, points, triangles with places in the group).
type Group = (usize, usize, Vec<[u32; 3]>);
fn groups(piece: &Piece) -> Result<Vec<Group>> {
    let mut out: Vec<Group> = vec![(0, 0, vec![])];
    for t in &piece.tris {
        let t = t.map(usize::from);
        let (first, n, tris) = out.last().unwrap();
        let mut new: Vec<usize> = t.iter().copied().filter(|x| !(*first..first + n).contains(x)).collect();
        new.sort_unstable();
        new.dedup();
        if tris.len() >= 120 || n + new.len() > 120 {
            let next = first + n;
            out.push((next, 0, vec![]));
        }
        let (first, n, tris) = out.last_mut().unwrap();
        let mut local = [0; 3];
        for (l, x) in local.iter_mut().zip(t) {
            ensure!(x >= *first && x <= *first + *n, "The character's points are not in drawing order");
            if x == *first + *n {
                *n += 1;
            }
            *l = (x - *first) as u32;
        }
        tris.push(local);
    }
    let (first, n, _) = out.last().unwrap();
    ensure!(first + n == piece.points.len(), "The character has points no triangle uses");
    Ok(out)
}

/// A part of the game's own: its description, and its buffers behind each other.
struct Part {
    s: Vec<u8>,
    g: Vec<u8>,
}
fn template(packs: &mut File, at: u64) -> Result<Part> {
    let (mut blocks, mut at) = (Vec::<Vec<u8>>::new(), at);
    while blocks.len() < 4 {
        packs.seek(SeekFrom::Start(at))?;
        let mut head = [0; 2];
        if packs.read_exact(&mut head).is_err() || head != [0x78, 0xda] {
            break;
        }
        packs.seek(SeekFrom::Start(at))?;
        let mut z = flate2::bufread::ZlibDecoder::new(std::io::BufReader::new(&mut *packs));
        let mut b = vec![];
        z.by_ref().take(64 << 20).read_to_end(&mut b)?;
        at = (at + z.total_in() + 15) & !15;
        blocks.push(b);
    }
    let name = format!("{CLOTH}.#dr");
    if blocks.len() < 2 || !blocks[0].windows(name.len()).any(|w| w == name.as_bytes()) {
        bail!("The game's files are not the version this was made for (1.0.2.1)");
    }
    let g = blocks.split_off(1).concat();
    Ok(Part { s: blocks.remove(0), g })
}
fn get<const N: usize>(b: &[u8], o: usize) -> Result<[u8; N]> {
    match b.get(o..o + N) {
        Some(x) => Ok(x.try_into()?),
        None => bail!("The game's part is not as expected"),
    }
}
fn g16(b: &[u8], o: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(get(b, o)?).into())
}
fn g32(b: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(get(b, o)?))
}
fn g64(b: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(get(b, o)?))
}
fn put(b: &mut [u8], o: usize, v: &[u8]) -> Result<()> {
    match b.get_mut(o..o + v.len()) {
        Some(x) => x.copy_from_slice(v),
        None => bail!("The game's part is not as expected"),
    }
    Ok(())
}
/// What a pointer at `o` points to within the description.
fn link(s: &[u8], o: usize) -> Option<usize> {
    let v = g64(s, o).ok()?;
    (SYS..SYS + s.len() as u64).contains(&v).then(|| (v - SYS) as usize)
}
struct Mesh {
    rec: usize,
    vb: usize,
    h: usize,
    ib: usize,
    n: usize,
    pal: Vec<usize>,
}
fn meshes(s: &[u8]) -> Result<Vec<Mesh>> {
    let mut out = vec![];
    for rec in (0..s.len().saturating_sub(0xa0)).step_by(8) {
        let Some(vb) = link(s, rec).filter(|d| d + 32 <= s.len()) else { continue };
        if g32(s, vb + 16)? != 0x1601 || g16(s, vb + 12)? != 4 {
            continue;
        }
        let Some(h) = link(s, rec + 56) else { continue };
        let Some(ib) = link(s, h).filter(|i| g32(s, i + 16).is_ok_and(|k| k == 0x1380)) else { continue };
        let n = g32(s, rec + 0x24)? as usize;
        let list = |o: usize| -> bool {
            let Some(a) = link(s, o) else { return false };
            let Some(b) = s.get(a..a + 4 * n) else { return false };
            let v: Vec<u32> = b.chunks_exact(4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).collect();
            g16(s, o - 0x14).is_ok_and(|x| x == n) && v.windows(2).all(|w| w[0] < w[1]) && link(s, o - 0x10).is_some()
        };
        let pal = (0x18..s.len() - 8).step_by(8).filter(|o| list(*o)).collect();
        out.push(Mesh { rec, vb, h, ib, n, pal });
    }
    // meshes with lists of one length: theirs come in the same order
    let counts: Vec<usize> = out.iter().map(|m| m.n).collect();
    for i in 0..out.len() {
        let same = counts.iter().filter(|n| **n == counts[i]).count();
        let k = counts[..i].iter().filter(|n| **n == counts[i]).count();
        if out[i].pal.len() == same {
            out[i].pal = vec![out[i].pal[k]];
        }
    }
    ensure!(!out.is_empty() && out.iter().all(|m| m.pal.len() == 1), "The game's part is not as expected");
    Ok(out)
}

fn step(x: f64) -> u32 {
    ((x + 1.) * 511.5).round_ties_even().clamp(0., 1023.) as u32
}
fn normal_word(n: V3) -> u32 {
    let sum = n[0].abs() + n[1].abs() + n[2].abs();
    let [mut x, mut y, z] = n.map(|v| v / sum);
    if z < 0. {
        let (sx, sy) = (if x >= 0. { 1. } else { -1. }, if y >= 0. { 1. } else { -1. });
        (x, y) = ((1. - y.abs()) * sx, (1. - x.abs()) * sy);
    }
    step(x) | step(y) << 10
}
/// The direction along the cloth as an angle round the normal, as the game stores it beside the normal.
fn spin_word(n: V3, t: V3) -> u32 {
    let s = if n[2] >= 0. { 1. } else { -1. };
    let a = -1. / (s + n[2]);
    let b = n[0] * n[1] * a;
    let t0 = [1. + s * (n[0] * n[0]) * a, s * b, -s * n[0]];
    let b0 = [b, s + (n[1] * n[1]) * a, -n[1]];
    let full = 2. * std::f64::consts::PI;
    let g = (-dot(t, b0)).atan2(dot(t, t0)).rem_euclid(full);
    ((g / full * 1024.).round_ties_even() as u32 % 1024) << 20 | 0x8000_0000
}
fn along(n: V3) -> V3 {
    let flat = n[0].hypot(n[1]);
    let t = if flat > 0.05 { [-n[1], n[0], 0.] } else { [1., 0., 0.] };
    let l = dot(t, t).sqrt();
    let t = t.map(|x| x / l);
    let d = dot(t, n);
    let t = [t[0] - n[0] * d, t[1] - n[1] * d, t[2] - n[2] * d];
    let l = dot(t, t).sqrt().max(1e-9);
    t.map(|x| x / l)
}

fn one(part: &Part, piece: &Piece, names: &[String]) -> Result<Vec<u8>> {
    let mut s = part.s.clone();
    let ms = meshes(&s)?;
    let m = &ms[0];
    let n = piece.points.len();
    let at = |o: usize| -> Result<usize> { Ok(g64(&part.s, o)?.checked_sub(GPU).ok_or_else(|| anyhow::anyhow!("The game's part is not as expected"))? as usize) };
    // bones, in the order of their numbers
    let used: std::collections::BTreeSet<usize> = piece.points.iter().flat_map(|p| p.w.iter().zip(p.b).filter(|(w, _)| **w > 0).map(|(_, b)| usize::from(b))).collect();
    let mut bones: Vec<(u32, usize)> = used.into_iter().map(|b| (joaat(&skin_bone(&names[b])), b)).collect();
    bones.sort_unstable();
    let place = |b: u8| bones.iter().position(|(_, k)| *k == usize::from(b)).unwrap_or(0) as u8;
    // the buffer of points: a head that says where each channel starts, then the channels
    let old_at = at(m.vb + 24)?;
    let Some(old) = part.g.get(old_at..old_at + g32(&s, m.vb + 8)? as usize * 4) else { bail!("The game's part is not as expected") };
    let mut slots = vec![];
    for i in 0..23 {
        let w = g32(old, 4 * i)?;
        if w != 0 {
            slots.push((i, w & 255, (w >> 8) as usize * 2));
        }
    }
    slots.sort_by_key(|c| c.2);
    ensure!(slots.len() > 1 && slots[0].0 == 0 && slots[0].1 == 0x42, "The game's part is not as expected");
    let had = (slots[1].2 - 128) / 8;
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in &piece.points {
        for k in 0..3 {
            lo[k] = lo[k].min(p.p[k]);
            hi[k] = hi[k].max(p.p[k]);
        }
    }
    let (lo, hi) = (lo.map(|x| x - 0.001), hi.map(|x| x + 0.001));
    let turn = |v: V3| [v[2], v[0], v[1]];
    let (rl, rh) = (turn(lo), turn(hi));
    let sc: V3 = std::array::from_fn(|k| (rh[k] - rl[k]) / [16_777_215., 16_777_215., 65_535.][k]);
    let mut head = old[..128].to_vec();
    let (mut body, mut off, mut moved) = (vec![], 128usize, std::collections::HashMap::new());
    for (j, &(i, t, o)) in slots.iter().enumerate() {
        let width = (slots.get(j + 1).map_or(old.len(), |x| x.2) - o) / had;
        let first = old.get(o..o + width).ok_or_else(|| anyhow::anyhow!("The game's part is not as expected"))?;
        for p in &piece.points {
            let spot = match i {
                3 | 14 => Some(AREAS[usize::from(p.area)]),
                4 => Some([0.45, 0.55]),
                15 => Some([0.5, 0.5]),
                _ => None,
            };
            let mut sorted: Vec<(u8, u8)> = p.w.iter().copied().zip(p.b).filter(|(w, _)| *w > 0).collect();
            sorted.sort_by_key(|(w, _)| std::cmp::Reverse(*w));
            let start = body.len();
            match (i, t, width) {
                (0, _, 8) => {
                    let raw = turn(p.p);
                    let q: [u32; 3] = std::array::from_fn(|k| ((raw[k] - rl[k]) / sc[k]).round_ties_even() as u32);
                    body.extend([q[0] as u8, q[1] as u8]);
                    for v in [q[0] >> 8, q[1] >> 8, q[2]] {
                        body.extend((v as u16).to_le_bytes());
                    }
                }
                (2, _, 4) => body.extend((normal_word(p.n) | spin_word(p.n, along(p.n))).to_le_bytes()),
                (11 | 19, 0x27, _) => {
                    let v = along(p.n).map(step);
                    body.extend((v[0] | v[1] << 10 | v[2] << 20 | 0xC000_0000).to_le_bytes());
                }
                (3 | 4 | 14 | 15, 0x42, 8) => spot.unwrap().iter().for_each(|x| body.extend((*x as f32).to_le_bytes())),
                (3 | 4 | 14 | 15, 0x28, 4) => spot.unwrap().iter().for_each(|x| body.extend(((x * 8191.).round_ties_even() as i16).to_le_bytes())),
                (6, _, 4) => body.extend((0..4).map(|k| sorted.get(k).map_or(0, |x| x.0))),
                (8, 0x8c, 16) => (0..4).for_each(|k| body.extend(u32::from(sorted.get(k).map_or(0, |x| place(x.1))).to_le_bytes())),
                (8, _, 4) => body.extend((0..4).map(|k| sorted.get(k).map_or(0, |x| place(x.1)))),
                (0 | 2 | 6 | 8, ..) => bail!("The game's part is not as expected"),
                (7 | 9, ..) => body.resize(start + width, 0),
                (17, ..) => {
                    body.extend([0, 0]);
                    body.resize(start + width, 0x80);
                }
                (_, 0x42, 8) => AREAS[usize::from(p.area)].iter().for_each(|x| body.extend((*x as f32).to_le_bytes())),
                (_, 0x28, 4) => AREAS[usize::from(p.area)].iter().for_each(|x| body.extend(((*x as f32 * 8191.).round_ties_even() as i16).to_le_bytes())),
                _ => body.extend(first),
            }
            ensure!(body.len() == start + width, "The game's part is not as expected");
        }
        put(&mut head, 4 * i, &(t | ((off / 2) as u32) << 8).to_le_bytes())?;
        moved.insert(o as u32, off as u32);
        off += width * n;
    }
    // the record's own table of where each channel starts, and the number of points
    let t88 = link(&s, m.rec + 0x88).ok_or_else(|| anyhow::anyhow!("The game's part is not as expected"))?;
    let last = g32(&s, t88 + 312)?;
    ensure!((last >> 10) as usize == had, "The game's part is not as expected");
    for k in 0..52 {
        let Some(new) = moved.get(&g32(&s, t88 + 4 * k)?) else { bail!("The game's part is not as expected") };
        put(&mut s, t88 + 4 * k, &new.to_le_bytes())?;
    }
    put(&mut s, t88 + 312, &((n as u32) << 10 | last & 1023).to_le_bytes())?;
    for k in 0..3 {
        put(&mut head, 96 + 4 * k, &(rl[k] as f32).to_le_bytes())?;
        put(&mut head, 112 + 4 * k, &(sc[k] as f32).to_le_bytes())?;
    }
    put(&mut head, 108, &1u32.to_le_bytes())?;
    let pad = |b: &mut Vec<u8>, k: usize| b.resize(b.len().next_multiple_of(k), 0);
    let mut vb = [head, body].concat();
    pad(&mut vb, 16);
    // the buffer of triangles
    let gs = groups(piece)?;
    let mut ib = vec![];
    ib.extend((gs.len() as u16).to_le_bytes());
    ib.extend(0x8000u16.to_le_bytes());
    ib.extend((piece.tris.len() as u32).to_le_bytes());
    ib.extend((n as u32).to_le_bytes());
    let mut first = 0u16;
    for (a, count, tris) in &gs {
        ib.extend(((count - 1) as u16 | ((tris.len() - 1) as u16) << 7).to_le_bytes());
        ib.extend(0x4000u16.to_le_bytes()); // 2.0 as a half float
        ib.extend((*a as u16).to_le_bytes());
        ib.extend(first.to_le_bytes());
        ib.extend((0x800u64 | 0x800 << 12 | 0x800 << 32).to_le_bytes());
        first = first.wrapping_add(tris.len() as u16);
    }
    for (k, (_, _, tris)) in gs.iter().enumerate() {
        for t in tris {
            ib.extend((t[0] | t[1] << 7 | t[2] << 14 | (k as u32) << 21).to_le_bytes());
        }
    }
    for x in 0..n {
        ib.extend((x as u16).to_le_bytes());
    }
    pad(&mut ib, 16);
    // the part's other meshes stay, with every triangle folded to a point
    let mut g = if ms.len() == 1 { vec![] } else { part.g.clone() };
    for x in &ms[1..] {
        let a = at(x.ib + 24)?;
        let (c, t) = (g16(&g, a)?, g32(&g, a + 4)? as usize);
        for k in 0..t {
            let o = a + 12 + 16 * c + 4 * k;
            let v = g32(&g, o)? & 0xFFE0_0000;
            put(&mut g, o, &v.to_le_bytes())?;
        }
    }
    pad(&mut g, 16);
    let vo = g.len();
    g.extend(&vb);
    let io = g.len();
    g.extend(&ib);
    pad(&mut g, 0x10000);
    // the description: sizes, places, bones and bounds
    put(&mut s, m.vb + 8, &((vb.len() / 4) as u32).to_le_bytes())?;
    put(&mut s, m.vb + 24, &(GPU + vo as u64).to_le_bytes())?;
    put(&mut s, m.ib + 8, &((ib.len() / 4) as u32).to_le_bytes())?;
    put(&mut s, m.ib + 24, &(GPU + io as u64).to_le_bytes())?;
    put(&mut s, m.h + 8, &(gs.len() as u64 | (piece.tris.len() as u64) << 16 | (n as u64) << 40).to_le_bytes())?;
    let o = m.pal[0];
    let bounds = link(&s, o - 0x10).ok_or_else(|| anyhow::anyhow!("The game's part is not as expected"))?;
    for (k, v) in [lo[0], lo[1], lo[2], lo[0], hi[0], hi[1], hi[2], hi[0]].iter().enumerate() {
        put(&mut s, bounds + 4 * k, &(*v as f32).to_le_bytes())?;
    }
    pad(&mut s, 16);
    let end = s.len() as u64;
    put(&mut s, o, &(SYS + end).to_le_bytes())?;
    put(&mut s, o - 0x14, &(bones.len() as u16).to_le_bytes())?;
    put(&mut s, m.rec + 0x24, &(bones.len() as u32).to_le_bytes())?;
    put(&mut s, o + 8, &[bones.len() as u8])?;
    let key = g64(&s, m.rec + 0x28)? ^ 0x5A17_B07C_4A6E_1D35;
    put(&mut s, m.rec + 0x28, &key.max(1).to_le_bytes())?;
    for (h, _) in &bones {
        s.extend(h.to_le_bytes());
    }
    pad(&mut s, 16);
    let d = link(&s, 0x30).and_then(|x| link(&s, x)).ok_or_else(|| anyhow::anyhow!("The game's part is not as expected"))?;
    let up = [0., 0., 1.];
    let size: V3 = std::array::from_fn(|k| hi[k] - lo[k]);
    let mid: V3 = std::array::from_fn(|k| (lo[k] + hi[k]) / 2. + up[k]);
    let whole = [mid[0], mid[1], mid[2], dot(size, size).sqrt() / 2.];
    for (k, v) in whole.iter().enumerate() {
        put(&mut s, d + 0x20 + 4 * k, &(*v as f32).to_le_bytes())?;
    }
    for k in 0..3 {
        put(&mut s, d + 0x30 + 4 * k, &((lo[k] + up[k]) as f32).to_le_bytes())?;
        put(&mut s, d + 0x40 + 4 * k, &((hi[k] + up[k]) as f32).to_le_bytes())?;
    }
    ensure!(s.len() < 0x10000, "The game's part is not as expected");
    let mut out = b"RSC8".to_vec();
    out.extend(0x1FB1u32.to_le_bytes());
    out.extend((s.len() as u32 | 0xB).to_le_bytes());
    out.extend((g.len() as u32 | 1).to_le_bytes());
    out.extend(s);
    out.extend(g);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Vec<u8> {
        let mut b = MAGIC.to_vec();
        for t in ["Test one", "\u{1}"] {
            if t.len() > 1 {
                b.push(t.len() as u8);
            }
            b.extend(t.as_bytes());
        }
        b.push(11);
        b.extend(b"SKEL_Pelvis");
        b.push(1);
        for v in [joaat(TABLES[0]), 0x0300_0201, 3, 1] {
            b.extend(v.to_le_bytes());
        }
        for x in 0..3 {
            for v in [x as f32 * 0.1, 0., (x % 2) as f32, 0., -1., 0.] {
                b.extend(v.to_le_bytes());
            }
            b.extend([x as u8, 255, 0, 0, 0, 0, 0, 0, 0]);
        }
        for x in 0..3u16 {
            b.extend(x.to_le_bytes());
        }
        b
    }
    #[test]
    fn a_whole_file_is_read_and_a_wrong_one_never() {
        let good = small();
        let c = parse(&good).unwrap();
        assert_eq!((c.name.as_str(), c.pieces.len(), c.dyes()), ("Test one", 1, vec!["385E3F0D 03000201".to_owned()]));
        for n in 0..good.len() {
            assert!(parse(&good[..n]).is_err(), "cut at {n}");
        }
        assert!(parse(&[good.clone(), vec![0]].concat()).is_err());
        let points = good.len() - 6 - 3 * 33;
        let with = |at: usize, v: &[u8]| {
            let mut b = good.clone();
            b[at..at + v.len()].copy_from_slice(v);
            parse(&b)
        };
        assert!(with(points, &f32::NAN.to_le_bytes()).is_err());
        assert!(with(points, &50f32.to_le_bytes()).is_err());
        assert!(with(points + 24, &[3]).is_err(), "an area there is not");
        assert!(with(points + 25, &[254]).is_err(), "weights");
        assert!(with(points + 29, &[1]).is_err(), "a bone there is not");
        assert!(with(good.len() - 2, &[3, 0]).is_err(), "a point there is not");
        assert!(with(points - 8, &u32::MAX.to_le_bytes()).is_err(), "more points than there is room for");
        assert!(with(points - 16, &[0; 4]).is_err(), "colours");
        assert!(with(7, b"../..\\xx").is_err(), "a name");
        assert!(with(17, b"X").is_err(), "a bone's name");
    }
    /// Any single byte changed: read or refused, never a crash.
    #[test]
    fn damaged_files_never_crash() {
        let good = small();
        for at in 0..good.len() {
            for v in [0, 1, 127, 128, 255] {
                let mut b = good.clone();
                b[at] = v;
                let _ = parse(&b);
            }
        }
    }
    /// `LARP_TEST_GAME=<game folder> LARP_TEST_MADE=<folder convert_character.py wrote>`, `--ignored`.
    #[test]
    #[ignore]
    fn builds_the_same_files_as_the_converter() {
        let env = |k: &str| std::path::PathBuf::from(std::env::var_os(k).expect("both folders"));
        let (game, made) = (env("LARP_TEST_GAME"), env("LARP_TEST_MADE"));
        let mut n = 0;
        for f in std::fs::read_dir(&made).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "vchar")) {
            let raw = std::fs::read(&f).unwrap();
            let id = f.file_stem().unwrap().to_str().unwrap().trim_start_matches("up_").to_owned();
            let t = std::time::Instant::now();
            let files = parse(&raw).unwrap().build(&game, &id).unwrap();
            println!("{id}: {} KB sent, {} files built in {:?}", raw.len() >> 10, files.len(), t.elapsed());
            for (name, bytes) in files {
                let other = std::fs::read(made.join(&name)).unwrap();
                let differ = bytes.iter().zip(&other).filter(|(a, b)| a != b).count();
                let first = bytes.iter().zip(&other).position(|(a, b)| a != b);
                assert!(bytes.len() == other.len() && differ == 0, "{name}: {} and {} bytes, {differ} differ, first at {first:x?}", bytes.len(), other.len());
                n += 1;
            }
        }
        assert!(n > 0);
    }
}
