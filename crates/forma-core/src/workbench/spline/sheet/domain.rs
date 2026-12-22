//! Vertical decomposition in normalized parameter space. A hole can
//! straddle a periodic seam. Work on translated copies of its lifted wire.
use super::*;

type Segment = [Uv; 2];
fn edges(w: &[Uv]) -> impl Iterator<Item = Segment> + '_ {
    w.iter()
        .zip(w.iter().cycle().skip(1))
        .map(|(&a, &b)| [a, b])
}
fn crosses([a, b]: Segment, [c, d]: Segment) -> bool {
    if (0..2).any(|i| a[i].max(b[i]) < c[i].min(d[i]) || c[i].max(d[i]) < a[i].min(b[i])) {
        return false;
    }
    let side = |x, y, z| signed(x, y, z).signum();
    side(a, b, c) * side(a, b, d) <= 0 && side(c, d, a) * side(c, d, b) <= 0
}
fn inside(w: &[Uv], p: Uv) -> bool {
    edges(w).fold(false, |odd, [a, b]| {
        odd ^ ((a[1] > p[1]) != (b[1] > p[1]) && (signed(a, b, p) > 0) == (b[1] > a[1]))
    })
}
fn holes(trims: &[Trim], periodic: [bool; 2]) -> R<Vec<Vec<Uv>>> {
    let mut out: Vec<Vec<Uv>> = vec![];
    let mut ids = BTreeSet::new();
    if trims.len() > 12 || trims.iter().map(|t| t.points.len()).sum::<usize>() > 512 {
        return Err(BUDGET.into());
    }
    for trim in trims {
        if trim.id == 0 || !ids.insert(trim.id) || trim.points.len() < 3 {
            return Err("Use a unique positive trim ID and at least three vertices".into());
        }
        let w: Vec<_> = trim
            .points
            .iter()
            .map(|p| p.map(|t| (t * ONE as f64).round() as i64))
            .collect();
        for i in 0..2 {
            let lo = w.iter().map(|p| p[i]).min().unwrap();
            let hi = w.iter().map(|p| p[i]).max().unwrap();
            if if periodic[i] {
                !(0..ONE).contains(&w[0][i]) || hi.saturating_sub(lo) >= ONE
            } else {
                lo <= 0 || hi >= ONE
            } {
                return Err("Trim crosses a nonperiodic boundary or spans a whole period".into());
            }
        }
        for (i, e) in edges(&w).enumerate() {
            // A new handle may subdivide a straight edge. Reject reversal
            // along that edge, which would place two trims on top of each other.
            let next = w[(i + 2) % w.len()];
            let reversal = signed(e[0], e[1], next) == 0
                && (0..2).any(|k| (e[1][k] - e[0][k]).signum() != (next[k] - e[1][k]).signum());
            if e[0] == e[1]
                || reversal
                || edges(&w)
                    .enumerate()
                    .any(|(j, f)| (i + 1 < j && !(i == 0 && j + 1 == w.len())) && crosses(e, f))
            {
                return Err("Self-intersecting or degenerate trim loop".into());
            }
        }
        for dx in -1..=1 {
            for dy in -1..=1 {
                let t: Vec<_> = w
                    .iter()
                    .map(|[x, y]| [x + dx * ONE, y + dy * ONE])
                    .collect();
                if (0..2).any(|i| t.iter().all(|p| p[i] < 0) || t.iter().all(|p| p[i] > ONE)) {
                    continue;
                }
                if out.iter().any(|r| {
                    inside(r, t[0])
                        || inside(&t, r[0])
                        || edges(r).any(|e| edges(&t).any(|f| crosses(e, f)))
                }) {
                    return Err("Surface holes must be disjoint and non-nested".into());
                }
                out.push(t);
            }
        }
    }
    Ok(out)
}
fn stations(basis: &Spline) -> BTreeSet<i64> {
    basis
        .knots
        .iter()
        .filter(|&&t| (0.0..=1.).contains(&t))
        .map(|&t| (t * ONE as f64).round() as i64)
        .collect()
}
fn at([a, b]: Segment, x: i64) -> i64 {
    // Round the exact linear interpolation, independent of edge direction.
    let (a, b) = if a[0] < b[0] { (a, b) } else { (b, a) };
    let d = i128::from(b[0] - a[0]);
    a[1] + (i128::from(x - a[0]) * i128::from(b[1] - a[1]) + d / 2).div_euclid(d) as i64
}
fn spans([a, b]: Segment, x: i64) -> bool {
    (a[0].min(b[0])..=a[0].max(b[0])).contains(&x)
}
pub(super) fn triangles(p: &Patch, periodic: [bool; 2], trims: &[Trim]) -> R<Vec<Triangle>> {
    let wires = holes(trims, periodic)?;
    let mut xs = stations(&p.u);
    let ys = stations(&p.v);
    let mut segments = vec![];
    // Split oblique trims at every V knot and the top and bottom seams.
    for [a, b] in wires.iter().flat_map(|w| edges(w)) {
        let mut points = vec![a, b];
        for &v in &ys {
            if a[1].min(b[1]) < v && v < a[1].max(b[1]) {
                points.push([at([[a[1], a[0]], [b[1], b[0]]], v), v]);
            }
        }
        points.sort_unstable();
        for q in &points {
            if (0..=ONE).contains(&q[0]) && (0..=ONE).contains(&q[1]) {
                xs.insert(q[0]);
            }
        }
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if (0..=ONE).contains(&a[1]) && (0..=ONE).contains(&b[1]) && a[0] <= ONE && b[0] >= 0 {
                segments.push([a, b]);
            }
        }
    }
    if xs.len() * ys.len() > LIMIT || xs.len() * segments.len() > 500_000 {
        return Err(BUDGET.into());
    }
    let column = |x| {
        let mut col = ys.clone();
        for &s @ [a, b] in &segments {
            if spans(s, x) {
                if a[0] == b[0] {
                    col.extend([a[1], b[1]]);
                } else {
                    col.insert(at(s, x));
                }
            }
        }
        col
    };
    let xs: Vec<_> = xs.into_iter().collect();
    let mut cols: Vec<_> = xs.iter().map(|&x| column(x)).collect();
    if periodic[0] {
        let last = cols.len() - 1;
        let seam: BTreeSet<_> = cols[0].union(&cols[last]).copied().collect();
        cols[0] = seam.clone();
        cols[last] = seam;
    }
    let mut triangles = vec![];
    for (i, slab) in xs.windows(2).enumerate() {
        let (l, r) = (slab[0], slab[1]);
        if r - l < 16 {
            return Err("Unresolved trim at knot line".into());
        }
        let x = (l + r) / 2;
        let mut rows: Vec<_> = ys.iter().map(|&y| [y, y]).collect();
        for &s in &segments {
            if spans(s, x) {
                rows.push([at(s, l), at(s, r)]);
            }
        }
        rows.sort_unstable_by_key(|[a, b]| a + b);
        rows.dedup();
        for band in rows.windows(2) {
            let ([a, b], [c, d]) = (band[0], band[1]);
            if a > c || b > d || c + d - a - b < 16 {
                return Err("Unresolved surface trim band".into());
            }
            let center = [x, (a + b + c + d) / 4];
            if wires.iter().any(|w| inside(w, center)) {
                continue;
            }
            // Include *all* events on the shared column, even when a
            // vertical trim starts or ends only in the neighboring slab.
            let polygon: Vec<_> = cols[i + 1]
                .range(b..=d)
                .map(|&v| [r, v])
                .chain(cols[i].range(a..=c).rev().map(|&v| [l, v]))
                .collect();
            for [u, v] in edges(&polygon) {
                if signed(center, u, v) <= 0 {
                    return Err("Degenerate trimmed cell".into());
                }
                triangles.push([center, u, v]);
                if triangles.len() > LIMIT {
                    return Err(BUDGET.into());
                }
            }
        }
    }
    if triangles.is_empty() {
        return Err("Empty surface".into());
    }
    Ok(triangles)
}
