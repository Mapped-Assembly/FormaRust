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
from OCP.GeomAbs import GeomAbs_BSplineSurface, GeomAbs_Sphere
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt, gp_Vec

CASES = ("boss", "variable", "bore", "junction", "corner", "rail",
         "oblique", "ring-chain", "rail-chain", "ridge", "valley",
         "network", "crown", "trough", "tee", "cross", "passage",
         "equal-tee", "equal-cross", "angled-tee", "reentrant", "loop", "split",
         "mixed", "mixed-l", "fold", "fold-contact", "fork", "pinch", "loft-all",
         "return-fold", "river", "quartic", "weave", "notch")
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



def rounded_l_volume() -> float:
    """Integrate the areas of parallel sections of the rounded L-profile."""
    axial, rim = 4., 2.
    area = 44*32-18*18 - (4-math.pi)*axial**2
    perimeter = 2*(44+32)-6*(2-math.pi/2)*axial
    # Axial corners are five convex and one concave. The inward parallel
    # area is A-P*d+pi*d² while the offset remains a simple contour.
    return 16*area-2*perimeter*rim**2*(1-math.pi/4)+2*math.pi*rim**3*(5/3-math.pi/2)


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



def radius_law(t: float, start: float, end: float) -> float:
    """Cubic Hermite interpolation between the fixed third-points."""
    knots = [2., start, end, 2.]
    i = max(0, min(int(3*t), 2))
    u = 3*t-i
    return knots[i]+(knots[i+1]-knots[i])*u*u*(3-2*u)


def loft_override_volume() -> float:
    """Remove the exact extra wedge area for every rotated loft edge."""
    scale = math.hypot(1, .25)
    width, depth = (size-4*(scale+.25) for size in (40, 30))
    angle = math.acos(.25/scale)
    bottom_top_x = [(width, math.pi-angle), (width-8, angle)]
    bottom_top_y = [(depth, math.pi-angle), (depth-8, angle)]
    upright = [(16*math.sqrt(1.125), math.acos((.25/scale)**2))]
    runs = bottom_top_x + bottom_top_y + upright + bottom_top_x + upright + bottom_top_y + upright*2
    volume = network_volume()
    for i, (length, theta) in enumerate(runs):
        r = 1.25+i/8
        # Mean of (2+(r-2)*smoothstep)^2 on the two end thirds.
        ramp = 4+2*(r-2)+13*(r-2)**2/35
        square = (2*ramp+r*r)/3
        volume -= length*(math.tan(theta/2)-theta/2)*(square-4)
    return volume


def check_loft_members(splines: list[BRepAdaptor_Surface], errors: list[float],
                       tangency: list[float]) -> None:
    """Recover each edge by its two support planes in the unrotated loft."""
    roll, yaw = math.radians(12), math.radians(21)

    def local(p: gp_Pnt | gp_Vec) -> gp_Vec:
        """Undo the fixture placement for both points and unit normals."""
        x, y, z = p.Coord()
        t = y*math.cos(yaw)-x*math.sin(yaw)
        return gp_Vec(x*math.cos(yaw)+y*math.sin(yaw), t*math.cos(roll)+z*math.sin(roll),
                      z*math.cos(roll)-t*math.sin(roll))

    planes = [(gp_Vec(0, 0, -1), 0.), (gp_Vec(0, 0, 1), 20.),
              (gp_Vec(0, -1, .25), 15.), (gp_Vec(1, 0, .25), 20.),
              (gp_Vec(0, 1, .25), 15.), (gp_Vec(-1, 0, .25), 20.)]
    pairs = [(0, 2), (1, 2), (0, 3), (1, 3), (2, 3), (0, 4),
             (1, 4), (3, 4), (0, 5), (1, 5), (2, 5), (4, 5)]
    scale = math.hypot(1, .25)
    w, d = (size-4*(scale+.25) for size in (40, 30))
    counts = [0]*12
    for s in splines:
        assert s.VDegree() == 2
        ids = []
        for v in (0., 1.):
            p = local(s.Value(.5, v))
            ids.append(min(range(6), key=lambda k: abs(planes[k][0].Dot(p)-planes[k][1])))
        a, b = sorted(ids)
        edge = pairs.index((a, b))
        counts[edge] += 1
        for j in range(13):
            u = j/12
            p, q, r = [s.Value(u, v) for v in (0., .5, 1.)]
            x, y, z = local(p).Coord()
            if a <= 1:
                t = .5+(x/(w-8*a) if b in (2, 4) else y/(d-8*a))
            else:
                # Project onto the sloping intersection of the two inset planes.
                t = ((z-2)-.25*(abs(x)-w/2+abs(y)-d/2))/(16*1.125)
            assert -TOL <= t <= 1+TOL
            actual = section_radius(p, q, r)
            errors.append(abs(actual-radius_law(t, 1.25+edge/8, 1.25+edge/8)))
            for v, index in zip((0., 1.), ids):
                pt, normal = sample(s, u, v)
                axis, distance = planes[index]
                assert abs(axis.Dot(local(pt))-distance) < TOL
                tangency.append(axis.Normalized().Crossed(local(normal)).Magnitude())
    assert counts == [3]*12, counts


def mixed_volume(concave: bool) -> float:
    """Integrate removed cross sections relative to a constant rim."""
    q = 1-math.pi/4
    if concave:
        # Five convex corners and one reentrant corner at (18,14).
        area = 44*32-18*18-q*(5**2+4*4**2-3**2)
        perimeter = 2*(44+32)-2*q*(5+4*4+3)
        base = 16*area-8*perimeter*q+16*math.pi*(5/3-math.pi/2)
        edges = [(35, 3., 3.), (35, 1.5, 1.5)]
    else:
        # Dilation of the inner 36 x 26 x 16 box by a 2 mm ball.
        base = 36*26*16+4*(36*26+36*16+26*16)+4*math.pi*(36+26+16)+32*math.pi/3
        edges = [(16, 3., 3.), (16, 1.5, 2.5), (16, 4., 4.),
                 (36, 3.5, 3.5), (26, 2.8, 2.8)]
    return base-sum(length*q*(radius_law((i+t)/3, a, b)**2-4)*w/3
                    for length, a, b in edges for i in range(3) for t, w in quadrature())


def saddle_volume(pinch: bool) -> float:
    """Integrate the absolute product and the segment between each pair of planes."""
    if pinch:
        base = 40*30*20-.0006*(2*20**3/3)*15**2
        arms = [(20, 2.), (20, 3.)]
    else:
        base = 40*30*20+.0125*20**2*15**2
        arms = [(20, 2.), (20, 3.), (15, 1.5), (15, 2.5)]
    for length, r in arms:
        for t, w in quadrature():
            slope = .0006*(length*t)**2 if pinch else .0125*length*t
            base += (-1 if pinch else 1)*length*w*r*r*(slope-math.atan(slope))
    return base


# Lower and upper bounds of each straight edge before rounding. The
# negative octant of the removed tool touches three reentrant edges.
def notch_edges() -> list[tuple[int, tuple[int,...], tuple[int,...], float, bool]]:
    """Enumerate the edges of a box with its upper positive octant removed."""
    result = []
    sizes = (24,20,15)
    values = {0:1.5, 7:2.75, 14:3.25, 3:1.25, 10:2.5, 17:3.5}
    for k in range(3):
        pairs = []
        for a,b in [(-1,-1),(-1,1),(1,-1),(1,1),(0,0),(0,1),(1,0)]:
            def point(t: int) -> tuple[int,...]:
                """Locate one endpoint in stock coordinates."""
                p = [a,b]
                p.insert(k,t)
                return tuple(x*r+d for x,r,d in zip(p,sizes,(0,0,15)))
            pairs.append((point(-1 if a*b else 0),point(0 if a==b==1 else 1),a==b==0))
        for p,q,inner in sorted(pairs):
            result.append((k,p,q,values.get(len(result),2.),inner))
    return result


def notch_volume() -> float:
    """Flux of the rounded solid, decomposed into edges and local corner corrections.

    Cut a small box around each vertex and use that vertex as flux origin.
    Flat walls have zero moment. Account for the missing length of each
    quarter cylinder before adding the curved vertex patch's signed flux.
    """
    result = 48*40*30-24*20*15
    corners: dict[tuple[int,...], dict[int,tuple[float,bool]]] = {}
    for k,p,q,r,inner in notch_edges():
        result += (1 if inner else -1)*(q[k]-p[k])*r*r*(1-math.pi/4)
        for point in (p,q):
            corners.setdefault(point,{})[k] = (r,inner)
    angles = [(math.cos(t*math.pi/2),math.sin(t*math.pi/2),w*math.pi/2) for t,w in quadrature()]
    for corner in corners.values():
        radii = [corner[k][0] for k in range(3)]
        inner = [k for k in range(3) if corner[k][1]]
        reflex = len(inner)==1
        pole = inner[0] if reflex else radii.index(min(radii))
        a,b,c = (radii[k%3] for k in (pole+1,pole+2,pole))
        sign = 1 if inner else -1
        for co,si,w in angles:
            r = b*co*co+a*si*si
            d = 2*(a-b)*co*si
            lateral = -c*(a*a+b*b) if reflex else a*a*(c*co+b*(1-co))+b*b*(c*co+a*(1-co))
            result -= sign*w*(si+co-1)*(lateral+c*c*r)/3
            for h,v,weight in angles:
                if reflex:
                    length = c+r*(1-h)
                    x,y = c-length*co,c-length*si
                    xu,yu = length*si-d*(1-h)*co,-length*co-d*(1-h)*si
                    xv,yv = -r*v*co,-r*v*si
                else:
                    x,y = b+(c*(1-co)-b)*h,a+(c*(1-si)-a)*h
                    xu,yu = c*si*h,-c*co*h
                    xv,yv = (b-c*(1-co))*v,(a-c*(1-si))*v
                z,zu,zv = r*(1-v),d*(1-v),-r*h
                flux = x*(yu*zv-zu*yv)+y*(zu*xv-xu*zv)+z*(xu*yv-yu*xv)
                result += sign*w*weight*flux/3
    return result


def check_notch(splines: list[Any], errors: list[float], tangency: list[float]) -> None:
    """Check the cylinder radius through both vertex contacts and match each end normal."""
    arms = [s for s in splines if s.UDegree()==1]
    corners = [s for s in splines if s.UDegree()==6]
    assert len(arms)==21 and len(corners)==14
    remaining = notch_edges()
    for s in arms:
        middle = s.Value(.5,.5).Coord()
        axis = max(range(3),key=lambda k:abs(s.Value(1,.5).Coord()[k]-s.Value(0,.5).Coord()[k]))
        i,j = [k for k in range(3) if k!=axis]
        edge, = [e for e in remaining if e[0]==axis and e[1][axis]<middle[axis]<e[2][axis]
                 and max(abs(e[1][k]-middle[k]) for k in (i,j))<4]
        remaining.remove(edge)
        _,p,_,r,_ = edge
        for u in (0.,.25,.5,.75,1.):
            for v in (0.,.25,.5,.75,1.):
                point,n = sample(s,u,v)
                d = [abs(a-b) for a,b in zip(point.Coord(),p)]
                errors.append(abs(math.hypot(d[i]-r,d[j]-r)-r))
                if v in (0.,1.):
                    tangency.append(math.sqrt(n.Coord()[axis]**2+min(n.Coord()[i]**2,n.Coord()[j]**2)))
                if u in (0.,1.) and 0<v<1:
                    # The matching parametric boundary may be reversed.
                    candidates = [sample(c,x,y) for c in corners for t in (v,1-v)
                                  for x,y in [(0,t),(1,t),(t,0),(t,1)]
                                  if c.Value(x,y).Distance(point)<1e-7]
                    assert candidates
                    tangency.append(max(n.Crossed(m).Magnitude() for _,m in candidates))


def field(name: str, x: float, y: float) -> tuple[float, float, float]:
    """Height above 20 and the Cartesian derivatives of one source roof."""
    if name == "quartic":
        return 1e-6*x**4*y, 4e-6*x**3*y, 1e-6*x**4
    if name == "river":
        d = x*x-64
        return .00045*d*(y-.006*d), .0009*x*(y-.012*d), .00045*d
    a, b = x-y*y/100, y-x*x/100
    return .01*a*b, .01*(b-.02*x*a), .01*(a-.02*y*b)


def center(name: str, axis: int, t: float, root: float) -> tuple[float, float, float]:
    """Solve offset coincidence in the two contact ordinates using analytic slopes."""
    def height(s: float) -> tuple[float, float]:
        """Transverse height and slope."""
        f = field(name, s, t) if axis else field(name, t, s)
        return f[0], f[2-axis]
    sign = math.copysign(1., height(root)[1])
    def offset(x: float, side: float) -> tuple[float, float]:
        """Project the contact along its unit normal by 2 mm."""
        h, d = height(x)
        return x-2*side*d/math.hypot(1, d), side*h+2/math.hypot(1, d)
    a = b = root
    for _ in range(12):
        x, z = offset(a, -sign)
        y, w = offset(b, sign)
        if max(abs(x-y), abs(z-w)) < 1e-13:
            break
        la, lb = -sign*height(a)[1], sign*height(b)[1]
        da = ((w-z)-lb*(y-x))/(la-lb)
        db = da-(y-x)
        a += da*1e-6/(offset(a+1e-6, -sign)[0]-x)
        b += db*1e-6/(offset(b+1e-6, sign)[0]-y)
    else:
        raise ArithmeticError("Section offset did not converge")
    # The two original polynomial pieces integrate exactly with three nodes.
    def sharp(l: float, r: float) -> float:
        """Area under one sharp flank, relative to z=20."""
        return (r-l)*sum(w*abs(height((l+r+q*(r-l))/2)[0])
                         for q, w in [(-math.sqrt(.6), 5/18), (0, 4/9), (math.sqrt(.6), 5/18)])
    def arc(s: float) -> float:
        """Primitive for a circle of radius two."""
        return z*s-.5*s*math.sqrt(4-s*s)-2*math.asin(s/2)
    return x, z+20, arc(b-x)-arc(a-x)-sharp(a, root)-sharp(root, b)


def curved_network_volume(name: str) -> float:
    """Integrate the original absolute polynomial and each disjoint replacement strip."""
    if name not in ("river", "quartic", "weave"):
        raise ValueError(f"Unknown curved network {name!r}")
    if name == "quartic":
        return 24000+288+160*sum(w*(.16*t**4-math.atan(.16*t**4)) for t,w in quadrature())
    nodes = list(quadrature())
    def seam(axis: int, t: float) -> float:
        """Area added by all transverse trims at one station."""
        if name == "river":
            roots = [-8., 8.] if axis else [.006*(t*t-64)]
        else:
            roots = [.01*t*t]
        return sum(center(name, axis, t, v)[2] for v in roots)
    if name == "river":
        base = sum(2*w*(b-a)*.00045*abs(d)*(225+(.006*d)**2)
                   for a,b in [(0,8),(8,20)] for t,w in nodes for d in [(a+(b-a)*t)**2-64])
        spans = [[-20,-8,8,20],[-15,0,15]]
    else:
        def section(y: float) -> float:
            """Integrate in x between every real polynomial root on this row."""
            xs = [-20., y*y/100, 20.]
            if 0 < y < 4:
                xs = [-20., -10*math.sqrt(y), y*y/100, 10*math.sqrt(y), 20.]
            return sum(w*(b-a)*abs(field(name,a+(b-a)*t,y)[0])
                       for a,b in zip(xs,xs[1:]) for t,w in nodes)
        base = sum(w*(15*section(-15*t)+8*t*section(4*t*t)+11*section(4+11*t))
                   for t,w in nodes)
        spans = [[-20,0,20],[-15,0,15]]
    return 24000+base+sum(w*(b-a)*seam(i,a+(b-a)*t) for i,limits in enumerate(spans)
                          for a,b in zip(limits,limits[1:]) for t,w in nodes)


def check_graph(name: str, splines: list[Any], errors: list[float], tangency: list[float]) -> None:
    """Compare the circular arcs with analytic centers and the independent surface gradients."""
    spans = set()
    for s in splines:
        if s.VDegree() != 2:
            continue
        a, b = s.Value(0,.5), s.Value(1,.5)
        axis = int(abs(a.X()-b.X()) < abs(a.Y()-b.Y()))
        for j in range(1, 12):
            u = j/12
            x, y, _ = s.Value(u, .5).Coord()
            t = y if axis else x
            if name == "river":
                root = math.copysign(8., x) if axis else .006*(x*x-64)
            else:
                root = 0. if name == "quartic" else .01*t*t
            spans.add((axis, root if axis and name == "river" else 0,
                       int(x > -8)+int(x > 8) if name == "river" and not axis else int(t>0)))
            pos, z, _ = center(name, axis, t, root)
            c = gp_Pnt(pos, t, z) if axis else gp_Pnt(t, pos, z)
            for v in (0., .25, .5, .75, 1.):
                errors.append(abs(c.Distance(s.Value(u,v))-2))
            if s.Value(u,0).Distance(s.Value(u,1)) < 1e-5:
                continue
            for v in (0., 1.):
                q,n = sample(s,u,v)
                f,dx,dy = field(name,q.X(),q.Y())
                assert abs(q.Z()-20-abs(f)) < 2e-6
                sign = math.copysign(1., f)
                tangency.append(n.Crossed(gp_Vec(-sign*dx,-sign*dy,1).Normalized()).Magnitude())
    assert len(spans) == {"quartic":2, "river":7, "weave":4}[name], spans


def folded(v: float) -> tuple[float, float]:
    """Return the independent quintic Y ordinate and its derivative."""
    control = [0, 22, 24, 2, 4, 26]
    y = sum(math.comb(5, i)*v**i*(1-v)**(5-i)*c for i, c in enumerate(control))
    dy = sum(5*math.comb(4, i)*v**i*(1-v)**(4-i)*(b-a)
             for i, (a, b) in enumerate(zip(control, control[1:])))
    return y, dy


def fold_volume(seam: bool, reverse: bool = False) -> float:
    """Integrate z dy on the folded curve, including its backward part."""
    def section(t: float) -> float:
        """Station area, omitting the common parabolic height."""
        def height(v: float) -> float:
            """The independent section height polynomial."""
            return 10+50*v-30*v*v if reverse else 10+20*v
        a, b, area = 0., 1., 0.
        for left, r in ([(True, 2.)] if seam else [(True, 1.5+t), (False, 2.)]):
            lo, hi = (0., .3) if left else (.7, 1.)
            for _ in range(56):
                v = (lo+hi)/2
                y, dy = folded(v)
                dz = 50-60*v if reverse else 20
                h = math.hypot(dy, dz)
                gap = 10+20*v+r*dy/h-16 if seam else y+dz*r/h-(r if left else 26-r)
                if gap < 0:
                    lo = v
                else:
                    hi = v
            cy = y+(-1 if seam else 1)*dz*r/h
            cz = height(v)+(1 if seam else -1)*r*dy/h
            theta = math.atan2(dy, -dz)
            if seam:
                area += 14*cy
                start, end = -math.pi/2, theta-math.pi
            elif left:
                start, end = math.pi, theta
            else:
                start, end = theta, 0.
            def integral(angle: float) -> float:
                """Primitive of z dy along a circle in the section plane."""
                return cz*r*math.cos(angle)-r*r*(angle/2-math.sin(2*angle)/4)
            area += integral(end)-integral(start)
            if left:
                a = v
            else:
                b = v
        return area+sum(w*(b-a)*height(a+(b-a)*v)*folded(a+(b-a)*v)[1]
                        for v, w in quadrature())
    return 40*(26*4/3+sum(w*section(t) for t, w in quadrature()))



def volume(name: str) -> float:
    """Integrate the removed or added quarter-round sections analytically."""
    if name == "notch":
        return notch_volume()
    if name in ("river", "quartic", "weave"):
        return curved_network_volume(name)
    if name == "return-fold":
        return fold_volume(False, True)
    if name == "loft-all":
        return loft_override_volume()
    if name in ("fork", "pinch"):
        return saddle_volume(name == "pinch")
    if name in ("fold", "fold-contact"):
        return fold_volume(name == "fold-contact")
    if name in ("mixed", "mixed-l"):
        return mixed_volume(name == "mixed-l")
    if name == "angled-tee":
        return angled_volume(math.pi/3)
    if name in ("equal-tee", "equal-cross"):
        return branch_volume(12., 12., 2 if name == "equal-cross" else 1)
    if name in ("loop", "split"):
        return multiple_trim_volume(name == "loop")
    if name == "reentrant":
        return rounded_l_volume()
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
    BRepGProp.VolumeProperties_s(solid, props, 1e-10)
    relative = abs(props.Mass() / volume(name) - 1)
    assert relative < TOL, (name, props.Mass(), volume(name))
    surfaces = [BRepAdaptor_Surface(TopoDS.Face_s(face)) for face in traverse(solid, TopAbs_FACE)]
    splines = [s for s in surfaces if s.GetType() == GeomAbs_BSplineSurface]
    errors: list[float] = []
    tangency: list[float] = []
    if name == "notch":
        check_notch(splines, errors, tangency)
    elif name in ("river", "quartic", "weave"):
        check_graph(name, splines, errors, tangency)
    elif name == "loft-all":
        balls = [s.Sphere() for s in surfaces if s.GetType() == GeomAbs_Sphere]
        assert len(balls) == 8
        errors.extend(abs(b.Radius()-2) for b in balls)
        check_loft_members(splines, errors, tangency)
    elif name in ("fork", "pinch"):
        arms: set[int] = set()
        for s in splines:
            if s.VDegree() != 2:
                continue
            x, y, _ = s.Value(.5, .5).Coord()
            along_x = abs(x) > abs(y)
            arm = int(x > 0) if along_x else 2+int(y > 0)
            arms.add(arm)
            r = (2., 3., 1.5, 2.5)[arm]
            for j in range(13):
                u = j/12
                x, y, _ = s.Value(u, .5).Coord()
                slope = .0006*x*x if name == "pinch" else .0125*max(abs(x), abs(y))
                cz = 20+(-r if name == "pinch" else r)*math.hypot(1, slope)
                center = gp_Pnt(x if along_x else 0, 0 if along_x else y, cz)
                for v in (0., .25, .5, .75, 1.):
                    errors.append(abs(center.Distance(s.Value(u, v))-r))
                if slope < 1e-6:
                    continue  # collapsed endpoint, checked by radius and solid incidence
                for v in (0., 1.):
                    pt, normal = sample(s, u, v)
                    px, py, z = pt.Coord()
                    if name == "pinch":
                        h = 20-.0006*px*px*abs(py)
                        dx, dy = -.0012*px*abs(py), -math.copysign(.0006*px*px, py)
                    else:
                        h = 20+.0125*abs(px*py)
                        dx = math.copysign(.0125*abs(py), px)
                        dy = math.copysign(.0125*abs(px), py)
                    assert abs(h-z) < 2e-6
                    tangency.append(normal.Crossed(gp_Vec(-dx, -dy, 1).Normalized()).Magnitude())
        assert arms == set(range(2 if name == "pinch" else 4))
    elif name in ("fold", "fold-contact", "return-fold"):
        arcs = [s for s in splines if s.VDegree() == 2]
        assert len(arcs) >= (1 if name == "fold-contact" else 2)
        for s in arcs:
            for j in range(17):
                u = j/16
                a, b, c = [s.Value(u, v) for v in (0., .5, 1.)]
                x = a.X()
                r = 2 if name == "fold-contact" or b.Y() > 13 else 2+x/40
                errors.append(abs(section_radius(a, b, c)-r))
                for v in (0., 1.):
                    pt, normal = sample(s, u, v)
                    x, y, z = pt.Coord()
                    arch = 2-x*x/200
                    if min(abs(y), abs(26-y)) < TOL:
                        ref = gp_Vec(0, 1, 0)
                    elif name == "fold-contact" and v == 0:
                        assert abs(z-arch-14) < TOL
                        ref = gp_Vec(x/100, 0, 1)
                    else:
                        t = (z-arch-10)/20
                        if name == "return-fold":
                            t = (50+math.copysign(math.sqrt(2500-120*(z-arch-10)), y-13))/60
                        expected, dy = folded(t)
                        assert abs(y-expected) < 2e-6
                        ref = gp_Vec(x*dy/100, 60*t-50 if name == "return-fold" else -20, dy)
                    tangency.append(normal.Crossed(ref.Normalized()).Magnitude())
    elif name in ("mixed", "mixed-l"):
        ramps = 0
        seen_radii: set[int] = set()
        for s in splines:
            if s.VDegree() != 2 or s.UDegree() not in (1, 3):
                continue
            if s.UDegree() == 3:
                ramps += 1
            for j in range(9):
                u = j/8
                a, b, c = [s.Value(u, v) for v in (0., .5, 1.)]
                x, y, z = b.Coord()
                radius = 2.
                if name == "mixed":
                    if abs(a.Z()-c.Z()) < TOL:
                        start, end = ((3., 3.) if y < 0 else (1.5, 2.5)) if x > 0 else (
                            (4., 4.) if y < 0 else (2., 2.))
                        radius = radius_law((z-2)/16, start, end)
                    elif z < 10:
                        if abs(a.X()-c.X()) < TOL and y < 0:
                            radius = radius_law((x+18)/36, 3.5, 3.5)
                        if abs(a.Y()-c.Y()) < TOL and x > 0:
                            radius = radius_law((y+13)/26, 2.8, 2.8)
                elif abs(a.Z()-c.Z()) < TOL:
                    radius = 5 if x < 5 and y < 5 else 3 if 17 < x < 22 and 13 < y < 18 else 4
                elif y < 4 and abs(a.X()-c.X()) < TOL:
                    r = 1.5 if z < 8 else 3.
                    radius = radius_law((x-5)/35, r, r)
                errors.append(abs(section_radius(a,b,c)-radius))
                seen_radii.add(round(100*radius))
                for v in (0., 1.):
                    _, normal = sample(s, u, v)
                    tangency.append(min(normal.Crossed(axis).Magnitude() for axis in
                                        (gp_Vec(1,0,0),gp_Vec(0,1,0),gp_Vec(0,0,1))))
        assert ramps == (11 if name == "mixed" else 4), ramps
        assert {150, 200, 300, 400} <= seen_radii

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
    elif name == "reentrant":
        assert len(splines) == 36
        for s in splines:
            if s.UDegree() == s.VDegree() == 1:
                continue
            for j in range(9):
                t = j/8
                if s.UDegree() == 1:
                    errors.append(abs(section_radius(*(s.Value(t, v) for v in (0., .5, 1.)))-4))
                    continue
                errors.append(abs(section_radius(*(s.Value(u, t) for u in (0., .5, 1.)))-2))
                for u in (0., 1.):
                    pt, normal = sample(s, u, t)
                    if min(abs(pt.Z()), abs(pt.Z()-16)) < TOL:
                        tangency.append(math.hypot(normal.X(), normal.Y()))
                    else:
                        tangency.append(abs(normal.Z()))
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
    tolerance = 2e-6 if name in ("return-fold", "river", "quartic", "weave", "crown", "trough", "tee", "cross", "passage", "equal-tee", "equal-cross", "angled-tee", "loop", "split", "fork", "pinch", "fold", "fold-contact") else TOL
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
