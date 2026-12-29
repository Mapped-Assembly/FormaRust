"use strict";

// The two offline replays share exact indexed meshes, camera-space depth
// and two-sided shading. The viewer supplies width, rows, pixels and depth.
function expand([points,indices]) {
  const result=new Float64Array(3*indices.length);
  for(let i=0;i<indices.length;i++) {
    const j=3*indices[i];
    result[3*i]=points[j];
    result[3*i+1]=points[j+1];
    result[3*i+2]=points[j+2];
  }
  return result;
}

// Project the three corners and rasterize a two-sided triangle. Coordinates
// and depth use the same scale so the face normal is in camera space.
function triangle(data, a, b, c, color) {
  const W = width, H = rows;
  const x = data[a], y = data[a+1], z = data[a+2];
  const x1 = data[b], y1 = data[b+1], z1 = data[b+2];
  const x2 = data[c], y2 = data[c+1], z2 = data[c+2];
  const left = Math.max(0,Math.ceil(Math.min(x,x1,x2)));
  const right = Math.min(W-1,Math.floor(Math.max(x,x1,x2)));
  const top = Math.max(0,Math.ceil(Math.min(y,y1,y2)));
  const bottom = Math.min(H-1,Math.floor(Math.max(y,y1,y2)));
  if (left>right || top>bottom) return;
  const dx=x1-x, dy=y1-y, dz=z1-z, ex=x2-x, ey=y2-y, ez=z2-z;
  const det=dx*ey-ex*dy;
  if (Math.abs(det)<1e-7) return;
  const nx=dy*ez-dz*ey, ny=dz*ex-dx*ez;
  const length=Math.sqrt(nx*nx+ny*ny+det*det);
  const light=Math.max(0,Math.sign(det)*(-.47*nx-.73*ny+.49*det)/length);
  const edge=1-Math.abs(det)/length;
  const shade=.42+.64*light+.14*edge;
  const light2=light*light, light4=light2*light2;
  const shine=58*light4*light4*light4*light2+42*edge*edge*edge;
  const r=Math.min(255,Math.round(color[0]*shade+shine));
  const g=Math.min(255,Math.round(color[1]*shade+shine));
  const bl=Math.min(255,Math.round(color[2]*shade+shine+7));
  for (let row=top; row<=bottom; row++) {
    let u=((left-x)*ey-(row-y)*ex)/det, v=((row-y)*dx-(left-x)*dy)/det;
    for (let col=left, i=row*W+col; col<=right; col++,i++,u+=ey/det,v-=dy/det) {
      if (u<0 || v<0 || u+v>1) continue;
      const d=z+u*dz+v*ez;
      if (d<=depth[i]) continue;
      depth[i]=d;
      pixels[i*4]=r;
      pixels[i*4+1]=g;
      pixels[i*4+2]=bl;
      pixels[i*4+3]=255;
    }
  }
}
