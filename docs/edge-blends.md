# Selecting and regenerating edge blends

In Studio, open one of the [editable designs](../fixtures/blends178).
Select the fillet in the tree and edit its radius. To pick a new target in
3D, start a **Fillet** on the source solid and click a highlighted edge.
A circular pick selects the entire tangent chain, including all four
quadrants. Orbit if two edges overlap. On a four-sided prism choose **Rolling corner**
in **Blend target** to highlight the three incident edges at each vertex.
For boxes, the signs refer to local stock axes before placement. On skew
stock, choose the base vertex and the top or bottom cap. Start another
fillet on a rim or spline result to see the remaining sharp edges.

## Supported cases

| Fixture | Target and expected result |
|---|---|
| fold | A quintic reverses in Y while rising from 10 to 30 mm. Round the left rim from 1.5 to 2.5 mm and the right rim at 2 mm. |
| fold-stations | Reproduce fold-contact with a smooth knot at U = 0.375 and a quartic, nonuniform X map on the second roof. The R2 contact must retain the same volume, radius and tangents. |
| twin-forks | Two intersections of the same three roofs at X = ±10 mm. Fit two junction balls (R0.85 and R1.05), four exits and an R1.15 bridge midpoint. |
| twin-valleys | Exchange X and Y and reverse the height differences for an intersection Boolean. Check the same radii at Y = ±10 mm and the splice at Y = 0. |
| fold-contact | Intersect the same overhang with a second roof in a union. Round the interior contact at 2 mm. |
| saddle-fork | The union of z = 20 ± xy/80 on a 40 × 30 mm rectangle has four branches. Use 2, 3, 1.5 and 2.5 mm in −X, +X, −Y and +Y order. |
| pinch | Intersect z = 20 ± 0.0006 x²y on the same rectangle. The 2 and 3 mm trims collapse at the tangent line x = 0. |
| loft-all | Override every edge of the rotated tapered loft with 12 different values from 1.25 to 2.625 mm. Check all three runs per edge against the original supporting planes. |
| mixed-members | Apply a 2 mm network to a 40 × 30 × 20 mm block. Five individual overrides include a 1.5 to 2.5 mm law and three different edge radii around one vertex. |
| mixed-l | Change one convex and one concave upright to 5 and 3 mm and the two long straight rim runs to 3 and 1.5 mm. |
| section-return | Round both rims on a section with a backward Y run and a height maximum at v = 5/6. |
| river | Two vertical creases cross a parabola at x = ±8 mm. Seven spans get independent 2 mm blends. |
| weave | Follow both parabolas x = y²/100 and y = x²/100 into a common saddle. Neither is a parameter line. |
| quartic | Round the two creases on the union of z = 20 ± 10⁻⁶ x⁴y. The sheets touch to fourth order along x = 0. |
| independent-notch | Remove the upper positive octant of a 48 × 40 × 30 mm block. Six overrides on 21 edges include three different constant radii at one corner. |
| boss | Upper outer rim of a cylinder of radius 20 and height 12 mm. A 3 mm fillet removes material. |
| bore | Upper rim of an 8 mm radius through bore in that cylinder. The opening grows to radius 11 mm. |
| junction | Concave foot of an 8 mm radius boss on the 20 mm radius base. A 3 mm root fillet adds material. |
| variable | Outer rim with 3 mm radius at local +X and 7 mm at −X. The radius returns continuously to 3 mm. |
| corner | Three edges meeting at the positive corner of a 40 × 30 × 20 mm box rotated about all three axes. A 3 mm sphere meets three tangent cylinder patches. |
| rail | Near edge of a cubic height profile swept across 24 mm. The section radius rises from 2 to 6 mm along 60 mm of travel. |
| oblique | Rotated parallelogram prism with a 65° corner. The common 3 mm sphere is tangent to all three cylinders. |
| ring-chain | Round the bore by 3 mm, the upper outside rim by 2–4 mm and the lower outside rim by 1.5 mm. An upper end radius of 10 mm overlaps the bore trim and must fail. |
| rail-chain | Two spans joined at the mid-knot. The near edge varies from 2 to 6 mm and the far edge from 4 to 2 mm. |
| ridge | Intersect two spline roofs. Blend the curved intersection by 2–4 mm, then trim both outer rails. |
| valley | Union the same roofs and use the same three laws. The concave center blend adds material. |
| pyramid | Intersect 60 mm triangular extrusions at right angles. Their 40 × 30 mm base tapers to a point 24 mm high. Eight distinct edge radii join five nominal 1.5 mm junctions. Expect six ball patches and one extra cylindrical bridge. |
| tapered-l | Loft the L to 80% scale over 16 mm. Use 1.2 mm on all 18 edges and 1.5 mm at all 12 vertices. Check both rolling transitions where the inclined inside cylinder meets the rims. |
| three-roofs | Union two opposing parabolic roofs and add a third curved roof between them. Round the first seam from 2 to 3 mm and the second from 3 to 4 mm. Verify the original face IDs on both trims. |
| mixed | Use the rotated tapered loft with twelve independent edge radii (1.5–2.6 mm) and eight independent junction radii (1.65–2.35 mm). Verify all 36 round strips and eight corner balls. |
| network | Loft from 40 × 30 to 30 × 20 mm over 20 mm. Round all twelve edges by 2 mm. Expect six planar flanks, twelve cylindrical strips and eight spherical corners. |
| crown | Intersect two doubly curved cubic-by-quadratic roofs. Section radii run from 2 to 4 mm. |
| trough | Union the same two curved supports. The 2–4 mm blend adds material. |
| tee | A branch of radius 5 mm meets a 12 mm radius trunk. The rolling ball radius is 2 mm. |
| cross | A branch passes through the trunk. Both saddles share one 2 mm law. |
| passage | Cut a smaller connected tee from the outer tee, then round the outside and the bore. The 2 mm wall terminates in three annular ports. |
| equal-tee | Two perpendicular cylinders of radius 12 mm meet at the middle of a 50 mm trunk. The 2 mm saddle terminates at two tangent points. |
| angled-tee | Tilt the same tee to 60°. The longer contact reaches 14√3 mm along the trunk. A 3 mm radius overruns the 25 mm clearance. |
| equal-cross | Extend the same branch through both sides of the trunk. All four half-ellipse contacts meet at the tangent points. |
| asymmetric | On the reentrant L profile, set the six upright radii to 2, 3, 4, 5, 1 and 4 mm. Use a 2 mm upper rim and a 1.5 mm lower rim. Only the first upper corner becomes spherical. |
| reentrant | Extrude an L by 16 mm. Round the upright edges by 4 mm and the rims by 2 mm, including the concave corner. A 5 mm rim must fail. |
| loop | Union two quadratic roofs over a 40 mm square. Round their closed circular intersection with a 2 mm section radius. |
| offset-loop | Union two quadratic roofs. The trim circle of radius 8 mm centered at (9, 3) excludes the stock center. Vary the section radius from 1 to 2.5 mm. |
| offset-valley | Intersect the same profiles around (−8, −6). Apply a constant 2 mm radius on the opposite envelope. |
| twin-loops | Union a quartic roof with a flat roof. Round the two circles of radius 5 mm centered at (±10, 0) independently at 1.5 and 3 mm. |
| split | Round two disconnected crossings by 2 and 3 mm. Reversing selection order preserves the STEP geometry. |

### Geometry

For a circular rim the kernel trims neighboring meridian segments by the
radius and inserts a tangent rational quadratic arc. It revolves the result
in four quadrants. **Variable radius** uses
`r(θ) = start + (end − start)(1 − cos θ)/2`. Multiplying the homogeneous
Bernstein polynomials gives degree-four angular rails. This preserves both
contact curves and a smooth circumferential seam. Clearance is checked
against the larger radius, the adjacent spans and other profile segments.

Each subsequent rim or rail fillet reuses the original support geometry
and rebuilds all retained trims together. Adjacent circular trims must
leave positive clearance at both angular extrema. For example, the upper
rim and bore on the ring share 12 mm, so their two setbacks must sum to
less than 12 mm at both ends of the radius law.

Spline roofs may run along X or Y. Each transverse row has constant
weight, a straight section and the same slope as the other rows.
Knot insertion separates smooth multi-span rails into Bernstein spans.
At each control station the two tangent setbacks must fit on their
common flank. Radius is affine in longitudinal distance and is measured
in the transverse plane. It can differ from the normal-plane radius.

For a union or intersection, two such roofs in the same frame can share
a curved trim when the longitudinal knots, degree, weights and XY stations
match. Their transverse sections must cross strictly inside the width at
every control station, with the same left and right owners throughout.
The kernel computes each crossing before constructing the rational arcs.
Swapping the retained faces invalidates the stored intersection pick.

A rolling corner requires a single uncut convex four-sided prism.
All three cylinders use the same radius. Their common sphere center is
one radius inside each selected plane. The cylinder ends are projected
onto the opposing planes and checked against the neighboring faces.
Each new face shares a reversed boundary with its neighbor.
STEP stores rational tensor patches, shared spline edges, trimmed planes
and a spherical surface for the corner. The display mesh is checked for
two opposite uses of every edge. Its volume is approximate.

### Curved faces and connected junctions

For **Surface intersection**, use a union or intersection in fitted mode.
Each NURBS roof is evaluated through its own XY inverse map and first
derivatives. In a transverse section the kernel finds the crossing, solves
the two normal offsets for a common center, and replaces the intervening
surface with a circular arc. The sign of the offset changes between
intersection and union. The two remaining faces are fit back to the original
surfaces. The solver subdivides in both directions and rejects contact
fits exceeding 2 × 10⁻⁷ mm at the intermediate check stations. This is a
sampled tolerance. For open trims the radius law is linear in longitudinal
distance. For a closed trim the kernel first samples rays from the footprint
center. Each radial sweep uses the start radius on +X and the end radius
on −X. The cosine law closes smoothly. Each crossing is addressed by sweep direction,
crossing count, position in the ordered list and source IDs. The solver
rebuilds all trim setbacks together. A change to the number of crossings
invalidates a saved pick.

When the stock center lies outside a closed trim, the kernel can locate
interior points by subdividing the Bernstein coefficients of the signed
height difference. It refines each point to an extremum in XY and requires
one transverse crossing per sampled ray. With several loops it tries
splitting the footprint halfway between consecutive extrema along X,
then Y. Both sides of each shared cut use the same subdivision stations.
The outer roof and base meet across the cut without an internal wall.
For multiple loops, bindings include the partition axis, loop count,
order and source IDs. Each loop can carry its own radius law.

For **Branch junction**, union two circular extrusions. The smaller branch
can end inside the trunk or pass through it. The center of the rolling ball
lies on both cylinders enlarged by its radius. The two radial projections
give the contacts on the original cylinders. Fit the saddle and trim the
cylinder walls using the same span boundaries. The outer and bore radii
must be distinct and the branch must clear both end caps. To make a hollow
junction, subtract a smaller coaxial union with matching end planes in
fitted mode. Select **Pipe junction** to sew the two skins and annular ends.
One constant radius applies to every saddle on that junction.

For equal diameters, use intersecting axes. A terminating
branch starts on the trunk axis. The offset-cylinder intersection splits
into half ellipses at two common tangencies. Each vanishing arc becomes
a single vertex in the sewn shell. The verifier measures the circular
sections away from these poles and checks the entire solid for closure
and self-intersections. For each angle θ between outgoing axes the
contact extends (R + r) cot(θ/2) along both cylinders. Both ends must
clear that distance. The angled tee reference integrates radial flux
from the intersection over the retained cylinders and saddle.

Use **Round all connected edges** on convex planar stock to roll a common
ball around the full edge graph. Each supporting plane moves inward by
the radius. Adjacent offset vertices determine the cylinder axes. The
incident normals at each vertex bound one spherical face, including at
vertices with four incident edges. A topology change or collapsed offset
face requires a smaller radius. Triangulation diagonals never form part
of the selected graph.

Enable **Individual edges and junctions** on a convex planar network or a supported concave loft.
Pick a highlighted edge to focus its field. In the version 1 fillet with
`corner: 400000`, `network_radii.edges` supplies the middle radius on each
edge. `network_radii.vertices` supplies a tangent ball radius at each original
vertex. Both arrays are required together. The default radius initializes
the arrays and is used again when the overrides are turned off.
The saved reference records the ordered sets of incident planes as hex
bit masks. Edges follow support pairs ordered by larger index, then smaller
index. Reloading a legacy uniform network upgrades its count-only reference.
A changed incidence sequence requires reselection.

Each end of an edge is set back to its vertex ball contact plane. The
middle third of the remaining length is cylindrical. The outer thirds use
the cubic law `a + (b-a) * t² * (3-2t)` between radii a and b.
Cross sections normal to the original edge stay circular. The zero end
slopes give a shared tangent plane at both seams. These are section radii,
not the minimum principal radius of curvature along the transition.

The independent check integrates the change in wedge area along each
strip. For the rectangular pyramid it starts from the exact inset body,
a roof with a short ridge, and adds the ball dilation before correcting
the eight original edges. The ridge stays at the junction radius.

A non-simple vertex can have several feasible intersections of its local
offset planes. Each contributes a spherical patch. A shared internal pair
of planes contributes a short cylindrical connection between patches.
These internal connections do not become authoring targets. Colliding
setbacks, ambiguous contacts and potentially folding transitions fail
before the editor commits a new revision.

### Concave lofts and curved seams

For a straight-sided loft with corresponding parallel profile segments,
the network keeps the bottom vertices in sketch order followed by the
upper vertices. The reference also records the inward turns. Each inside
upright keeps its assigned radius along its axis. The junction values at
its ends set the radii of the rolling rims. Offsetting the inclined
cylinder and the cap gives an elliptical path for the rolling center.
A rational surface of degrees two and six joins the two adjacent rim
strips, the cylinder and the cap. The independent check integrates a
parallel body with the rounded inside included, then accounts for the
changing edge radii.

For a chain of unions or a chain of intersections on coincident
rectangular domains, the freeform solver retains the original NURBS
graphs. Each section uses the highest graph for unions or the lowest
for intersections. The solver checks the order of the exposed graphs,
solves each switch between them and binds the trim to the two source IDs.
Changing the source of a trim requires reselection. The independent
three-roof check integrates circular contacts in transverse sections
and checks their positions and tangent planes against all three equations.

Use **Uprights and rims** on a straight polygon extrusion, including
concave profiles. The main radius rounds the upright edges. Enable
**Separate rim radius** to size both rims. Enable **Different lower rim**
to override the bottom and **Individual uprights** to edit each vertex.
In version 1 design JSON the target is `400001`, `radius` is the default
upright radius, and `axial_radii` replaces it in profile order.
Both rims inherit `end_radius` unless `lower_rim_radius` overrides the bottom.
The kernel validates each inward offset before sewing the planar caps, cylinder strips and
toroidal corners. At equal radii the convex corners become spheres.

### Selection and recovery

#### Linked junctions after changing roof order

For polygon layouts 3 through 6 the same roof network can be built in
several orders. To reuse a saved selection, each junction must have a
unique counterclockwise sequence of exposed roof IDs, including repeated
corners. The sequence may start at a different corner. The body, Boolean
envelope and layout must match. Every junction and arm must map exactly
once, and both ends of each bridge must agree on the old radius slot.
A changed layout, split bridge or ambiguous match requires reselection.
Rectangular partitions still require an exact key. Layout 7 uses the
same oriented-ring and bridge checks plus the spatial ordering below. This matching rule does not compare distances or radius values.

Swap the second and third input roofs (IDs 2 and 4) and adjust their
Boolean references. Keep the final fillet unchanged. The following
one-based lists give the original slots in the new order.

| Fixtures | Junctions | Arms including bridges |
| --- | --- | --- |
| uneven-tree, curved-tree, oblique-tree, oblique-double-exit | 1, 4, 3, 2 | 5, 6, 3, 4, 1, 2, 9, 8, 7 |
| oblique-loop | 1, 3, 2 | 1, 3, 2, 5, 6, 4 |
| mixed-forks | 1, 2 | 1, 2, 3, 4, 5, 6 |

The native exporter sets the radii explicitly without a saved pick.
Studio loads the old pick after the reorder, saves and reopens the design,
checks every radius control and compares STEP bytes to that reference.

```bash
cargo test --locked -p forma-core linked_picks
cargo run --locked -p forma-core --example blend_exchange -- target/blends178
FORMA_WORKBENCH=1 bash scripts/build-studio.sh target/Blends.html
cases=(uneven-tree curved-tree oblique-tree oblique-double-exit oblique-loop mixed-forks)
python -I scripts/check-folded-junctions.py target/blends178/reordered "${cases[@]}"
python -I scripts/verify-blends.py target/Blends.html target/blends178 --cases "${cases[@]}"
```

#### Repeated sites

Swap roofs 2 and 6 in the second and fourth input positions. Each
group of junctions with the same set of roofs must retain its order
along the coordinate with greatest spread. A unique oriented ring
must identify each site independently. Reject reversed ranks even
when every pair of bridge halves agrees. Never use the radius values
to identify a junction.

| Design | Original arm slots in the new order (one-based) |
| --- | --- |
| repeat-four, repeat-inward | 2, 3, 1, 6, 4, 5, 7 |
| repeat-chain, repeat-oblique | 2, 1, 4, 3, 5, 6, 7, 8, 9, 10, 11 |

All four examples keep the vertex radii in the same order. Run
`cargo test --locked -p forma-core repeated_picks` for the chain,
reverse edit and invalid root swap. The browser exercises the four
reordered examples against explicit native assignments.

#### Saved edge references

The version 1 fillet accepts a source body and a numeric pick from that
body's `blend_edges`. The selectable handles map to `blend_refs`. A preview
or commit resolves the pick and writes `edge_ref` to the returned feature.
Save the returned nodes to preserve that binding. For example, the boss
fixture starts with this command after creating the extrusion.

```json
{"op":"add","node":{"id":3,"feature":{"kind":"fillet","body":2,"corner":100001,"radius":3}}}
```

On rebuild the stored reference takes precedence over the number. It
includes the body ID and one of the following descriptions.

- Circular chains follow the outside wall upwards or the bore downwards.
  Store that wall’s radius/height directions between the caps and the
  selected junction within the wall. A change to the opposite wall
  preserves this reference.
- Box corners use the three local side choices. Other prism corners use
  the cap and the two incident base directions.
- Spline rails use the longitudinal axis and transverse side. A trimmed
  roof also records the retained source face, or both faces for a seam.
- For a swept freeform trim, store the sweep axis or radial sweep, upper
  or lower envelope, ordered source faces and the selected crossing’s
  ordinal among crossings of that pair. Count both orientations of the
  pair. A new crossing between other faces leaves this binding intact.
  Detached islands, grids and forks retain their separate rules.
- A single simple four-way crossing records the arm (−X, +X, −Y, +Y),
  ordered source faces, Boolean envelope and traversal direction. The
  straight solver starts at the crossing. The curved solver approaches
  it on −X and −Y, so those two arms exchange their start and end radii
  when switching solvers. Reopening the saved result keeps that order.
  Tangencies and multiple crossings retain solver-specific keys.
- On an orthogonal solid with three edges meeting at each vertex, a
  complete upright or rim uses its two endpoint ranks along each local
  axis and a digest of the ordered boundary spans and incident planes.
  Moving a wall without changing their order preserves this binding.
  Splitting or merging a span changes the graph and requires reselection.
- Other ordinary edge picks use normalized local endpoints and the edge
  count. An older endpoint pick upgrades only on a unique match to the
  saved geometry. Reopen and save it before moving the wall. Edge zero
  keeps its original all-axial behavior.

Missing or ambiguous references fail the transaction. Change the target
in the inspector to reselect it. Model clients can replace the feature
with a new pick and omit the old reference. For a topology-changing edit,
submit the revised nodes and replacement pick together in one load.
The last committed geometry remains available after a failed preview or
commit. Unrelated node order does not participate in the key. This is
conservative geometric matching. Some edits
that move individual features will require a new selection.

#### Bore and freeform seam regressions

| Before | After | Selected geometry | Old pick | New pick |
|---|---|---|---:|---:|
| `rim-flush` | `rim-stepped` | Upper bore, radius 2 mm | 100002 | 100004 |
| `seam-hidden` | `seam-exposed` | Faces 1 and 2, radius 2 to 3 mm | 600000 | 600001 |

The coaxial stock has a through bore of radius 8 mm and height 22 mm.
Reduce the outer radius above z = 12 mm from 20 to 14 mm. The bore
round must still touch z = 22 and the cylinder of radius 8. In reverse,
removing a selected shoulder requires reselection even when the upper
bore inherits its numeric handle.

On the 40 mm square, use two roofs with heights
20 + 0.0025(x² + y²) ± 0.45y. A third roof differs from the negative-slope
roof by −0.2(y + d). Change d from 24 to 12 mm. This exposes a new seam
at y = −12 and leaves the original at y = 0. Require a circular section
of radius 2 + (x + 20)/40 at the original seam. In the negative case,
the middle roof from `three-roofs` separates the original pair. Reject
the old selection on preview and commit and retain the previous solid.

A saved full-contour or global trim key upgrades on a unique exact match
against the previous representation. Reopen and save older designs before
changing their topology. No matching by proximity is attempted. Edits that
change the chosen wall’s steps, the sweep, or the number of crossings of
the chosen pair can require a new selection.

In `branch-straight` and `branch-bent`, replace only the first two roofs
with their counterparts from the other fixture. All four arms should
still meet at R2, reaching R3 at the −X wall and R1.5 at the −Y wall.
Reopen and save older branch picks on their original geometry first.
Changing the envelope or losing the crossing must request reselection.

After exporting the fixtures and building Studio as below, run

```bash
cargo test --locked -p forma-core curved_picks
cargo test --locked -p forma-core crossing_picks
python -I scripts/check-blends.py target/blends178
python -I scripts/verify-blends.py target/Blends.html target/blends178 --cases rim-flush rim-stepped seam-hidden seam-exposed branch-straight branch-bent
```

#### Inside upright regression

In `inside-upright`, select upright 5 at (18, 14) mm on a 44 × 32 × 16 mm
L-shaped extrusion. Shorten the 18 mm descending leg to 16 mm and
start the same contour one vertex later. In `inside-shifted` the chosen
upright is now 4 at (18, 16) mm. Require the saved reference to select
that upright even when the old handle still exists. Compare reopened
STEP to the explicit pick. Check the 2 mm radius at five heights,
tangency to both walls and the volume including the added inside round.
The separate rim test cuts a 6 mm notch through the upper edge, reselects
a surviving portion and removes the notch. Both topology changes must
reject stale references in preview and commit without changing the
saved nodes, revision or STEP.

```bash
cargo test --locked -p forma-core grid_pick
cargo run --locked -p forma-core --example blend_exchange -- target/blends178
python -I scripts/check-blends.py target/blends178
FORMA_WORKBENCH=1 bash scripts/build-studio.sh target/Blends.html
python -I scripts/verify-blends.py target/Blends.html target/blends178 --cases inside-upright inside-shifted
```

### Crossing section chains and inside edges on different axes

The cross-valley and cross-crest cases combine two Boolean pairs of
quadratic roofs. Each source has height
`20 + .005 x² + .0025 y² ± .4 x ± .3 y` on a 40 mm square. Union
selects the high branches and intersection selects the low branches.
The two trim chains meet in the interior. Apply 3 mm to 600000 and
5 mm to 600001, in either order. The contact solver intersects the
offsets on each axis separately and combines the rational curves with
product weights. The crossing preserves each transverse radius and
the contact tangent planes. Each chain has a constant section radius.
These radii describe planar sections. They do not specify a rolling
sphere tangent to all four roofs. This decomposition requires matching
knot spaces and separable rational height functions, with corresponding
roofs differing by the same transverse lift. The independent check
integrates the two circular sections and samples both partial derivatives.

Grid chains use the local transverse axis and position along that axis.
Each reference records the upper or lower envelope, cell counts, and
exposed roof IDs in rows from low to high Y, with X increasing in each
row. Regrouping the same Boolean operands by the other axis can change
all numeric handles while leaving those references intact. Reopen and
save a legacy grid on its original layout before regrouping it. A lost
crossing or changed cell owner requires reselection.

The `grid-repeat` union has height
`20 + .015 |x² − 64| + .01 |y² − 36|` before rounding. At x = −8 and
+8 mm use R1.5 and R2. At y = −6 and +6 mm use R2.5 and R3. Regroup
(1, 2) and (4, 5) as (1, 4) and (2, 5). The four handles move from
600000–600003 to 600002, 600003, 600000 and 600001 in feature order.
Require identical STEP bytes after regrouping and reopening. The
independent check solves the two offset contacts on each half-axis,
integrates the resulting sections and checks the heights, normals
and radii on the exported solid within 1e-7.

```bash
cargo test --locked -p forma-core grid_chains
python -I scripts/verify-blends.py target/Blends.html target/blends178 --cases cross-valley cross-crest grid-repeat
```

The terrace case unites an L-shaped extrusion and a taller block.
The resulting graph contains a vertical inside edge and a horizontal
one. The solver uses oriented incident panels to distinguish reflex
turns from convex turns. It checks that both half-edges cover their
shared segment. The two end planes of each reflex edge are recovered
from the vertex masks. Each end must have three incident supports.
Isolated reflex edges retain a constant radius between rolling rims.
The graph requires
one boundary loop per support, positive clearance and consistent
winding. Coplanar splits and contact with a remote plane can cause
conservative rejection. The independent volume check subtracts the
corner octants, rim sweeps and integrated cubic shoulders.

The notch and plinth exercise three and two inside edges meeting at
a vertex, respectively. Three inside edges meet on an inward-facing
sphere. At a mixed vertex the two edges of the same kind approach the
junction radius. The third edge keeps its own radius at that end.
A rational rolling rim joins them. When the end plane is oblique,
the two skew fixtures use a cylindrical transition between the oblique
rim and the first circular station on the third edge. The two cuts
have the same angular parameter. The ruled patch uses degree elevation
to keep the circular profile and share its original quadratic edge.
The axis must have at least 0.5 absolute dot product with the end normal. The reference volumes integrate signed spherical octants, sweeps
and cubic shoulders. Both fixtures have 21 edge and 14 vertex controls.

Duo exercises a 60-edge tapered wrench. The stored reference volume
comes from the earlier dense STEP export. The test independently
checks the physical radii and tangents on the exchanged faces.
Large mixed networks share a reduced display sampling schedule on
both sides of every seam. STEP still uses the original rational nets.

### Three-way roof forks

The fork fixture uses three quadratic height functions in millimetres.
Each has the same base of `20 + 0.005 x² + 0.0025 y²`, plus one of
`−0.4 x − 0.3 y`, `0.4 x − 0.3 y` and `0.3 y`. The upper envelope has
a Y at (0, 0, 20). Selecting any arm selects the whole fork. The stored
reference includes the operation sign and the exposed roof ID at each
corner of the footprint. Moving a branch to a different exit side
invalidates that selection.

The start radius specifies the common tangent ball. The optional end
radius applies to all three walls unless individual arm values are set.
For a fork, `network_radii.vertices` contains one ball radius and
`network_radii.edges` contains three wall radii. Their order follows the
footprint counterclockwise from minimum X and Y, skipping uncut sides.
The Studio controls identify each arm by the incident roof IDs.
The rational-fork fixture uses R1.2 at the ball and R0.85, R1.45 and
R1.85 at the walls. The cubic-fork fixture adds a weighted cubic
surface with an interior knot at 0.45. For heavily subdivided forks
the mesh exporter estimates the cost of all patches, spheres and walls
before choosing a common sample count for degree-six seams. This only
affects display tessellation. The STEP surface uses all fitted poles.

The solver uses the original NURBS height and gradient at each contact.
It intersects three tangent planes to find the triple point and repeats
the solve on offset surfaces for the ball. The plane of each section
turns from the two ball normals to the exit wall. A smooth cubic law
changes the radius with zero end slopes. The radius is measured in
the section plane. The junction itself uses a rolling ball.

The construction accepts different curvatures, degrees, weights and
knots when the roofs are height graphs on the same rectangular footprint.
It requires a single transverse interior triple point with three distinct
exit sides. Boundary and branch sampling can miss short extra crossings.
The solver checks intermediate contact samples and subdivides matching
roof and wall spans together when a radial fit exceeds tolerance.
It rejects tangencies, local fan reversals, wall overruns and exhausted
fit budgets. Folds, multiple competing triple points, general higher
valence and arbitrary mixed concave corners are still outside this path.

At R1 the ball center is approximately (0, 0.123794, 21.081593).
The independent check samples the exchanged radii and both tangent
directions against the original roof equations.

### Current boundaries

Circular rim chains need coaxial stock with a single material interval
per layer. The ordered crossing solver accepts up to five height graphs in a
common rectangular domain with one to four consistently ordered
transverse crossings. A linked junction network can extend to ten
supporting graphs when each intermediate Boolean admits a valid partition. Extending a chain requires an existing supported graph trim
and one new roof. Sampling can miss narrow changes between stations.
Outside the separable crossing and three-roof fork cases, triple points, branches and changes in
the order of exposed surfaces are outside this construction. Closed
contours must be star-shaped about the footprint center or a resolved
interior extremum. The detached-loop fallback needs
a single Bézier span with matching XY controls, weights and degrees, or
one level roof and one single-span roof. It tries at most four isolated
extrema with disjoint axis-aligned strips. An ambiguous extremum, contact
at a strip boundary or exhausted fitting budget can prevent selection.
A crossing that forks, turns tangent, disappears or crosses an
outer boundary within the sweep needs a different decomposition. Folded
sheet pairs remain outside this solver. Equal-diameter pipe axes must
intersect. Convex planar networks support at most 32 planes
with a common radius or independent network radii. The display budget is
20,000 triangles per body. The conservative transition check may reject
a feasible but very steep change. The separate rim option requires an uncut single polygon
extrusion with at most 32 edges. The concave loft path requires 4–30
straight segments, upright axial direction cosine of at least 0.5, and
enough space for each local trim within half the estimated clearance.
The solver does not cover general concave solids.
A deep valley may be rejected if its end cap cannot be triangulated without overlap. Keep the JSON design for
editing. The workbench STEP importer does not yet reconstruct these general
multi-face solids.

## Acceptance for #178

The exchange includes 127 standard designs. Use the same commit for the native
example and the offline editor. Keep Python CAD packages outside both
build and browser environments. The browser verifier rejects installed
CAD modules and network requests. Run the independent checks in a
separate interpreter with cadquery-ocp, SciPy and NumPy.

| Requirement | Regression and expected result |
|---|---|
| Edge and chain selection | Click the highlighted `boss` rim in 3D. Four quadrants share a single persisted pick. Compare every fillet binding and the STEP bytes with native Rust before and after reopening. |
| Geometry | Measure `boss`, `bore`, `junction`, `angled-tee`, `corner`, `variable` and `rail` with independent equations. Require closed, valid solids with no detected self-intersection. |
| History | Change the width in `corner` from 40 to 46 mm, reopen with an unrelated circle before and after the rectangle, and require unchanged selection and identical resized STEP output. |
| Detached loops | Reverse the two fillets in `twin-loops` and require identical STEP output. Reject R80 on edge 600001 without changing the solid, recover at R2, then undo and redo. A saved two-loop pick must require reselection on `offset-loop`. |
| Ambiguity | At 20 mm the `junction` shoulder disappears. Transferring a `split` binding to `crown` also changes the topology. Both must request reselection and preserve revision and STEP bytes. |
| Failure and recovery | At 18 mm the shoulder collides. R3 on `angled-tee` reaches an end cap. Require diagnostics for edges 100002 and 500000 respectively. Recover with 9 mm stock radius or R1.5 saddle, undo, then redo. |

The two independent scripts cover 61 analytic or numerical comparisons
and 66 additional solids. Both checkers require one valid solid with one
closed shell. Native panel tests exercise additional sign patterns without an
editor fixture. These checks cover the listed shapes and edits. They do
not establish universal support for arbitrary solids.

### Skew notch and plinth

Identify all 21 edges from the two supporting planes, independent of STEP
face order. Check both contacts at nine stations on each of the three
spans. At 17 stations per span measure the circular section against the
edge radius and the cubic shoulder law. The carrier retains its own
radius at a mixed corner. Check both shoulder joins on each edge.

At the oblique end measure 33 rolling sections against the vertex radius.
Check 165 collar samples against the cylinder offset from the tool plane
`x = 20 + 0.1(y - 16)` and the 14 mm ledge. Compare positions and normals
at both collar seams. Require radius errors and gaps below 1e-7 mm and
tangent sine below 2e-6. Each design has 1,269 radius samples.

### Full acceptance run

Build the native exchange and offline Studio together, then run
`scripts/verify-blends.py` without a case filter. The Chromium workflow
checks both persistent and fresh pages for native loads and editor
operations. In a separate Python 3.12 environment run

```bash
python -m pip install cadquery-ocp==7.8.1.1.post1 numpy==2.3.5 scipy==1.17.0
python -I scripts/audit-blends.py target/blends178 target/acceptance
```

The independent workflow partitions the same 127 designs across workers.
Each case runs in a separate process and records the STEP digest, checker
output and exit status. Folded or linked STEP files over 2,200,000 bytes
use the bounded boundary check with up to 32 faces per compound. Compare
digests to the browser run before combining evidence. Missing exports,
missing results and nonzero exits do not count as passes. The same workers
also check the ten reordered exports against the original geometry laws.
Their reports use the `reordered-` prefix and are counted separately.

### Additional branching designs

The following three designs use the exposed regions of the original roofs
to build the junction cells. The two cycles include a bounded central roof. The
tree has one short bridge and two bridges about four times as long.

| Design | Boolean | Junctions | Exterior arms | Shared bridges |
|---|---|---:|---:|---:|
| `obtuse-loop` | Union | 3 | 3 | 3 |
| `uneven-tree` | Union | 4 | 6 | 3 |
| `pentagon-valley` | Intersection | 5 | 5 | 5 |

Each junction and arm has a distinct radius in the design. Check the
spheres and section radii to 1e-7 mm. Follow matching section midpoints
from each ball to the end of its arm. At 17 stations per fitted span,
measure a circle through both contacts and the arc midpoint. Check its
radius against the cubic law `r0 + (r1 - r0) * t² * (3 - 2t)` over the
whole arm. Require three departures per ball, two arrivals per shared
bridge and one per exterior exit. Compare both halves of every
bridge at 65 stations, with gap below 1e-7 mm and tangent sine below
2e-6. At nine stations on every rounded strip, compare both contact
heights and normals to the original quadratic roofs. Require height
error below 2e-6 mm and tangent sine below 2e-6. The native test shifts
roof 6 in the tree down by 0.035 mm. The selection must survive. Moving
the binding to `oblique-tree` must require reselection even though both
designs have the same number of arms and junctions. Reject 80 mm on the
ninth arm without changing the last valid solid. Recover at 0.65 mm and
verify undo and redo in the offline editor.

### Mixed-valence junctions

These five networks join different numbers of rounded branches at one or
more sites. Each entry in the valence column counts the arms departing
from one ball, in the order of the saved vertex radii.

| Design | Boolean | Valences | Exterior arms | Bridges |
|---|---|---|---:|---:|
| `mixed-forks` | Union | 4, 3 | 5 | 1 |
| `mixed-valleys` | Intersection | 4, 3 | 5 | 1 |
| `double-four` | Union | 4, 4 | 6 | 1 |
| `five-spoke` | Intersection | 5, 3 | 6 | 1 |
| `six-spoke` | Union | 6, 3, 3 | 8 | 2 |

The first three share the roofs at 35 + 0.0003(x² + y²) ± 0.32x
in millimetres. The upper pair intersects them at (0, 9) and the
lower roof or pair at (0, −8). Require a transverse splice at y = 0.5.
The other two designs use oblique splices and at least five distinct
directions around the central ball. During the build of `five-spoke`,
two arms of an intermediate three-way junction exit on the same wall.

Check the section radii, roof contacts and splices as above, with the
listed arm counts. Each bridge radius must occur twice and each exterior
radius once. At 65 stations along every arc from a ball into an arm,
require radial error below 1e-7 mm and tangent sine below 2e-6 against
the sphere in the STEP file. Each design must produce a single valid
solid with no detected small edges or self-intersections.

For `mixed-forks`, raise roof 8 by 0.12 mm and require an unchanged
selection. Tilting roof 6 by −0.01x preserves the four-way meeting point
but invalidates the common ball. Require an error naming roof 6 and
edge 600000. Raising that roof by 1.2 mm instead splits the junction and
requires reselection. Reject R80 at junction 1 without changing revision
or STEP bytes. Recover at R0.45, then undo and redo in offline Studio.

### Branches that curve in plan view

These designs require curved intersections in XY. Use the same ball,
section, seam, solid and roof contact tolerances as above. The valences
follow the order of the saved vertex radii.

| Design | Boolean | Valences | Exterior arms | Bridges |
|---|---|---|---:|---:|
| `curved-loop` | Union | 3, 3, 3 | 3 | 3 |
| `curved-valley` | Intersection | 3, 3, 3, 3, 3 | 5 | 5 |
| `curved-tree` | Union | 3, 3, 3, 3 | 6 | 3 |
| `curved-five` | Intersection | 5, 3 | 6 | 1 |
| `curved-six` | Union | 6, 3, 3 | 8 | 2 |

In the tree, roof 2 has degree three in U and roof 4 has a V knot at
0.35. Their rational weights differ. The independent check evaluates
each source surface on a 9 by 9 parameter grid and recovers its physical
quadratic height, including the cross term. Require a residual below
1e-8 mm at these samples. At all 14 splices, solve for equal exposed
heights between the exported contacts. Use the gradient and Hessian of
the height difference to check that the projected trim has curvature
above 1e-5 per mm and the section is normal to the trim within a sine
of 2e-6.

Shift roof 6 in the tree down by 0.035 mm and retain the binding. Reject
transfer to `uneven-tree` and an 80 mm ninth arm, then recover at 0.65 mm.
In the valley, subtract 0.0006(x² + y²) from the central roof height in
mm. This exposes it on the left stock wall near y = 10.6 mm. Require
reselection of the changed loop and preserve the revision and STEP bytes.

### Repeated crossings on the same roofs

Each design starts with the same two pairs of supporting surfaces.
In local coordinates u and v, add the following heights to the common
datum 35 + 0.0003(u² + v²) mm. Use the upper envelope for unions and
negate the offsets before taking the lower envelope for intersections.

- A and B have offsets ±0.30u.
- C and D have offsets ±0.15u + 0.0235(v² − 81).
- In the two chains, E has offset 0.0235(v² − 81) + 0.026(v² − 15.2²).
- In `repeat-offset`, lower D by 1.2 + 0.03v mm.

| Design | Boolean | Arms per ball | Exterior arms | Bridges |
|---|---|---|---:|---:|
| `repeat-four` | Union | 4, 4 | 6 | 1 |
| `repeat-inward` | Intersection | 4, 4 | 6 | 1 |
| `repeat-chain` | Union | 4, 4, 3, 3 | 8 | 3 |
| `repeat-oblique` | Intersection | 4, 4, 3, 3 | 8 | 3 |
| `repeat-offset` | Union | 3, 3, 3, 3 | 6 | 3 |

The u and v axes of `repeat-oblique` are rotated 2° about Z. The inward
pair and union chain use independent rational charts. For both chains,
A and B meet between v = −9 and 9 mm. C and D meet on two separate
branches from each end of that interval to v = ±15.2 mm. Check the
three section planes at v = 0, −12.1 and 12.1 mm in edge radius order.
In the offset design the two extra sites solve B = C = D. Both outer
bridges use B and C. Check each splice against its own perpendicular
bisector. Require both section contacts to lie within 1e-7 mm of the
expected plane and to belong to the expected pair. Check every ball
center in plan view against the corresponding sharp site within one
ball radius. Apply the same section, splice and contact tolerances as
for the other region designs.

In `repeat-four`, translate the quadratic in C and D by 0.75 mm along v.
Require a stable pick and identical STEP bytes after reopening. One
shared vertex at z = 39.56766875 mm exercises the STEP rounding boundary.
At both lower stock corners, the entire last row of each triangular
fan converges to one point. Preserve identical control points exactly.
Roundoff in the degree-six fit can otherwise turn the apex into a tiny
loop that fails the OpenCascade self-intersection check.
The roof fit uses polynomial sections sampled from the source surface.
Set their unit weights after both interpolation passes and check the
residual again on the final controls. Keep the fillets rational.
Transferring the pick to `repeat-offset` must request reselection and
preserve the last revision and STEP bytes. In `repeat-chain`, reject an
80 mm tenth arm, then recover at 0.42 mm and leave the eleventh at 0.48 mm.
Arm seven already has radius 0.42 mm. Identify the two halves of each
splice by their plane and roof pair before comparing radii.
Verify undo and redo in the offline editor.

### Longer mixed-radius networks

A split along the stock wall can end at a point other than a stock
corner. Test the outgoing tangent and sampled intersection chords at
that endpoint while constructing each sharp Boolean. A reversed fan in
an intermediate solid can otherwise make the whole network unavailable
before the fillet feature runs.

| Design | Roofs | Boolean | Arms per ball | Exterior arms | Bridges | STEP faces |
|---|---:|---|---|---:|---:|---:|
| `long-four` | 6 | Union | 4, 4, 4, 4 | 10 | 3 | 338 |
| `long-seven` | 7 | Union | 4, 4, 4, 4, 3, 3 | 12 | 5 | 404 |
| `long-inward` | 7 | Intersection | 4, 4, 4, 4, 3, 3 | 12 | 5 | 404 |

Use the same 40 mm square footprint and A–D offsets as above, with
u = x, v = y and datum 65 + 0.0003(x² + y²) mm. Let
H = 0.0235(y² − 81) + 0.03(y² − 196). E and F have offsets H ± 0.06x.
The seventh roof has offset H + 0.03(y² − 289). Negate all offsets for
the intersection.

The balls occur at y = −9, 9, −14, 14 and, for seven roofs, −17 and
17 mm. Verify the shared sections at y = 0, −11.5, 11.5, −15.5 and
15.5 mm in that order. On both seven-roof designs, reject R800 on the
last bridge without changing the revision or STEP output. Recover by
changing its radius from 0.44 to 0.39 mm. Its opposite bridge must
remain at 0.43 mm and the saved selection must survive undo and redo.

For a wider sweep use the first five, six or seven roofs, with both
Boolean signs. Rotate the local axes by 0°, 1° or 2° about Z on fixed
stock, keeping the datum unchanged. Use 11, 13 or 17 edge radii,
respectively, starting at 0.28 mm in increments of 0.01 mm. Use four,
four or six vertex radii starting at 0.15 mm in increments of 0.015 mm.
All 18 combinations should retain edge 600000 and export a solid.

### Dense seven-roof previews

The `dense-union` and `dense-inward` fixtures rotate the local axes
by 5° on the fixed square. Use the seven-roof radius schedule above,
the datum 50 + 0.0003(x² + y²) mm and the same A–D offsets. In local
coordinates define H = 0.0235(v² − 81) + 0.026(v² − 15.2²). The last
three offsets are H ± 0.03u and H + 0.03(v² − 18²). Negate all offsets
before intersection. Require six balls at v = ±9, ±15.2 and ±18 mm
before rounding, with shared sections at v = 0, ±12.1 and ±16.6 mm.

Both designs have 620 STEP faces. The initial compact preview exceeds
20,000 triangles even with four subdivisions per degree-six span.
Only if that preview exceeds the limit, retry with three subdivisions
on every degree-six span, including matching boundary curves on the
caps. Keep the circular sections and sphere rings at their previous
resolution. This affects the preview and mesh-derived measurements.
The STEP writer uses the original fitted patches. Require a closed
preview with paired edges, Euler characteristic two and at most 20,000
triangles. Reject a second overflow.

The `dense-12deg` and `dense-14deg` unions use the same roof offsets
at 12° and 14°. A sharp intermediate roof can lose a fan tip if the
last station is evaluated as p + (q − p). Spokes with different start
points can round to slightly different endpoints. Interpolating those
differences can turn a point into a short edge, which then collapses
during preview welding. Use the supplied endpoint q at the last radial
band and again at its final interpolation sample.

| Union | First affected roof | STEP faces | Preview triangles |
|---|---:|---:|---:|
| `dense-12deg` | 7 | 540 | 14,278 |
| `dense-14deg` | 3 | 560 | 14,842 |

On narrow triangular roofs, OpenCascade reported self-intersections at
the collapsed end of three 14° faces. For a single polynomial degree-six
blend span whose last column is exactly one point, distinguish tips at
stock corners from tips at intermediate cuts in the local XY chart.
At corners use the quarter turn `S(v, 1-u)`, placing the tip at u = 0.
The opposite quarter turn (u = 1) caused a self-intersection report on
the 6° shifted chain at the lower left stock corner.
OpenCascade reported interference at v = 0 on `repeat-four`,
`repeat-inward` and `tilted-center`, and at v = 1 on reordered
`repeat-four`. Elsewhere use `S(1-u, 1-v)` to place the apex at v = 0.
Both rotations preserve the oriented normal and reuse the original
control points, weights, edge curves and trim loops. The dense
fixtures check each imported face independently before the boundary pairs.

#### Half-degree samples around the fan regressions

Keep the seven roofs, zero shift, stock, radius schedule and union order
of `dense-12deg`. Change only the rotation. For the quadratic Bézier
control ordinates at each x, y in {−20, 0, 20}, use x and y for linear
terms, xy for the product, and 2x² − 400 and 2y² − 400 for the square
terms after expanding the rotated equations. Round heights to 12 decimal
places in mm. This reproduces the 12° and 14° control nets as well.

| Fixture | STEP faces | Preview triangles | Section samples |
|---|---:|---:|---:|
| `dense-11p5deg` | 540 | 14,278 | 2,788 |
| `dense-12p5deg` | 584 | 15,466 | 3,060 |
| `dense-13p5deg` | 560 | 14,842 | 2,924 |
| `dense-14p5deg` | 560 | 14,842 | 2,924 |

Require six junctions and five shared sections in each case. Check the
roof envelope, section radii, contact points and tangent directions with
the same tolerances as the integer cases. These are discrete samples.
They establish no guarantee for an interval.

At 12.5° change only the last bridge radius (edge slot 16, zero-based)
from 0.44 to 800 mm. Require an edge and junction diagnostic with no
change to the revision or STEP bytes. Recover at 0.39 mm, preserve the
binding, then undo and redo with byte-identical STEP at each state.

After the native export and Studio build described below, run

```bash
cases=(dense-{11,12,13,14}p5deg)
cargo test --locked -p forma-core split_wall_trims_survive
python -I scripts/verify-blends.py target/Blends.html target/blends178 --cases "${cases[@]}"
for model in "${cases[@]}"; do
  python -I scripts/check-folded-junctions.py --batch-size 16 --resume-dir target/occt-progress target/blends178 "$model" || exit 1
done
```

### Rotated chains near stock corners

Use the five union roofs from `repeat-chain` with polynomial charts.
Rotate the u and v axes by the listed angle about Z. In the offsets
of C, D and E replace v with v minus the listed shift, leaving the
common datum unchanged. Keep the 40 mm square stock fixed.

The standard suite includes every integer angle from 1° through 15°
with a 0.25 mm shift. The independent verifier checks the five input
quadratics against the specified rotation at nine XY stations within
1e-8 mm, then checks the exported envelope, section laws and three
bridges. The 2° and 5° cases retain their historical names. The extra
half-degree designs, reflected chain and unshifted center are separate
controls. These discrete rotations do not establish continuous coverage.

| Design | Angle | Shift (mm) | Expected sites | STEP faces |
|---|---:|---:|---|---:|
| `chain-1deg` | 1° | 0.25 | 4, 4, 3, 3 | 236 |
| `shifted-chain` | 2° | 0.25 | 4, 4, 3, 3 | 238 |
| `chain-3deg` | 3° | 0.25 | 4, 4, 3, 3 | 272 |
| `chain-4deg` | 4° | 0.25 | 4, 4, 3, 3 | 304 |
| `tilted-center` | 5° | 0 | 4, 4, 3, 3 | 304 |
| `tilted-chain` | 5° | 0.25 | 4, 4, 3, 3 | 304 |
| `chain-6deg` | 6° | 0.25 | 4, 4, 3, 3 | 304 |
| `chain-7deg` | 7° | 0.25 | 4, 4, 3, 3 | 304 |
| `chain-7p5deg` | 7.5° | 0.25 | 4, 4, 3, 3 | 306 |
| `chain-8deg` | 8° | 0.25 | 4, 4, 3, 3 | 306 |
| `chain-8p5deg` | 8.5° | 0.25 | 4, 4, 3, 3 | 308 |
| `chain-9deg` | 9° | 0.25 | 4, 4, 3, 3 | 308 |
| `chain-10deg` | 10° | 0.25 | 4, 4, 3, 3 | 308 |
| `chain-11deg` | 11° | 0.25 | 4, 4, 3, 3 | 308 |
| `chain-11p5deg` | 11.5° | 0.25 | 4, 4, 3, 3 | 308 |
| `chain-12deg` | 12° | 0.25 | 4, 4, 3, 3 | 330 |
| `chain-12p5deg` | 12.5° | 0.25 | 4, 4, 3, 3 | 330 |
| `chain-13deg` | 13° | 0.25 | 4, 4, 3, 3 | 328 |
| `chain-14deg` | 14° | 0.25 | 4, 4, 3, 3 | 328 |
| `chain-15deg` | 15° | 0.25 | 4, 4, 3, 3 | 304 |
| `mirrored-chain` | −5° | 0.25 | 4, 4, 3, 3 | 304 |

If a straight fan to a stock corner folds across its trim, the solver
tries one interior anchor and closes the gap with triangular patches.
At 3° the first sampled chord misses a reversal. Check the intersection
tangent at the junction as well. At 8° and 10° two adjacent fans can
share an anchor. Close their wall with one triangle to avoid collapsed
edges. At 10° the midpoint of a neighboring wall interval can still be
on the wrong side of the tangent. Use the midpoint of the remaining
interval after clipping, then recheck every strip during fitting.

At 11° the last strip reverses near the positive X wall. At 12° the
corresponding failure is at the negative X wall. Resolve the arm radii
before choosing the anchor. Test the usual 15% setback against the
contact curve, including a short final chord at the exit. If necessary,
clip the segment from that point to the wall against each oriented chord
and take the midpoint of the surviving interval. Reject an empty interval
and keep the strip orientation, radius and roof checks during fitting.

The contact curve can reverse even when the sharp intersection clears
the corner. Test its initial direction at both ends of a stock wall,
including an end introduced by a partition. At 8.5° a short chord near
the junction is also needed when clipping the anchor interval.

If a repeated junction still fails to fit, retry the shared partitions
at 75% and 50% of their original extent about the solved crossings.
Rebuild the adjacent cells together. Require the original ordered roof
owners and radius slots before fitting and checking the shell again.

In `chain-clearance` (9°, 1.5 mm shift) the third arm exits just
0.0593 mm from the stock corner. Changing its tip to 0.36 mm would
place a contact outside the stock. Reject that edit without changing
the saved pick, revision or STEP solid. A 0.04 mm tip fits.

Only an exterior polygon edge can use the direction towards its solved
exit to qualify a shallow crossing. Internal splices retain the original
alignment requirement. These tests do not cover arbitrary rotations.

Check the same radius and contact tolerances as above. Also sample each
degree-six roof patch on a 9 × 9 grid and require agreement with the
exposed envelope to within 1e-7 mm. Moving from `tilted-center` to
`tilted-chain` must preserve the pick. Transferring it to `shifted-chain`
must require reselection because the outer trims change stock sides.
Exercise the 80 mm rejection and 0.42 mm recovery on `tilted-chain`.

## Verification

Run from the repository root. Use a browser environment with Playwright
and Chromium and without installed CAD packages. Set CHROMIUM if needed.

```bash
cargo test --locked -p forma-core --lib -- workbench::blend workbench::tests::variable_blends workbench::tests::transverse_drilling workbench::tests::history --nocapture
cargo run --locked -p forma-core --example blend_exchange -- target/blends178
FORMA_WORKBENCH=1 bash scripts/build-studio.sh target/Blends.html
python -I scripts/verify-blends.py target/Blends.html target/blends178
```

The browser run builds each chain in order and checks native STEP bytes,
all saved edge bindings, reopen, resize,
invalid radius rollback and undo/redo. On memory-constrained runners,
add `--batch-size 6` to start fresh Chromium sessions. The report counts
sessions. Only a single-session run exercises long-session stability. In a separate environment with
cadquery-ocp, run the independent check.

```bash
python -I scripts/check-blends.py target/blends178
python -I scripts/check-folded-junctions.py target/blends178
```

For the offset cases, with d measured from the specified loop center, the
two heights are 41.6 − 0.0225d² and 40 + 0.0025d² in mm. For the twin
case the roof above the 70 mm datum has signed height
−0.00004((x² + y² + 75)² − 400x²). The two extrema lie at (±√125, 0).
The independent verifier integrates signed polar corrections to the outer
roof and measures the radius and both contact normals at nine stations on
every fitted blend patch. It requires coverage of all four quadrants of
each loop.

The independent check requires one valid solid, a small-edge and
self-intersection check, relative volume error under 1e-7, radius errors
under 1e-7 mm and tangent sine under 1e-7 for analytic cases. The
fitted surface and branch cases allow 2e-6 mm radius error and 2e-6
tangent sine. Independent volumes use section integration, the parallel
body formula for the rounded loft and projected area flux for the branch
saddles. The hollow fixture also checks the two handles in its mesh
and the contact radii of the inner and outer walls. The sample
checks do not certify arbitrary surfaces between stations.

### Linked junctions and return folds

- `linked-forks.json` uses four roof equations and one selection at 600000.
  Two triple points share a circular section at the stock midplane.
  In `network_radii`, vertices are ordered low half then high half.
  Edges 1–4 are the exterior arms, in the same half order and then
  counterclockwise from the bottom wall. Edge 5 sets the radius at the
  bridge midpoint. Both halves use the same section there with zero
  radius slope. The solver checks opposing boundary rails before removing
  the two partition walls. The common roofs must be invariant along
  the bridge axis, mirror-symmetric about the partition, or quadratic
  with a stationary section there. For example,
  `bowed-bridge.json` has a quadratic lift in both common roofs. The hidden roof is checked at sampled stations.
- `fork-chain.json` exposes three triple points on five graphs.
  The solver orders visible junctions along a common axis and puts
  each partition halfway between successive points. It retains the
  original stock midpoint for compatible two-junction bindings. For
  N ordered nodes, specify N vertex radii, N+2 exterior arm radii in
  node and wall order, then N-1 bridge radii in increasing axis order.
  Each cell must have three visible roofs. This supports chains of up
  to eight triple points, subject to visibility, fit and mesh budgets.
- In a rectangular arrangement of triple points, each cell has three
  incident arms. The solver pairs internal walls by their two roof owners
  and verifies reversed boundary curves and weights before sewing. A
  closed loop has fewer independent radii than a chain with as many nodes.
  Order junctions by row from low Y, then by increasing X. Specify exterior
  arms first in junction order, walking each cell from its bottom edge
  counterclockwise. Then specify bridges in junction order, left before
  bottom at each cell. The regression `four_forks_close_a_loop` checks
  four junctions, four exterior arms and four bridges across five roofs.
  `fork-ladder.json` joins two loops with six triple points, including
  two with three internal neighbors. It has four exterior arms and
  seven bridges. Each intervening Boolean must retain a supported surface arrangement.
  The solver searches up to 12 junctions on at most 10 roofs. Shared
  trims in this layout require stationary sections.
- When neither a chain nor a grid works, layout 3 clips a Voronoi
  polygon around each visible triple point in the stock XY plane.
  Each cell uses its three original NURBS roofs. Neighbors must agree
  on the exposed owners and reverse each shared boundary. Section
  planes stop rotating at the join so the two halves approach a common
  orientation, even when the roof slope along the bridge is nonzero.
  The two halves share a radius with zero derivative at the splice.
  The kernel compares the fitted seam poles and weights before sewing.
- `oblique-loop.json` has three oblique bridges forming a triangle.
  `oblique-tree.json` has a central triangular cell with three internal
  neighbors, six exterior arms and three bridges. In
  `oblique-double-exit.json`, two arms leave through the same stock
  side. The solver splits that side inside the intervening roof region.
  For layout 3, order
  nodes lexicographically by the triples of source face indices.
  The binding lists each cell's owners and arm indices in polygon order.
  Zero means no arm, a single occurrence means an exterior exit, and
  two occurrences identify the halves of one bridge. Supply one radius
  per positive index, followed separately by the vertex radii.
- If rectangular cells and nearest-site polygons both fail, layout 4
  follows the shared roofs. All surfaces must use the same XY controls,
  knots, degrees and weights. The kernel checks every control height
  against a common graph plus a separate affine function per roof.
  Those offsets make the active regions convex in XY. Each pair of
  incident roofs can share at most one straight trim in projection,
  even when it curves in height.
- For each bounded region, use the mean of its junctions as an interior
  point. For each boundary region, use a point on its exposed perimeter
  interval. Cut each bridge perpendicular to its XY projection at the
  midpoint. Connect both ends of that section to the corresponding
  region points, staying inside their triangles with the two junctions.
  The cells need only be star-shaped about the junction. Walk each
  polygon counterclockwise from its first source roof's point. Use the
  same exterior-first numbering and reversed seam checks as layout 3.
  A change of layout invalidates the saved selection.
- Layout 4 also handles a single three-way junction with two exits
  through one wall. This preserves an intermediate Boolean that a
  rectangular cell cannot represent.
- Layout 5 applies the same region construction when at least four
  roofs share a site. Collect every exposed roof within 1e-9 mm in
  height and merge duplicate triple solves at that site. Sort the
  resulting owner lists by source index. Preserve cyclic arm order
  and store each site once in the binding. Solve three offset tangent
  planes and check each remaining roof against the same ball center.
  Require contact residual below 1e-10 mm. The ordered circular arcs
  bound one spherical face, with the same section as each outgoing
  strip. Both inward and outward balls use the requested radius.
- Layout 6 handles region networks whose roofs have different charts
  or non-affine height differences. Evaluate each roof in physical XY
  on the same stock. Sample 128 intervals per stock side and refine
  changes of the exposed roof. Connect incident junctions by solving
  for equal height in 33 planes transverse to their projected chord.
  Reject a lost crossing, a competing roof at an interior station or
  a change in the sign of the transverse derivative. At the middle
  station, align the shared section with the XY gradient difference.
  Limit its length by the lines from each site to the roof anchor.
  Check actual roof exposure at each endpoint. Both cells must share
  the same reversed section and pass the usual fit and sewing checks.
- Layouts 4–6 require one exposed perimeter interval per boundary roof,
  unambiguous exits away from stock corners and compatible intermediate
  Booleans. Layout 6 requires single-valued height graphs and a single
  transverse branch per adjacent pair. The samples can miss narrow
  intervening regions. Repeated crossings, unrestricted folds and
  junctions requiring several balls or non-spherical transitions are
  outside this construction.
- Layout 7 handles repeated owner pairs when the earlier region
  construction cannot identify a unique incidence. Follow the exposed
  branch inward from each wall crossing and require one destination.
  For each candidate pair of sites, test all common roof pairs with
  the same transverse solve as layout 6. Require two incident trims
  for every owner at each site. Group the incidents of each roof by
  connectivity along the accepted bridges and use one anchor per
  connected region. Disconnected regions can have different perimeter
  intervals. Within a repeated owner tuple, order sites along the axis
  of greatest projected spread, preferring Y on a tie.
- The solver still requires a compatible sequence of intermediate
  Booleans, transverse sections, one boundary interval per connected
  region and a single common ball per site. Fitting can subdivide each
  arm into up to 32 spans. A fold back through a section plane or a
  competing roof can still prevent construction.
- The blend STEP writer checks adjacent vertex bins when a coordinate
  lies within 1e-10 mm of a bin boundary. Neighboring entries must be
  within 1e-10 mm in 3D. The full reversed rail comparison, including
  weights, still uses 1e-9.
- One roof triple can contribute multiple sites. Start the tangent-plane
  solve at the center, then at the remaining eight points of a 3 by 3
  grid of cell centers. Merge solutions within 1e-7 mm for the same
  triple. A clipped polygon uses its own solved site. In `twin-forks`
  the common term is 30 + (x² + y²)/200. Add −0.4y, +0.4y and
  x²/100 − 1 respectively. The center is singular, but both transverse
  roots lie inside the stock. The third surface exits twice on each
  outer X wall. In `twin-valleys` reverse those additions and exchange
  the axes. Each fixture uses one five-edge network.
- Discovery is bounded. Narrow basins may be missed and each detected
  site still needs a compatible clipped cell. Visibility
  is sampled on triangles from the node to each wall. An unexpected exposed
  roof, a grazing arm, an ambiguous corner or an unmatched seam can
  prevent selection. A valid graph may require a different partition.
  Polygonal routing retains the existing roof, node and display budgets.
- `return-fold.json` uses a rational profile extruded along Y. X reverses
  twice, so the profile cannot be evaluated as a single height over XY.
  Select 400000 and supply one edge radius per sharp crease in increasing
  U order, with an empty vertex list. Normal offsets locate both contacts.
  Homogeneous subdivision preserves the original spans and circular
  inserts use rational quadratics. The profile can reverse in both X and Z.
  At each evaluated station the solver checks the input and trimmed
  spans for strict order along a common direction in the XZ plane.
  Where a single projection fails, it checks local orders and separation
  of nonadjacent control boxes, retrying with one midpoint subdivision.
  The fallback checks up to 128 spans after subdivision. This remains a
  sampled check along V.
- `smooth-fold.json` adds smooth U knots at 0.14 and 0.84 to a warped
  rational sheet with two sharp creases. The solver inserts knots on
  a working copy to extract Bézier spans. The saved net and knot vector
  stay in the authored basis. Smooth subdivisions consume no radius and
  do not change the crease selection. Both contacts must still fit in
  the spans adjacent to each crease. In Studio, select Return fold and
  enable Individual crease radii to edit them in increasing U order.
  The cubic Rust test also exercises simple and double knots with
  15 authored rows and 22 rows in the internal decomposition.
- `warped-fold.json` varies both crease positions and slopes over one
  transverse rational span. The Y controls and relative column weights
  must be common across the profile. Trim each station in its XZ plane
  and refine degree-six strips together to a sampled 1e-9 fit tolerance.
  Radii refer to these sections. The selected creases must keep their
  order and turning signs throughout the sheet.
- `multispan-fold.json` adds an interior transverse knot at V = 0.4.
  The station solver contracts the rational basis at each V and
  splits the surface fit at every distinct knot. Interior knots must
  preserve at least first-derivative continuity across the sheet.
- The panel solver handles all-inward higher-valence fans by reversing
  the local offset problem and the resulting orientation. The Rust
  regression joins 4, 5 and 7 inward edges to trivalent saddles with
  different edge radii. A separate four-way test joins two opposite valleys
  and two ridges. The tensor saddle requires matching projected cylinder
  sections and transverse tangents parallel to each incident generator.
  A second four-way case ends one valley against a pair of convex
  end planes at each end. Two rolling sections must meet on the same
  sphere at the valley bisector. The opposing end may be trivalent.
  In that case both pieces share a single cap plane and the split
  continues along the cylinder without adding a spherical ridge.
  The complementary case joins a ridge to three inward edges at
  each end in an open pocket. Solve in the reversed normal frame,
  restore the orientation of both collars and use inward spherical
  triangles. The Rust test checks the sewn mesh, volume and rejection
  of excessive radii. Incompatible cap pairs are rejected. Clearance uses the larger of
  plane distance and distance to the enclosing box of each unrelated
  finite panel, both conservative lower bounds on panel distance.
  Other mixed higher-valence sign patterns remain unsupported.

Run `python -I scripts/check-folded-junctions.py target/blends178` after
the exchange example, with cadquery-ocp, NumPy and SciPy installed.
It measures the folded and linked fixtures independently. The
four-way panel geometry is covered separately by Rust kernel tests.
These cases do not establish support for arbitrary branch graphs or
unrestricted folded surfaces.

### Bounded intersection checks

For a dense export, run the independent verifier in a separate Python
environment with cadquery-ocp, SciPy and NumPy. Select one model per
invocation to release native allocations between models.

```bash
python -I scripts/test-folded-verification.py
python -I scripts/check-folded-junctions.py --batch-size 16 --resume-dir target/occt-progress target/blends178 dense-14deg
python -I scripts/check-folded-junctions.py --batch-size 16 --resume-dir target/occt-progress target/blends178 dense-12deg
```

Without the option the checker runs OpenCascade's original whole-solid
operation. With the option it still requires one solid, checks its topology
and small edges, and tests each face individually. It bounds the original
surfaces, edges and vertices without triangulation, expanding each box
by the maximum local tolerance plus OpenCascade's confusion tolerance.

Each unordered pair belongs to one block above or on the diagonal. Only
disjoint boxes are excluded. The remaining pairs, including pairs sharing
edges or vertices, are checked in compounds of the original faces. The
limit controls faces per compound. A smaller value can reduce
peak memory at the cost of more calls. The verifier stores one box per
face and one batch at a time. An individual difficult intersection can
still be expensive. Require successful process exit and the geometry
measurements after the pair summary. A partial log is inconclusive.

The optional `--resume-dir` must be a trusted local directory. The checker
atomically records the last successful batch. Rerunning the same command
checks the topology and individual faces again, verifies the saved batch
sequence and resumes the pair checks. The checkpoint key includes the
STEP bytes, checker source, OCP version and batch size. Omit this option
for an independent clean run. An incomplete batch is always retried.

The candidate count is unique even when a compound rechecks some pairs.
With cadquery-ocp 7.8.1.1 and a 16-face limit, the 14° model has 11,438
candidates among 156,520 pairs. The 12° model has 7,701 among 145,530.
The regression includes a cavity penetrating its stock wall. All faces
are individually valid, but both the original and bounded checks must
reject the crossing. This checks boundary interference. It cannot establish
shell containment or equivalence to every OpenCascade operation.

### Fold parity regression

After generating native references and offline Studio as described in
[the session guide](blend-browser-session.md), exercise both page lifetimes.

```bash
python -I scripts/verify-blends.py target/Blends.html target/blends178 \
  --session-log target/fold-edits.jsonl \
  --cases smooth-fold return-fold warped-fold multispan-fold linked-forks mixed
python -I scripts/verify-blends.py target/Blends.html target/blends178 \
  --session-log target/fold-loads.jsonl --load-only \
  --cases smooth-fold return-fold warped-fold multispan-fold linked-forks mixed
```

For `smooth-fold`, the verifier also rejects an 80 mm radius and checks
revision, rollback, recovery, undo and redo. The independent STEP check
expects seven strips per band, including circular sections of 1.3 and
2.1 mm. It requires a gap below 1e-7 mm, tangent sine below 2e-6 and
radius and source errors below 2e-6 mm at the sampled stations.

The quadratic weight normalization now uses a square root for the middle
pole. On Linux, the general power function previously produced a different
last-bit rounding from WASM on `multispan-fold`. Regenerate native STEP
references with the tested revision. Browser comparisons use exact bytes.

## Section and member edits

### Folded and branching trims

For an overhanging section the kernel works in the YZ plane at each
longitudinal station. It intersects parametric curve offsets, splits
the rational curves at the contact parameters and fits strips between
stations. The outward normal can point below the XY plane. **Folded left
rim**, **Folded right rim** and **Folded intersection** can be selected
separately. Use fitted Boolean mode for the intersection.

On a saddle, pick each outgoing **Branch** separately. The two flanks
have the same tangent plane at the common vertex. At a double root,
the faces touch without exchanging sides in one direction. Only the
two outgoing creases have selectable **Tangent trim** handles. There
is no extra edge along the smooth contact. The radius law starts at
the vertex and ends at the outside wall. The limiting circle has a
finite radius and zero angular extent. The four retained quadrants use
the same contact curves as the rounded strips. The solver checks the
orientation of sampled cells and rejects overlaps.

A folded section may change direction in height as well as width. The
kernel splits the Bernstein curves and checks for common monotone
projections on adjacent pieces and separating directions on distant
pieces. This test includes the longitudinal control rows. If it cannot
establish that the untrimmed section is simple it declines the fold.

For more general networks, use fitted union or intersection with a common
spline chart. The solver detects shared roots of entire sections and
follows the remaining roots through the chart. At a repeated root the
new edge list excludes the smooth contact. If neither branch follows a
parameter line, the solver locates the saddle by solving for zero gradient
and checking the height difference and the Hessian. Each branch between
two junctions or between a junction and the wall has its own pick.
The section solver intersects normal offsets on the two actual flanks.
The four boundary curves of each cell interpolate its projection, which
is then lifted onto the retained roof. The kernel checks for reversed
cells, wrong owners, overlapping contacts and fitting error.

### Editing individual network members

After a uniform convex network or a prism with a common rim radius, add another fillet to the resulting body
and select a highlighted edge. Additional edits can be made in any
order. The original network sets the vertex ball radius. An override
sets the middle third of the edge, with cubic ramps to the two balls.
An optional second radius varies the middle third between the two
values. Each third interpolates its end values using 3t² − 2t³, so the
radius derivative is zero at each join. Every transverse section is a
rational circular arc, with tangency to both supporting planes.

On a polygon prism an upright override sets its entire radius, which
must be at least the rim radius. Upper and lower straight edges have
independent overrides with the same cubic ramps into the rim corners.
The selected edges retain the original incident supports. A consumed
member disappears from the list. Edit its existing feature to change it.

Choose **Independent corners** on orthogonal stock to carry each
constant radius to the corner itself. This option is separate from the
rolling-ball network above. Start with a default radius, then select
**Independent edge** on the result for each override. On a variable
member the two radii apply at the ends of its run. The corner patches
use two rational quarter turns and match the tangent plane of each
incident cylinder. A reentrant upright produces an extra planar arc at
the cap. End sections are shared with the edge strips even when adjoining
corners choose different polar axes. No common vertex sphere is required.

### Limits and regression checks

YZ sections require one transverse Bernstein span, equal weights down
each column, strictly increasing X controls and a simple section. The
longitudinal charts may have different degrees, X controls and smooth
knots. In that case the radius law follows normalized physical X. Invert
each chart separately and fit over the union of knot stations, with a
limit of 32 fitted intervals. A full-multiplicity interior knot is a
crease and requires separate handling. The original matching single-span
charts retain their common parameter and sampling order. The fitted
intersection requires one transverse crossing. The XZ return folds
above retain their own crease picks and smooth U knots.

The branching solver needs a shared rectangular single-span chart with
matching XY controls and weights. It handles two ordered families with
four arms at each simple interior saddle. Repeated section roots can
reach the spline degree. Detached cycles, cusps and unrestricted valence
remain open. The independent corner path requires orthogonal stock,
three edges per vertex and a support grid of at most 32,768 points.

Use the normal exchange and browser commands above. The twelve recovered
cases include `mixed-members`, `saddle-fork`, `independent-notch` and
`section-return`. These have different geometry from `mixed`, `fork`,
`notch` and `return-fold`. Keep both sets of references when comparing
volumes and contacts in `scripts/check-blends.py`.
