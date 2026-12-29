// Test only. Observe production workers and race the first agent batch against
// manual controls as a second client would, without modifying the WASM module.
window.sent=0;
window.batches=[];
window.firstOverrun=null;
window.Worker=class extends Worker {
  constructor(...args){
      super(...args);
      // Register before the client resolves the inspection promise.
      this.addEventListener('message',({data})=>{
        const snap=data.snapshot;
        if(snap){
          this.tick=snap.tick;
          if(snap.clock?.overruns && !window.firstOverrun)
            window.firstOverrun={tick:snap.tick,seconds:snap.feedback.time_s,...snap.clock};
        }
        if(data.reply && data.reply===this.stockRequest)this.stock=JSON.parse(data.result).state;
        if(data.reply<0){
          const batch=this.batch;
          if([-1,-8,-9,-10].includes(data.reply)){
            if(data.reply===-1 || data.reply===-10)this.before=data.result;
            else if(data.reply===-9)batch.manualRejected=this.before===data.result;
            else {
              // The valid ten-tick batch changes contact and support readings.
              // Only those observations may change before reconciliation.
              const {transfer,...ledger}=JSON.parse(data.result).state;
              const {transfer:initial,...opening}=this.stock;
              batch.unchanged=this.before===data.result && JSON.stringify(ledger)===JSON.stringify(opening)
                && transfer.decision===initial.decision && !transfer.decision;
              batch.reservations=Object.keys(ledger.reservations).length;
              batch.tick=this.tick;
            }
          }else batch.errors.push(data.rejected);
        }
      });
  }
  postMessage(message,...args) {
    window.sent++;
    const send=m=>super.postMessage(m);
    if(message.command==='inventory' && message.request==='"inspect"')this.stockRequest=message.id;
    if(message.request?.op==='sample' && !this.batch){
      this.batch={errors:[],manualDisabled:document.getElementById('step').disabled};
      window.batches.push(this.batch);
      const inspect=id=>send({command:'inventory',id,request:'"inspect"'});
      inspect(-1);
      for(const [i,op] of ['step','resume','fork','save'].entries())
        send({command:'checkpoint',id:-2-i,request:{op,tick:message.request.tick,steps:[]}});
      const transfer=this.stock.transfer.id;
      const request=JSON.stringify({reconcile:{operation:'html-confirm',transfer,
        owner:this.stock.reservations[transfer].owner,expected_revision:this.stock.revision,tick:0}});
      send({command:'inventory',id:-6,request});
      inspect(-9);
      send(message);
      inspect(-10);
      send({...message,id:-7});
      inspect(-8);
      return;
    }
    super.postMessage(message,...args);
  }
};
