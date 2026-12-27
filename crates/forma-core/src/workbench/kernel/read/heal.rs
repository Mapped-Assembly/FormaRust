//! Candidate-local corrections to redundant edge geometry. Never mutate
//! shared STEP entities or increase the tolerance of topology checks.
use super::*;

const LIMIT_MM: f64 = 0.001;
const MAX_REPAIRS: usize = 32;

#[derive(Default, Serialize)]
pub(super) struct Healing {
    pub(super) tolerance_mm: f64,
    repairs: Vec<Repair>,
}

#[derive(Serialize)]
struct Repair {
    kind: &'static str,
    first_node: Id,
    edge_curve: Index,
    point: Index,
    before_mm: P,
    after_mm: P,
    distance_mm: f64,
}

pub(super) struct EdgeAudit<'a> {
    pub(super) healing: &'a mut Healing,
    pub(super) node: Id,
    pub(super) edge: Index,
    pub(super) first_use: bool,
}

impl Healing {
    pub(super) fn new(tolerance_mm: f64) -> R<Self> {
        if !(tolerance_mm > 0. && tolerance_mm <= LIMIT_MM) {
            return Err("STEP healing requires a positive tolerance up to 0.001 mm".into());
        }
        Ok(Self {
            tolerance_mm,
            ..Self::default()
        })
    }
}

impl EdgeAudit<'_> {
    fn record(&mut self, kind: &'static str, point: Index, before_mm: P, after_mm: P) -> R<()> {
        let distance_mm = norm(sub(after_mm, before_mm));
        if !distance_mm.is_finite() || distance_mm > self.healing.tolerance_mm {
            return Err("STEP healing tolerance exceeded".into());
        }
        // Both incident faces validate the edge. Report its correction once.
        if self.first_use {
            if self.healing.repairs.len() >= MAX_REPAIRS {
                return Err("STEP healing repair limit exceeded".into());
            }
            self.healing.repairs.push(Repair {
                kind,
                first_node: self.node,
                edge_curve: self.edge,
                point,
                before_mm,
                after_mm,
                distance_mm,
            });
        }
        Ok(())
    }

    pub(super) fn selector(&mut self, point: Index, source: P, vertex: P, other: P) -> R<()> {
        if near(source, vertex) {
            return Ok(());
        }
        if self.healing.tolerance_mm == 0.
            || norm(sub(source, vertex)) >= 0.5 * norm(sub(vertex, other))
        {
            return Err("Invalid Cartesian STEP trim".into());
        }
        self.record("trim_selector", point, source, vertex)
    }

    // Translate only parallel lines. Both endpoints must still pass the
    // original line test after the same perpendicular translation.
    pub(super) fn line(&mut self, point: Index, p: P, d: P, a: P, b: P, axes: [P; 3]) -> R<()> {
        let offset = |v| cross(d, cross(sub(v, p), d));
        let (u, v) = (offset(a), offset(b));
        let max = norm(cross(d, sub(a, p))).max(norm(cross(d, sub(b, p))));
        if max <= EPS {
            return Ok(());
        }
        if self.healing.tolerance_mm == 0. || norm(sub(u, v)) > EPS {
            return Err("Invalid STEP line trim".into());
        }
        if max > self.healing.tolerance_mm {
            return Err("STEP healing tolerance exceeded".into());
        }
        let corrected = add(p, mul(add(u, v), 0.5));
        if [a, b]
            .iter()
            .any(|&x| norm(cross(d, sub(x, corrected))) > EPS)
        {
            return Err("Invalid STEP line trim".into());
        }
        self.record("line_origin", point, map(axes, p), map(axes, corrected))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SLOT: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/step179/slot.step"
    ));
    const BLOCK: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/step179/ap203.step"
    ));

    fn damaged_slot() -> String {
        SLOT.replace(
            "#400 = TRIMMED_CURVE('',#115,(#112)",
            "#500 = CARTESIAN_POINT('',(30.,14.0004,8.));\n#400 = TRIMMED_CURVE('',#115,(#500)",
        )
        .replace("(5.,6.,8.)", "(5.,6.0006,8.)")
    }

    fn healed(source: &str) -> Value {
        serde_json::from_str(&Design::import_step_with_healing(source, LIMIT_MM).unwrap()).unwrap()
    }

    #[test]
    fn step_healing_is_explicit_and_audits_both_incident_faces_once() {
        let source = damaged_slot();
        assert!(Design::import_step(&source).is_err());
        assert!(Design::import_step_with_healing(&source, 0.0005).is_err());
        let candidate = healed(&source);
        let original: Value = serde_json::from_str(&Design::import_step(SLOT).unwrap()).unwrap();
        assert!(original["step_properties"].get("healing").is_none());
        assert_eq!(candidate["nodes"], original["nodes"]);
        assert_eq!(
            candidate["step_properties"]["solids"],
            original["step_properties"]["solids"]
        );
        let report = &candidate["step_properties"]["healing"];
        assert_eq!(report["tolerance_mm"], LIMIT_MM);
        let repairs = report["repairs"].as_array().unwrap();
        assert_eq!(repairs.len(), 2);
        for (edge, point, kind, delta) in [
            (110, 500, "trim_selector", 0.0004),
            (121, 125, "line_origin", 0.0006),
        ] {
            let action = repairs.iter().find(|r| r["edge_curve"] == edge).unwrap();
            assert_eq!(action["point"], point);
            assert_eq!(action["kind"], kind);
            assert!((action["distance_mm"].as_f64().unwrap() - delta).abs() < 1e-12);
        }
        assert_eq!(
            healed(SLOT)["step_properties"]["healing"]["repairs"],
            json!([])
        );
        assert!(Design::import_step(&source).is_err());
    }
    #[test]
    fn step_healing_uses_mm_once_per_repeated_definition() {
        let change = |x: &str| {
            BLOCK.replace(
                "#129 = CARTESIAN_POINT('',(0.,0.,0.));",
                &format!("#129 = CARTESIAN_POINT('',({x},0.,0.));"),
            )
        };
        let text = change("0.00003");
        assert!(Design::import_step(&text).is_err());
        let doc = healed(&text);
        assert_eq!(doc["nodes"].as_array().unwrap().len(), 4);
        let repairs = doc["step_properties"]["healing"]["repairs"]
            .as_array()
            .unwrap();
        assert_eq!(repairs.len(), 1);
        assert_eq!(repairs[0]["first_node"], 1);
        assert!((repairs[0]["distance_mm"].as_f64().unwrap() - 0.000762).abs() < 1e-12);
        assert!(Design::import_step_with_healing(&change("0.00004"), LIMIT_MM).is_err());
    }
    #[test]
    fn step_healing_keeps_orientation_topology_and_resource_limits() {
        for tol in [0., -1., 0.00101, f64::NAN, f64::INFINITY] {
            assert!(Design::import_step_with_healing(SLOT, tol).is_err());
        }
        for bad in [
            damaged_slot().replace("6.0006", "6.002"),
            damaged_slot().replace("(-1.,-0.,0.)", "(-1.,0.00001,0.)"),
            damaged_slot().replace("(#500),(#114)", "(#114),(#500)"),
            damaged_slot().replace("#113,#122,#401", "#111,#122,#401"),
            damaged_slot().replace("#116,4.", "#116,4.0001"),
        ] {
            assert!(Design::import_step_with_healing(&bad, LIMIT_MM).is_err());
        }
        let mut healing = Healing::new(LIMIT_MM).unwrap();
        let mut audit = EdgeAudit {
            healing: &mut healing,
            node: 1,
            edge: 1,
            first_use: true,
        };
        for i in 0..MAX_REPAIRS {
            audit.edge = i as Index + 1;
            audit
                .selector(1, [LIMIT_MM, 0., 0.], [0.; 3], BASIS[0])
                .unwrap();
        }
        assert!(audit
            .selector(1, [LIMIT_MM, 0., 0.], [0.; 3], BASIS[0])
            .unwrap_err()
            .contains("repair limit"));
    }
}
