'use strict'
// The model runs locally on a worker. A separate copy of the microphone
// signal goes to optional denoising, so VAD sees no spectral-mask artifacts.
function localVad(onFrame,onFailure){
 const worker=new Worker('/vad-worker.js')
 const pending=new Map()
 let sequence=0,at=0,raw=new Float32Array(512),out=new Float32Array(512)
 let readyResolve,readyReject,closed=false,loaded=false,watchdog
 const ready=new Promise((resolve,reject)=>{readyResolve=resolve;readyReject=reject})
 function close(){
  if(closed)return
  closed=true;clearTimeout(watchdog);pending.clear()
  worker.terminate()
  if(!loaded)readyReject(new Error('语音检测已停止'))
 }
 function failure(){
  if(closed)return
  const error=Error('本机人声检测不可用，请重新打开语音页')
  if(!loaded)readyReject(error)
  close()
  onFailure(error)
 }
 watchdog=setTimeout(failure,12000)
 worker.onerror=failure
 worker.onmessage=({data})=>{
  if(closed)return
  if(data.error){console.error(data.error);failure();return}
  if(data.ready){clearTimeout(watchdog);loaded=true;readyResolve();return}
  const block=pending.get(data.id)
  if(!block)return
  pending.delete(data.id)
  clearTimeout(watchdog)
  if(pending.size)watchdog=setTimeout(failure,3000)
  onFrame(block,data.score)
 }
 function reset(){
  if(closed||!loaded)return
  at=0;pending.clear();clearTimeout(watchdog)
  worker.postMessage({reset:true})
 }
 function feed(input,clean,reference){
  if(!loaded||closed)return
  // 48 kHz mono -> 16 kHz. Carry partial samples across 1024-frame blocks.
  for(let i=0;i<input.length;i++){
   const j=Math.floor(at/3)
   if(at%3===0){raw[j]=0;out[j]=0}
   raw[j]+=input[i]/3
   out[j]+=clean[i]/3
   if(++at<1536)continue
   const id=++sequence
   if(pending.size>=18){failure();return}
   if(!pending.size)watchdog=setTimeout(failure,3000)
   const echo=reference&&matchesPlayback(raw,reference.pcm,reference.audio.currentTime)
   pending.set(id,{samples:out,echo:!!echo})
   worker.postMessage({id,pcm:raw},[raw.buffer])
   raw=new Float32Array(512);out=new Float32Array(512);at=0
  }
 }
 return {ready,close,reset,feed}
}
// Compare the current mic block with recent TTS samples. A delayed copy of
// our own voice must not interrupt playback even when the VAD detects speech.
function matchesPlayback(mic,pcm,time){
 const end=Math.min(pcm.length,Math.round(time*16000)+256)
 const begin=Math.max(0,end-7680)
 let energy=0
 for(let i=0;i<512;i+=4)energy+=mic[i]*mic[i]
 if(energy<.0001)return false
 for(let j=end-512;j>=begin;j-=2){
  let cross=0,total=0
  for(let i=0;i<512;i+=4){
   const x=pcm[j+i];cross+=mic[i]*x;total+=x*x
  }
  if(total>.0001&&cross*cross>.38*energy*total)return true
 }
 return false
}
// On 16 kHz PCM a nearly pure low hum can look like a voiced vowel for
// several frames. A second difference weights the higher harmonics that
// distinguish a spoken wake phrase. Only gate *entry* into standby capture.
function hasSpeechBand(samples){
 let energy=0,detail=0
 for(let i=2;i<samples.length;i++){
  const v=samples[i],d=v-2*samples[i-1]+samples[i-2]
  energy+=v*v;detail+=d*d
 }
 return detail>energy*.001
}
// Different thresholds for entering and sustaining speech. No amount of
// amplitude by itself can start a turn or reset the end-of-speech timer.
function modelGate(){
 let floor=.002,environment=.002,strong=0
 function gate(rms,prob,waiting,playing,sensitivity,hearing,echo){
  if(echo){strong=0;return false}
  // Learn background during the trailing pause too. Freezing the floor here
  // can misclassify a newly started fan as another word on every segment.
  if(prob<.18&&!playing){
   const weight=rms<floor ? .18:.055
   floor+=weight*(Math.min(.05,rms)-floor)
   environment+=.07*(floor-environment)
  }
  const noise=Math.max(0,Math.min(1,(environment-.001)/.011))
  const base=playing?[0,.026,.014,.007][sensitivity]:[0,.008,.004,.002][sensitivity]
  const required=hearing ? .4+.1*noise:playing?[0,.9,.82,.74][sensitivity]:.54+.22*noise+(waiting ? .03:0)
  const snr=hearing ? .95:playing?1.7:1.15+.17*noise
  const loud=prob>=required&&rms>=Math.max(base*(hearing ? .48:playing?1:.64+.6*noise),floor*snr)
  strong=loud&&prob>.88&&!hearing?strong+1:0
  const fast=strong>=3&&noise<.35
  gate.needed=playing?(fast?[0,224,96,96]:[0,288,224,160])[sensitivity]
   :noise>.65?160:strong>=2&&noise<.35?64:noise<.35?96:128
  // Brief tonal noise can look like 3–4 frames of weak speech at startup.
  // Keep the existing fast path for clear wake words and in-call replies.
  if(waiting&&strong<2)gate.needed=Math.max(gate.needed,160)
  return loud
 }
 return gate
}
