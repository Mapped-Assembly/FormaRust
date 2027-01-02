"""Independent SI winch oracle for #433. No Forma or engine dependencies."""
import json
from math import exp, log
from typing import NamedTuple


class State(NamedTuple):
    """Winding A, motor rad/s, lift m, temperature rise K and integrated work J."""

    current: float = 0.
    speed: float = 0.
    height: float = 0.
    rise: float = 0.
    source: float = 0.
    losses: float = 0.


def steady(mass: float = 20., ratio: float = 20., resistance: float = .2) -> dict[str, float]:
    """Solve static torque balance then Kirchhoff's voltage equation."""
    arm = .05 / ratio
    current = mass * 9.81 * arm / .1
    bus = 24 - resistance * current
    return dict(amps=current, volts=bus, velocity=arm * (bus - .4 * current) / .1)


def trajectory(cut: bool, hz: int = 10000) -> dict[str, dict[str, float]]:
    """Integrate the taut, inextensible reduction by RK4, splitting at unplug."""
    if hz <= 0 or hz % 1000:
        raise ValueError("require whole steps per ms")
    arm = .05 / 20
    inertia = .002 + 20 * arm**2
    weight = 20 * 9.81
    dt = 1 / hz
    state = State()
    samples = {}

    def rate(s: State, live: bool) -> State:
        """Freewheel through an ideal diode until winding current reaches zero."""
        i, w, _, temp, _, _ = s
        i = max(0., i)
        battery = i if live else 0.
        resistance = .4 * (1 + .00393 * temp)
        heat = resistance * i**2
        di = (24 * live - .2 * battery - resistance * i - .1 * w) / .012
        if not live and i == 0:
            di = 0.
        drag = .0004 * w
        return State(di, (.1 * i - weight * arm - drag) / inertia, arm * w,
                     (heat - .8 * temp) / 100, 24 * battery,
                     .2 * battery**2 + drag * w + .8 * temp)

    def add(s: State, k: State, scale: float) -> State:
        """Advance one trial stage."""
        return State(*(a + b * scale for a, b in zip(s, k)))

    for tick in range(1, (1200 if cut else 4000) * hz // 1000 + 1):
        live = not cut or tick <= hz
        a = rate(state, live)
        b = rate(add(state, a, dt/2), live)
        c = rate(add(state, b, dt/2), live)
        d = rate(add(state, c, dt), live)
        state = add(state, State(*(p+2*q+2*r+s for p, q, r, s in zip(a,b,c,d))), dt/6)
        if not live and state.current < 0:
            state = state._replace(current=0.)
        if tick % (hz // 1000):
            continue
        ms = tick * 1000 // hz
        if ms in (1, 10, 50, 100, 500, 1000, 1001, 1002, 1005, 1050, 1200, 4000):
            i, w, h, temp, work, lost = state
            stored = .006*i*i + inertia*w*w/2 + weight*h + 100*temp
            samples[str(ms)] = dict(amps=i, source_amps=i if live else 0.,
                                    velocity=w*arm, height=h, rise=temp, work=work,
                                    losses=lost, stored=stored)
    return samples


def locked(seconds: float, limit: float) -> dict[str, float]:
    """Cold blocked rotor. Return prospective dose with interruption disabled."""
    # Winding current before limiting is 40(1-exp(-t/0.02)).
    t = min(seconds, -.02 * log(1-limit/40))
    ramp = 1600 * (t - .04*(1-exp(-t/.02)) + .01*(1-exp(-2*t/.02)))
    # Ideal PWM buck at the clamp, solve Ibus*(24-.2*Ibus)=.4*Ilim^2.
    supply = 60 - (3600 - 2*limit**2)**.5
    return dict(dose=ramp + supply**2 * (seconds - t), clamp_bus=supply)


def fuse_trip(limit: float) -> float:
    """Find first threshold crossing in seconds, or -1 for no trip by 300 ms."""
    lo, hi = 0., .3
    if locked(hi, limit)["dose"] < 100:
        return -1.
    for _ in range(50):
        mid = (lo + hi) / 2
        if locked(mid, limit)["dose"] < 100:
            lo = mid
        else:
            hi = mid
    return hi


def heat_cycle(cooling: float, first_trip: bool = False) -> float:
    """Exact winding rise for a regulated 10 A / zero current thermal bench."""
    elapsed = rise = 0.
    for _ in range(6):
        for amps, seconds in ((10, 30), (0, 10)):
            watts = .4 * amps**2
            net = cooling - .00393 * watts
            before = rise
            rise = watts/net + (rise - watts/net)*exp(-seconds*net/100)
            if first_trip and rise >= 25:
                return elapsed - 100/net * log((25 - watts/net)/(before - watts/net))
            elapsed += seconds
    return -1. if first_trip else rise


def targets() -> dict[str, object]:
    """Return numeric witnesses for each isolated qualification run."""
    return dict(nominal=steady(), light=steady(10), heavy=steady(30),
                weak=steady(resistance=.6), fast=steady(ratio=10), slow=steady(ratio=30),
                lift=trajectory(False), unplug=trajectory(True),
                short=locked(.05, 35), sustained=locked(.3, 35), limited=locked(.3, 12),
                fuse_s=fuse_trip(35), thermal_s=heat_cycle(.8, True),
                warm=heat_cycle(.8), cooled=heat_cycle(3.))


if __name__ == "__main__":
    print(json.dumps(targets(), indent=2, allow_nan=False))
