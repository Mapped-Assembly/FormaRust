//! Shared, benchmark-only CAD path. Hosts supply engine bindings and clocks.
use forma_core::workbench::{solid_asset, Design};
use serde_json::{json, Value};

pub fn evaluate(input: &str) -> Result<Value, String> {
    let case: Value = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let (tree, export, stl) = if let Some(spec) = case.get("spec") {
        let result = solid_asset::author(spec.to_string().as_bytes())?;
        (result.tree, Some(result.step), result.stl)
    } else {
        (
            json!({"op":"load","nodes":case["nodes"]}).to_string(),
            None,
            vec![],
        )
    };
    let mut doc = Design::default();
    let scene: Value =
        serde_json::from_str(&doc.edit(0, &tree, false)?).map_err(|e| e.to_string())?;
    let step = doc.step()?;
    if export.is_some_and(|original| original != step) {
        return Err("Tree replay differs from STEP".into());
    }
    let bodies = scene["scene"]["bodies"]
        .as_array()
        .ok_or("Missing bodies")?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut total = 0.;
    let mut moving = 0.;
    let mut preview = 0.;
    let mut approximation = false;
    for body in bodies {
        let bounds: [[f64; 3]; 2] =
            serde_json::from_value(body["bounds"].clone()).map_err(|e| e.to_string())?;
        for i in 0..3 {
            lo[i] = lo[i].min(bounds[0][i]);
            hi[i] = hi[i].max(bounds[1][i]);
        }
        let mesh = body["volume"].as_f64().ok_or("Missing mesh volume")?;
        let analytic = body["analytic_volume"].as_f64();
        approximation |= analytic.is_none();
        let volume = analytic.unwrap_or(mesh);
        total += volume;
        preview += mesh;
        if case["moving_id"].is_null() || case["moving_id"] == body["id"] {
            moving += volume;
        }
    }
    if !moving.is_finite() || moving <= 0. {
        return Err("Missing moving mass".into());
    }
    let mass = moving * 2700e-9;
    let k = case["k"].as_f64().ok_or("Missing stiffness")?;
    // Test fixture with a single translational DOF. No collision or rotary inertia claim.
    let xml = format!(
        r#"<mujoco><option timestep="0.001" integrator="RK4" gravity="0 0 0"/>
    <worldbody><body><joint type="slide" axis="1 0 0" stiffness="{k}" springref="0.01"/>
    <geom type="box" size="0.01 0.01 0.01" mass="{mass}" contype="0" conaffinity="0"/>
    </body></worldbody></mujoco>"#
    );
    Ok(
        json!({"volume":total,"preview":preview,"bounds":[lo,hi],"count":bodies.len(),
        "approximation":approximation,"mass":mass,"xml":xml,"step":step,"tree":tree,"stl":stl}),
    )
}
