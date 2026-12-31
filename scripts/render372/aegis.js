// Inserted into the hash-checked Aegis 17 closure for the optional live run.
const owners372=new WeakMap(), seen372=new Set();
let broad372=0, calls372=0, triangles372=0, flying372=0;
function stage372(i,t) {
  const j=i-16;
  return N(6*(j%10-4.5),3+5.5*(Math.floor(j/10)%4)+1.5*Math.sin(2*t),-36-10*Math.floor(j/40));
}
window.driver = {
  setup(n) {
    if(n>16 && !Z("num").querySelector('option[value="'+n+'"]')) Z('num').add(new Option(String(n),String(n)));
    Z('num').value=String(n);
    Z('who').value='0';
    try { $c(); } catch(error) {
      return {error:String(error),allocated:Vr.length,wasm:Vr[0].chain.qpos.buffer.byteLength};
    }
    setView('follow');
    trial.speed=1;
    Z('go').click();
    if(!mn || Te.length!==n || Zs.length!==n || ui.flatMap(u=>u.halves).length!==34 ||
       new Set(Te.map(d=>d.chain)).size!==n || new Set(Te.map(d=>d.pos.toArray().join())).size!==n)
      throw Error('Invalid initial world');
    Nc=broad372=flying372=0;
    for(const d of Te)d.root.traverse(o=>owners372.set(o,d.i));
    Fe.setPixelRatio(.88);
    return {allocated:Te.length,arena:eh.narena,version:es.mj_versionString()};
  },
  tick(){Wy(1/45);},
  roots(){
    return Te.map(d=>{
      const {hub:p,yaw:q}=d.actual;
      return [100*p.x,-100*p.z,100*p.y,q.x,-q.z,q.y,q.w];
    });
  },
  tips(){return Te.map(d=>d.actual.nodes.flatMap(link=>link[2].toArray()));},
  state(){
    return [Te.map(d=>[d.state,d.h?.unit.id,d.h?.sign,d.h?.state,...d.actual.joints]),
            ui.map(u=>u.lock),Kd,broad372,flying372];
  },
  counts(){
    return [Te.filter(d=>d.speed>1e-8).length,Te.filter(d=>d.h).length,
            Te.filter(d=>d.h?.state==='flying').length,Kd,broad372,flying372];
  },
  memory(){return Te[0].chain.qpos.buffer.byteLength;},
  full(dt){
    const [tick,physics,draw]=[za,meter16.physics,meter16.draw];
    calls372=triangles372=0;seen372.clear();
    Xy(dt);
    return [za-tick,meter16.physics-physics,meter16.draw-draw,calls372,triangles372,seen372.size];
  },
  size(){return [Fe.domElement.width,Fe.domElement.height,Fe.isSoft];}
};
