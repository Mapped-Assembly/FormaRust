# Selecting and regenerating edge blends

In Studio, open one of the [35 editable designs](../fixtures/blends178).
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
| network | Loft from 40 × 30 to 30 × 20 mm over 20 mm. Round all twelve edges by 2 mm. Expect six planar flanks, twelve cylindrical strips and eight spherical corners. |
| crown | Intersect two doubly curved cubic-by-quadratic roofs. Section radii run from 2 to 4 mm. |
| trough | Union the same two curved supports. The 2–4 mm blend adds material. |
| tee | A branch of radius 5 mm meets a 12 mm radius trunk. The rolling ball radius is 2 mm. |
| cross | A branch passes through the trunk. Both saddles share one 2 mm law. |
| passage | Cut a smaller connected tee from the outer tee, then round the outside and the bore. The 2 mm wall terminates in three annular ports. |
| equal-tee | Two perpendicular cylinders of radius 12 mm meet at the middle of a 50 mm trunk. The 2 mm saddle terminates at two tangent points. |
| angled-tee | Tilt the same tee to 60°. The longer contact reaches 14√3 mm along the trunk. A 3 mm radius overruns the 25 mm clearance. |
| equal-cross | Extend the same branch through both sides of the trunk. All four half-ellipse contacts meet at the tangent points. |
| reentrant | Extrude an L by 16 mm. Round the upright edges by 4 mm and the rims by 2 mm, including the concave corner. A 5 mm rim must fail. |
| loop | Union two quadratic roofs over a 40 mm square. Round their closed circular intersection with a 2 mm section radius. |
| split | Round two disconnected crossings by 2 and 3 mm. Reversing selection order preserves the STEP geometry. |
| fold | A quintic reverses in Y while rising from 10 to 30 mm. Round the left rim from 1.5 to 2.5 mm and the right rim at 2 mm. |
| fold-contact | Intersect the same overhang with a second roof in a union. Round the interior contact at 2 mm. |
| fork | The union of z = 20 ± xy/80 on a 40 × 30 mm rectangle has four branches. Use 2, 3, 1.5 and 2.5 mm in −X, +X, −Y and +Y order. |
| pinch | Intersect z = 20 ± 0.0006 x²y on the same rectangle. The 2 and 3 mm trims collapse at the tangent line x = 0. |
| loft-all | Override every edge of the rotated tapered loft with 12 different values from 1.25 to 2.625 mm. Check all three runs per edge against the original supporting planes. |
| mixed | Apply a 2 mm network to a 40 × 30 × 20 mm block. Five individual overrides include a 1.5 to 2.5 mm law and three different edge radii around one vertex. |
| mixed-l | Change one convex and one concave upright to 5 and 3 mm and the two long straight rim runs to 3 and 1.5 mm. |
| return-fold | Round both rims on a section with a backward Y run and a height maximum at v = 5/6. |
| river | Two vertical creases cross a parabola at x = ±8 mm. Seven spans get independent 2 mm blends. |
| weave | Follow both parabolas x = y²/100 and y = x²/100 into a common saddle. Neither is a parameter line. |
| quartic | Round the two creases on the union of z = 20 ± 10⁻⁶ x⁴y. The sheets touch to fourth order along x = 0. |
| notch | Remove the upper positive octant of a 48 × 40 × 30 mm block. Six overrides on 21 edges include three different constant radii at one corner. |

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
distance. For a closed trim the kernel samples rays from the footprint
center, with the start radius on +X and the end radius on −X. The cosine
law closes smoothly. Each crossing is addressed by sweep direction,
crossing count, position in the ordered list and source IDs. The solver
rebuilds all trim setbacks together. A change to the number of crossings
invalidates a saved pick.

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

Use **Uprights and rims** on a straight polygon extrusion, including
concave profiles. The main radius rounds the upright edges. Enable
**Separate rim radius** to set a smaller radius on the top and bottom
edges. In version 1 design JSON the target is `400001`, `radius` is the
upright radius and `end_radius` is the rim radius. The kernel validates
the inward offset before sewing the planar caps, cylinder strips and
toroidal corners. At equal radii the convex corners become spheres.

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

After the network operation, add another fillet to the resulting body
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

### Selection and recovery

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

- Circular chains use the ordered directions of the radius/height contour
  and the selected junction.
- Box corners use the three local side choices. Other prism corners use
  the cap and the two incident base directions.
- Spline rails use the longitudinal axis and transverse side. A trimmed
  roof also records the retained source face, or both faces for a seam.
- A branch saves both owners, direction, span, crossing counts and
  multiplicities. An independent corner edge saves the ordered support
  levels and adjacent wall directions. Changes to that graph require reselection.
- Existing edge picks use normalized local endpoints and the edge count.
  Edge zero keeps its original all-axial behavior.

Missing or ambiguous references fail the transaction. Change the target
in the inspector to reselect it. Model clients can replace the feature
with a new pick and omit the old reference. For a topology-changing edit,
submit the revised nodes and replacement pick together in one load.
The last committed geometry remains available after a failed preview or
commit. Unrelated node order does not participate in the key. This is
conservative geometric matching. Some edits
that move individual features will require a new selection.

### Current boundaries

Circular rim chains need coaxial stock with a single material interval
per layer. The freeform solver accepts two height graphs in a common
rectangular domain with one to four consistently ordered transverse
crossings. Closed contours must be star-shaped about the footprint
center. The folded path accepts a single Bernstein span per direction,
common X stations, separable weights, a simple section and one transverse
crossing. The branch network solver accepts rectangular single-span
charts with matching XY controls and weights. Its graph must admit two
ordered families of transverse spans, with four arms at each simple
interior saddle. Repeated section roots are supported up to the spline
degree. Closed branch cycles disconnected from the boundary, cusps and
arbitrary valence are outside this method. Root tracing and surface
fitting use sampled checks.

Equal-diameter pipe axes must intersect. The rolling-ball and prism
options support convex planar stock with up to 32 planes and straight
single-loop extrusions with up to 32 sides. The independent corner
option accepts orthogonal layered stock with three edges per vertex,
simple planar boundaries and a support grid of at most 32,768 points.
Non-orthogonal reentrant networks and vertices of higher valence with
independent radii remain open under #178. All methods retain the
workbench mesh limits.
Keep the JSON design for
editing. The workbench STEP importer does not yet reconstruct these general
multi-face solids.

## Verification

Run from the repository root. Use a browser environment with Playwright
and Chromium and without installed CAD packages. Set CHROMIUM if needed.

```bash
cargo test --locked -p forma-core --lib -- workbench::blend workbench::tests::variable_blends workbench::tests::transverse_drilling workbench::tests::history --nocapture
cargo run --locked -p forma-core --example blend_exchange -- target/blends178
bash scripts/build-browser.sh
FORMA_WORKBENCH=1 node bindings/studio/build.mjs target/Blends.html
python -I scripts/verify-blends.py target/Blends.html target/blends178
```

The browser run builds each chain in order and checks native STEP bytes,
all saved edge bindings, reopen, resize,
invalid radius rollback and undo/redo. In a separate environment with
cadquery-ocp, run the independent check.

```bash
python -I scripts/check-blends.py target/blends178
```

The independent check requires one valid solid, a small-edge and
self-intersection check, relative volume error under 1e-7, radius errors
under 1e-7 mm and tangent sine under 1e-7 for analytic cases. The
fitted surface and branch cases allow 2e-6 mm radius error and 2e-6
tangent sine. Independent volumes use section integration, the parallel
body formula for the rounded loft and projected area flux for the branch
saddles. The hollow fixture also checks the two handles in its mesh
and the contact radii of the inner and outer walls. The new network references integrate the sharp polynomial roofs and the
changes to their transverse sections. The notch check uses a signed
volume correction for each straight run and each three-edge corner.
The sample checks do not certify arbitrary surfaces between stations.
