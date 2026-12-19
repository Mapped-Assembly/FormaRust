# Dubbing booth console

An operator signals the performer with the amber side bar, opens the teal talkback key for a short direction, then gives the cue again. Hold each key against its seat for 0.5 s, release fully and let it return before the next press. The red monitor mute strip on the roof can be probed but is unnecessary for this sequence. The simulation models key motion and contact only. It produces no audio or light.

The console has three perpendicular faces. Each guided ram starts clear of its key. Positive commands move the side ram right, the front ram away from the operator and the upper ram down. All distances below are in millimetres.

| Control | Direction | Initial gap | Probe command | Travel to seat | Full command |
| --- | --- | ---: | ---: | ---: | ---: |
| Cue bar | +X | 4 | 7 | 12 | 17.5 |
| Talkback key | +Y | 5 | 8 | 16 | 22.5 |
| Mute strip | −Z | 3 | 6 | 14 | 18.5 |

The model assumes gravity compensation and ideal linear guides. Each 0.15 kg key returns on a 250 N/m spring with 15 N·s/m damping. A probe advances 3 mm beyond the initial gap, leaving the key clear of its seat. At full command, 1.5 mm of excess ram travel loads the compliant servo against the fixed seat. The work guards check pad and seat contact forces and the absolute key centre position. Zero command withdraws the ram and lets the spring restore the initial gap.
