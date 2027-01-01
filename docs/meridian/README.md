# Meridian

[Open Meridian in your browser](https://isayahc.github.io/projects/meridian.html) · [Download the offline instrument](Meridian.html?raw=true) · [Inspect the simplified 3D model](preview.md) · [Back to FormaRust](../../readme.md)

To run Meridian offline, download the HTML file and open it in your browser. The file includes the FormaRust WebAssembly CAD kernel, the Workbench renderer and MuJoCo 4.1.0. It runs locally without a server.

## Try it

| Control | What changes |
| --- | --- |
| **M** or **Power** | Cuts or restores motor torque. With power off, gravity, inertia and bearing drag still act on the rings. |
| **Space** or **Pause** | Stops or resumes simulation time. |
| **R** or **Reverse** | Reverses the powered drive. |
| Select a dial | Holds that hinge relative to its parent. Select it again to release it. |
| Drag or scroll | Changes the view without moving the mechanism. |
| **Design & export** | Changes the ecliptic tilt or globe radius and rebuilds the CAD at the starting pose. |

Select a part to export its Workbench document. Clear the selection to export the full collection. **Export STEP** saves the assembly at its starting pose. **How the mechanism works** also offers the MuJoCo dynamics XML.

## How the rings move

The pedestal and outer frame hold 115 solids fixed. Four nested hinges carry the remaining 149. The ivory moon rides on the lunar ring. The gold star on the blue globe makes its separate spin visible.

| Joint | Parent | Nominal speed at 1× |
| --- | --- | ---: |
| Ecliptic | Fixed frame | +3 rpm |
| Solstice | Ecliptic | −6 rpm |
| Lunar | Solstice | +9 rpm |
| Globe | Lunar | −15 rpm |

The hinge axes come from opposing CAD pins. MuJoCo advances the coupled bodies at 240 steps per simulated second. The model uses ideal hinges and estimated mass properties. It omits contact forces and bearing wear. The rates illustrate the mechanism and have no astronomical calibration.

## Working on the brake challenge

Use the local file `docs/meridian/Meridian.html` from the checkout. Work on a copy. The readable scripts and the embedded binary payloads share the same file.

- Search for `const Meridian=` and `class Drive` to find the controller. The lunar joint has index 2. Its angle and velocity are relative to the solstice ring.
- `Drive.step` writes motor commands into `data.ctrl` before each MuJoCo step. Apply bounded torque here and keep the other drives enabled. The existing dial hold provides a useful comparison.
- Measure elapsed simulation time with `data.time`. Use `data.qpos[2]` and `data.qvel[2]` for the unwrapped angle in radians and velocity in radians per second. The display wraps at 360°.
- Run both trials from reset. Give each drive time to reach its requested speed, record the speed at braking and state what counts as stopped. Check that releasing the brake lets the drive resume.

The [animation](Meridian.webp) records one cycle at 1.6× from a fixed camera. The [interactive instrument](https://isayahc.github.io/projects/meridian.html) starts at 1×. The bundled CAD kernel was built from [FormaRust e00b020](https://github.com/Mapped-Assembly/FormaRust/tree/e00b0200c42a9f610fccb3b101e639f13f20ca23). The HTML contains the license notices for FormaRust, MuJoCo, DM Sans and Cormorant Garamond.
