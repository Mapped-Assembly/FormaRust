//! Conservative snapshot of the initialized native model. Never steps physics.
use super::*;
use forma_core::navigation::{plan, Rect, Request, Snapshot};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    body: String,
    search: Request,
}

struct Bounds {
    min: [f64; 3],
    max: [f64; 3],
}

/// Project MuJoCo's local bounding box through its current world transform.
fn project(local: &[f64], pos: &[f64], rot: &[f64]) -> Result<Bounds, Error> {
    let mut out = Bounds {
        min: [0.; 3],
        max: [0.; 3],
    };
    for i in 0..3 {
        let mut center = pos[i];
        let mut extent = 0.;
        for j in 0..3 {
            center += rot[i * 3 + j] * local[j];
            extent += rot[i * 3 + j].abs() * local[j + 3];
        }
        if !center.is_finite() || !extent.is_finite() || extent < 0. {
            return Err(err("Invalid geometry transform"));
        }
        out.min[i] = center - extent;
        out.max[i] = center + extent;
    }
    Ok(out)
}

fn snapshot(engine: &Engine, name: &str) -> Result<Snapshot, Error> {
    // SAFETY: Engine owns the forwarded model and data throughout this read.
    // Indices come from model counts and compiled body/joint references.
    unsafe {
        let m = &*engine.model;
        let d = &*engine.data;
        let body = (1..m.nbody as usize)
            .find(|&i| {
                let p = mj_id2name(engine.model, 1, i as i32);
                !p.is_null() && CStr::from_ptr(p).to_bytes() == name.as_bytes()
            })
            .ok_or_else(|| err("Unknown mobile body"))?;
        // MuJoCo 4.1 mjJNT_FREE = 0.
        if *m.body_jntnum.add(body) != 1 || *m.jnt_type.add(*m.body_jntadr.add(body) as usize) != 0
        {
            return Err(err("Navigation requires a free body"));
        }
        if m.nflex != 0 {
            return Err(err("Flexible geometry is unsupported"));
        }
        let start = [*d.xpos.add(body * 3), *d.xpos.add(body * 3 + 1)];
        let (mut low, mut high, mut radius) = (f64::INFINITY, f64::NEG_INFINITY, 0_f64);
        let mut others = Vec::new();
        let mut floor = f64::NEG_INFINITY;
        for i in 0..m.ngeom as usize {
            let id = *m.geom_bodyid.add(i) as usize;
            let own = *m.body_rootid.add(id) as usize == body;
            let pos = slice::from_raw_parts(d.geom_xpos.add(i * 3), 3);
            let rot = slice::from_raw_parts(d.geom_xmat.add(i * 9), 9);
            // mjGEOM_PLANE, then sphere through box. Include visual geoms
            // conservatively, even when normal collision masks are disabled.
            match *m.geom_type.add(i) {
                0 if !own && rot[2] == 0. && rot[5] == 0. && rot[8] > 0. => {
                    floor = floor.max(pos[2]);
                    continue;
                }
                2..=6 => (),
                _ => return Err(err("Expected primitives and horizontal ground planes")),
            }
            let b = project(slice::from_raw_parts(m.geom_aabb.add(i * 6), 6), pos, rot)?;
            if own {
                if *m.body_weldid.add(id) as usize != body {
                    return Err(err("Articulated carrier is unsupported"));
                }
                low = low.min(b.min[2]);
                high = high.max(b.max[2]);
                let extent =
                    |k: usize| (b.max[k] - start[k]).abs().max((b.min[k] - start[k]).abs());
                radius = radius.max(extent(0).hypot(extent(1)));
            } else {
                others.push(b)
            }
        }
        if radius <= 0. || low < floor {
            return Err(err("Missing carrier geometry or ground penetration"));
        }
        let obstacles = others
            .into_iter()
            .filter(|b| b.min[2] <= high && b.max[2] >= low)
            .map(|b| Rect {
                min: [b.min[0], b.min[1]],
                max: [b.max[0], b.max[1]],
            })
            .collect();
        Ok(Snapshot {
            start,
            radius,
            obstacles,
        })
    }
}

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let [config, query] = args else {
        return Err("Usage: forma-service navigate CONFIGURATION.json REQUEST.json".into());
    };
    let path = Path::new(config);
    let root = path.canonicalize()?;
    let config = serde_json::from_slice(&std::fs::read(path)?)?;
    let query: Query = serde_json::from_slice(&std::fs::read(query)?)?;
    let engine = Engine::new(
        root.parent().ok_or("Missing configuration directory")?,
        &config,
    )?;
    let world = snapshot(&engine, &query.body)?;
    let result = plan(&world, &query.search);
    let meta = engine.metadata();
    println!(
        "{}",
        json!({"body":query.body,"snapshot":world,"plan":result,
        "joints":{"names":meta["joint_names"],"types":meta["jnt_type"],"limited":meta["jnt_limited"],"ranges":meta["jnt_range"]}})
    );
    Ok(())
}
