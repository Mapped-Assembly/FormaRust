// A paired measurement display, separate from both the solver and Three.js.
// The worker passes the Rust measurements through intact. Chart lengths are
// normalized to the medium's capacity and never used as physical coordinates.
const arms = ['uncovered', 'covered'];
const colors = [[.83,.45,.14,1], [.02,.52,.56,1]];
const rotation = [1,0,0, 0,1,0, 0,0,1];

export function chartModel(study) {
  const bodies = [], geoms = [];
  for (const scenario of study.scenarios) {
    for (const [side,arm] of arms.entries()) {
      const index = bodies.length;
      bodies.push({index, name:scenario.id+' · '+arm});
      geoms.push({type:6,body:index,size_mm:[16,26,.5],position_mm:[0,0,.5],
        quaternion:[1,0,0,0],color:colors[side]});
    }
  }
  return {format:'forma.measurements',bodies,geoms};
}

export function chartFrame({scenarios,medium}) {
  const bodies=scenarios.flatMap((scenario,pair)=>arms.map((arm,side)=>{
    const value=scenario[arm].end_storage_l;
    return {index:pair*2+side,rotation,position_mm:[pair*100+side*37,0,0],
      scaleZ:240*value/medium.saturation_l,measurement:value.toFixed(2)+' L'};
  }));
  return {bodies};
}

// Only format measured quantities here. The same Rust snapshot supplies
// both headless evidence and the stop/acceptance decision shown on screen.
export function measurementReadout(state, meta) {
  const {study,program} = state;
  const routing=state.inventory?.routing;
  if (routing) {
    const {stock,trace,loads,operator,phase,lot,retry,status,verified,held,conflicts}=routing;
    const events=stock.history.events.map(e=>e.action.kind);
    const count=k=>events.filter(kind=>kind===k).length;
    const reserved=Object.keys(stock.reservations).length;
    const quantity=Object.values(stock.lots).reduce((sum,l)=>sum+l.quantity,0);
    const sent=stock.receipts.reduce((sum,{command:c})=>
      sum+(c.action.kind==='receive'?c.action.entity.components[0].quantity:0),0);
    const details=stock.warehouse?count('receive')+' received · '+count('dispatch')+' dispatched':
      count('transform')+' commits · '+conflicts.length+' conflicts';
    const total=stock.warehouse?sent+' pieces dispatched':quantity+' mg accounted';
    const notice=status==='completed'?'Verified · '+total:
      status==='blocked'?'Blocked · '+trace.at(-1).cause+' · '+held+' held':
      (retry?'Clearing obstruction · ':'')+operator+' · '+lot+' · '+phase;
    return {
      title:meta.target.scene_id.replaceAll('-',' ').replace(/\b\w/g,s=>s.toUpperCase()),
      axis:'VERIFIED',value:verified+' / '+loads.length,outcome:status,notice,
      progress:details+' · '+reserved+' reserved',
      events:[
        ...trace.map(r=>'Tick '+r.tick+' · '+r.lot+' · '+r.phase+(r.retry?' retry':'')+
          ' · '+(r.cause??'verified')+(r.obstruction_n?' · '+r.obstruction_n.toFixed(3)+' N at gate':'')),
        ...loads.map(l=>l.payload+' · '+l.position_mm.map(v=>v.toFixed(2)).join(', ')+' mm · '+
          l.peak_n.toFixed(4)+' N peak drive'),
        ...stock.receipts.map(({command:c})=>'Tick '+c.tick+' · '+c.owner+' · '+c.action.kind+' · '+c.operation),
        ...conflicts.map(c=>'Tick '+c.tick+' · '+c.owner+' · denied · '+c.code),
      ],
      assumptions:['MuJoCo '+meta.engine+' · '+meta.timestep_s*1000+' ms steps',
        stock.warehouse?'Guided loaded pallets · Dispatch at supported bay handoff':
          'Pre-segmented stock · Clamp and release contacts · No cutting model'],
    };
  }
  const assay=state.inventory?.assay;
  if (assay) {
    const {benches,method,status,phase,round,lane,verified,held,trace}=assay;
    const name=meta.target.scene_id.replaceAll('-',' ').replace(/\b\w/g,s=>s.toUpperCase());
    const result=b=>b.status==='completed'?b.mean_mg_l.toFixed(3):'—';
    const waste=benches.reduce((n,b)=>n+b.waste_mg,0);
    const cell=benches.reduce((n,b)=>n+b.cell_mg,0);
    const retries=benches.flatMap(b=>b.attempts).filter(a=>a.retry).length;
    const fault=benches.find(b=>b.reason);
    const current=['dispense','release','drain','reset'].includes(phase)?
      'Round '+(round+1):benches[lane].sample;
    const notice=status==='completed'?'Verified · '+benches.map(result).join(' / ')+' mg/L':
      status==='blocked'?'Blocked · '+(trace.at(-1).cause??fault?.reason??phase)+' · '+held+' held':
      current+' · '+phase+(fault?' · '+fault.sample+' held':'');
    return {
      title:name+' · '+method.wavelength_nm+' nm',axis:'VERIFIED',value:verified+' / '+benches.length,
      outcome:status,notice,
      progress:cell+' mg in cells · '+waste+' mg waste'+(retries?' · '+retries+' retries':''),
      events:benches.flatMap(b=>[
        b.id+' · '+b.sample+' · '+(b.reason??b.status)+' · '+result(b)+' mg/L',
        b.cell_mg+' mg in cell · '+b.waste_mg+' mg waste · '+b.balance_mg+' mg unaccounted',
        ...b.attempts.map(a=>'Tick '+a.tick+' · '+method.steps[a.step].name+' · '+
          a.actual_mg.reduce((n,q)=>n+q,0)+' mg'+(a.reason?' · '+a.reason.replaceAll('_',' '):'')+
          (a.retry?' · retry':'')),
        ...b.readings.map(r=>'Tick '+r.tick+' · '+r.kind+' · '+r.abs.toFixed(5)+' AU'+
          (r.estimate==null?'':' · '+r.estimate.toFixed(3)+' mg/L')+(r.passed?'':' · rejected')),
      ]),
      assumptions:['MuJoCo '+meta.engine+' · '+meta.timestep_s*1000+' ms steps',
        'Guided carriage · Contact metering at '+assay.mg_per_mm+' mg/mm',
        'Equal density · Ideal mixing and drainage · Simulated absorbance'],
    };
  }
  const production=state.inventory?.production;
  if (production) {
    const {kind,status,operation,phase,trace,receipts,lots,verified,held,scrap}=production;
    const notice=status==='completed'?'Verified · '+verified+' operations':
      status==='blocked'?'Blocked · '+trace.at(-1).cause+' · '+held+' held':operation+' · '+phase;
    const events=trace.map(r=>{
      const label='Tick '+r.tick+' · '+r.operation+' · '+r.phase;
      if (r.cause) return label+' · '+r.cause;
      if (r.phase==='bore') return label+' · '+r.cutting_deg.toFixed(1)+'° in contact · '+r.peak_tool_n.toFixed(3)+' N';
      if (r.phase==='proof') return label+' · '+r.minimum_proof_n.toFixed(3)+' N minimum · '+r.proof_ticks+' ticks';
      if (r.phase==='retract' && r.payload) return label+' · '+r.payload+' · '+r.lift_ticks+' lift ticks · '+r.settle_ticks+' settled';
      return label+(r.payload?' · '+r.payload:'');
    });
    return {
      title:meta.target.scene_id.replaceAll('-',' ').replace(/\b\w/g,s=>s.toUpperCase()),
      axis:'VERIFIED',value:verified+' / '+(verified+held),outcome:status,notice,
      progress:receipts.length+' receipts · '+Object.keys(lots).length+' lots',
      events:[
        ...receipts.map(t=>'Tick '+t.tick+' · '+t.machine+' · '+t.inputs.join(' + ')+' → '+t.output),
        ...Object.entries(lots).map(([id,l])=>id+' · '+l.resource+' · '+l.bodies.join(', ')),
        ...scrap.map(id=>'Scrap tray · '+id),
        ...events,
      ],
      assumptions:['MuJoCo '+meta.engine+' · '+meta.timestep_s*1000+' ms steps',
        kind==='gantry'?'Material handling · Guided 25 g markers represent order lots. No fabrication credit.':
          'Guided stock · Rotary tool with breakaway cores · Keyed fasteners verified under load'],
    };
  }
  const assembly=state.inventory?.assembly;
  if (assembly) {
    const {measurements:m,phase,stage,stage_count,status,trace,joints,seats,verified,held}=assembly;
    const proof=trace.find(t=>t.phase==='proof');
    const load=proof??m;
    const lift=load.lift_mm.toFixed(2).replace(/^-0\.00$/,'0.00');
    const retained=joints.filter(j=>j.retained).length;
    const seated=seats.filter(s=>s.seated).length;
    const name=meta.target.scene_id.replaceAll('-',' ').replace(/\b\w/g,s=>s.toUpperCase());
    const notice=verified?'Verified · '+verified+' parts · '+assembly.product:
      status==='blocked'?'Blocked · '+phase+' · '+trace.at(-1).cause+' · '+held+' held':
      (stage+1)+' / '+stage_count+' · '+phase+' · '+retained+' latched';
    return {
      title:name+' assembly',axis:'SEATED',value:seated+' / '+seats.length,
      outcome:status,notice,
      progress:lift+' mm lift · '+load.load_n.toFixed(3)+' N load',
      events:[...trace.map(t=>'Tick '+t.tick+' · '+t.phase+' · '+(t.verified?'verified':t.cause)),
        ...joints.map(j=>j.part+' · '+j.error_mm.toFixed(2)+' mm error · '+j.latch_n.toFixed(4)+' N latch'),
        ...seats.map(s=>s.part+' · '+s.support_n.toFixed(4)+' N on '+s.support),
        m.proof_ticks+' proof samples · '+m.minimum_load_n.toFixed(3)+' N minimum load'],
      assumptions:['MuJoCo '+meta.engine+' · '+meta.timestep_s*1000+' ms steps',
        'Guided parts · Spring latches · Vertical proof load',
        'Force and lift readings hold the proof result during return.'],
    };
  }
  const process=state.inventory?.process;
  if (process) {
    const {ledger:l,measurements:m,phase,stage,stage_count,status,retry,trace}=process;
    const step=(stage+1)+' / '+stage_count+' · '+phase;
    const grams=mg=>mg/1000+' g';
    const film=l.film_drawn_mm?l.film_applied_mm:Math.round(m.film_applied_mm);
    const jam=trace.find(r=>r.jam_ticks>0 && !r.verified);
    const cause=(l.failure??trace.at(-1)?.cause??phase).replaceAll('_',' ').toLowerCase();
    const notice=l.shipped?'Dispatched · '+grams(l.cloth_mg)+' cloth'+(jam?' · Gate cleared':''):
      status==='blocked'?'Blocked · '+cause+' · Shipment held':
      retry?'Clearing gate · '+Math.round(jam.obstruction_n)+' N':
      m.obstruction_n>0?'Gate contact · '+Math.round(m.obstruction_n)+' N':
      step+' · '+Math.round(m.skid_x_mm)+' mm';
    return {
      title:'Textile mill & packaging',axis:l.cloth_mg?'YIELD':'FEED',
      value:l.cloth_mg?l.yield_ppm/10000+'%':Math.round(m.feed_mm)+' mm',
      outcome:status,notice,
      progress:grams(l.trim_mg)+' trim · '+film+' mm film · '+l.film_waste_mm+' mm offcut',
      events:[...trace.map(t=>'Tick '+t.tick+' · '+t.phase+(t.retry?' retry':'')+
        ' · '+(t.verified?'verified':t.motion==='timed_out'?'timed out':'held')),
        grams(l.yarn_left_mg)+' yarn left · '+grams(l.scrap_mg)+' scrap',
        l.film_left_mm+' mm film left · '+l.reservations.length+' reserved'],
      assumptions:['MuJoCo '+meta.engine+' · '+meta.timestep_s*1000+' ms steps',
        'Bulk web model · Metered feed and pressure · Fixed roll radius',
        'Packaging uses a rigid load and measured closure pressure.'],
    };
  }
  if (study) {
    const scenarios=study.scenarios;
    const selected=scenarios.find(s=>s.id===state.target.scenario);
    const gain=s=>(s.retention_delta_l>0?'+':'')+s.retention_delta_l.toFixed(2)+' L';
    const pair=s=>s.uncovered.end_storage_l.toFixed(2)+' → '+s.covered.end_storage_l.toFixed(2)+' L';
    return {
      time:state.tick+' / '+study.days+' d', pacing:'Daily steps',
      title:'Water retention', focus:selected.id+' · covered', engine:state.engine,
      description:'Stored litres per scenario. Orange uncovered, teal covered. Tap a bar to inspect.',
      axis:'GAIN · '+selected.id, value:gain(selected), outcome:selected.status??'pending',
      progress:'Stored water · Orange uncovered / Teal covered · Synthetic data, no field calibration',
      series:scenarios.map(s=>[s.id,gain(s),s.status]),
      notice:selected.id+' · '+pair(selected)+' · Target gain '+study.required_gain_l+' L',
      events:scenarios.map(s=>s.id+' · '+pair(s)+' · '+gain(s)+' · '+(s.status??'pending')),
      assumptions:['EcoIR · One day per step',study.evidence_status,
        'Area '+study.medium.area_m2.toFixed(2)+' m² · Capacity '+study.medium.saturation_l.toFixed(2)+' L',
        'Required gain '+study.required_gain_l+' L',...(state.result?.input.provenance.assumptions??[])],
    };
  }
  if (program) {
    const report=program.verdict, limit=program.max_x_error_m*1000;
    const peak=report?.ranges?.x_error_m[1];
    const request=state.requests.find(r=>r.status==='accepted');
    return {
      axis:peak==null?'PROGRAM':'PEAK ERROR',
      value:peak==null?program.step+' / '+program.steps:(peak*1000).toFixed(3)+' mm',
      outcome:program.status, progress:'Proof load · Maximum alignment error '+limit+' mm',
      notice:report?.error??(report?report.samples+' hold samples · '+report.status:
        'Step '+(program.step+1)+' of '+program.steps+' · '+(request?.action_id??'settling')),
      events:report?.violations??[],
      assumptions:['MuJoCo '+meta.engine+' · '+meta.timestep_s*1000+' ms steps',
        program.protocol+' · Alignment limit '+limit+' mm'],
    };
  }
}
