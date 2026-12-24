// Deterministic orthographic comparison. Both images share the same frame.
const $=id=>document.getElementById(id),suite=JSON.parse($('suite').textContent);
const W=1024,H=768,rad=Math.PI/180;
const sub=(a,b)=>a.map((x,i)=>x-b[i]);
const dot=(a,b)=>a[0]*b[0]+a[1]*b[1]+a[2]*b[2];
const cross=([a,b,c],[x,y,z])=>[b*z-c*y,c*x-a*z,a*y-b*x];
const unit=a=>{const m=Math.hypot(...a)||1;return a.map(x=>x/m);};

function camera(c,data){
  const [a,b]=c.view.map(x=>x*rad);
  const eye=[Math.cos(a)*Math.cos(b),Math.sin(a)*Math.cos(b),Math.sin(b)];
  const right=unit(cross([0,0,1],eye)),up=cross(eye,right);
  const project=p=>[dot(right,p),-dot(up,p),dot(eye,p)];
  const lo=[Infinity,Infinity],hi=[-Infinity,-Infinity];
  for(const part of [data.bare,data.part])for(const face of part.mesh)for(const p of face){
    const q=project(p);
    for(let i=0;i<2;i++){lo[i]=Math.min(lo[i],q[i]);hi[i]=Math.max(hi[i],q[i]);}
  }
  const scale=.84*Math.min(W/(hi[0]-lo[0]),H/(hi[1]-lo[1]));
  return {eye,screen:p=>{
    const [x,y,z]=project(p);
    return [(x-(lo[0]+hi[0])/2)*scale+W/2,(y-(lo[1]+hi[1])/2)*scale+H/2,z];
  }};
}

function render(c,data){
  const cam=camera(c,data);
  function prepare(mesh,tile){
    const depth=new Float64Array(W*H).fill(-Infinity);
    const fields=new Float32Array(W*H*8);
    const pixels=[];
    const target=c.nodes.at(-1).finish.layers[0].target;
    for(const face of mesh){
      const projected=face.map(cam.screen);
      for(let j=2;j<face.length;j++){
        const [x,y,z]=projected[0], [a,b,d]=sub(projected[j-1],projected[0]),[e,f,g]=sub(projected[j],projected[0]);
        const det=a*f-b*e;
        if(Math.abs(det)<1e-9)continue;
        const p=face[0],v=sub(face[j-1],p),w=sub(face[j],p);
        const N=unit(cross(v,w));
        const radial=Math.abs(N[2])<1e-5;
        const active=tile&&(target==='sheet'||(target==='cylinder'?radial:N[2]>.999));
        const x0=Math.max(0,Math.ceil(x+Math.min(0,a,e))),x1=Math.min(W-1,x+Math.max(0,a,e));
        const y0=Math.max(0,Math.ceil(y+Math.min(0,b,f))),y1=Math.min(H-1,y+Math.max(0,b,f));
        for(let py=y0;py<=y1;py++)for(let px=x0;px<=x1;px++){
          const s=((px-x)*f-(py-y)*e)/det,t=((py-y)*a-(px-x)*b)/det;
          if(s< -1e-9||t< -1e-9||s+t>1.000000001)continue;
          const k=py*W+px,D=z+d*s+g*t;
          if(D<=depth[k])continue;
          if(depth[k]===-Infinity)pixels.push(k);
          depth[k]=D;
          const X=p[0]+s*v[0]+t*w[0],Y=p[1]+s*v[1]+t*w[1],Z=p[2]+s*v[2]+t*w[2];
          const i=k*8;
          let [nx,ny,nz]=N;
          if(radial){const r=Math.hypot(X,Y);nx=X/r;ny=Y/r;nz=0;}
          if(active){
            const u=radial?Math.atan2(Y,X)*c.radius:X;
            const h=radial?Z-c.height/2:Y;
            const index=q=>Math.min(c.size-1,Math.max(0,Math.floor((q/c.span+.5)*c.size)));
            const m=8*(index(-h)*c.size+index(u));
            for(let l=0;l<5;l++)fields[i+l]=tile[m+l];
            const A=tile[m+5],B=tile[m+6],C=tile[m+7];
            if(radial){[nx,ny,nz]=[C*nx-A*ny,C*ny+A*nx,B];}
            else [nx,ny,nz]=[A,B,C];
          }else{
            fields[i]=.34;fields[i+1]=.4;fields[i+2]=.46;fields[i+3]=.2;fields[i+4]=.6;
          }
          fields[i+5]=nx;fields[i+6]=ny;fields[i+7]=nz;
        }
      }
    }
    const image=new ImageData(W,H),rgba=image.data;
    for(let i=0;i<rgba.length;i+=4){rgba[i]=24;rgba[i+1]=36;rgba[i+2]=45;rgba[i+3]=255;}
    return angle=>{
      const a=angle*rad;
      const light=unit([Math.cos(a),Math.sin(a),1]);
      const half=unit(light.map((x,i)=>x+cam.eye[i]));
      for(let j=0;j<pixels.length;j++){
        const k=pixels[j],i=k*8,x=fields[i+5],y=fields[i+6],z=fields[i+7];
        const diffuse=Math.max(0,x*light[0]+y*light[1]+z*light[2]);
        const shine=Math.max(0,x*half[0]+y*half[1]+z*half[2])**(4+95*(1-fields[i+4]));
        const spec=shine*(.15+.7*fields[i+3]);
        for(let m=0;m<3;m++)rgba[k*4+m]=255*Math.sqrt(fields[i+m]*(.24+diffuse)+spec);
      }
      return image;
    };
  }
  const left=prepare(data.bare.mesh,null),right=prepare(data.part.mesh,data.tile);
  return angle=>[left(angle),right(angle)];
}

let current,record,draw,busy=false,playing=false;
function light(){
  const angle=Number($('light').value);
  $('az').value=angle+'°';
  const images=draw(angle);
  for(const [i,id] of ['bare','partView'].entries())$(id).getContext('2d').putImageData(images[i],0,0);
}
function play(){
  playing=!playing;
  $('play').textContent=playing?'Pause':'Sweep light';
  let step=3;
  function tick(){
    if(!playing)return;
    let a=Number($('light').value);
    if(a>=90)step=-3;
    if(a<=0)step=3;
    $('light').value=a+step;
    light();
    requestAnimationFrame(tick);
  }
  if(playing)tick();
}
const url=URL.createObjectURL(new Blob([$('worker').textContent],{type:'text/javascript'}));
const worker=new Worker(url);
URL.revokeObjectURL(url);
function lock(flag){
  busy=flag;
  for(const el of document.querySelectorAll('select,button,input'))el.disabled=flag;
}
function rebuild(saved){
  if(playing)play();
  lock(true);
  $('status').textContent='Evaluating…';
  const key=[$('part').value,$('edit').value,$('level').value].join('-');
  current=structuredClone(suite.find(c=>c.key===key));
  if(saved){current.nodes=saved.nodes;if(current.detail)current.detail=current.nodes.pop();}
  worker.postMessage({input:current,binary:record?null:$('binary').textContent});
}
function fail(reason){
  $('status').textContent='Rejected · '+reason;
  lock(false);
  for(const id of ['save','step','glb','xml','play','light'])$(id).disabled=true;
}
worker.onerror=e=>fail(e.message);
worker.onmessage=({data})=>{
  if(data.error)return fail(data.error);
  record=data;
  draw=render(current,data);
  light();
  const pitch=data.samples[1][0].distance_mm-data.samples[0][0].distance_mm;
  $('stats').textContent='R '+current.radius+' mm   /   '+pitch.toFixed(3)+' mm per turn   /   '+current.size+'² samples'+
    (data.mass?'   /   '+data.part.analytic_volume.toFixed(2)+' mm³   /   '+(data.mass*1000).toFixed(2)+' g':'   /   trimmed sheet');
  $('scope').textContent=current.detail?
    'Physical '+current.detail.feature.pattern.direction+' · The recipe stays attached after regeneration. STEP stores geometry and GLB includes the finish.':
    'Curved sheet · Edit changes the radius and moves the opening. This sheet has no thickness or physical groove.';
  $('diagnostic').textContent=[data.diagnostic,data.invalid].filter(Boolean).join(' · ');
  lock(false);
  $('xml').hidden=!data.xml;
  $('status').textContent='Offline · Ready';
};
function save(ext,bytes){
  const a=document.createElement('a');
  a.href=URL.createObjectURL(new Blob([bytes],{type:'application/octet-stream'}));
  a.download=current.key+'.'+ext;a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),5000);
}
$('save').onclick=()=>save('json',JSON.stringify(record.design));
$('glb').onclick=()=>save('glb',record.glb);
$('step').onclick=()=>save('step',record.step);
$('xml').onclick=()=>save('xml',record.xml);
$('open').onclick=()=>$('file').click();
$('file').onchange=async e=>{
  try{
    const file=e.target.files[0];
    if(!file)return;
    if(file.size>100000)throw Error('Case too large');
    const saved=JSON.parse(await file.text());
    const c=suite.find(c=>c.key===saved.key);
    if(!c||saved.version!==2||
      !Array.isArray(saved.nodes)||saved.nodes.length!==c.nodes.length+Number(Boolean(c.detail)))throw Error('Unknown case');
    const [part,edit,level]=c.key.split('-');
    $('part').value=part;$('edit').value=edit;$('level').value=level;
    rebuild(saved);
  }catch(err){fail(err);}
  finally{e.target.value='';}
};
for(const part of new Set(suite.map(c=>c.name)))$('part').add(new Option(part[0].toUpperCase()+part.slice(1),part));
for(const id of ['part','edit','level'])$(id).onchange=()=>rebuild();
$('light').oninput=light;
$('play').onclick=play;
rebuild();
