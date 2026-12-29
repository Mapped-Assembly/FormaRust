//! Independent M0 controls in mm. The solids here *are* closed axis-aligned
//! boxes. Their intervals are exact geometry, never proxies for suit meshes.
//! Dyadic inputs make exact comparisons at contact intentional.

#[derive(Clone, Copy)]
struct Solid {
    min: [f64; 3],
    max: [f64; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Face {
    axis: usize,
    positive: bool,
}

#[derive(Debug, PartialEq)]
enum Relation {
    Apart(f64),
    Touch(Face, Face),
    EdgeOrCorner,
    Contained,
    Overlap,
}

impl Relation {
    fn allowed(self, free_gap: f64, mount: Option<(Face, Face)>) -> bool {
        match self {
            Self::Apart(gap) => gap >= free_gap,
            Self::Touch(a, b) => mount == Some((a, b)),
            _ => false,
        }
    }
}

fn classify(a: Solid, b: Solid) -> Relation {
    let inside = |x: Solid, y: Solid| (0..3).all(|i| y.min[i] < x.min[i] && x.max[i] < y.max[i]);
    if inside(a, b) || inside(b, a) {
        // All six boundary planes of the outer solid miss the inner solid.
        return Relation::Contained;
    }
    let mut distance_squared = 0.;
    let mut contact = Relation::Overlap;
    for axis in 0..3 {
        let forward = b.min[axis] - a.max[axis];
        let reverse = a.min[axis] - b.max[axis];
        let gap = forward.max(reverse);
        if gap > 0. {
            distance_squared += gap * gap;
        } else if gap == 0. {
            contact = match contact {
                Relation::Overlap => Relation::Touch(
                    Face {
                        axis,
                        positive: forward == 0.,
                    },
                    Face {
                        axis,
                        positive: reverse == 0.,
                    },
                ),
                _ => Relation::EdgeOrCorner,
            };
        }
    }
    if distance_squared > 0. {
        Relation::Apart(distance_squared.sqrt())
    } else {
        contact
    }
}

#[test]
fn only_the_named_faces_may_touch_and_never_overlap() {
    let mount = Solid {
        min: [0.; 3],
        max: [4.; 3],
    };
    let tab = |x, y| Solid {
        min: [x, y, 1.],
        max: [x + 1., y + 1., 2.],
    };
    let seat = Face {
        axis: 0,
        positive: true,
    };
    let foot = Face {
        axis: 0,
        positive: false,
    };
    let permitted = Some((seat, foot));
    let seated = tab(4., 1.);
    assert!(classify(mount, seated).allowed(0., permitted));
    assert!(classify(seated, mount).allowed(0., Some((foot, seat))));
    assert!(!classify(mount, seated).allowed(0., None));
    assert!(!classify(mount, tab(1., 4.)).allowed(0., permitted)); // adjacent +Y face
    assert!(!classify(mount, tab(4., 4.)).allowed(0., permitted)); // shared edge
    assert!(!classify(mount, tab(3.875, 1.)).allowed(0., permitted));
    assert!(!classify(mount, tab(5.875, 1.)).allowed(2., None));
    assert!(classify(mount, tab(6., 1.)).allowed(2., None));
    assert_eq!(classify(mount, tab(7., 8.)), Relation::Apart(5.));
}

#[test]
fn containment_is_forbidden_even_without_a_surface_crossing() {
    let shell = Solid {
        min: [-10.; 3],
        max: [10.; 3],
    };
    let insert = Solid {
        min: [-1., 2., 3.],
        max: [1., 3., 4.],
    };
    for pair in [classify(shell, insert), classify(insert, shell)] {
        assert_eq!(pair, Relation::Contained);
        assert!(!pair.allowed(0., None));
    }
}

#[test]
fn a_thin_plate_is_crossed_between_clear_samples() {
    let plate = Solid {
        min: [0., -1., -1.],
        max: [0.03125, 1., 1.],
    };
    let at = |u: f64| {
        let x = -4. + 16. * u;
        Solid {
            min: [x, -0.5, -0.5],
            max: [x + 0.25, 0.5, 0.5],
        }
    };
    for u in [0., 0.5, 1.] {
        assert!(classify(plate, at(u)).allowed(2., None));
    }
    // Solve the two moving X-face equations. Y and Z overlap for the entire move.
    let dx = at(1.).min[0] - at(0.).min[0];
    let entry = (plate.min[0] - at(0.).max[0]) / dx;
    let exit = (plate.max[0] - at(0.).min[0]) / dx;
    assert_eq!(classify(plate, at(entry - 2. / dx)), Relation::Apart(2.));
    assert!(0. < entry && entry < exit && exit < 0.5);
    assert_eq!(classify(plate, at((entry + exit) / 2.)), Relation::Overlap);
}
