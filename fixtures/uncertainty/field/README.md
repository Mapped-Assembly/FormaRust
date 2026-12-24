# Emergency dewatering pump base

A field crew must build a two-point mount for a temporary pump after a flood. A corner post carries the pump head. The second bearing can use either a short, broad foot on an eastern pad or a longer, narrow foot on a northern pad. The crew has both feet but only one 40 × 40 × 10 mm steel sole plate. The fixture models placement of the bearing surfaces. Bolting, pump operation and structural load testing are outside its scope.

The plate slides on two perpendicular guides. A jack pushes it 30 mm against one of two fixed abutments. The jacks can only push, and the plate leaves the other jack's path. A separate press seats the head on the post. Each foot has its own press and bears directly on the deployed plate. The head and foot slides are counterbalanced, modeled by omitting gravity. Slide friction retains the parts after retraction. All presses take up 5 mm of clearance and command 1.5 mm of overtravel. The checks require contact at both the ram and the bearing surface, then verify the released position.

After the first complete press cycle, one of the two foot presses loses power. Seating the head first keeps both options open.

| Lost press | Remaining work after seating the head |
| --- | --- |
| bed_short | Push north, then bed the long foot. |
| bed_long | Push east, then bed the short foot. |

Deploying the plate first can still succeed if the matching press survives. If it fails, the available foot has no support under it. There is no return jack or spare plate. Removing the plate altogether leaves the head press usable but prevents either build. A failed force or position check indicates an unverified placement, distinct from running out of feasible construction choices.
