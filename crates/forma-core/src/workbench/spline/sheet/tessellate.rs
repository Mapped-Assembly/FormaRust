//! Conforming adaptive triangles. Each pass shares a marked edge set
//! across adjacent triangles and both copies of a periodic seam.
use super::*;
type Edge = [Uv; 2];
fn edge(a: Uv, b: Uv, periodic: [bool; 2]) -> Edge {
    let (a, b) = (key(a, periodic), key(b, periodic));
    [a.min(b), a.max(b)]
}
fn middle(a: Uv, b: Uv) -> Uv {
    [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]
}
fn sides(t: Triangle) -> [Edge; 3] {
    [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]
}
fn params(p: Uv) -> [f64; 2] {
    p.map(|x| x as f64 / ONE as f64)
}
fn point(p: &Patch, q: Uv, periodic: [bool; 2]) -> R<P> {
    let [u, v] = params(key(q, periodic));
    let [a, b, c] = p.jet(u, v);
    if norm(cross(b, c)) <= 1e-12 * norm(b) * norm(c) || a.iter().any(|x| !x.is_finite()) {
        return Err("Singular surface sample".into());
    }
    Ok(a)
}
fn split(t: Triangle, flags: [bool; 3], next: &mut Vec<Triangle>) {
    let n = flags.into_iter().filter(|&x| x).count();
    if n == 0 {
        next.push(t);
        return;
    }
    let i = (0..3)
        .find(|&i| flags[i] && (n != 2 || flags[(i + 1) % 3]))
        .unwrap();
    let (a, b, c) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
    let (d, e, f) = (middle(a, b), middle(b, c), middle(c, a));
    match n {
        1 => next.extend([[a, d, c], [d, b, c]]),
        2 => next.extend([[a, d, c], [d, b, e], [d, e, c]]),
        _ => next.extend([[a, d, f], [b, e, d], [c, f, e], [d, e, f]]),
    }
}

fn audit(tris: &[Triangle], periodic: [bool; 2], trims: &[Trim]) -> R<(usize, usize)> {
    let mut incidence = BTreeMap::<Edge, (i32, i32, bool, f64)>::new();
    for &t in tris {
        for [a, b] in sides(t) {
            let k = edge(a, b, periodic);
            let item = incidence.entry(k).or_default();
            item.0 += 1;
            item.1 += if k[0] == key(a, periodic) { 1 } else { -1 };
            item.2 |= (0..2).any(|i| periodic[i] && a[i] == b[i] && (a[i] == 0 || a[i] == ONE));
            item.3 = ((a[0] - b[0]) as f64).hypot((a[1] - b[1]) as f64) / ONE as f64;
        }
    }
    let mut seam = 0;
    let mut boundary = 0;
    let mut length = 0.;
    for (count, orientation, on_seam, size) in incidence.into_values() {
        match (count, orientation, on_seam) {
            (2, 0, true) => seam += 1,
            (2, 0, false) => (),
            (1, _, false) => {
                boundary += 1;
                length += size;
            }
            _ => return Err("Open seam or inconsistent surface edge uses".into()),
        }
    }
    let mut expected = 2. * periodic.into_iter().filter(|p| !*p).count() as f64;
    for trim in trims {
        let points = &trim.points;
        for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
            expected += (a[0] - b[0]).hypot(a[1] - b[1]);
        }
    }
    if (length - expected).abs() > 1e-8 {
        return Err("Unmatched trim edges in surface mesh".into());
    }
    Ok((boundary, seam))
}

type Refined = (Mesh, Vec<[[f64; 2]; 3]>, f64, usize, usize);
pub(super) fn refine(
    p: &Patch,
    periodic: [bool; 2],
    mut tris: Vec<Triangle>,
    tol: f64,
    trims: &[Trim],
) -> R<Refined> {
    let mut values = BTreeMap::new();
    let mut at = |q| -> R<P> {
        let k = key(q, periodic);
        if let Some(&value) = values.get(&k) {
            return Ok(value);
        }
        if values.len() >= 180_000 {
            return Err(BUDGET.into());
        }
        let value = point(p, k, periodic)?;
        values.insert(k, value);
        Ok(value)
    };
    for _ in 0..14 {
        let mut marked = BTreeSet::new();
        let mut visited = BTreeSet::new();
        let mut worst = 0.0_f64;
        let mut mesh = Vec::with_capacity(tris.len());
        for &t @ [a, b, c] in &tris {
            if signed(a, b, c) <= 0 {
                return Err("Collapsed parameter triangle".into());
            }
            let (x, y, z) = (at(a)?, at(b)?, at(c)?);
            for [u, v] in sides(t) {
                let k = edge(u, v, periodic);
                if !visited.insert(k) {
                    continue;
                }
                let (s, e) = (at(u)?, at(v)?);
                let mid = middle(u, v);
                for (q, f) in [(middle(u, mid), 0.25), (mid, 0.5), (middle(mid, v), 0.75)] {
                    let err = norm(sub(at(q)?, add(s, mul(sub(e, s), f))));
                    worst = worst.max(err);
                    if err > tol {
                        marked.insert(k);
                        break;
                    }
                }
            }
            let center = [(a[0] + b[0] + c[0]) / 3, (a[1] + b[1] + c[1]) / 3];
            let err = norm(sub(at(center)?, mul(add(add(x, y), z), 1. / 3.)));
            worst = worst.max(err);
            let [u, v] = params(center);
            let [_, du, dv] = p.jet(u, v);
            if err > tol || dot(cross(sub(y, x), sub(z, x)), cross(du, dv)) <= 0. {
                for [s, e] in sides(t) {
                    marked.insert(edge(s, e, periodic));
                }
            }
            mesh.push(vec![x, y, z]);
        }
        if marked.is_empty() {
            let (boundary, seam) = audit(&tris, periodic, trims)?;
            let uv = tris.into_iter().map(|t| t.map(params)).collect();
            return Ok((mesh, uv, worst, boundary, seam));
        }
        let mut next = vec![];
        for t in tris {
            split(
                t,
                sides(t).map(|[a, b]| marked.contains(&edge(a, b, periodic))),
                &mut next,
            );
            if next.len() > LIMIT {
                return Err(BUDGET.into());
            }
        }
        tris = next;
    }
    Err(BUDGET.into())
}
