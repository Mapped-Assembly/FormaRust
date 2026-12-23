"""Read the exported blends in isolated Open CASCADE and compare analytic references."""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
from typing import Any, Iterator

from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Check
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GeomAbs import GeomAbs_BSplineSurface, GeomAbs_Plane, GeomAbs_Sphere
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt, gp_Vec

CASES = ("rational-fork", "fork", "notch", "plinth", "cross-crest", "cross-valley", "terrace", "duo", "boss", "variable", "bore", "junction", "corner", "rail",
         "oblique", "ring-chain", "rail-chain", "ridge", "valley",
         "network", "mixed", "pyramid", "tapered-l", "three-roofs", "crown", "trough", "tee", "cross", "passage",
         "equal-tee", "equal-cross", "angled-tee", "reentrant", "asymmetric", "loop", "split")
TOL = 1e-7


def quadrature() -> Iterator[tuple[float, float]]:
    """Return Gauss-Legendre nodes and weights on [0, 1]."""
    order = 24
    for j in range(order):
        x = math.cos(math.pi * (j + .75) / (order + .5))
        for _ in range(8):
            a, b = 1., x
            for k in range(2, order+1):
                a, b = b, ((2*k-1)*x*b-(k-1)*a)/k
            derivative = order*(a-x*b)/(1-x*x)
            x -= b/derivative
        yield (1+x)/2, 1/((1-x*x)*derivative**2)


def branch_volume(main: float, arm: float, count: int) -> float:
    """Integrate x times projected area over the ports and saddle.

    Remove the elliptical footprint on the main cylinder. Integrate the
    rolling surface directly on ball directions, independent of STEP.
    """
    ball = 2.
    k = (arm+ball)/(main+ball)
    ay, az = k*main, arm+ball
    delta = math.pi*arm*arm*30
    nodes = list(quadrature())
    for t, w in nodes:
        theta = math.pi*t/2
        c, s = math.cos(theta), math.sin(theta)
        w *= 2*math.pi
        delta -= w*ay*az*c*c*math.sqrt(main*main-(ay*s)**2)
        h = math.sqrt(1-(k*c)**2)
        n, b = gp_Vec(h, k*c, 0), gp_Vec(0, c, s)
        dn, db = gp_Vec(k*k*c*s/h, -k*s, 0), gp_Vec(0, -s, c)
        center_rate = gp_Vec((main+ball)*dn.X(), -az*s, az*c)
        for u, weight in nodes:
            direction = n.Scaled(1-u).Added(b.Scaled(u))
            normal = direction.Normalized()
            scale = -ball/direction.Magnitude()
            dv = dn.Scaled(1-u).Added(db.Scaled(u))
            du = b.Subtracted(n)
            a = dv.Subtracted(normal.Scaled(normal.Dot(dv))).Scaled(scale).Added(center_rate)
            d = du.Subtracted(normal.Scaled(normal.Dot(du))).Scaled(scale)
            delta += w*weight*((main+ball)*h-ball*normal.X())*a.Crossed(d).X()
    return math.pi*main**2*50+count*delta


def angled_volume(angle: float) -> float:
    """Use radial flux from the axes' intersection over the trimmed union.

    Start with both complete cylinders. Each half ellipse removes a
    strip from each cylinder, whose area follows by integrating its
    sinusoidal axial length. Add the flux over the rolling-ball envelope
    by integrating the unit contact directions between the two normals.
    """
    radius, ball = 12., 2.
    inflated = radius+ball
    total = math.pi*radius**2*(50+30)
    nodes = list(quadrature())
    sn, cs = math.sin(angle), math.cos(angle)
    for side in (-1, 1):
        reach = inflated*(1+side*cs)/sn
        total -= 4*radius*radius*reach/3
        for t, w in nodes:
            s, c = math.sin(math.pi*t), math.cos(math.pi*t)
            center = gp_Vec(inflated*s, inflated*c, side*reach*s)
            rate = gp_Vec(inflated*c, -inflated*s, side*reach*c)
            n, b = gp_Vec(s, c, 0), gp_Vec(-side*cs*s, c, side*sn*s)
            dn, db = gp_Vec(c, -s, 0), gp_Vec(-side*cs*c, -s, side*sn*c)
            for u, weight in nodes:
                direction = n.Scaled(1-u).Added(b.Scaled(u))
                normal = direction.Normalized()
                scale = -ball/direction.Magnitude()
                dv, du = dn.Scaled(1-u).Added(db.Scaled(u)), b.Subtracted(n)
                a = dv.Subtracted(normal.Scaled(normal.Dot(dv))).Scaled(scale).Added(rate)
                d = du.Subtracted(normal.Scaled(normal.Dot(du))).Scaled(scale)
                area = a.Crossed(d).Magnitude()
                total += math.pi*w*weight*(center.Dot(normal)-ball)*area/3
    return total


def graph(t: float, y: float, first: bool) -> tuple[float, float, float]:
    """Evaluate the analytic test roof and its X and Y derivatives."""
    v = 1-t
    h = 16*v**3+69*t*v*v+45*t*t*v+18*t**3
    q = 10*v**3+39*t*v*v+33*t*t*v+14*t**3
    dh = (7*v*v-16*t*v+3*t*t)/20
    dq = (3*v*v-4*t*v+3*t*t)/20
    m, bend = (.52, .06) if first else (-.4, .11)
    d = bend+.06*t
    y2 = (y/24)**2+(1-y/24)**2
    return h+m*(y-q)+d*y2, dh-m*dq+.001*y2, m+d*(y/12-1)/12


def graph_volume(ridge: bool) -> float:
    """Integrate the two quadratic flanks and a circular segment."""
    sign = -1 if ridge else 1
    volume = 0.
    for t, w in quadrature():
        radius = 2+2*t
        center = 12.
        for _ in range(10):
            offsets = []
            for first in (ridge, not ridge):
                y = center
                for _ in range(12):
                    slope = graph(t, y, first)[2]
                    y = center+sign*radius*slope/math.hypot(1, slope)
                offsets.append((y, graph(t, y, first)[0]+sign*radius/math.hypot(1, slope), slope))
            (a, z1, m1), (b, z2, m2) = offsets
            center -= (z1-z2)/(m1-m2)
        assert abs(z1-z2) < 1e-10 and a < b
        area = 0.
        for start, end, first in ((0., a, ridge), (b, 24., not ridge)):
            area += (end-start)*sum(weight*graph(t, y, first)[0] for weight, y in
                                    ((1, start), (4, (start+end)/2), (1, end)))/6
        area += (b-a)*z1
        for y, factor in ((b, -sign), (a, sign)):
            x = y-center
            area += factor*(x*math.sqrt(radius**2-x*x)+radius**2*math.asin(x/radius))/2
        volume += 60*w*area
    return volume


def tapered_l_volume() -> float:
    """Dilate the inset L, including its concave cylinder, then correct the edge laws."""
    r, edge, height = 1.5, 1.2, 16.
    d = r + edge
    h = height-2*r
    vertices = ((0, 0), (44, 0), (44, 32), (18, 32), (18, 14), (0, 14))
    scale = [math.hypot(1, k/80) for k in (0, 44, 32, 18, 14, 0)]
    normals = [(x/s, y/s, z/(80*s)) for (x, y, z), s in zip(
        [(0, -1, 0), (1, 0, 44), (0, 1, 32), (-1, 0, -18), (0, 1, 14), (-1, 0, 0)], scale)]
    angles = [math.acos(sum(x*y for x, y in zip(normals[i-1], n))) for i, n in enumerate(normals)]
    axis = (-18/80, -14/80, 1.)
    stretch = math.hypot(*axis)
    theta = angles[4]
    # Orthogonal section of the offset cylinder, projected along its axis onto the cap.
    extra = stretch*d*d*(math.tan(theta/2)-theta/2)
    a, b = normals[3:5]
    bis = [(x+y)/(1+math.cos(theta)) for x, y in zip(a, b)]
    trims = [d*abs(bis[i]-n[i]-(bis[2]-n[2])*axis[i]) for i, n in ((1, a), (0, b))]

    def section(z: float) -> tuple[float, list[float]]:
        """Return horizontal area and remaining straight portions in boundary order."""
        f = 1-z/80
        x, y = 44*f-r*scale[1], 32*f-r*scale[2]
        u, v = 18*f+r*scale[3], 14*f-r*scale[4]
        return ((x-r)*(y-r)-(u-r)*(y-v)+extra,
                [x-r, y-r, x-u, y-v-trims[0], u-r-trims[1], v-r])

    bottom, top = section(r), section(height-r)
    core = h*(bottom[0]+4*section(height/2)[0]+top[0])/6
    area = bottom[0]+top[0]+theta*d*h*stretch
    curvature = -theta*h*stretch
    spans = []
    for i, (x, y) in enumerate(vertices):
        area += scale[i]*h*(bottom[1][i]+top[1][i])/2
        if i != 4:
            spans.append((h*math.hypot(1, x/80, y/80), angles[i]))
        for sign, cap in ((-1, bottom), (1, top)):
            spans.append((cap[1][i], math.acos(sign*normals[i][2])))
    # The two cap dihedrals sum to pi at corresponding points of the ellipse.
    for t, weight in quadrature():
        nz_derivative = (-math.cos((1-t)*theta)*a[2]+math.cos(t*theta)*b[2])/math.sin(theta)
        curvature += math.pi*weight*d*theta*math.hypot(1, stretch*nz_derivative)
    curvature += sum(length*angle for length, angle in spans)
    uniform = core+r*area+r*r*curvature/2+4*math.pi*r**3/3
    delta = edge-r
    mean_change = (2*(r*delta+13*delta**2/35)+edge**2-r**2)/3
    return uniform-mean_change*sum(length*(math.tan(angle/2)-angle/2) for length, angle in spans)


def network_volume() -> float:
    """Steiner formula for the ball dilation of the inset frustum."""
    r, taper = 2., .25
    scale = math.hypot(1, taper)
    width, depth = (size-2*r*(scale+taper) for size in (40, 30))
    h = 20-2*r
    top, back = width-2*taper*h, depth-2*taper*h
    core = h*(width*depth+(width+top)*(depth+back)+top*back)/6
    area = width*depth+top*back+h*scale*(width+top+depth+back)
    angle = math.acos(taper/scale)
    mean = ((width+depth)*(math.pi-angle)+(top+back)*angle
            + 2*h*math.sqrt(1+2*taper**2)*math.acos((taper/scale)**2))
    return core+r*area+r*r*mean+4*math.pi*r**3/3



MIXED = (1.5, 2.2, 2.6, 1.7, 2.3, 1.9, 1.6, 2.1, 1.8, 2.4, 2.5, 2.0)


JUNCTIONS = (1.85, 1.95, 2.05, 2.15, 2.25, 1.75, 2.35, 1.65)
# Undirected pairs in support order, pinned before reading the STEP file.
PAIRS = ((2, 3), (4, 5), (1, 2), (5, 6), (2, 5), (0, 1),
         (6, 7), (1, 6), (0, 3), (4, 7), (3, 4), (0, 7))


def mixed_volume() -> float:
    """Integrate cylindrical wedges and the two kinds of frustum corner."""
    taper = .25
    scale, rise = math.hypot(1, taper), math.sqrt(1+2*taper**2)
    upright = math.acos((taper/scale)**2)
    result = 20*(40*30+70*50+30*20)/6
    setbacks = []
    for i, radius in enumerate(JUNCTIONS):
        # Distance along each original edge to the terminal arc per unit ball.
        sign = 1 if i < 4 else -1
        lateral = scale+sign*taper
        axial = (1+2*sign*taper*lateral)/rise
        setbacks.append((lateral, axial))
        theta = math.acos(-sign*taper/scale)
        # Solid angle of the spherical triangle of outward support normals.
        omega = 2*math.atan2(1/scale**2, (1-sign*taper/scale)**2)
        # Three tangent wedges up to the terminal arcs, less the ball sector.
        result -= radius**3*(2*lateral*math.tan(theta/2)+axial*math.tan(upright/2)-omega)/3
    for k, ((i, j), r) in enumerate(zip(PAIRS, MIXED, strict=True)):
        vertical = i < 4 <= j
        theta = upright if vertical else math.acos((-1 if i < 4 else 1)*taper/scale)
        length = 20*rise if vertical else (40 if k in (0, 1, 5, 6) else 30)-(10 if i >= 4 else 0)
        mean_square = r*r
        for vertex in (i, j):
            ball = JUNCTIONS[vertex]
            length -= ball*setbacks[vertex][int(vertical)]
            # Integral of (ball + delta * smoothstep(t))² on the unit interval.
            mean_square += ball*r + 13*(r-ball)**2/35
        result -= length*(math.tan(theta/2)-theta/2)*mean_square/3
    return result


PYRAMID = (1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.8)


def pyramid_volume() -> float:
    """Dilate the inset hipped roof and integrate independent edge wedges."""
    r, x, y, h = 1.5, 20., 15., 24.
    sx, sy = math.hypot(x, h), math.hypot(y, h)
    a, b = x-r*(x+sx)/h, y-r*(y+sy)/h
    rise = b*h/y
    ridge = a-rise*x/h
    core = 4*b*rise*(2*a+ridge)/6
    area = 4*a*b+2*rise*((a+ridge)*sy+b*sx)/h
    side = rise*math.sqrt(1+(x/h)**2+(y/h)**2)
    angle = math.acos(x*y/(sx*sy))
    u, v = math.acos(-y/sy), math.acos(-x/sx)
    curvature = 2*(a*u+b*v+side*angle)+ridge*2*math.atan2(h, y)
    volume = core+r*area+r*r*curvature+4*math.pi*r**3/3
    for k, radius in enumerate(PYRAMID):
        length, theta = ((2*a, u) if k in (1, 5) else (2*b, v)
                         if k in (0, 3) else (side, angle))
        delta = radius-r
        shoulder = r*delta+13*delta**2/35
        volume -= length*(math.tan(theta/2)-theta/2)*(2*shoulder+radius**2-r**2)/3
    return volume


def rounded_l_volume(asymmetric: bool) -> float:
    """Integrate parallel sections of the L with a concave fifth vertex."""
    axial = (2, 3, 4, 5, 1, 4) if asymmetric else (4,)*6
    rims = (1.5, 2.) if asymmetric else (2., 2.)
    area = 44*32-18*18 - (1-math.pi/4)*(sum(r*r for r in axial)-2*axial[4]**2)
    perimeter = 2*(44+32)-(2-math.pi/2)*sum(axial)
    # The inward parallel area is A-P*d+pi*d² while the contour stays simple.
    return 16*area-sum(perimeter*r**2*(1-math.pi/4)-math.pi*r**3*(5/3-math.pi/2) for r in rims)


def three_roof_volume() -> float:
    """Integrate two signed normal contacts per section of the three parabolic roofs."""
    total = 0.
    for t, w in quadrature():
        x = 40*t-20
        middle, outer = 24-.0025*x*x, 20+.0025*x*x
        for r in (2+t, 3+t):
            center = (middle-outer)/.45
            for _ in range(12):
                values = []
                for z, m in ((middle, 0.), (outer, .45)):
                    y = center
                    for _ in range(16):
                        slope = m+.005*y
                        y = center+r*slope/math.hypot(1, slope)
                    values.append((y, z+m*y+.0025*y*y+r/math.hypot(1, slope), slope))
                (a, za, ma), (b, zb, mb) = values
                center -= (za-zb)/(ma-mb)
            assert abs(za-zb) < 1e-10 and 0 < a < b < 20
            area = middle*a+outer*(20-b)+.225*(400-b*b)+.0025*(a**3+8000-b**3)/3
            for u, weight in quadrature():
                y = a+u*(b-a)
                area += (b-a)*weight*(za-math.sqrt(r*r-(y-center)**2))
            total += 40*w*area
    return total


def multiple_trim_volume(loop: bool) -> float:
    """Integrate two parabola contacts in Cartesian or radial sections."""
    total = 1600*(20+2*.0025*400/3)
    for radius in ([2.] if loop else [2., 3.]):
        center = math.sqrt(160.)
        for _ in range(12):
            values = []
            for height, coefficient in ((24., -.0225), (20., .0025)):
                y = center
                for _ in range(16):
                    slope = 2*coefficient*y
                    y = center+radius*slope/math.hypot(1, slope)
                values.append((y, height+coefficient*y*y+radius/math.hypot(1, slope), slope))
            (a, za, ma), (b, zb, mb) = values
            center -= (za-zb)/(ma-mb)
        assert abs(za-zb) < 1e-10 and a < b
        for start, end in ((0., a), (a, b)):
            for t, w in quadrature():
                y = start+(end-start)*t
                h = 24-.0225*y*y if start == 0 else za-math.sqrt(radius**2-(y-center)**2)
                total += (end-start)*w*(h-20-.0025*y*y)*(2*math.pi*y if loop else 40)
    return total


def section_radius(a: gp_Pnt, b: gp_Pnt, c: gp_Pnt) -> float:
    """Recover a circular radius from three points in a section plane."""
    area = gp_Vec(a, b).Crossed(gp_Vec(a, c)).Magnitude()
    return a.Distance(b)*b.Distance(c)*c.Distance(a)/(2*area)



def grid_profile(k: int, sign: int) -> tuple[float, float, float, float, float]:
    """Tangency of a circle centered on the symmetry axis and a quadratic."""
    a, m, r = ((.005, .4, 3.), (.0025, .3, 5.))[k]
    t = 0.
    for _ in range(25):
        slope = 2*a*t+sign*m
        t = sign*r*slope/math.hypot(1., slope)
    return a, sign*m, r, t, a*t*t+sign*m*t+sign*r/math.hypot(1., slope)


def grid_volume(sign: int) -> float:
    """Integrate the two symmetric section laws independently of the CAD net."""
    total = 20.*40*40
    for k in (0, 1):
        a, b, r, t, c = grid_profile(k, sign)
        arc = (t*math.sqrt(r*r-t*t)+r*r*math.asin(t/r))/2
        total += 80*(c*t-sign*arc+a*(8000-t**3)/3+b*(400-t*t)/2)
    return total


def terrace_volume() -> float:
    """Subtract spherical octants, variable strips and the inside rim sweeps."""
    points = [(0,14,0),(0,0,0),(0,0,16),(0,14,16),(26,0,16),(44,0,0),
              (44,32,0),(26,32,16),(18,32,0),(18,32,16),(18,14,0),(18,14,16),
              (44,0,28),(26,0,28),(44,32,28),(26,32,28)]
    masks = [int(k,16) for k in 'a1.83.103.121.142.86.8c.148.98.118.b0.130.206.242.20c.248'.split('.')]
    edges = []
    for i in range(10):
        for j in range(i):
            ends = [k for k, m in enumerate(masks) if m & (1<<i) and m & (1<<j)]
            if len(ends)==2:
                edges.append(ends)
    inside = {}
    total = (44*32-18*18)*16+18*32*12
    loss = 1-math.pi/4
    for k, (u,v) in enumerate(edges):
        if [u,v] in ([4,7],[10,11]):
            radius = 1.1+.1*(k%4)
            inside[u] = inside[v] = radius
            total += math.dist(points[u],points[v])*loss*radius**2
    for i in range(16):
        r = 1.2+.1*(i%3)
        if i in inside:
            total -= math.pi/2*(inside[i]*loss*r*r + (5/6-math.pi/4)*r**3)
        else:
            total -= (1-math.pi/6)*r**3
    for k, (u,v) in enumerate(edges):
        if [u,v] in ([4,7],[10,11]):
            continue
        r = 1.1+.1*(k%4)
        a, b = (1.2+.1*(i%3) for i in (u,v))
        length = math.dist(points[u],points[v])-inside.get(u,a)-inside.get(v,b)
        mean = r*r+(r*(a+b-2*r)+13*((a-r)**2+(b-r)**2)/35)/3
        total -= loss*length*mean
    return total


def joined_volume(name: str) -> float:
    """Integrate signed octants, quarter-turn saddles and cubic strip sections."""
    if name == "notch":
        points = [(0,0,0),(40,0,0),(40,16,14),(40,32,0),(40,32,14),(20,32,14),
                  (0,32,0),(20,16,14),(20,32,26),(20,16,26),(0,32,26),
                  (0,0,26),(40,0,26),(40,16,26)]
        keys = "49.43.a2.46.86.94.4c.b0.114.130.10c.109.103.122"
        inside = {(2,7),(5,7),(7,9)}
        total = 40*32*26-20*16*12
    else:
        points = [(0,32,0),(0,0,0),(0,0,14),(0,32,14),(40,0,0),(40,0,14),
                  (40,16,14),(40,32,0),(20,32,14),(20,16,14),(40,16,26),
                  (20,16,26),(40,32,26),(20,32,26)]
        keys = "49.43.83.89.46.86.94.4c.a8.b0.114.130.10c.128"
        inside = {(6,9),(8,9)}
        total = 40*32*14+20*16*12
    masks = [int(k, 16) for k in keys.split(".")]
    edges = []
    for i in range(9):
        for j in range(i):
            pair = tuple(k for k,m in enumerate(masks) if m & (1<<i) and m & (1<<j))
            if len(pair) == 2:
                edges.append(pair)
    assert len(edges) == 21
    loss = 1-math.pi/4
    ends = {}
    for i in range(14):
        adjacent = [e for e in edges if i in e]
        count = sum(e in inside for e in adjacent)
        sign = 1 if count < 2 else -1
        r = 1.5+.25*(i%2)
        if count in (0,3):
            total -= sign*(1-math.pi/6)*r**3
            for e in adjacent:
                ends[i,e] = (r,r)
        else:
            carrier, = (e for e in adjacent if (e in inside) == (count == 1))
            b = 1.5+.25*(edges.index(carrier)%3)
            total += sign*(loss*b*b*r-math.pi/2*(b*loss*r*r+(5/6-math.pi/4)*r**3))
            for e in adjacent:
                ends[i,e] = (r,b) if e == carrier else (b,r)
    for k,e in enumerate(edges):
        u,v = e
        (left,a),(right,b) = ends[u,e],ends[v,e]
        length = math.dist(points[u],points[v])-left-right
        r = 1.5+.25*(k%3)
        mean = r*r+(r*(a+b-2*r)+13*((a-r)**2+(b-r)**2)/35)/3
        total += (1 if e in inside else -1)*loss*length*mean
    return total


def fork_height(i: int, x: complex, y: complex) -> complex:
    """Evaluate expanded Bernstein polynomials independently of the CAD kernel."""
    if i == 0:
        return 20+.005*x*x+.0025*y*y-.4*x-.3*y
    if i == 1:
        return 20+.005*x*x+.0025*y*y+.4*x-.3*y+.6*((20+x)*(20-y)/1600)**2
    # Invert the XY contraction due to the raised center pole weight.
    d = 1.
    for _ in range(8):
        a,b = x*d,y*d
        w = (1-(a/20)**2)*(1-(b/20)**2)/4
        d = 1+.0005*w
    return (20+.005*a*a+.0025*b*b+.3*b+(.9+.0005*17.9)*w+.25*((20-a)*(20+b)/1600)**2)/d


def volume(name: str) -> float:
    """Integrate the removed or added quarter-round sections analytically."""
    if name in ("cross-crest", "cross-valley"):
        return grid_volume(1 if name == "cross-valley" else -1)
    if name == "rational-fork":
        # Independent integration of z*dA using complex-step roof gradients
        # and equal-offset contact points. Orders 18 and 24 agree to 1e-9.
        return 42484.4876245334
    if name == "fork":
        # Projected triangle integration of the exact three quadratic sectors,
        # offset-section arcs and inward unit ball. Richardson estimates with
        # 64/128 and 128/256 subdivisions give 42312.015831 and 42312.015832.
        return 42312.0158325
    if name in ("notch","plinth"):
        return joined_volume(name)
    if name == "terrace":
        return terrace_volume()
    if name == "duo":
        # Independent archived high-resolution export, before adaptive preview.
        return 26504.383792852794
    if name == "angled-tee":
        return angled_volume(math.pi/3)
    if name in ("equal-tee", "equal-cross"):
        return branch_volume(12., 12., 2 if name == "equal-cross" else 1)
    if name == "three-roofs":
        return three_roof_volume()
    if name in ("loop", "split"):
        return multiple_trim_volume(name == "loop")
    if name in ("reentrant", "asymmetric"):
        return rounded_l_volume(name == "asymmetric")
    if name == "pyramid":
        return pyramid_volume()
    if name == "tapered-l":
        return tapered_l_volume()
    if name == "mixed":
        return mixed_volume()
    if name == "network":
        return network_volume()
    if name in ("crown", "trough"):
        return graph_volume(name == "crown")
    if name in ("tee", "cross", "passage"):
        total = branch_volume(12, 5, 2 if name == "cross" else 1)
        return total - branch_volume(10, 3, 1) if name == "passage" else total
    area = 1 - math.pi / 4
    moment = 5 / 6 - math.pi / 4
    if name == "oblique":
        angle = math.radians(65)
        # Parallel strips overlap by t²/sin(angle). At height H-r+z
        # the setback t is r-sqrt(r²-z²), leaving corner radius r-t.
        wedge = 1/math.tan(angle/2) - (math.pi-angle)/2
        return (40*30*20*math.sin(angle) - 70*9*area
                + 27*(5/3-math.pi/2)/math.sin(angle) - wedge*9*(20-1))
    if name == "ring-chain":
        # Outer laws 3-cos(theta) and 1.5, plus the original bore.
        return volume("bore") - 2*math.pi*(20*area*(9.5+1.5**2) - moment*(31.5+1.5**3))
    if name == "rail-chain":
        return 60*24*(12+18.5+17.5+14+18 + 17.5 + 18.5 + 14)/8 - 60*area*(52+28)/3
    if name in ("ridge", "valley"):
        # Four-point Gaussian quadrature integrates the degree-six unrounded area.
        total = 0.
        left, right = (.4, -.3) if name == "ridge" else (-.3, .4)
        for x, weight in ((.3399810435848563, .6521451548625461),
                          (.8611363115940526, .3478548451374538)):
            for u in ((1-x)/2, (1+x)/2):
                v = 1-u
                h = 15*v**3+63*v*v*u+51*v*u*u+19*u**3
                y = 10*v**3+42*v*v*u+33*v*u*u+13*u**3
                total += weight*(24*h-left*y*y/2+right*(24-y)**2/2)/2
        # Each signed turn removes r² (tan(turn/2) - turn/2).
        a, b = math.atan(left), math.atan(right)
        for turn, square in ((math.pi/2-a, 4), (a-b, 28/3), (math.pi/2+b, 2.25)):
            total -= square*(math.tan(turn/2)-turn/2)
        return 60*total
    if name == "rail":
        return 60 * 24 * (12 + 25 + 10 + 18) / 4 - 60 * area * (4 + 12 + 36) / 3
    if name == "corner":
        return 40*30*20 - (40+30+20-9)*9*area - 27*(1-math.pi/6)
    # Angular means of r² and r³ for r = 5 - 2 cos(theta).
    square, cube = (27, 155) if name == "variable" else (9, 27)
    base = 20**2 * 12
    if name in ("boss", "variable"):
        return math.pi * (base - 2 * (20 * area * square - moment * cube))
    sign, length = (-1, 12) if name == "bore" else (1, 10)
    return math.pi * (base + sign * (8**2 * length + 2*(8*area*square + moment*cube)))


def traverse(shape: Any, kind: Any) -> Iterator[Any]:
    """Enumerate OCCT subshapes of one type."""
    it = TopExp_Explorer(shape, kind)
    while it.More():
        yield it.Current()
        it.Next()


def sample(surface: BRepAdaptor_Surface, u: float, v: float) -> tuple[gp_Pnt, gp_Vec]:
    """Evaluate the exchanged surface and its geometric normal."""
    pt, du, dv = gp_Pnt(), gp_Vec(), gp_Vec()
    surface.D1(u, v, pt, du, dv)
    return pt, du.Crossed(dv).Normalized()


def check(path: Path, name: str) -> dict[str, Any]:
    """Check one closed solid, self-intersections, radius laws and tangent contacts."""
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots() == 1
    shape = reader.OneShape()
    solid, = traverse(shape, TopAbs_SOLID)
    assert BRepCheck_Analyzer(solid).IsValid(), name
    assert BRepAlgoAPI_Check(solid, True, True).IsValid(), name
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(solid, props, 1e-12 if name in ("asymmetric", "mixed", "pyramid", "tapered-l") else 1e-10)
    relative = abs(props.Mass() / volume(name) - 1)
    assert relative < TOL, (name, props.Mass(), volume(name))
    surfaces = [BRepAdaptor_Surface(TopoDS.Face_s(face)) for face in traverse(solid, TopAbs_FACE)]
    splines = [s for s in surfaces if s.GetType() == GeomAbs_BSplineSurface]
    errors: list[float] = []
    tangency: list[float] = []
    if name == "rational-fork":
        ball, = (s.Sphere() for s in surfaces if s.GetType() == GeomAbs_Sphere)
        errors.append(abs(ball.Radius()-1.2))
        center = gp_Pnt(-.050815024912, -.216072463075, 21.428678130402)
        errors.append(ball.Location().Distance(center))
        # Initial section normals from the three independent sphere contacts.
        arms = {
            (0,1): (.85, (0,-1,0), (-.00473158228,-.956568278884,.291469964082)),
            (1,2): (1.45, (1,0,0), (.818149101346,.550902779693,.164736684723)),
            (0,2): (1.85, (-1,0,0), (-.820650543916,.546545531787,.166795283068)),
        }
        stations = {key: [] for key in arms}
        for strip in splines:
            if strip.UDegree() != 6 or strip.VDegree() != 2:
                continue
            for i in range(13):
                u = i/12
                pts = [strip.Value(u, v) for v in (0., .5, 1.)]
                owners = []
                for v in (0., 1.):
                    point, normal = sample(strip, u, v)
                    x, y, z = point.Coord()
                    owner = max(range(3), key=lambda j: fork_height(j,x,y).real)
                    owners.append(owner)
                    errors.append(abs(z-fork_height(owner,x,y)))
                    dx = fork_height(owner,x+1e-20j,y).imag*1e20
                    dy = fork_height(owner,x,y+1e-20j).imag*1e20
                    target = gp_Vec(-dx, -dy, 1.).Normalized()
                    tangency.append(normal.Crossed(target).Magnitude())
                key = tuple(sorted(owners))
                end, wall, start = arms[key]
                # Recover the sweep parameter from the section plane itself.
                axis = gp_Vec(pts[0],pts[1]).Crossed(gp_Vec(pts[0],pts[2])).Normalized()
                a = axis.Crossed(gp_Vec(*start)).Magnitude()
                b = axis.Crossed(gp_Vec(*wall)).Magnitude()
                t = a/(a+b)
                stations[key].append(t)
                errors.append(abs(section_radius(*pts)-(1.2+(end-1.2)*t*t*(3-2*t))))
        assert all(ts and min(ts)<TOL and max(ts)>1-TOL for ts in stations.values())
    elif name == "fork":
        ball, = (s.Sphere() for s in surfaces if s.GetType() == GeomAbs_Sphere)
        errors.append(abs(ball.Radius()-1))
        errors.append(ball.Location().Distance(gp_Pnt(0, .123793539672, 21.081593169847)))
        # A section strip has a non-unit weight at its middle pole.
        # The neighboring roof fans have polynomial sections.
        strips = [s for s in splines if s.UDegree() == 6 and s.VDegree() == 2
                  and s.BSpline().Weight(1, 2) < .999999]
        contacts = set()
        for strip in strips:
            for i in range(13):
                u = i/12
                pts = [strip.Value(u, v) for v in (0., .5, 1.)]
                errors.append(abs(section_radius(*pts)-1))
                for v in (0., 1.):
                    point, normal = sample(strip, u, v)
                    x, y, z = point.Coord()
                    a, b = max(((-.4,-.3), (.4,-.3), (0.,.3)), key=lambda k: k[0]*x+k[1]*y)
                    contacts.add((a,b))
                    errors.append(abs(z-(20+.005*x*x+.0025*y*y+a*x+b*y)))
                    target = gp_Vec(-.01*x-a, -.005*y-b, 1.).Normalized()
                    tangency.append(normal.Crossed(target).Magnitude())
        assert len(contacts) == 3 and len(strips) >= 3
    elif name in ("cross-valley", "cross-crest"):
        assert len(splines) == 9
        sign = 1 if name == "cross-valley" else -1
        profiles = [grid_profile(k, sign) for k in (0, 1)]
        for face in splines:
            for i in range(9):
                for j in range(9):
                    point, normal = sample(face, i/8, j/8)
                    z, slopes = 20., []
                    for x, (a, b, r, t, c) in zip(point.Coord()[:2], profiles, strict=True):
                        if abs(x) <= t:
                            d = math.sqrt(r*r-x*x)
                            z += c-sign*d
                            slopes.append(sign*x/d)
                        else:
                            z += a*x*x+b*abs(x)
                            slopes.append(2*a*x+(b if x > 0 else -b))
                    errors.append(abs(point.Z()-z))
                    tangency.append(normal.Crossed(gp_Vec(-slopes[0], -slopes[1], 1.).Normalized()).Magnitude())
            for j in range(9):
                if face.UDegree() == 2:
                    errors.append(abs(section_radius(*(face.Value(u, j/8) for u in (0., .5, 1.)))-3))
                if face.VDegree() == 2:
                    errors.append(abs(section_radius(*(face.Value(j/8, v) for v in (0., .5, 1.)))-5))
    elif name in ("notch", "plinth"):
        planes = [s.Plane() for s in surfaces if s.GetType() == GeomAbs_Plane]
        balls = [s.Sphere() for s in surfaces if s.GetType() == GeomAbs_Sphere]
        assert (len(planes), len(balls), len(splines)) == (9, 11, 66)
        if name == "notch":
            center = gp_Pnt(21.75, 17.75, 15.75)
            errors.append(min(ball.Location().Distance(center) for ball in balls))
        for saddle, vertex in zip(splines[:3], (2,5,9) if name == "notch" else (6,8,9), strict=True):
            for i in range(9):
                radius = section_radius(*(saddle.Value(u, i/8) for u in (0., .5, 1.)))
                errors.append(abs(radius-(1.5+.25*(vertex%2))))
        for k in range(21):
            strips = splines[3+3*k:6+3*k]
            assert [s.UDegree() for s in strips] == [3,1,3]
            for strip in strips:
                for v in (0., 1.):
                    plane = min(planes, key=lambda p: sum(p.Distance(strip.Value(t,v)) for t in (0., .5, 1.)))
                    for i in range(9):
                        point, normal = sample(strip,i/8,v)
                        errors.append(plane.Distance(point))
                        tangency.append(normal.Crossed(gp_Vec(plane.Axis().Direction())).Magnitude())
            for i in range(9):
                radius = section_radius(*(strips[1].Value(i/8,v) for v in (0., .5, 1.)))
                errors.append(abs(radius-(1.5+.25*(k%3))))
    elif name in ("mixed", "pyramid", "tapered-l", "duo", "terrace"):
        planes = [s.Plane() for s in surfaces if s.GetType() == GeomAbs_Plane]
        balls = [s.Sphere() for s in surfaces if s.GetType() == GeomAbs_Sphere]
        saddles = []
        if name in ("duo", "terrace"):
            feature = json.loads((Path(__file__).resolve().parents[1]/"fixtures"/"blends178"/f"{name}.json").read_text())["nodes"][-1]["feature"]
            law = feature["network_radii"]
            if name == "duo":
                masks = [(1 << (2+i)) | (1 << (2+(i-1)%20)) | bit for bit in (1,2) for i in range(20)]
                inside = [(i,i+20) for i in (2,3,7,8,12,13,17,18)]
            else:
                masks = [int(k,16) for k in 'a1.83.103.121.142.86.8c.148.98.118.b0.130.206.242.20c.248'.split('.')]
                inside = [(4,7),(10,11)]
            pairs = []
            for i in range(len(planes)):
                for j in range(i):
                    ends = tuple(k for k, mask in enumerate(masks) if mask & (1<<i) and mask & (1<<j))
                    if len(ends)==2:
                        pairs.append(ends)
            assert len(pairs)==len(law["edges"])
            radii = [law["edges"][k] for k, pair in enumerate(pairs) if pair not in inside]
            corners = [r for k,r in enumerate(law["vertices"]) if not any(k in pair for pair in inside)]
            outer = [pair for pair in pairs if pair not in inside]
            for pair in inside:
                low, high, wall, *splines = splines
                assert wall.UDegree()==1 and wall.VDegree()==6
                axis = gp_Vec(wall.Value(0,.5), wall.Value(1,.5)).Normalized()
                for i in range(9):
                    def projected(v: float) -> gp_Pnt:
                        """Remove axial translation before checking the cylinder."""
                        q = wall.Value(i/8,v)
                        return q.Translated(axis.Multiplied(-gp_Vec(gp_Pnt(),q).Dot(axis)))
                    errors.append(abs(section_radius(*(projected(v) for v in (0., .5, 1.)))-law["edges"][pairs.index(pair)]))
                for face, vertex in zip((low, high), pair, strict=True):
                    u, end = min(((u,e) for u in (0.,1.) for e in (0.,1.)),
                                 key=lambda ab: face.Value(ab[0],.5).Distance(wall.Value(ab[1],.5)))
                    plane = min(planes, key=lambda p: p.Distance(face.Value(1-u,.5)))
                    for j in range(9):
                        t = j/8
                        p, normal = sample(face, u, t)
                        q, other = sample(wall, end, t)
                        errors.extend([p.Distance(q), abs(section_radius(*(face.Value(z,t) for z in (0.,.5,1.)))-law["vertices"][vertex])])
                        tangency.append(normal.Crossed(other).Magnitude())
                        q, other = sample(face,1-u,t)
                        errors.append(plane.Distance(q))
                        tangency.append(other.Crossed(gp_Vec(plane.Axis().Direction())).Magnitude())
                    saddles.extend((face,v) for v in (0.,1.))
        elif name == "tapered-l":
            assert len(planes) == 8 and len(balls) == 10 and len(splines) == 54
            radii, corners = (1.2,)*17, (1.5,)*10
            bottom, top, wall, *splines = splines
            assert [(s.UDegree(), s.VDegree()) for s in (bottom, top, wall)] == [(2, 6), (2, 6), (1, 6)]
            axis = gp_Vec(-18., -14., 80.).Normalized()
            a = gp_Vec(-80., 0., -18.).Normalized()
            b = gp_Vec(0., 80., 14.).Normalized()
            center = gp_Pnt(18., 14., 0.).Translated(a.Added(b).Multiplied(1.2/(1+a.Dot(b))))
            for j in range(17):
                for u in (0., .5, 1.):
                    point, normal = sample(wall, u, j/16)
                    radial = gp_Vec(center, point).Crossed(axis)
                    errors.append(abs(radial.Magnitude()-1.2))
                    tangency.append(abs(normal.Dot(axis)))
            for face, z in ((bottom, 0.), (top, 16.)):
                cap = min((0., 1.), key=lambda u: abs(face.Value(u, .5).Z()-z))
                end = min((0., 1.), key=lambda u: abs(wall.Value(u, .5).Z()-z))
                for j in range(17):
                    v = j/16
                    errors.append(abs(section_radius(*(face.Value(u, v) for u in (0., .5, 1.)))-1.5))
                    point, normal = sample(face, cap, v)
                    errors.append(abs(point.Z()-z))
                    tangency.append(math.hypot(normal.X(), normal.Y()))
                    p, n = sample(face, 1-cap, v)
                    q, m = sample(wall, end, v)
                    errors.append(p.Distance(q))
                    tangency.append(n.Crossed(m).Magnitude())
                saddles.extend((face, v) for v in (0., 1.))
        elif name == "pyramid":
            assert len(planes) == 5 and len(balls) == 6 and len(splines) == 25
            radii, corners = PYRAMID, (1.5,)*6
            # The two tangent balls at the apex share a short round bridge.
            bridge, *splines = splines
            assert bridge.UDegree() == 1
            neighbors = set()
            for u in (0., 1.):
                i = min(range(6), key=lambda j: balls[j].Location().Distance(bridge.Value(u, .5)))
                neighbors.add(i)
                for j in range(9):
                    point, normal = sample(bridge, u, j/8)
                    radial = gp_Vec(balls[i].Location(), point)
                    errors.append(abs(radial.Magnitude()-1.5))
                    tangency.append(normal.Crossed(radial.Normalized()).Magnitude())
            assert len(neighbors) == 2
        else:
            assert len(planes) == 6 and len(balls) == 8 and len(splines) == 36
            radii, corners = MIXED, JUNCTIONS
        errors.extend(abs(ball.Radius()-r) for ball, r in zip(balls, corners, strict=True))
        for k, radius in enumerate(radii):
            left, middle, right = splines[3*k:3*k+3]
            assert [s.UDegree() for s in (left, middle, right)] == [3, 1, 3]
            for strip in (left, middle, right):
                # Locate the two contact planes without using the Rust face IDs.
                for v in (0., 1.):
                    plane = min(planes, key=lambda p: p.Distance(strip.Value(.5, v)))
                    for i in range(9):
                        point, normal = sample(strip, i/8, v)
                        errors.append(plane.Distance(point))
                        tangency.append(normal.Crossed(gp_Vec(plane.Axis().Direction())).Magnitude())
            for i in range(9):
                t = i/8
                errors.append(abs(section_radius(*(middle.Value(t, v) for v in (0., .5, 1.)))-radius))
            endpoints = PAIRS[k] if name == "mixed" else (0, 0)
            if name in ("duo", "terrace"):
                endpoints = outer[k]
            for ramp, vertex in zip((left, right), endpoints, strict=True):
                # STEP may reverse the parameterization to preserve outward winding.
                u, end = min(((i, j) for i in (0., 1.) for j in (0., 1.)),
                             key=lambda pair: ramp.Value(pair[0], .5).Distance(middle.Value(pair[1], .5)))
                ball = min(balls, key=lambda b: b.Location().Distance(ramp.Value(1-u, .5)))
                base = law["vertices"][vertex] if name in ("duo", "terrace") else corners[vertex]
                neighbor = next(((face, side) for face, side in saddles
                                 if face.Value(.5, side).Distance(ramp.Value(1-u, .5)) < TOL), None)
                if not neighbor:
                    errors.append(abs(ball.Radius()-base))
                if neighbor:
                    saddles.remove(neighbor)
                    face, side = neighbor
                    flip = face.Value(0., side).Distance(ramp.Value(1-u, 0.)) > TOL
                reverse = ramp.Value(u, 0.).Distance(middle.Value(end, 0.)) > TOL
                for i in range(9):
                    t = i/8
                    expected = base+(radius-base)*t*t*(3-2*t)
                    section = t if u else 1-t
                    errors.append(abs(section_radius(*(ramp.Value(section, v) for v in (0., .5, 1.)))-expected))
                    point, normal = sample(ramp, 1-u, t)
                    if neighbor:
                        contact, other = sample(face, 1-t if flip else t, side)
                        errors.append(point.Distance(contact))
                        tangency.append(normal.Crossed(other).Magnitude())
                    else:
                        radial = gp_Vec(ball.Location(), point)
                        errors.append(abs(radial.Magnitude()-base))
                        tangency.append(normal.Crossed(radial.Normalized()).Magnitude())
                    p, n = sample(ramp, u, t)
                    q, m = sample(middle, end, 1-t if reverse else t)
                    errors.append(p.Distance(q))
                    tangency.append(n.Crossed(m).Magnitude())
        assert not saddles
    elif name == "network":
        balls = [s.Sphere() for s in surfaces if s.GetType() == GeomAbs_Sphere]
        assert len(balls) == 8 and len(splines) == 12
        errors.extend(abs(ball.Radius()-2) for ball in balls)
        for s in splines:
            for u in (0., 1.):
                ball = min(balls, key=lambda b: s.Value(u, .5).Distance(b.Location()))
                for j in range(17):
                    pt, normal = sample(s, u, j/16)
                    radial = gp_Vec(ball.Location(), pt)
                    errors.append(abs(radial.Magnitude()-2))
                    tangency.append(normal.Crossed(radial.Normalized()).Magnitude())
    elif name in ("reentrant", "asymmetric"):
        asymmetric = name == "asymmetric"
        vertices = ((0, 0), (44, 0), (44, 32), (18, 32), (18, 14), (0, 14))
        expected = (2, 3, 4, 5, 1, 4) if asymmetric else (4,)*6
        uprights: set[int] = set()
        balls = [s.Sphere() for s in surfaces if s.GetType() == GeomAbs_Sphere]
        assert len(balls) == int(asymmetric) and len(splines) == 36-len(balls)
        for ball in balls:
            errors.extend((abs(ball.Radius()-2), abs(ball.Location().Z()-14)))
        for s in splines:
            if s.UDegree() == s.VDegree() == 1:
                continue
            for j in range(9):
                t = j/8
                if s.UDegree() == 1:
                    mid = s.Value(.5, .5)
                    index = min(range(6), key=lambda i: math.dist(vertices[i], (mid.X(), mid.Y())))
                    uprights.add(index)
                    errors.append(abs(section_radius(*(s.Value(t, v) for v in (0., .5, 1.)))-expected[index]))
                    continue
                rim = 1.5 if asymmetric and s.Value(.5, .5).Z() < 8 else 2.
                errors.append(abs(section_radius(*(s.Value(u, t) for u in (0., .5, 1.)))-rim))
                for u in (0., 1.):
                    pt, normal = sample(s, u, t)
                    if min(abs(pt.Z()), abs(pt.Z()-16)) < TOL:
                        tangency.append(math.hypot(normal.X(), normal.Y()))
                    else:
                        tangency.append(abs(normal.Z()))
        assert len(uprights) == 6
    elif name == "three-roofs":
        seen = set()
        for s in splines:
            if s.VDegree() != 2:
                continue
            for i in range(17):
                a, b, c = [s.Value(i/16, v) for v in (0., .5, 1.)]
                side = -1 if b.Y() < 0 else 1
                seen.add(side)
                radius = (2 if side < 0 else 3)+(b.X()+20)/40
                errors.append(abs(section_radius(a, b, c)-radius))
                for v in (0., 1.):
                    pt, normal = sample(s, i/16, v)
                    x, y, z = pt.Coord()
                    central = 24-.0025*x*x+.0025*y*y
                    outer = 20+.0025*(x*x+y*y)+.45*abs(y)
                    errors.append(abs(z-max(central, outer)))
                    dx = -.005*x if central > outer else .005*x
                    dy = .005*y+(0. if central > outer else .45*side)
                    tangency.append(normal.Crossed(gp_Vec(-dx, -dy, 1).Normalized()).Magnitude())
        assert seen == {-1, 1}
    elif name in ("loop", "split"):
        seen: set[int] = set()
        for s in splines:
            if s.VDegree() != 2:
                continue
            for i in range(9):
                u = i/8
                a, b, c = [s.Value(u, v) for v in (0., .5, 1.)]
                radius = 2 if name == "loop" or b.Y() < 0 else 3
                seen.add(radius)
                errors.append(abs(section_radius(a, b, c)-radius))
                for v in (0., 1.):
                    pt, normal = sample(s, u, v)
                    x, y, z = pt.Coord()
                    distance = math.hypot(x, y) if name == "loop" else abs(y)
                    high = distance < math.sqrt(160.)
                    h = 20+.0025*(x*x+y*y)+(4-.025*distance**2 if high else 0.)
                    assert abs(z-h) < 2e-6
                    dx = (-.045 if high and name == "loop" else .005)*x
                    dy = (-.045 if high else .005)*y
                    tangency.append(normal.Crossed(gp_Vec(-dx, -dy, 1).Normalized()).Magnitude())
        assert seen == ({2} if name == "loop" else {2, 3})
    elif name in ("crown", "trough"):
        arcs = [s for s in splines if s.VDegree() == 2]
        assert len(arcs) >= 2
        for s in arcs:
            for i in range(17):
                u = i/16
                a, b, c = [s.Value(u, v) for v in (0., .5, 1.)]
                t = a.X()/60
                twice_area = gp_Vec(a, b).Crossed(gp_Vec(a, c)).Magnitude()
                radius = a.Distance(b)*b.Distance(c)*c.Distance(a)/(2*twice_area)
                errors.append(abs(radius-2-2*t))
                for v in (0., 1.):
                    pt, n = sample(s, u, v)
                    h, dx, dy = graph(t, pt.Y(), (name == "crown") == (v == 0))
                    assert abs(pt.Z()-h) < 2e-6
                    tangency.append(n.Crossed(gp_Vec(-dx, -dy, 1).Normalized()).Magnitude())
    elif name in ("tee", "cross", "passage", "equal-tee", "equal-cross", "angled-tee"):
        equal = name.startswith(("equal-", "angled-"))
        axis = gp_Vec(math.sqrt(.75), 0, .5) if name == "angled-tee" else gp_Vec(1, 0, 0)

        def branch_radial(x: float, y: float, z: float) -> gp_Vec:
            """Project onto the plane normal to the branch axis."""
            pos = gp_Vec(x, y, z-25)
            return pos.Subtracted(axis.Scaled(pos.Dot(axis)))

        samples: set[tuple[int, int]] = set()
        for s in splines:
            if s.UDegree() != 6 or s.VDegree() != 2:
                continue
            x, y, z = s.Value(.5, 1).Coord()
            x0, y0, _ = s.Value(.5, 0).Coord()
            if not equal and abs(math.hypot(x, y)-math.hypot(x0, y0)) < .05:
                continue  # cylinder panel
            main = 12 if math.hypot(x0, y0) > 11 else 10
            arm = main if equal else main-7
            samples.add((main, 1 if x > 0 else -1))
            for j in range(9):
                u = j/8
                if equal and s.Value(u, 0).Distance(s.Value(u, 1)) < .05:
                    # The limiting point has no unique circumcircle.
                    continue
                a, b, c = [s.Value(u, v) for v in (0., .5, 1.)]
                ab, ac = gp_Vec(a, b), gp_Vec(a, c)
                cross = ab.Crossed(ac)
                center = a.Translated(ac.Crossed(cross).Scaled(ab.SquareMagnitude()).Added(
                    cross.Crossed(ab).Scaled(ac.SquareMagnitude())).Scaled(.5/cross.SquareMagnitude()))
                cx, cy, cz = center.Coord()
                errors.extend((abs(center.Distance(a)-2), abs(math.hypot(cx, cy)-main-2),
                               abs(branch_radial(cx, cy, cz).Magnitude()-arm-2)))
                for v in (0., 1.):
                    pt, normal = sample(s, u, v)
                    x, y, z = pt.Coord()
                    radial = gp_Vec(x, y, 0) if v == 0 else branch_radial(x, y, z)
                    errors.append(abs(radial.Magnitude()-(main if v == 0 else arm)))
                    tangency.append(normal.Crossed(radial.Normalized()).Magnitude())
        expected = {"tee": {(12, 1)}, "cross": {(12, -1), (12, 1)},
                    "passage": {(12, 1), (10, 1)}}
        assert samples == expected[name.removeprefix("equal-").removeprefix("angled-")], (name, samples)

    elif name in ("corner", "oblique"):
        ball, = [s.Sphere() for s in surfaces if s.GetType() == GeomAbs_Sphere]
        errors.append(abs(ball.Radius() - 3))
        assert len(splines) == 3
        for s in splines:
            # The rolling cylinder must meet the sphere at one end and
            # be tangent to the same two planes along the entire span.
            u = min((0., 1.), key=lambda t: s.Value(t, 0).Distance(ball.Location()))
            for j in range(17):
                pt, normal = sample(s, u, j/16)
                radial = gp_Vec(ball.Location(), pt)
                errors.append(abs(radial.Magnitude()-3))
                tangency.append(normal.Crossed(radial.Normalized()).Magnitude())
                for side in (0., 1.):
                    tangent = sample(s, j/16, side)[1]
                    tangency.append(tangent.Crossed(sample(s, u, side)[1]).Magnitude())
    elif name in ("rail-chain", "ridge", "valley"):
        rounds = [s for s in splines if s.VDegree() == 2]
        assert len(rounds) == (4 if name == "rail-chain" else 3)
        for s in rounds:
            for i in range(17):
                pts = [s.Value(i/16, v) for v in (0., .5, 1.)]
                a, b, c = pts
                x, y, _ = b.Coord()
                u, v = x/60, 1-x/60
                # Circumradius of three points on a transverse section.
                double_area = gp_Vec(a, b).Crossed(gp_Vec(a, c)).Magnitude()
                measured = a.Distance(b)*a.Distance(c)*b.Distance(c)/(2*double_area)
                if name == "rail-chain":
                    expected = 2+4*u if y < 12 else 4-2*u
                    controls = (12, 18.5, 18, 16.875) if x <= 30 else (16.875, 15.75, 14, 18)
                    t = 2*u if x <= 30 else 2*u-1
                    d, e, f = [q-p for p, q in zip(controls, controls[1:])]
                    dh = (d*(1-t)**2+2*e*(1-t)*t+f*t*t)/10
                    dq = left = right = 0.
                    seam = 12.
                else:
                    expected = 2 if y < 6 else 1.5 if y > 18 else 2+2*u
                    left, right = (.4, -.3) if name == "ridge" else (-.3, .4)
                    seam = 10*v**3+42*v*v*u+33*v*u*u+13*u**3
                    dh = (6*v*v-8*v*u+2*u*u)/20
                    dq = (4*v*v-6*v*u+2*u*u)/20
                errors.append(abs(measured-expected))
                for side in (0., 1.):
                    pt, normal = sample(s, i/16, side)
                    slope = left if pt.Y() < seam else right
                    target = (gp_Vec(0, 1, 0) if min(abs(pt.Y()), abs(24-pt.Y())) < TOL
                              else gp_Vec(slope*dq-dh, -slope, 1).Normalized())
                    tangency.append(normal.Crossed(target).Magnitude())
    elif name == "rail":
        s, = [s for s in splines if s.VDegree() == 2]
        for i in range(17):
            for j in range(9):
                pt, normal = sample(s, i/16, j/8)
                x, y, z = pt.Coord()
                u, v = x/60, 1-x/60
                h = 12*v**3 + 75*v*v*u + 30*v*u*u + 18*u**3
                r = 2 + 4*u
                errors.append(abs(math.hypot(y-r, z-h+r)-r))
                if j == 0:
                    slope = (39*v*v - 90*v*u + 24*u*u)/60
                    tangency.append(normal.Crossed(gp_Vec(-slope, 0, 1).Normalized()).Magnitude())
                elif j == 8:
                    tangency.append(normal.Crossed(gp_Vec(0, 1, 0)).Magnitude())
    else:
        rounds = [s for s in splines if s.UDegree() == 2 and s.VDegree() >= 2]
        assert len(rounds) == (12 if name == "ring-chain" else 4), name
        outer = name in ("boss", "variable")
        for s in rounds:
            for i in range(17):
                for j in range(9):
                    pt, normal = sample(s, j/8, i/16)
                    x, y, z = pt.Coord()
                    rho = math.hypot(x, y)
                    r = 5-2*x/rho if name == "variable" else 3
                    base = 12
                    if name == "ring-chain":
                        outer = rho > 14
                        if outer:
                            base = 0 if z < 6 else 12
                            r = 1.5 if base == 0 else 3-x/rho
                    center = 20-r if outer else 8+r
                    h = 12+r if name == "junction" else abs(base-r)
                    errors.append(abs(math.hypot(rho-center, z-h)-r))
                    if j in (0, 8):
                        target = gp_Vec(0, 0, 1) if abs(z-base) < TOL else gp_Vec(x/rho, y/rho, 0)
                        tangency.append(normal.Crossed(target).Magnitude())
    tolerance = 2e-6 if name in ("rational-fork", "fork", "three-roofs", "crown", "trough", "tee", "cross", "passage", "equal-tee", "equal-cross", "angled-tee", "loop", "split") else TOL
    assert all(math.isfinite(x) and x < tolerance for x in errors+tangency), (name, max(errors), max(tangency))
    return dict(case=name, valid_solid=True, self_intersection_check=True, faces=len(surfaces),
                volume_mm3=props.Mass(), relative_volume_error=relative,
                radius_samples=len(errors), max_radius_error_mm=max(errors),
                tangent_samples=len(tangency), max_tangent_sine=max(tangency))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise ValueError("Run with assertions enabled")
    print(json.dumps([check(args.directory / f"{n}.step", n) for n in CASES], indent=2))
