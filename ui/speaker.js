'use strict'
// Worker only. CAMPPlus expects Kaldi 80-bin log-mel features (16 kHz).
importScripts('/ort.wasm.min.js')
ort.env.wasm.numThreads=1
ort.env.wasm.simd=false
ort.env.wasm.wasmPaths=self.location.origin+'/'
const model=ort.InferenceSession.create('/campplus.onnx',{executionProviders:['wasm']})
self.onmessage=async({data:{id,pcm}})=>{
 try{
  const net=await model
  if(!pcm){postMessage({id});return}
  const out=await net.run({[net.inputNames[0]]:features(pcm)})
  const vec=out[net.outputNames[0]].data
  const norm=Math.hypot(...vec)
  if(vec.length!==192||!(norm>0))throw Error('invalid embedding')
  postMessage({id,embedding:Array.from(vec,x=>x/norm)})
 }catch(e){postMessage({id,error:String(e)})}
}
