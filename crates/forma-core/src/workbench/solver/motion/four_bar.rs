//! Cut the passive rocker/coupler pin into a site pair. With parallel
//! revolute axes the three tree hinges already constrain out-of-plane motion.
use super::*;

pub(super) fn model(design: &Design, bodies: &[Body], report: &Report, root: Id) -> R<String> {
    let graph = &report.resolved;
    let invalid = "Expected a planar four-bar with one driven ground hinge and three free pins";
    let index = graph
        .iter()
        .position(|c| c.drive.is_some())
        .ok_or(invalid)?;
    let crank = &graph[index];
    let [lo, hi] = crank.limits.ok_or(invalid)?;
    let home = crank.drive.ok_or(invalid)?.to_radians();
    if crank.a != root
        || lo >= hi
        || graph
            .iter()
            .enumerate()
            .any(|(i, c)| i != index && (c.limits.is_some() || c.drive.is_some()))
    {
        return Err(invalid.into());
    }
    let rocker = graph
        .iter()
        .find(|c| c.a == root && c.b != crank.b)
        .ok_or(invalid)?;
    let coupler = graph.iter().find(|c| c.a == crank.b).ok_or(invalid)?;
    let close = graph
        .iter()
        .find(|c| c.a == rocker.b && c.b == coupler.b)
        .ok_or(invalid)?;
    let ids = [root, crank.b, rocker.b, coupler.b];
    if ids.into_iter().collect::<BTreeSet<_>>().len() != 4 {
        return Err(invalid.into());
    }
    let axis = map(report.frames[&root].r, unit(crank.u));
    for pin in graph {
        let direction = map(report.frames[&pin.b].r, unit(pin.v));
        if norm(cross(axis, direction)) > 1e-7 {
            return Err(invalid.into());
        }
    }
    let length = norm(cross(sub(coupler.p, crank.q), unit(crank.v))) * 0.001;
    if length < 1e-6 {
        return Err("Coincident crank pivots".into());
    }
    let mut assets = String::new();
    let mut moving_mass = 0.;
    let mut link = |id: Id, parent: Option<&Constraint>| -> R<String> {
        let body = bodies.iter().find(|b| b.id == id).ok_or(invalid)?;
        let node = design.nodes.iter().find(|n| n.id == id).ok_or(invalid)?;
        let (density, color) = material(if node.material.is_empty() {
            "aluminum"
        } else {
            &node.material
        })?;
        let frame = report.frames[&id];
        let base = parent.map_or(
            Frame {
                p: [0.; 3],
                r: BASIS,
            },
            |c| report.frames[&c.a],
        );
        let local = |p| base.r.map(|u| dot(u, p));
        let props = machine::local_properties(body, density, frame.p, frame.r)?;
        let [xx, yy, zz, xy, xz, yz] = props.inertia;
        write!(
            assets,
            r#"<mesh name="link_{id}" vertex="{}" face="{}"/>"#,
            props.vertices, props.faces
        )
        .unwrap();
        let mut out = format!(
            r#"<body name="part_{id}" pos="{}" xyaxes="{} {}">
<inertial pos="{}" mass="{}" fullinertia="{xx} {yy} {zz} {xy} {xz} {yz}"/>
<geom type="mesh" mesh="link_{id}" rgba="{color} 1"/>"#,
            xyz(mul(local(sub(frame.p, base.p)), 0.001)),
            xyz(local(frame.r[0])),
            xyz(local(frame.r[1])),
            xyz(mul(props.com, 0.001)),
            props.mass
        );
        if let Some(pin) = parent {
            moving_mass += props.mass;
            let range = if id == crank.b {
                format!(
                    r#"ref="{home}" limited="true" range="{} {}""#,
                    lo.to_radians(),
                    hi.to_radians()
                )
            } else {
                String::new()
            };
            write!(
                out,
                r#"<joint name="joint_{id}" type="hinge" pos="{}" axis="{}" {range}/>"#,
                xyz(mul(pin.q, 0.001)),
                xyz(unit(pin.v))
            )
            .unwrap();
        }
        Ok(out)
    };
    let ground = link(root, None)?;
    let input = link(crank.b, Some(crank))?;
    let bar = link(coupler.b, Some(coupler))?;
    let output = link(rocker.b, Some(rocker))?;
    let (min, max) = (lo.to_radians(), hi.to_radians());
    let load = moving_mass * length * length;
    let (kp, kv) = (1850. * load, 80. * load);
    let drive = crank.b;
    let xml = format!(
        r#"<mujoco model="workbench_four_bar">
<compiler angle="radian"/>
<option timestep="0.0005" gravity="0 0 0" integrator="RK4" tolerance="1e-14"><flag filterparent="disable"/></option>
<asset>{assets}</asset>
<worldbody>{ground}{input}{bar}
<site name="coupler_pin" pos="{}" size="0.0005"/></body></body>
{output}<site name="rocker_pin" pos="{}" size="0.0005"/></body></body></worldbody>
<equality><connect site1="coupler_pin" site2="rocker_pin" solref="0.001 1" solimp="0.9999 0.9999 0.001"/></equality>
<actuator><position name="drive_{drive}" joint="joint_{drive}" kp="{kp}" kv="{kv}" ctrllimited="true" ctrlrange="{min} {max}"/></actuator>
</mujoco>"#,
        xyz(mul(close.q, 0.001)),
        xyz(mul(close.p, 0.001))
    );
    Ok(json!({"xml":xml,"joints":[{"index":index,"body":drive,"scale":1f64.to_radians(),"home":home,"range":[min,max]}],
        "frames":report.frames,"closure":["coupler_pin","rocker_pin"]}).to_string())
}
