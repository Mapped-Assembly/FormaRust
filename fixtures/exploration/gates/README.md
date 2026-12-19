# Three-channel exposure mask

Open the blue gate, then amber, then blue again. Hold each shutter against its stop for 0.5 s and release it completely before the next exposure. The red reference gate remains available for probing. All three apertures stay covered during short probes.

Each shutter slides 1 mm above a fixed mask. Apertures are physical through holes measured along X and Y. A narrow ram presses an outer edge of each shutter so the ram stays outside the beam along Z. The model represents exposure by mechanical clearance only.

| Gate | Aperture (mm) | Travel direction | Initial gap (mm) | Probe command (mm) | Travel to stop (mm) | Full command (mm) |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| Blue | 6 × 20 | +X | 3 | 6 | 13 | 17.5 |
| Amber | 12 × 8 | +Y | 4 | 7 | 17 | 22.5 |
| Red | 4 × 14 | −X | 5 | 8 | 12 | 18.5 |

The guides carry the weight of the assemblies, modeled with zero gravity. Each 0.15 kg shutter has a 250 N/m return spring and 14 N·s/m viscous damping. Ram mass includes the carriage. A full command includes 1.5 mm of overtravel to maintain contact through servo compliance. Work guards check ram contact, stop contact and absolute shutter position. MJCF uses SI units. JSON coordinates are in millimeters.
