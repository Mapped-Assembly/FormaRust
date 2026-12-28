//! Route each occurrence of a trim by following the exposed crossing.
//! A source roof can have multiple disconnected regions in the stock.
use super::*;

struct Bridge {
    sites: [usize; 2],
    owners: [usize; 2],
    mid: P,
    normal: P,
}

// Follow the crossings from the perimeter inward. Require one destination
// per exit. Choosing the nearest matching site can jump a hidden segment.
fn destination(p: &Pair, nodes: &[Site], i: usize, j: usize, start: P) -> Option<usize> {
    let mut sites = nodes.iter().enumerate().filter(|(_, (site, ids))| {
        ids.contains(&i) && ids.contains(&j) && section(p, i, j, start, *site).is_some()
    });
    let site = sites.next()?.0;
    sites.next().is_none().then_some(site)
}

// Only a continuously exposed pair connects two sites. Several pairs
// can be common to both ends, particularly at repeated four-way sites.
fn bridges(p: &Pair, nodes: &[Site]) -> Vec<Bridge> {
    let mut result = vec![];
    for (a, (start, ids)) in nodes.iter().enumerate() {
        for (b, (end, other)) in nodes[..a].iter().enumerate() {
            let common: Vec<_> = ids.iter().copied().filter(|i| other.contains(i)).collect();
            for (index, &i) in common.iter().enumerate() {
                for &j in &common[..index] {
                    if let Some((mid, normal)) = section(p, i, j, *start, *end) {
                        result.push(Bridge {
                            sites: [a, b],
                            owners: [i, j],
                            mid,
                            normal,
                        });
                    }
                }
            }
        }
    }
    result
}

pub(in super::super) fn repeated(p: &Pair, nodes: &[Site], scale: f64) -> Option<Vec<Vec<P>>> {
    if nodes.len() < 2 {
        return None;
    }
    let mut cells = vec![vec![]; nodes.len()];
    let mut degree = vec![vec![0; p.faces.len()]; nodes.len()];
    let exits = curved_exits(p, |i, j, start| {
        let site = destination(p, nodes, i, j, start)?;
        degree[site][i] += 1;
        degree[site][j] += 1;
        Some(site)
    })?;
    let links = bridges(p, nodes);
    for link in &links {
        for site in link.sites {
            for owner in link.owners {
                degree[site][owner] += 1;
            }
        }
    }
    // Every roof sector at a ball has exactly two incident trims.
    for (site, (_, ids)) in nodes.iter().enumerate() {
        if ids.iter().any(|&i| degree[site][i] != 2) {
            return None;
        }
    }

    // Partition each roof's incident sites by connectivity along its
    // own trims. A boundary anchor belongs to one such component.
    // At most twelve sites. Relabel both ends of a merge together,
    // leaving the other owners of the same sites independent.
    let mut labels: Vec<_> = (0..nodes.len()).map(|i| vec![i; p.faces.len()]).collect();
    for link in &links {
        for k in link.owners {
            let [from, to] = link.sites.map(|site| labels[site][k]);
            for row in &mut labels {
                if row[k] == from {
                    row[k] = to;
                }
            }
        }
    }
    let mut anchors = vec![vec![None; p.faces.len()]; nodes.len()];
    boundary(p, nodes, exits, &mut cells, |left, right, owner, q| {
        let region = labels[left][owner];
        if region != labels[right][owner] || anchors[region][owner].replace(q).is_some() {
            return None;
        }
        exposed(p, owner, q)
    })?;
    for (site, (_, ids)) in nodes.iter().enumerate() {
        for &owner in ids {
            let region = labels[site][owner];
            let anchor = &mut anchors[region][owner];
            if anchor.is_none() {
                let mut sum = [0.; 3];
                let mut count = 0;
                for (i, (q, owners)) in nodes.iter().enumerate() {
                    if owners.contains(&owner) && labels[i][owner] == region {
                        sum = add(sum, xy(*q));
                        count += 1;
                    }
                }
                if count < 3 {
                    return None;
                }
                let q = mul(sum, 1. / count as f64);
                exposed(p, owner, q)?;
                *anchor = Some(q);
            }
            cells[site].push((*anchor)?);
        }
    }
    let anchor = |site: usize, owner: usize| anchors[labels[site][owner]][owner];
    for link in links {
        let [a, b] = link.sites;
        let [i, j] = link.owners;
        for (k, dir) in [(i, link.normal), (j, mul(link.normal, -1.))] {
            let end = endpoint(nodes[a].0, nodes[b].0, anchor(a, k)?, link.mid, dir)?;
            let end = if scale == 1. {
                end
            } else {
                mix(link.mid, end, scale)
            };
            exposed(p, k, end)?;
            cells[a].push(end);
            cells[b].push(end);
        }
    }
    for (i, (site, ids)) in nodes.iter().enumerate() {
        order(&mut cells[i], *site, anchor(i, ids[0])?)?;
    }
    Some(cells)
}
