/** Standalone stdio transport for the existing OI Rust adapter; no alternate scene store. */
import {callRustTool} from './server/mcp-rust';
import {rustTools} from './server/mcp-rust-contract.mjs';
let pending = Promise.resolve();
let buffer = '';
const send = (value: unknown) => process.stdout.write(JSON.stringify(value)+'\n');
async function handle(request: any) {
  if (!Object.hasOwn(request, 'id')) return;
  const reply = (result: unknown) => send({jsonrpc:'2.0',id:request.id,result});
  if(request.method==='initialize') return reply({protocolVersion:'2024-11-05',capabilities:{tools:{}},serverInfo:{name:'forma-workspace',version:'1.0.0'}});
  if(request.method==='ping') return reply({});
  if(request.method==='tools/list') return reply({tools:rustTools.map(t=>({...t,name:t.name.replace(/^astra\./,'openindustries.')}))});
  if(request.method==='tools/call') {
    try {
      const name=String(request.params?.name).replace(/^openindustries\./,'astra.');
      const result=await callRustTool(name,request.params?.arguments??{});
      return reply({content:[{type:'text',text:JSON.stringify(result)}],structuredContent:result});
    } catch(error:any) {return reply({content:[{type:'text',text:JSON.stringify({code:error.code??'UNAVAILABLE',message:error.message})}],isError:true});}
  }
  send({jsonrpc:'2.0',id:request.id,error:{code:-32601,message:'Method not found'}});
}
process.stdin.setEncoding('utf8');
process.stdin.on('data',chunk=>{
 buffer+=chunk;
 if(Buffer.byteLength(buffer)>1024*1024){console.error('MCP request exceeds 1 MiB');process.exit(1);}
 let index;
 while((index=buffer.indexOf('\n'))>=0){
  const line=buffer.slice(0,index);buffer=buffer.slice(index+1);
  pending=pending.then(async()=>{try{await handle(JSON.parse(line));}catch{send({jsonrpc:'2.0',id:null,error:{code:-32700,message:'Invalid request'}});}});
 }
});
