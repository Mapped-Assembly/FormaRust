// Presentation only. The same scene consumes measured live and recorded body poses.
import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import { inspector } from './offline-inspector.js';

const V = THREE.Vector3;

function texture(w, h, paint) {
  const sheet = document.createElement('canvas');
  sheet.width = w;
  sheet.height = h;
  paint(sheet.getContext('2d'), w, h);
  const map = new THREE.CanvasTexture(sheet);
  map.colorSpace = THREE.SRGBColorSpace;
  map.anisotropy = 4;
  return map;
}

// Printed markings share the local frame of a measured geom. No extra machine
// movement, collision shape or stock entity is introduced by the illustration.
function print(mesh, width, height, offset, rotation, map) {
  const ink = new THREE.Mesh(new THREE.PlaneGeometry(width,height),
    new THREE.MeshStandardMaterial({map, transparent:true, roughness:.78, depthWrite:false}));
  ink.position.set(...offset);
  ink.rotation.set(...rotation);
  ink.receiveShadow = true;
  mesh.add(ink);
}

function parcel(mesh, [x,y,z]) {
  const tape = texture(256,256, ctx => {
    ctx.fillStyle='#ffdaa1';
    ctx.fillRect(98,0,60,256);
    ctx.fillStyle='#633619';
    ctx.fillRect(127,0,2,256);
  });
  print(mesh,2*x,2*y,[0,0,z+.04],[0,0,0],tape);
  const label = texture(384,480, ctx => {
    ctx.fillStyle='#ffdaa1';
    ctx.fillRect(147,0,90,100);
    ctx.fillStyle='#fff6e3';
    ctx.fillRect(42,144,210,196);
    ctx.fillStyle='#292521';
    ctx.font='bold 44px sans-serif';
    ctx.fillText('01',58,200);
    for(let i=0;i<31;i++)ctx.fillRect(57+i*5.8,220,1+(i*13)%5,80);
    ctx.fillRect(58,312,96,7);
    for(const x of [294,338]){
      ctx.fillRect(x,256,10,66);
      ctx.beginPath();
      ctx.moveTo(x+5,218);ctx.lineTo(x+24,262);ctx.lineTo(x-14,262);
      ctx.fill();
    }
    ctx.fillRect(276,330,90,10);
  });
  for(const s of [-1,1])print(mesh,2*x,2*z,[0,s*(y+.04),0],[Math.PI/2,s>0?Math.PI:0,0],label);
}

function barrier(mesh,[x,y,z]) {
  const stripes=texture(640,384,(ctx,w,h)=>{
    ctx.fillStyle='#be3326';
    ctx.fillRect(0,0,w,h);
    ctx.fillStyle='#fff4e6';
    for(let i=-320;i<w;i+=168){
      ctx.beginPath();
      ctx.moveTo(i+192,0);ctx.lineTo(i+276,0);ctx.lineTo(i+84,h);ctx.lineTo(i,h);
      ctx.fill();
    }
  });
  for(const s of [-1,1])print(mesh,1.92*y,1.3*z,[s*(x+.05),0,0],[Math.PI/2,s*Math.PI/2,0],stripes);
}

function bolt(ctx,x,y,r) {
  const steel=ctx.createLinearGradient(x,y-r,x,y+r);
  steel.addColorStop(0,'#f7fafc');steel.addColorStop(1,'#536477');
  for(const [size,fill] of [[1.25,'#0c1929'],[1,steel],[.46,'#223241']]){
    ctx.fillStyle=fill;
    ctx.beginPath();ctx.arc(x,y,r*size,0,Math.PI*2);ctx.fill();
  }
}

function hardware(mesh,[x,y,z]) {
  if(mesh.name==='drive-case') {
    const vents=texture(768,256,(ctx,w,h)=>{
      ctx.fillStyle='#30475a';ctx.fillRect(0,0,w,h);
      for(let i=0;i<13;i++){
        ctx.fillStyle='#637988';ctx.fillRect(84+i*24,60,12,142);
        ctx.fillStyle='#102330';ctx.fillRect(84+i*24,58,12,140);
      }
      for(const u of [34,w-34])for(const v of [30,h-30])bolt(ctx,u,v,12);
      ctx.fillStyle='#f5c454';
      ctx.beginPath();ctx.moveTo(475,174);ctx.lineTo(535,66);ctx.lineTo(595,174);ctx.fill();
      ctx.font='bold 80px sans-serif';ctx.fillStyle='#213754';ctx.fillText('!',522,161);
    });
    print(mesh,1.62*x,1.72*z,[4,-y-.06,0],[Math.PI/2,0,0],vents);
    const cover=texture(768,320,(ctx,w,h)=>{
      ctx.fillStyle='#192635';ctx.fillRect(0,0,w,h);
      ctx.fillStyle='#42586a';ctx.fillRect(5,5,w-10,h-10);
      for(const u of [38,w-38])for(const v of [36,h-36])bolt(ctx,u,v,14);
      for(let i=0;i<4;i++){
        ctx.fillStyle='#788b98';ctx.fillRect(113,66+i*58,500,24);
        ctx.fillStyle='#213348';ctx.fillRect(113,64+i*58,500,22);
      }
    });
    print(mesh,1.56*x,1.72*y,[5,0,z+.06],[0,0,0],cover);
  } else if(mesh.name==='drive-cap'){
    const plate=texture(384,256,(ctx,w,h)=>{
      for(const u of [40,w-40])for(const v of [40,h-40])bolt(ctx,u,v,14);
      for(let i=0;i<7;i++){
        ctx.fillStyle='#1a3143';ctx.fillRect(101+i*28,70,13,116);
      }
    });
    print(mesh,2*y,2*z,[-x-.06,0,0],[Math.PI/2,-Math.PI/2,0],plate);
  } else if(mesh.name==='upright'){
    const tracks=texture(128,640,(ctx,w,h)=>{
      ctx.fillStyle='#b1c2ca';ctx.fillRect(0,0,w,h);
      ctx.fillStyle='#314354';ctx.fillRect(42,0,44,h);
      for(const v of [40,h-40])bolt(ctx,w/2,v,12);
    });
    print(mesh,1.42*x,1.95*z,[0,-y-.06,0],[Math.PI/2,0,0],tracks);
  } else if(mesh.name==='near-runner' || mesh.name==='far-runner'){
    const track=texture(2048,64,(ctx,w,h)=>{
      ctx.fillStyle='#a8b9c0';ctx.fillRect(0,0,w,h);
      ctx.fillStyle='#59717f';ctx.fillRect(0,20,w,24);
      for(let i=32;i<w;i+=124)bolt(ctx,i,32,11);
    });
    print(mesh,1.98*x,1.50*y,[0,0,z+.06],[0,0,0],track);
  }
}

function bed(mesh,transfer) {
  const {width,height,depth}=mesh.geometry.parameters;
  const x=width/2,y=height/2,z=depth/2;
  const layout=texture(2048,640,(ctx,w,h)=>{
    ctx.scale(w/(2*x),h/(2*y));
    ctx.translate(x,y);
    ctx.fillStyle='#384951';
    for(let u=-x+20;u<=x-20;u+=5){
      const major=!(Math.round(u+x-20)%25);
      ctx.fillRect(u,y-7,.6,major?5:2);
      ctx.fillRect(u,-y+7,.6,major?-5:-2);
    }
    for(const sx of [-1,1])for(const sy of [-1,1]){
      const a=sx*(x-9),b=sy*(y-9);
      ctx.beginPath();ctx.arc(a,b,3,0,Math.PI*2);ctx.fill();
      ctx.fillStyle='#c0c9cd';ctx.fillRect(a-1.9,b-.4,3.8,.8);ctx.fillStyle='#384951';
    }
    if (!transfer) return;
    // Mark the horizontal section of the configured 3D destination tolerance.
    const at=mesh.worldToLocal(new V().fromArray(transfer.destination_mm));
    ctx.fillStyle='#758e98';
    for(let u=at.x+transfer.tolerance_mm+20;u<x-30;u+=24){
      ctx.beginPath();
      ctx.moveTo(u,-12);ctx.lineTo(u+12,0);ctx.lineTo(u,12);
      ctx.lineTo(u+7,12);ctx.lineTo(u+19,0);ctx.lineTo(u+7,-12);ctx.fill();
    }
    ctx.beginPath();ctx.arc(at.x,-at.y,transfer.tolerance_mm,0,Math.PI*2);
    ctx.fillStyle='rgba(0,143,119,.24)';ctx.fill();
    ctx.strokeStyle='#087561';ctx.lineWidth=1.5;ctx.stroke();
    ctx.fillStyle='#096756';ctx.fillRect(at.x-7,-at.y-.7,14,1.4);ctx.fillRect(at.x-.7,-at.y-7,1.4,14);
    ctx.font='bold 7px sans-serif';ctx.textAlign='center';
    ctx.fillText('OUT',at.x,-at.y+transfer.tolerance_mm+10);
  });
  print(mesh,2*x,2*y,[0,0,z+.04],[0,0,0],layout);
  const plate=texture(1024,128,(ctx,w,h)=>{
    ctx.fillStyle='#1d303d';ctx.fillRect(0,0,w,h);
    ctx.fillStyle='#fff';ctx.font='bold 72px sans-serif';ctx.fillText('FORMA',54,91);
    ctx.font='52px monospace';ctx.fillText('/  TRANSFER  01',393,84);
  });
  print(mesh,12*z,1.5*z,[-x*.6,-y-.05,0],[Math.PI/2,0,0],plate);
}

function build(model) {
  const root=new THREE.Group(), bodies=new Map();
  for(const b of model.bodies){
    const node=new THREE.Group();
    node.name=b.name;
    bodies.set(b.index,node);
    root.add(node);
  }
  for(const g of model.geoms){
    const owner=bodies.get(g.body);
    if(!owner || !g.color[3])continue;
    const [x,y,z]=g.size_mm;
    let shape;
    if(g.type===6)shape=new RoundedBoxGeometry(2*x,2*y,2*z,2,Math.min(1.8,x*.18,y*.18,z*.18));
    else if(g.type===5)shape=new THREE.CylinderGeometry(x,x,2*y,32).rotateX(Math.PI/2);
    else if(g.type===2)shape=new THREE.SphereGeometry(x,24,12);
    else throw Error('Unsupported delivery geometry '+g.type);
    const color=new THREE.Color(...g.color.slice(0,3)).convertSRGBToLinear();
    const mesh=new THREE.Mesh(shape,new THREE.MeshStandardMaterial({
      color,metalness:g.id==='load'?0:.18,roughness:g.id==='load'?.9:.45,
    }));
    mesh.name=g.id||'';
    const [w,a,b,c]=g.quaternion;
    mesh.quaternion.set(a,b,c,w);
    mesh.position.fromArray(g.position_mm);
    mesh.castShadow=mesh.receiveShadow=true;
    owner.add(mesh);
    if(g.type!==6)continue;
    if(g.id==='load')parcel(mesh,g.size_mm);
    if(g.id==='gate')barrier(mesh,g.size_mm);
    hardware(mesh,g.size_mm);
  }
  return {root,bodies};
}

function environment(box) {
  const size=box.getSize(new V()), center=box.getCenter(new V());
  const span=size.length(), floor=new THREE.Group();
  const grid=texture(512,512,(ctx,w,h)=>{
    ctx.fillStyle='#e6ecef';ctx.fillRect(0,0,w,h);
    for(let p=0;p<w;p+=64){
      ctx.fillStyle=p?'#d3dce1':'#c3d0d8';
      ctx.fillRect(0,p,w,p?1:2);ctx.fillRect(p,0,p?1:2,h);
    }
  });
  grid.wrapS=grid.wrapT=THREE.RepeatWrapping;
  grid.repeat.set(40,40);
  const ground=new THREE.Mesh(new THREE.PlaneGeometry(8000,8000),new THREE.MeshBasicMaterial({map:grid}));
  const contact=texture(512,256,ctx=>{
    ctx.shadowBlur=23;ctx.shadowColor='rgba(20,41,57,0.6)';
    ctx.fillStyle='rgba(20,41,57,0.22)';ctx.fillRect(55,54,402,148);
  });
  const shade=new THREE.Mesh(new THREE.PlaneGeometry(size.x*1.23,size.y*1.65),
    new THREE.MeshBasicMaterial({map:contact,transparent:true,depthWrite:false}));
  shade.position.z=.01;
  const shadow=new THREE.Mesh(new THREE.PlaneGeometry(span*3,span*3),
    new THREE.ShadowMaterial({opacity:.16,color:0x142332}));
  shadow.receiveShadow=true;shadow.position.z=.02;
  floor.add(ground,shade,shadow);
  floor.position.set(center.x,center.y,box.min.z-.1);
  return floor;
}

function release(group) {
  group.removeFromParent();
  group.traverse(node=>{
    node.geometry?.dispose();
    node.material?.map?.dispose();
    node.material?.dispose();
  });
}

/** One render surface per experiment. Only user input, a resize or an explicit frame repaints. */
export function makeScene(canvas) {
  const scene=new THREE.Scene(), camera=new THREE.OrthographicCamera(-1,1,1,-1,.1,10000);
  scene.background=new THREE.Color('#e6ecef');
  camera.up.set(0,0,1);
  const controls=new OrbitControls(camera,canvas);
  controls.minZoom=.45;controls.maxZoom=9;
  controls.maxPolarAngle=Math.PI/2;
  const gl=canvas.getContext('webgl2',{antialias:true});
  const renderer=gl?new THREE.WebGLRenderer({canvas,context:gl,antialias:true}):null;
  canvas.dataset.renderer=gl?'webgl2':'canvas2d';
  const light=new THREE.DirectionalLight(0xfff9eb,1.7);
  if(renderer){
    renderer.shadowMap.enabled=true;
    renderer.shadowMap.type=THREE.PCFShadowMap;
    light.castShadow=true;
    light.shadow.mapSize.set(1024,1024);
    light.shadow.radius=3;
    const rim=new THREE.DirectionalLight(0xddeaff,1.37);
    rim.position.set(.35,-1.4,1);
    scene.add(new THREE.HemisphereLight(0xfafcff,0xadb8bd,1.55),light,light.target,rim);
  }
  let machine, bounds, floor, transfer, mode='iso';
  const render=()=>{
    if(!bounds)return;
    if(renderer)renderer.render(scene,camera);
    else software(canvas,camera,machine.root);
  };
  const fit=(view='iso',body)=>{
    mode=view;
    if(!bounds)return;
    const region=body?new THREE.Box3().setFromObject(body):bounds;
    const center=region.getCenter(new V()), span=bounds.getSize(new V()).length();
    const direction=view==='top'?new V(0,-.00001,1):view==='side'?new V(0,-1,0):new V(-.8,-1.4,.97);
    camera.position.copy(direction.normalize().multiplyScalar(3*span).add(center));
    if(view==='iso'&&!body){
      // The tall mast occupies only the back of the bed.
      const trim=new V(0,0,-(bounds.max.z-bounds.min.z)*.08);
      center.add(trim);
      camera.position.add(trim);
    }
    controls.target.copy(center);
    camera.zoom=1;
    camera.lookAt(center);
    camera.updateMatrixWorld();
    const projected=region.clone().applyMatrix4(camera.matrixWorldInverse).getSize(new V());
    const aspect=canvas.width/canvas.height;
    const half=Math.max(projected.x/aspect,projected.y)*.55;
    Object.assign(camera,{top:half,bottom:-half,right:half*aspect,left:-half*aspect,far:span*20});
    camera.updateProjectionMatrix();
    controls.update();
    render();
  };
  const resize=()=>{
    const w=canvas.clientWidth,h=canvas.clientHeight;
    if(!w || !h)return;
    const ratio=Math.min(devicePixelRatio,2);
    if(renderer){renderer.setPixelRatio(ratio);renderer.setSize(w,h,false);}
    else {canvas.width=w*ratio;canvas.height=h*ratio;}
    fit(mode);
  };
  controls.addEventListener('change',render);
  const observer=new ResizeObserver(resize);
  observer.observe(canvas);
  resize();
  const matrix=new THREE.Matrix4();
  const panel=inspector(canvas,camera,render,body=>fit(mode,body));
  return {
    panel,
    init(model,config){
      if(machine)release(machine.root);
      if(floor)release(floor);
      machine=build(model);
      scene.add(machine.root);
      bounds=null;
      transfer=config;
    },
    draw(frame){
      for(const b of frame.bodies) {
        const node=machine.bodies.get(b.index);
        if(!node)continue;
        const [a,c,d,e,f,g,h,i,j]=b.rotation;
        matrix.set(a,c,d,0,e,f,g,0,h,i,j,0,0,0,0,1);
        node.quaternion.setFromRotationMatrix(matrix);
        node.position.fromArray(b.position_mm);
      }
      if(!bounds){
        bounds=new THREE.Box3().setFromObject(machine.root);
        const base=machine.root.getObjectByName('base');
        if(base?.geometry?.type==='RoundedBoxGeometry')bed(base,transfer);
        const span=bounds.getSize(new V()).length(),center=bounds.getCenter(new V());
        light.target.position.copy(center);
        light.position.set(-1.2,.88,3).multiplyScalar(span).add(center);
        Object.assign(light.shadow.camera,{left:-span*.6,right:span*.6,top:span*.6,bottom:-span*.6,near:.01,far:span*8});
        light.shadow.camera.updateProjectionMatrix();
        light.shadow.normalBias=span*.0004;
        if(renderer){floor=environment(bounds);scene.add(floor);}
        panel.install(machine.root,transfer.payload);
        fit(mode);
      } else render();
    },
    fit,
    dispose(){
      observer.disconnect();
      controls.dispose();
      if(machine)release(machine.root);
      if(floor)release(floor);
      renderer?.dispose();
    }
  };
}

// The delivery cell consists of boxes. For browsers lacking WebGL, project the
// same measured transforms and local box dimensions through the orbit camera.
function software(canvas,camera,root) {
  const ctx=canvas.getContext('2d'), w=canvas.width, h=canvas.height;
  ctx.fillStyle='#e6ecef';ctx.fillRect(0,0,w,h);
  camera.updateMatrixWorld();
  root.updateMatrixWorld();
  const faces=[];
  root.traverse(node=>{
    if(!node.isMesh)return;
    const {width:x,height:y,depth:z}=node.geometry.parameters;
    if(!x || !y) {
      // Non-box solids have indexed triangle geometry. They are uncommon in
      // this fixture but must not disappear on a software-only host.
      const {index,attributes}=node.geometry;
      const points=Array.from({length:attributes.position.count},(_,i)=>{
        const p=new V().fromBufferAttribute(attributes.position,i).applyMatrix4(node.matrixWorld).project(camera);
        return [(p.x+1)*w/2,(1-p.y)*h/2,p.z];
      });
      for(let i=0;i<index.count;i+=3) {
        const a=points[index.getX(i)],b=points[index.getX(i+1)],c=points[index.getX(i+2)];
        if((b[0]-a[0])*(c[1]-a[1])>=(b[1]-a[1])*(c[0]-a[0]))continue;
        faces.push({a,b,c,d:c,depth:(a[2]+b[2]+c[2])/3,fill:node.material.color.getStyle()});
      }
      return;
    }
    // Two coordinates span a face, and the third selects its outward normal.
    const project=(s,t,u)=> {
      const p=new V(s*x/2,t*y/2,u*(z||0)/2).applyMatrix4(node.matrixWorld).project(camera);
      return [(p.x+1)*w/2,(1-p.y)*h/2,p.z];
    };
    const quad=(a,b,c,d,factor)=>{
      if((b[0]-a[0])*(d[1]-a[1])<(b[1]-a[1])*(d[0]-a[0]))return;
      const name=z?node.name:node.parent.name;
      // Draw the supporting stack first. The steel deck's center can be
      // closer to the eye than moving geometry near its far edge.
      let depth=(a[2]+b[2]+c[2]+d[2])/4;
      if(!z) {
        // Draw each decal with its supporting face, even if the artwork
        // sits off-center along the length of the machine.
        const size=node.parent.geometry.parameters;
        const face=new V(0,0,1).applyQuaternion(node.quaternion);
        face.multiply(new V(size.width,size.height,size.depth)).multiplyScalar(.5);
        depth=face.applyMatrix4(node.parent.matrixWorld).project(camera).z-.00001;
      }
      if(name.endsWith('-foot'))depth+=3;
      if(name==='skirt')depth+=2;
      if(name==='base')depth+=1;
      if(name==='ram')depth+=.4;
      if(name.endsWith('-runner')){
        const front=(name==='near-runner')===(camera.getWorldDirection(new V()).y>0);
        depth+=front?-.25:.25;
      }
      faces.push({a,b,c,d,depth,fill:node.material.color.clone().multiplyScalar(factor).getStyle(),map:node.material.map});
    };
    quad(project(-1,1,1),project(1,1,1),project(1,-1,1),project(-1,-1,1),1.1);
    if(!z)return;
    for(const s of [-1,1]){
      quad(project(s,s,1),project(-s,s,1),project(-s,s,-1),project(s,s,-1),.78);
      quad(project(s,-s,1),project(s,s,1),project(s,s,-1),project(s,-s,-1),.94);
    }
  });
  faces.sort((a,b)=>b.depth-a.depth);
  for(const {a,b,c,d,fill,map} of faces) {
    if(map){
      ctx.save();
      ctx.transform(b[0]-a[0],b[1]-a[1],d[0]-a[0],d[1]-a[1],a[0],a[1]);
      ctx.drawImage(map.image,0,0,1,1);
      ctx.restore();
    }else{
      ctx.beginPath();ctx.moveTo(a[0],a[1]);
      for(const p of [b,c,d])ctx.lineTo(p[0],p[1]);
      ctx.closePath();ctx.fillStyle=fill;ctx.fill();
      ctx.strokeStyle=c===d?fill:'#18334144';ctx.stroke();
    }
  }
}
