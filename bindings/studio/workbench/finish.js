// Display Rust's linear surface channels on a gently curved reference coupon.
// The moving light never changes the underlying material or CAD document.
export const finishes = {
  polished: ['Polished metal', 0.45, 0.09],
  brush: ['Brushed metal', 0.65, 0.34],
  polymer: ['Molded polymer', 0.52, 0.51],
  rubber: ['Ribbed rubber', 2, 0.74],
};

export function shade(tile, size, angle, height = size, composite = false) {
  const pixels = new Uint8ClampedArray(size * height * 4);
  const lx = 0.91 * Math.sin(angle), ly = 0.24, lz = Math.sqrt(1 - lx * lx - ly * ly);
  const h = 1 / Math.hypot(lx, ly, lz + 1);
  const encode = x => 255 * Math.sqrt(x / (1 + x));
  for (let i = 0; i < size * height; i++) {
    const k = i * (composite ? 9 : 8), m = tile[k+3], r = tile[k+4];
    const a = ((i % size + 0.5) / size - 0.5) * 1.18;
    const b = (0.5 - (Math.floor(i / size) + 0.5) / height) * 0.46;
    const tx = tile[k+5], ty = tile[k+6], tz = tile[k+7];
    const t = ty * Math.sin(b) + tz * Math.cos(b);
    const x = tx * Math.cos(a) + t * Math.sin(a);
    const y = ty * Math.cos(b) - tz * Math.sin(b);
    const z = t * Math.cos(a) - tx * Math.sin(a);
    const nl = Math.max(0, lx*x + ly*y + lz*z);
    const nh = Math.max(0, Math.min(1, (lx*x + ly*y + (lz+1)*z)*h));
    const exponent = 2 / (r*r + 0.002);
    const gloss = Math.pow(nh, exponent) * (exponent+2) * 0.16;
    const sky = 0.055 + 0.16 * Math.max(0, y+0.25) + 0.3 * (1-z);
    for (let c=0; c<3; c++) {
      const albedo = tile[k+c];
      const specular = 0.04*(1-m) + albedo*m;
      pixels[i*4+c] = encode(albedo*(sky+(1-m)*nl*1.6) + specular*gloss*nl);
    }
    pixels[i*4+3] = composite ? 255*tile[k+8] : 255;
  }
  return pixels;
}

export function drawCoupon(canvas, tile, angle) {
  const n = canvas.width;
  canvas.getContext('2d').putImageData(new ImageData(shade(tile,n,angle),n,n),0,0);
}

export function preview(parent, doc, owner, layers, element, button) {
  const box = element('details', parent);
  element('summary', box, 'Compare committed layers');
  const mode = element('select', element('label', box, 'Preview'));
  element('option',mode,'Isolated material').value='single';
  element('option',mode,'All layers on selected face (UV)').value='stack';
  if(layers.some(l=>l.coating)) mode.value='stack';
  const message = element('small', box);
  const choose = element('select', element('label', box, 'Layer'));
  layers.forEach(layer => {
    element('option', choose, layer.id + ' · ' + finishes[layer.effect][0]).value = layer.id;
  });
  const canvas = element('canvas', box);
  canvas.width = canvas.height = 160;
  canvas.setAttribute('aria-label', 'Surface under directional light');
  canvas.style.cssText = 'position:static;width:100%;height:auto;border-radius:8px;margin:6px 0';
  const light = element('input', element('label', box, 'Light angle'));
  Object.assign(light, { type:'range', min:-80, max:80, value:12 });
  const span = element('select', element('label', box, 'Field width'));
  for (const size of [12,48,240]) element('option',span,size+' mm').value=size;
  let tile, running=false, handle;
  const draw = () => {
    if(!tile) return;
    const angle=Number(light.value)*Math.PI/180;
    const n=canvas.width;
    canvas.getContext('2d').putImageData(new ImageData(shade(tile,n,angle,n,mode.value==='stack'),n,n),0,0);
  };
  function bake() {
    const stack = mode.value==='stack';
    span.disabled=stack;
    message.textContent=stack?'Full UV domain · holes transparent':'Isolated sample · masks excluded';
    try {
      tile = stack ? doc.finish_map(owner,choose.value,canvas.width,canvas.height)
        : doc.finish_tile(owner,choose.value,canvas.width,Number(span.value));
    } catch(error) {
      stop();
      tile=null;
      canvas.getContext('2d').clearRect(0,0,canvas.width,canvas.height);
      message.textContent=String(error);
      return;
    }
    draw();
  }
  const toggle = button(box,'Sweep light',()=> {
    if (running) stop();
    else {
      running=true;
      toggle.textContent='Pause light';
      handle=requestAnimationFrame(tick);
    }
  });
  function stop() {
    running=false;
    toggle.textContent='Sweep light';
    cancelAnimationFrame(handle);
  }
  function tick(t) {
    if (!running || !box.isConnected || !box.open || !parent.open) return stop();
    light.value=75*Math.sin(t/1500);
    draw();
    handle=requestAnimationFrame(tick);
  }
  box.ontoggle=()=>box.open?bake():stop();
  box.oninput=e=>e.stopPropagation();
  light.oninput=()=>{stop();draw();};
  mode.onchange=choose.onchange=span.onchange=bake;
}
