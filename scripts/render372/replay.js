// Run FK on the recorded joint commands. These measured inputs are not
// a replacement for flight control or a new collision/assignment decision.
async ({source, binary, small, frames}) => {
  const url=URL.createObjectURL(new Blob([source],{type:'text/javascript'}));
  const init=(await import(url)).default;
  const mj=await init({locateFile:()=>url,wasmBinary:Uint8Array.from(atob(binary),c=>c.charCodeAt(0))});
  URL.revokeObjectURL(url);
  const arm=sign=>`<body pos="${sign*.32} -.65 0">
    <joint axis="1 0 0"/><joint axis="0 1 0"/>
    <geom type="capsule" size=".105" fromto="0 0 0 0 0 -2.17"/>
    <body pos="0 0 -2.17"><joint axis="0 1 0"/>
      <geom type="capsule" size=".085" fromto="0 0 0 0 0 -2.1"/>
      <body pos="0 0 -2.1"><geom type="sphere" size=".145"/></body>
    </body></body>`;
  const model=mj.MjModel.from_xml_string(`<mujoco>
    ${small?'<size memory="256K"/>':''}
    <worldbody>${arm(-1)}${arm(1)}</worldbody></mujoco>`);
  const states=[];
  try {
    for(const _ of frames[0].roots)states.push(new mj.MjData(model));
  } catch(error) {
    return {error:String(error),allocated:states.length,arena:model.narena};
  }
  let current;
  window.driver={
    roots:()=>current.roots,
    apply(i) {
      current=frames[i];
      const errors=[];
      for(const [j,data] of states.entries()){
        data.qpos.set(current.joints[j]);
        mj.mj_kinematics(model,data);
        const p=data.xpos;
        const tips=[...p.slice(9,12),...p.slice(18,21)];
        errors.push(...tips.map((v,k)=>Math.abs(v-current.tips[j][k])));
      }
      if(!(Math.max(...errors)<1e-9))throw Error('Gripper FK mismatch');
    },
  };
  driver.apply(0);
  return {allocated:states.length,arena:model.narena,version:mj.mj_versionString()};
}
