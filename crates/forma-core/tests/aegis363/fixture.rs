use super::geometry::{order, sub, Face, Tri, V};
use super::pose::Frame;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};
use std::sync::OnceLock;
use zip::ZipArchive;

pub const ARMS: [usize; 6] = [8, 9, 10, 14, 15, 16];
pub const TORSO: [usize; 3] = [1, 2, 3];
pub const NAMES: [&str; 17] = [
    "pelvis",
    "spine",
    "chest",
    "collar",
    "helmet",
    "thigh +X",
    "shin +X",
    "boot +X",
    "shoulder +X",
    "forearm +X",
    "glove +X",
    "thigh -X",
    "shin -X",
    "boot -X",
    "shoulder -X",
    "forearm -X",
    "glove -X",
];

#[derive(Deserialize)]
pub struct Surface {
    pub unit: usize,
    pub part: usize,
    pub child: usize,
    pub file: String,
    pub triangles: usize,
    local: [f64; 16],
    pub split: [f64; 4],
    #[serde(skip)]
    pub raw: Vec<Tri>,
}
impl Surface {
    pub fn bone_local(&self, tri: Tri) -> Tri {
        let m = self.local;
        tri.map(|[x, y, z]| {
            std::array::from_fn(|i| m[i] * x + m[4 + i] * y + m[8 + i] * z + m[12 + i])
        })
    }
    pub fn world(&self, frames: &[Frame; 17], tri: Tri) -> Tri {
        self.bone_local(tri).map(|p| frames[self.unit].point(p))
    }
}

#[derive(Default)]
pub struct Skin {
    pub points: Vec<V>,
    pub bones: Vec<u8>,
    pub weights: Vec<f64>,
    pub faces: Vec<[usize; 3]>,
}
#[derive(Deserialize)]
pub struct Rig {
    pub joints: [V; 17],
    pub scale: f64,
    pub base: f64,
    pub surfaces: Vec<Surface>,
    pub decals: Vec<serde_json::Value>,
    #[serde(skip)]
    pub skin: Skin,
}
impl Rig {
    pub fn vertex(&self, frames: &[Frame; 17], i: usize) -> V {
        let s = &self.skin;
        let mut v = [0.; 3];
        for k in 4 * i..4 * i + 4 {
            let j = s.bones[k] as usize;
            let q = frames[j].point(sub(s.points[i], self.joints[j]));
            for axis in 0..3 {
                v[axis] += s.weights[k] * q[axis];
            }
        }
        v
    }
    pub fn arm_skin(&self) -> impl Iterator<Item = (usize, [usize; 3])> + '_ {
        let skin = &self.skin;
        skin.faces
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, indices)| {
                indices.iter().any(|&v| {
                    (4 * v..4 * v + 4)
                        .any(|k| skin.weights[k] > 0. && ARMS.contains(&(skin.bones[k] as usize)))
                })
            })
    }
    /// Central torso triangles excluding the independently protected arm rings.
    pub fn liner(&self) -> impl Iterator<Item = &[usize; 3]> {
        let skin = &self.skin;
        let mut protected = vec![false; skin.faces.len()];
        for (i, _) in self.arm_skin() {
            protected[i] = true;
        }
        skin.faces
            .iter()
            .enumerate()
            .filter(move |(i, f)| {
                !protected[*i]
                    && f.iter().any(|&v| {
                        (4 * v..4 * v + 4)
                            .any(|k| skin.weights[k] > 0. && (1..=3).contains(&skin.bones[k]))
                    })
            })
            .map(|(_, f)| f)
    }
    pub fn mesh(&self, frames: &[Frame; 17]) -> [Vec<Face>; 18] {
        let mut groups: [Vec<Face>; 18] = std::array::from_fn(|_| Vec::new());
        for s in &self.surfaces {
            if ARMS.contains(&s.unit) || TORSO.contains(&s.unit) {
                groups[s.unit].extend(
                    s.raw
                        .iter()
                        .enumerate()
                        .map(|(i, t)| Face::new([s.unit, s.child, i], s.world(frames, *t))),
                );
            }
        }
        // Preserve all unmasked triangles influenced by either arm, including
        // mixed shoulder/torso rings. Slot 17 is skin, never an armor unit.
        let skin = &self.skin;
        let vertices: Vec<_> = (0..skin.points.len())
            .map(|i| self.vertex(frames, i))
            .collect();
        for (i, indices) in self.arm_skin() {
            groups[17].push(Face::new([17, 0, i], indices.map(|v| vertices[v])));
        }
        for id in TORSO {
            order(&mut groups[id]);
        }
        groups
    }
}
#[derive(Deserialize)]
pub struct Case {
    pub mode: String,
    pub phase: f64,
    pub a: [usize; 2],
    pub b: [usize; 2],
    pub world: [Tri; 2],
    pub side: usize,
    pub edge: usize,
    pub fraction: f64,
    pub bary: V,
    pub point: V,
}
#[derive(Deserialize)]
pub struct Checkpoint {
    pub mode: String,
    pub phase: f64,
    pub joints: [V; 17],
    pub skin_points: Vec<(usize, V)>,
}

pub struct Inputs {
    pub rigs: [Rig; 2],
    pub cases: [Vec<Case>; 2],
    pub skin: Case,
    pub checks: [Vec<Checkpoint>; 2],
}

fn floats(bytes: &[u8]) -> Vec<f64> {
    assert!(bytes.len().is_multiple_of(4));
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&b| f32::from_le_bytes(b) as f64)
        .collect()
}
fn groups<T: Copy, const N: usize>(flat: &[T]) -> Vec<[T; N]> {
    assert!(flat.len().is_multiple_of(N));
    flat.as_chunks::<N>().0.to_vec()
}
pub const DIGESTS: &str = include_str!("../../../../fixtures/aegis363/SHA256SUMS");

fn load() -> Inputs {
    let directory =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/aegis363");
    let read = |name: &str| {
        let bytes = std::fs::read(directory.join(name)).unwrap();
        let hash = format!("{:x}  {name}", Sha256::digest(&bytes));
        assert!(
            DIGESTS.lines().any(|line| line == hash),
            "fixture changed: {name}"
        );
        bytes
    };
    let mut rigs: [Rig; 2] = serde_json::from_slice(&read("rig.json")).unwrap();
    let mut zip = ZipArchive::new(Cursor::new(read("geometry.zip"))).unwrap();
    for (id, rig) in rigs.iter_mut().enumerate() {
        let mut bytes = |name: &str| {
            let mut b = Vec::new();
            zip.by_name(&format!("{id}/{name}"))
                .unwrap()
                .read_to_end(&mut b)
                .unwrap();
            b
        };
        for s in &mut rig.surfaces {
            let p = groups::<_, 3>(&floats(&bytes(&s.file)));
            s.raw = groups(&p);
            assert_eq!(s.raw.len(), s.triangles);
            assert_eq!(s.file, format!("part{}.{}.xyz", s.part, s.child));
        }
        let indices: Vec<_> = groups::<_, 2>(&bytes("skin.indices"))
            .into_iter()
            .map(|v| u16::from_le_bytes(v) as usize)
            .collect();
        rig.skin = Skin {
            points: groups(&floats(&bytes("skin.xyz"))),
            weights: floats(&bytes("skin.weights")),
            bones: bytes("skin.bones"),
            faces: groups(&indices),
        };
        assert_eq!(rig.skin.faces.len(), 26756);
        assert_eq!(rig.skin.points.len(), 14517);
        assert_eq!(rig.skin.bones.len(), 4 * rig.skin.points.len());
        assert_eq!(rig.skin.weights.len(), rig.skin.bones.len());
    }
    Inputs {
        rigs,
        cases: serde_json::from_slice(&read("cases.json")).unwrap(),
        skin: serde_json::from_slice(&read("skin.json")).unwrap(),
        checks: serde_json::from_slice(&read("checkpoints.json")).unwrap(),
    }
}
pub fn inputs() -> &'static Inputs {
    static FIXTURE: OnceLock<Inputs> = OnceLock::new();
    FIXTURE.get_or_init(load)
}
