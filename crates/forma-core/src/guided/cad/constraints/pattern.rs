//! Rectangular feature arrays. The pitch is the stock span divided by count.
//! Store the compact tool in the journal and the individual cuts in the CAD audit.
use super::geometry::Feature;
use super::Point;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Grid {
    columns: usize,
    rows: usize,
}
impl Grid {
    pub fn requested(source: &str) -> Option<Self> {
        let words = source.split_whitespace().collect::<Vec<_>>();
        words.windows(4).find_map(|w| {
            if !matches!(w[1], "by" | "x" | "×") || !matches!(w[3], "grid" | "array") {
                return None;
            }
            Some(Self {
                columns: w[0].parse().ok()?,
                rows: w[2].parse().ok()?,
            })
        })
    }
    fn count(self) -> Result<usize, String> {
        match self.columns.checked_mul(self.rows) {
            Some(n @ 1..=16) => Ok(n),
            _ => Err("Grid must have 1 to 16 cells".into()),
        }
    }
    pub fn schema(self, [w, h, t]: Point, pocket: bool) -> Value {
        let size = |v: f64| json!({"type":"number","enum":[v*0.5,v*0.25,v*0.75]});
        let mut props = json!({
            "grid":{"type":"object","properties":{
                "columns":{"type":"integer","enum":[self.columns]},
                "rows":{"type":"integer","enum":[self.rows]}},
                "required":["columns","rows"],"additionalProperties":false},
            "kind":{"type":"string","enum":[if pocket{"pocket"}else{"through"}]},
            "width_mm":size(w/self.columns.max(1) as f64),
            "height_mm":size(h/self.rows.max(1) as f64)
        });
        if pocket {
            props["depth_mm"] = size(t)
        }
        let keys = props.as_object().unwrap().keys().collect::<Vec<_>>();
        json!({"type":"array","minItems":1,"maxItems":1,"items":{"type":"object","properties":props,
            "required":keys,"additionalProperties":false}})
    }
}
pub(super) fn expand(
    tools: Vec<Feature>,
    dims: Point,
    request: Option<Grid>,
) -> Result<Vec<Feature>, String> {
    if let Some(grid) = request {
        grid.count()?;
        if tools.len() != 1 || tools[0].grid != Some(grid) {
            return Err("Supply one tool with the requested grid dimensions".into());
        }
    }
    let mut cuts = vec![];
    for mut tool in tools {
        let grid = tool.grid.take().unwrap_or(Grid {
            columns: 1,
            rows: 1,
        });
        if grid.count()? + cuts.len() > 16 {
            return Err("At most 16 cuts per part".into());
        }
        for row in 0..grid.rows {
            for col in 0..grid.columns {
                let mut cut = tool.clone();
                for (i, (index, count)) in [(col, grid.columns), (row, grid.rows)]
                    .into_iter()
                    .enumerate()
                {
                    cut.offset_mm[i] += dims[i] * ((index as f64 + 0.5) / count as f64 - 0.5);
                }
                cuts.push(cut);
            }
        }
    }
    Ok(cuts)
}
