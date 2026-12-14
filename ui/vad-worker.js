'use strict'
// Silero v5 has recurrent state. Process chunks in order, including resets.
importScripts('/ort.wasm.min.js')
ort.env.logLevel='error'
ort.env.wasm.numThreads=1
ort.env.wasm.simd=false
ort.env.wasm.wasmPaths=self.location.origin+'/'
const rate=new ort.Tensor('int64',BigInt64Array.of(16000n),[])
const windowPCM=new Float32Array(576)
let state
function reset(){
 state=new ort.Tensor('float32',new Float32Array(2*128),[2,1,128])
 windowPCM.fill(0)
}
reset()
let queue=ort.InferenceSession.create('/silero-vad.onnx',{executionProviders:['wasm'],logSeverityLevel:3})
 .then(net=>{postMessage({ready:true});return net})
 .catch(error=>postMessage({error:String(error)}))
self.onmessage=({data})=>{
 queue=queue.then(async net=>{
  if(data.reset){reset();return net}
  windowPCM.set(data.pcm,64)
  const result=await net.run({input:new ort.Tensor('float32',windowPCM,[1,576]),state,sr:rate})
  state=result.stateN
  windowPCM.copyWithin(0,512)
  const score=result.output.data[0]
  if(!Number.isFinite(score)||!state)throw Error('Invalid VAD output')
  postMessage({id:data.id,score})
  return net
 }).catch(error=>postMessage({error:String(error)}))
}
