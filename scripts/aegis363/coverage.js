"use strict";

// The triangle soup is fixed across poses. Cache only topology, never positions.
// The installation viewer supplies an unindexed stream and caches its still image.
const coverageTopology = new WeakMap();

function coverageFeatures(indices) {
  if (coverageTopology.has(indices)) return coverageTopology.get(indices);
  const vertices=new Set(), edges=new Set(), endpoints=[];
  // Pilot vertex IDs are below 2^16, so the packed key is exactly representable.
  for(let i=0;i<indices.length;i+=3) {
    for(let k=0;k<3;k++) {
      const a=indices[i+k], b=indices[i+(k+1)%3];
      vertices.add(3*a);
      const key=Math.min(a,b)*65536+Math.max(a,b);
      if(!edges.has(key)) {
        edges.add(key);
        endpoints.push(3*a,3*b);
      }
    }
  }
  const features={edges:Uint32Array.from(endpoints),vertices:Uint32Array.from(vertices)};
  coverageTopology.set(indices,features);
  return features;
}

// Orthographic ray intersections with the outer distance surface. The offset
// of a triangle is its parallel faces, three edge cylinders and vertex balls.
// Taking the nearest hit over the union gives the exterior even at skin folds.
// As in triangle(), all three coordinates and the radius are in pixel units.
function drawCoverage(projected, indices, radiusPx, color) {
  const r=radiusPx, rr=r*r, W=width, H=rows, p=projected;
  const features=indices && coverageFeatures(indices);
  const size=indices ? indices.length : p.length/3;

  function shade(i,z,nx,ny,nz) {
    depth[i]=z;
    // Matte weave, a narrow satin highlight and a cool grazing reflection.
    const light=Math.max(0,-.47*nx-.73*ny+.49*nz);
    const grazing=1-nz, edge=grazing*grazing*grazing;
    const l2=light*light, l4=l2*l2;
    const weave=((i%W+(Math.floor(i/W)>>1))&1) ? .96 : 1.04;
    const value=(.47+.62*light+.12*edge)*weave;
    const glint=19*l4*l4;
    pixels[i*4]=color[0]*value+glint+8*edge;
    pixels[i*4+1]=color[1]*value+glint+24*edge;
    pixels[i*4+2]=color[2]*value+glint+35*edge;
    pixels[i*4+3]=255;
  }

  function face(a,b,c) {
    const dx=p[b]-p[a],dy=p[b+1]-p[a+1],dz=p[b+2]-p[a+2];
    const ex=p[c]-p[a],ey=p[c+1]-p[a+1],ez=p[c+2]-p[a+2];
    const det=dx*ey-ex*dy;
    if(det===0) return;
    const u=dy*ez-dz*ey, v=dz*ex-dx*ez;
    const inv=Math.sign(det)/Math.sqrt(u*u+v*v+det*det);
    const nx=u*inv,ny=v*inv,nz=det*inv;
    const x=p[a]+r*nx,y=p[a+1]+r*ny,z=p[a+2]+r*nz;
    const x0=Math.max(0,Math.ceil(x+Math.min(0,dx,ex)));
    const x1=Math.min(W-1,Math.floor(x+Math.max(0,dx,ex)));
    const y0=Math.max(0,Math.ceil(y+Math.min(0,dy,ey)));
    const y1=Math.min(H-1,Math.floor(y+Math.max(0,dy,ey)));
    for(let row=y0;row<=y1;row++) {
      let s=((x0-x)*ey-(row-y)*ex)/det, t=((row-y)*dx-(x0-x)*dy)/det;
      for(let col=x0,i=row*W+col;col<=x1;col++,i++,s+=ey/det,t-=dy/det) {
        if(s<0 || t<0 || s+t>1) continue;
        const hit=z+s*dz+t*ez;
        if(hit>depth[i]) shade(i,hit,nx,ny,nz);
      }
    }
  }

  function edge(a,b) {
    const x=p[a], y=p[a+1], z=p[a+2];
    const dx=p[b]-x,dy=p[b+1]-y,dz=p[b+2]-z;
    const q=dx*dx+dy*dy, l=q+dz*dz;
    if(q===0) return; // End balls cover view-parallel edges.
    const x0=Math.max(0,Math.ceil(Math.min(x,p[b])-r));
    const x1=Math.min(W-1,Math.floor(Math.max(x,p[b])+r));
    const y0=Math.max(0,Math.ceil(Math.min(y,p[b+1])-r));
    const y1=Math.min(H-1,Math.floor(Math.max(y,p[b+1])+r));
    const zMax=Math.max(z,p[b+2])+r;
    for(let row=y0;row<=y1;row++) {
      const v=row-y;
      for(let col=x0,i=row*W+col;col<=x1;col++,i++) {
        if(depth[i]>=zMax) continue;
        // Solve distance to the infinite axis along this ray, then check
        // that the closest point on the axis belongs to the finite edge.
        const u=col-x,cross=dx*v-dy*u;
        const h2=rr-cross*cross/q;
        if(h2<0) continue;
        const h=Math.sqrt(h2*l/q), s=(u*dx+v*dy)/q, t=s+h*dz/l;
        if(t<0 || t>1) continue;
        const hit=z+s*dz+h;
        if(hit>depth[i]) shade(i,hit,(u-t*dx)/r,(v-t*dy)/r,h*q/(l*r));
      }
    }
  }

  function ball(a) {
    const x=p[a], y=p[a+1], z=p[a+2];
    const x0=Math.max(0,Math.ceil(x-r)), x1=Math.min(W-1,Math.floor(x+r));
    const y0=Math.max(0,Math.ceil(y-r)), y1=Math.min(H-1,Math.floor(y+r));
    for(let row=y0;row<=y1;row++) {
      const v=row-y;
      for(let col=x0,i=row*W+col;col<=x1;col++,i++) {
        if(depth[i]>=z+r) continue;
        const u=col-x, h2=rr-u*u-v*v;
        if(h2<0) continue;
        const h=Math.sqrt(h2);
        if(z+h>depth[i]) shade(i,z+h,u/r,v/r,h/r);
      }
    }
  }

  for(let i=0;i<size;i+=3) {
    const a=3*(indices ? indices[i] : i);
    const b=3*(indices ? indices[i+1] : i+1);
    const c=3*(indices ? indices[i+2] : i+2);
    face(a,b,c);
    if(!features) {
      edge(a,b); edge(b,c); edge(c,a);
      ball(a); ball(b); ball(c);
    }
  }
  if(features) {
    const {edges,vertices}=features;
    for(let i=0;i<edges.length;i+=2) edge(edges[i],edges[i+1]);
    for(let i=0;i<vertices.length;i++) ball(vertices[i]);
  }
}
