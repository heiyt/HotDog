'use strict'
// Streaming Zipformer KWS. Each row of the predictor is the context for
// one prefix of the chosen phrase. Batch all joiner evaluations per chunk.
importScripts('/ort.wasm.min.js')
ort.env.wasm.numThreads=1
ort.env.wasm.simd=false
ort.env.logLevel='error'
ort.env.wasm.wasmPaths=self.location.origin+'/'
const floats=(dims,data)=>new ort.Tensor('float32',data||new Float32Array(dims.reduce((a,b)=>a*b)),dims)
let encoder,joiner,states,contexts,word,scores,times,clock,buffer
function reset(){
 states={embed_states:floats([1,128,3,19]),processed_lens:new ort.Tensor('int64',new BigInt64Array(1),[1])}
 for(const [i,len] of [64,32,16,8,16,32].entries()){
  const heads=i===3?8:4
  states['cached_key_'+i]=floats([len,1,heads*32])
  states['cached_nonlin_attn_'+i]=floats([1,1,len,96])
  for(const n of [1,2]){
   states['cached_val'+n+'_'+i]=floats([len,1,heads*12])
   states['cached_conv'+n+'_'+i]=floats([1,128,i===2||i===3||i===4?7:15])
  }
 }
 scores=word.map(()=>-Infinity);times=word.map(()=>0)
 clock=0;buffer=new Float32Array(120)
}
async function setup(syllables){
 const tokens=new Map((await (await fetch('/kws-tokens.txt')).text()).trim().split(/\r?\n/).map(line=>{
  const [name,id]=line.split(' ');return [name,Number(id)]
 }))
 word=syllables.flatMap(s=>{
  const onset=s.match(/^(zh|ch|sh|[bpmfdtnlgkhjqxzcsryw])/u)?.[0]
  return (onset?[onset,s.slice(onset.length)]:[s]).map(k=>tokens.get(k))
 })
 if(!word.length||word.some(id=>!id||id>=197))throw Error('unsupported pronunciation')
 const load=name=>ort.InferenceSession.create('/kws-'+name+'.onnx',{executionProviders:['wasm'],logSeverityLevel:3})
 encoder=await load('encoder')
 const decoder=await load('decoder')
 joiner=await load('joiner')
 const inputs=word.flatMap((_,i)=>[word[i-2]??0,word[i-1]??0])
 contexts=(await decoder.run({y:new ort.Tensor('int64',BigInt64Array.from(inputs,BigInt),[word.length,2])})).decoder_out.data
 await decoder.release()
 reset()
}
// Keep a blank path and the best path advancing to each new prefix. The
// decoder is conditioned on the target prefix, so penalize competing words
// as well as improbable tokens. Never join partial matches across long gaps.
function scan(logits){
 const n=word.length
 scores[0]=0;times[0]=clock
 const next=word.map(()=>-Infinity),starts=word.map(()=>0)
 let hit=null
 for(let i=0;i<n;i++){
  if(!Number.isFinite(scores[i])||clock-times[i]>n*4+8)continue
  const row=logits.subarray(i*197,(i+1)*197)
  const best=Math.max(...row)
  let mass=0
  for(const x of row)mass+=Math.exp(x-best)
  const norm=best+Math.log(mass)
  const stay=scores[i]+row[0]-norm
  if(stay>next[i]){next[i]=stay;starts[i]=times[i]}
  const p=row[word[i]]-norm
  if(p< -8)continue
  const step=scores[i]+p
  if(i===n-1)hit={score:-step/n,frames:clock-times[i]+1}
  else if(step>next[i+1]){next[i+1]=step;starts[i+1]=times[i]}
 }
 scores=next;times=starts;clock++
 return hit
}
async function chunk(pcm){
 const x=features(pcm,false)
 const result=await encoder.run({...states,x})
 for(const key of Object.keys(states))states[key]=result['new_'+key]
 const data=result.encoder_out.data,n=word.length,t=data.length/320
 const left=new Float32Array(n*data.length),right=new Float32Array(left.length)
 for(let j=0;j<t;j++){
  for(let i=0;i<n;i++)left.set(data.subarray(j*320,(j+1)*320),(j*n+i)*320)
  right.set(contexts,j*n*320)
 }
 const {logit}=await joiner.run({encoder_out:floats([n*t,320],left),decoder_out:floats([n*t,320],right)})
 let found=null
 for(let i=0;i<t;i++){
  const hit=scan(logit.data.subarray(i*n*197))
  if(hit&&(!found||hit.score<found.score))found=hit
 }
 return found
}
let queue=Promise.resolve()
self.onmessage=({data})=>{
 queue=queue.then(async()=>{
  if(data.syllables){await setup(data.syllables);postMessage({ready:true});return}
  if(data.reset){reset();return}
  const raw=new Float32Array(buffer.length+data.pcm.length)
  raw.set(buffer);raw.set(data.pcm,buffer.length)
  buffer=raw
  let found=null
  while(buffer.length>=7440){
   const hit=await chunk(buffer.subarray(0,7440))
   buffer=buffer.slice(5120)
   if(hit&&(!found||hit.score<found.score))found=hit
  }
  postMessage({id:data.id,found})
 }).catch(e=>postMessage({error:String(e)}))
}
