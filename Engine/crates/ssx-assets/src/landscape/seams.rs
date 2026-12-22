//! A port mod's repair (the `hidden-maps` mod's test peak): closing the see-through cracks in a track's refined
//! terrain.
//!
//! A finished track's patches meet exactly once refined: each patch carries a hidden ring of its neighbours' faces, so
//! the drawn edges of neighbouring patches refine to the same curve. The developers' unused test tracks were left
//! unfinished there: some patches meet a neighbour whose cage differs along the seam, and some have slits in their own
//! cage, so the drawn surface opens up in lines (up to a few metres wide) that the sky shows through. This pulls the
//! drawn edges on either side of such a gap together, over a few passes, until they meet.
//!
//! What is pulled: a vertex on the edge of a patch's drawn surface whose nearest drawn edge of another patch (or of a
//! part of its own patch further along its edge) is between 1 cm and `MAX_GAP` away, roughly across the surface rather
//! than above or below it (a ledge or a jump keeps its drop; a step of up to 1.5 m between two drawn edges is closed), and only where the gap is open (the point halfway across
//! lies on no drawn surface, so a mound or a patch laid over the ground keeps its own edge).

use std::collections::{HashMap, HashSet};

use super::subdiv::SubdLevel;

/// The widest gap closed, in metres.
pub const MAX_GAP: f64 = 4.0;
const MIN_GAP: f64 = 0.01;
/// How far each pass moves a vertex towards the edge across: halfway at first, so both sides meet in the middle.
const PASSES: [f64; 5] = [0.5, 0.5, 0.5, 0.7, 1.0];
/// A patch's own drawn edge counts as across from a vertex only past this many edges along it.
const OWN_EDGE_HOPS: usize = 4;
/// The share of a gap that may run along the surface's normal (more is a step: a ledge or a jump's lip), once the gap
/// is wider than `MAX_STEP` (a narrower step between two drawn edges is a crack too).
const MAX_NORMAL_SHARE: f64 = 0.5;
const MAX_STEP: f64 = 1.5;
/// How near (along its normal) a drawn face must be to the point halfway across for the gap to count as covered.
const COVER_HEIGHT: f64 = 0.75;
/// Gaps narrower than this are closed without the cover test.
const ALWAYS_CLOSED: f64 = 0.1;
const CELL: f64 = 8.0;

type P = [f64; 3];

struct Patch {
    /// The drawn faces' corner loops.
    loops: Vec<Vec<u32>>,
    /// The drawn surface's edges (each in one drawn face only).
    border: Vec<[u32; 2]>,
    /// The drawn face (an index into `loops`) each edge of `border` belongs to.
    border_faces: Vec<usize>,
    /// Each vertex on the drawn edge, with the vertices within `OWN_EDGE_HOPS` along the edge.
    rims: Vec<(u32, HashSet<u32>)>,
    /// Each drawn-edge vertex's neighbours along the edge.
    along: HashMap<u32, Vec<u32>>,
}

impl Patch {
    fn of(level: &SubdLevel) -> Self {
        let loops: Vec<Vec<u32>> = level
            .faces
            .iter()
            .zip(level.face_loops())
            .filter(|(f, _)| !crate::terrain::is_hidden_face(f.unk_a))
            .map(|(_, l)| l)
            .collect();
        let mut count: HashMap<[u32; 2], (u32, usize)> = HashMap::new();
        for (f, l) in loops.iter().enumerate() {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                let e = count.entry([a.min(b), a.max(b)]).or_default();
                *e = (e.0 + 1, f);
            }
        }
        let mut edges: Vec<([u32; 2], usize)> =
            count.into_iter().filter(|&(_, (n, _))| n == 1).map(|(e, (_, f))| (e, f)).collect();
        edges.sort_unstable();
        let (border, border_faces): (Vec<[u32; 2]>, Vec<usize>) = edges.into_iter().unzip();
        let mut along: HashMap<u32, Vec<u32>> = HashMap::new();
        for &[a, b] in &border {
            along.entry(a).or_default().push(b);
            along.entry(b).or_default().push(a);
        }
        let mut verts: Vec<u32> = along.keys().copied().collect();
        verts.sort_unstable();
        let rims = verts
            .into_iter()
            .map(|v| {
                let mut ring = HashSet::from([v]);
                let mut front = vec![v];
                for _ in 0..OWN_EDGE_HOPS {
                    front = front
                        .iter()
                        .flat_map(|x| along.get(x).into_iter().flatten().copied())
                        .filter(|y| ring.insert(*y))
                        .collect();
                }
                (v, ring)
            })
            .collect();
        Self { loops, border, border_faces, rims, along }
    }
}

struct Seg {
    patch: usize,
    ends: [u32; 2],
    a: P,
    b: P,
}

/// Items by the `CELL`-sized cells their boxes (grown by a margin) touch; a point's cell lists every item within the
/// margin of it.
struct Grid {
    cells: HashMap<[i64; 3], Vec<usize>>,
}

impl Grid {
    fn key(p: P) -> [i64; 3] {
        p.map(|c| (c / CELL).floor() as i64)
    }

    fn new<'a>(items: impl Iterator<Item = &'a [P]>, margin: f64) -> Self {
        let mut cells: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        for (i, points) in items.enumerate() {
            let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
            for p in points {
                for k in 0..3 {
                    (lo[k], hi[k]) = (lo[k].min(p[k] - margin), hi[k].max(p[k] + margin));
                }
            }
            let (lo, hi) = (Self::key(lo), Self::key(hi));
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        cells.entry([x, y, z]).or_default().push(i);
                    }
                }
            }
        }
        Self { cells }
    }

    fn at(&self, p: P) -> &[usize] {
        self.cells.get(&Self::key(p)).map_or(&[], Vec::as_slice)
    }
}

/// A track's refined patches (each mesh's `SubdLevel::refined(levels)`, file by file), sealed, where its cracks are
/// closed: on the test peak's tracks while the `hidden-maps` mod is on (`None` elsewhere, the patches left as they are).
pub fn sealed_files<'a>(
    track: &str,
    files: impl Iterator<Item = &'a ssx_formats::subd::SubdFile>,
    levels: usize,
) -> Option<Vec<Vec<SubdLevel>>> {
    if levels == 0 || !crate::content::data::dev_peak::is_test_track(track) {
        return None;
    }
    let files: Vec<&ssx_formats::subd::SubdFile> = files.collect();
    let refined: Option<Vec<Vec<SubdLevel>>> = std::thread::scope(|s| {
        let handles: Vec<_> = files
            .iter()
            .map(|f| {
                s.spawn(move || f.meshes.iter().map(|m| SubdLevel::from_subd(m).refined(levels)).collect::<Vec<_>>())
            })
            .collect();
        handles.into_iter().map(|h| h.join().ok()).collect()
    });
    let refined = refined?;
    let counts: Vec<usize> = refined.iter().map(Vec::len).collect();
    let mut all: Vec<SubdLevel> = refined.into_iter().flatten().collect();
    seal(&mut all);
    let mut all = all.into_iter();
    Some(counts.into_iter().map(|n| all.by_ref().take(n).collect()).collect())
}

/// Closes the cracks between (and within) a track's refined patches; returns how many vertices moved.
pub fn seal(levels: &mut [SubdLevel]) -> usize {
    let patches: Vec<Patch> = levels.iter().map(Patch::of).collect();
    let mut moved = HashSet::new();
    bridge(levels, &patches, &mut moved);
    for frac in PASSES {
        let pos = |i: usize, v: u32| levels[i].vertices[v as usize].position;
        let segs: Vec<Seg> = patches
            .iter()
            .enumerate()
            .flat_map(|(i, p)| p.border.iter().map(move |&ends| (i, ends)))
            .map(|(patch, ends)| Seg { patch, ends, a: pos(patch, ends[0]), b: pos(patch, ends[1]) })
            .collect();
        let ends: Vec<[P; 2]> = segs.iter().map(|s| [s.a, s.b]).collect();
        let seg_grid = Grid::new(ends.iter().map(|e| &e[..]), MAX_GAP);
        let tris: Vec<[P; 3]> = patches
            .iter()
            .enumerate()
            .flat_map(|(i, p)| p.loops.iter().map(move |l| (i, l)))
            .flat_map(|(i, l)| (1..l.len().saturating_sub(1)).map(move |k| [l[0], l[k], l[k + 1]].map(|v| pos(i, v))))
            .collect();
        let tri_grid = Grid::new(tris.iter().map(|t| &t[..]), COVER_HEIGHT);
        let covered = |m: P| tri_grid.at(m).iter().any(|&j| on_triangle(m, &tris[j]));

        let mut moves = Vec::new();
        for (i, patch) in patches.iter().enumerate() {
            let normals = vertex_normals(&levels[i], &patch.loops);
            for (v, ring) in &patch.rims {
                let p = pos(i, *v);
                let mut best: Option<(f64, P)> = None;
                for &j in seg_grid.at(p) {
                    let s = &segs[j];
                    if s.patch == i && (ring.contains(&s.ends[0]) || ring.contains(&s.ends[1])) {
                        continue;
                    }
                    let q = closest_on_segment(p, s.a, s.b);
                    let d = dist(p, q);
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, q));
                    }
                }
                let Some((d, q)) = best else { continue };
                if !(MIN_GAP..MAX_GAP).contains(&d) {
                    continue;
                }
                let across = sub(q, p);
                if d > MAX_STEP && dot(across, normals[*v as usize]).abs() > MAX_NORMAL_SHARE * d {
                    continue;
                }
                if d >= ALWAYS_CLOSED && covered(scale(add(p, q), 0.5)) {
                    continue;
                }
                moves.push((i, *v, add(p, scale(across, frac))));
            }
        }
        for (i, v, to) in moves {
            levels[i].vertices[v as usize].position = to;
            moved.insert((i, v));
        }
    }
    moved.len()
}

/// The widest misaligned seam bridged (metres, across or up and down), and the shortest stretch of edge that counts as
/// a seam (two drawn edges running alongside each other the whole way, not a corner touching something).
const WIDE_GAP: f64 = 8.0;
const MIN_WIDE: f64 = 1.5;
const MIN_SEAM_LENGTH: f64 = 8.0;
/// How far into a patch (in multiples of the distance its edge moves) a bridged seam is smoothed out, within limits.
const FALLOFF_SCALE: f64 = 3.0;
const FALLOFF_MIN: f64 = 4.0;
const FALLOFF_MAX: f64 = 24.0;

/// Bridges the wider misaligned seams (a patch's edge running alongside its neighbour's, up to `WIDE_GAP` apart, often
/// one above the other): each side's edge moves halfway to the other's, the move faded out into the patch so the
/// surface bends smoothly to meet its neighbour, and the passes in `seal` then close what is left. Only open gaps (the
/// point halfway across lies on no drawn surface), only where the two edges are each other's nearest (back and forth)
/// and only along a seam of `MIN_SEAM_LENGTH` or more.
fn bridge(levels: &mut [SubdLevel], patches: &[Patch], moved: &mut HashSet<(usize, u32)>) {
    for (i, k, to) in bridged(levels, patches) {
        levels[i].vertices[k].position = to;
        moved.insert((i, k as u32));
    }
}

/// `bridge`'s moves (patch, vertex, new position).
fn bridged(levels: &[SubdLevel], patches: &[Patch]) -> Vec<(usize, usize, P)> {
    let pos = |levels: &[SubdLevel], i: usize, v: u32| levels[i].vertices[v as usize].position;
    let segs: Vec<Seg> = patches
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.border.iter().map(move |&ends| (i, ends)))
        .map(|(patch, ends)| Seg { patch, ends, a: pos(levels, patch, ends[0]), b: pos(levels, patch, ends[1]) })
        .collect();
    let ends: Vec<[P; 2]> = segs.iter().map(|s| [s.a, s.b]).collect();
    let seg_grid = Grid::new(ends.iter().map(|e| &e[..]), WIDE_GAP);
    // The centre of the drawn face behind each drawn edge (the side its surface lies on).
    let centre = |i: usize, f: usize| {
        let l = &patches[i].loops[f];
        scale(l.iter().fold([0.0; 3], |c, &v| add(c, pos(levels, i, v))), 1.0 / l.len() as f64)
    };
    let behind: Vec<P> = patches
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.border_faces.iter().map(move |&f| (i, f)))
        .map(|(i, f)| centre(i, f))
        .collect();
    let mut own_behind: Vec<HashMap<u32, (P, u32)>> = vec![HashMap::new(); patches.len()];
    let mut k = 0;
    for (i, p) in patches.iter().enumerate() {
        for &[a, b] in &p.border {
            for v in [a, b] {
                let e = own_behind[i].entry(v).or_insert(([0.0; 3], 0));
                *e = (add(e.0, behind[k]), e.1 + 1);
            }
            k += 1;
        }
    }
    let tris: Vec<[P; 3]> = patches
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.loops.iter().map(move |l| (i, l)))
        .flat_map(|(i, l)| {
            (1..l.len().saturating_sub(1)).map(move |k| [l[0], l[k], l[k + 1]].map(|v| pos(levels, i, v)))
        })
        .collect();
    let tri_grid = Grid::new(tris.iter().map(|t| &t[..]), COVER_HEIGHT);
    let covered = |m: P| tri_grid.at(m).iter().any(|&j| on_triangle(m, &tris[j]));
    // The nearest drawn edge to `p` (of any patch but `skip`'s nearby edge), within `WIDE_GAP`.
    let nearest = |p: P, skip: Option<(usize, &HashSet<u32>)>, only: Option<usize>| {
        let mut best: Option<(f64, P, usize, usize)> = None;
        for &j in seg_grid.at(p) {
            let s = &segs[j];
            if only.is_some_and(|o| o != s.patch) {
                continue;
            }
            if let Some((i, ring)) = skip
                && s.patch == i
                && (ring.contains(&s.ends[0]) || ring.contains(&s.ends[1]))
            {
                continue;
            }
            let q = closest_on_segment(p, s.a, s.b);
            let d = dist(p, q);
            if best.is_none_or(|(bd, ..)| d < bd) {
                best = Some((d, q, s.patch, j));
            }
        }
        best
    };

    // Each edge vertex's candidate move (the full gap to its partner) and its partner patch.
    let mut moves: Vec<HashMap<u32, (P, usize)>> = vec![HashMap::new(); patches.len()];
    for (i, patch) in patches.iter().enumerate() {
        for (v, ring) in &patch.rims {
            let p = pos(levels, i, *v);
            let Some((d, q, j, seg)) = nearest(p, Some((i, ring)), None) else { continue };
            if !(MIN_WIDE..WIDE_GAP).contains(&d) || covered(scale(add(p, q), 0.5)) {
                continue;
            }
            // Facing each other: this patch's surface lies back from its edge, the other's on beyond its own.
            let gap = sub(q, p);
            let Some(&(sum, n)) = own_behind[i].get(v) else { continue };
            let mine = scale(sum, 1.0 / f64::from(n));
            if dot(sub(mine, p), gap) >= 0.0 || dot(sub(behind[seg], q), gap) <= 0.0 {
                continue;
            }
            // Back and forth: from the point across, this patch's nearest edge is (about) this vertex.
            let Some((back, ..)) = nearest(q, None, Some(i)) else { continue };
            if (back - d).abs() > 0.3 * d {
                continue;
            }
            moves[i].insert(*v, (gap, j));
        }
    }
    // Only runs along the edge (same partner) of `MIN_SEAM_LENGTH` or more.
    for (i, patch) in patches.iter().enumerate() {
        let mut seen = HashSet::new();
        let keys: Vec<u32> = moves[i].keys().copied().collect();
        for start in keys {
            if !seen.insert(start) {
                continue;
            }
            let partner = moves[i][&start].1;
            let (mut run, mut stack, mut length) = (vec![start], vec![start], 0.0);
            while let Some(v) = stack.pop() {
                for &w in patch.along.get(&v).into_iter().flatten() {
                    if moves[i].get(&w).is_some_and(|m| m.1 == partner) && seen.insert(w) {
                        length += dist(pos(levels, i, v), pos(levels, i, w));
                        run.push(w);
                        stack.push(w);
                    }
                }
            }
            if length < MIN_SEAM_LENGTH {
                for v in run {
                    moves[i].remove(&v);
                }
            }
        }
    }
    // Each patch bends to meet its neighbours: its edge moves halfway, faded out into it.
    let mut out = Vec::new();
    for (i, patch_moves) in moves.iter().enumerate() {
        if patch_moves.is_empty() {
            continue;
        }
        let edge: Vec<(P, P, f64)> = patch_moves
            .iter()
            .map(|(&v, &(gap, _))| {
                let half = scale(gap, 0.5);
                let reach = (dot(gap, gap).sqrt() * FALLOFF_SCALE).clamp(FALLOFF_MIN, FALLOFF_MAX);
                (pos(levels, i, v), half, reach)
            })
            .collect();
        let points: Vec<[P; 1]> = edge.iter().map(|e| [e.0]).collect();
        let grid = Grid::new(points.iter().map(|p| &p[..]), FALLOFF_MAX);
        let shifted = levels[i].vertices.iter().enumerate().filter_map(|(k, vert)| {
            let p = vert.position;
            let (mut sum, mut weights, mut strongest) = ([0.0; 3], 0.0, 0.0f64);
            for &e in grid.at(p) {
                let (at, half, reach) = edge[e];
                let t = 1.0 - dist(p, at) / reach;
                if t <= 0.0 {
                    continue;
                }
                let w = t * t * (3.0 - 2.0 * t);
                sum = add(sum, scale(half, w));
                weights += w;
                strongest = strongest.max(w);
            }
            (weights > 0.0).then(|| (i, k, add(p, scale(sum, strongest / weights))))
        });
        out.extend(shifted);
    }
    out
}

fn vertex_normals(level: &SubdLevel, loops: &[Vec<u32>]) -> Vec<P> {
    let mut n = vec![[0.0; 3]; level.vertices.len()];
    for l in loops {
        let mut f = [0.0; 3];
        for i in 0..l.len() {
            let (a, b) =
                (level.vertices[l[i] as usize].position, level.vertices[l[(i + 1) % l.len()] as usize].position);
            f = add(f, cross(a, b));
        }
        for &v in l {
            n[v as usize] = add(n[v as usize], f);
        }
    }
    for x in &mut n {
        let len = dot(*x, *x).sqrt();
        if len > 0.0 {
            *x = scale(*x, 1.0 / len);
        }
    }
    n
}

fn on_triangle(m: P, [a, b, c]: &[P; 3]) -> bool {
    let (v0, v1) = (sub(*b, *a), sub(*c, *a));
    let n = cross(v0, v1);
    let len = dot(n, n).sqrt();
    if len < 1e-9 {
        return false;
    }
    let h = dot(sub(m, *a), n) / len;
    if h.abs() > COVER_HEIGHT {
        return false;
    }
    let v2 = sub(sub(m, scale(n, h / len)), *a);
    let (d00, d01, d11, d20, d21) = (dot(v0, v0), dot(v0, v1), dot(v1, v1), dot(v2, v0), dot(v2, v1));
    let den = d00 * d11 - d01 * d01;
    if den <= 0.0 {
        return false;
    }
    let (s, t) = ((d11 * d20 - d01 * d21) / den, (d00 * d21 - d01 * d20) / den);
    s >= -1e-3 && t >= -1e-3 && s + t <= 1.0 + 1e-3
}

fn closest_on_segment(p: P, a: P, b: P) -> P {
    let ab = sub(b, a);
    let l = dot(ab, ab);
    let t = if l > 1e-12 { (dot(sub(p, a), ab) / l).clamp(0.0, 1.0) } else { 0.0 };
    add(a, scale(ab, t))
}

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: P, s: f64) -> P {
    a.map(|c| c * s)
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dist(a: P, b: P) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}
