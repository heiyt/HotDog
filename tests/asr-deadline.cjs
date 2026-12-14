// Deterministic 32 ms VAD frames with a simulated clock. Never touches a mic.
const vm=require('node:vm'),fs=require('node:fs'),assert=require('node:assert/strict')
function deferred(){
 let resolve,reject
 const promise=new Promise((ok,fail)=>{resolve=ok;reject=fail})
 return {promise,resolve,reject}
}
async function scenario({asr=async()=>({text:'现在几点？'}),verify,speechFrames=20,asrTimeoutSeconds}={}){
 let now=0,frame,tick
 const tasks=new Map(),el={},sent=[],hints=[],warnings=[]
 const ctx=vm.createContext({
  window:{},document:{hidden:false},performance:{now:()=>now},AbortController,
  setInterval:f=>{tick=f;return 1},clearInterval(){},
  setTimeout:(f,delay)=>{tasks.set(f,now+delay);return f},clearTimeout:f=>tasks.delete(f),
  data:{asrTimeoutSeconds,services:{asr:{url:'mock'}},voice:{waitSeconds:25,pauseMs:1300,interrupt:true,sensitivity:1,wakeWord:''}},
  $:id=>el[id]??={dataset:{},style:{setProperty(){},removeProperty(){}},setAttribute(){}},
  navigator:{mediaDevices:{getUserMedia:async()=>({getAudioTracks:()=>[{}]})}},
  AudioContext:class {
   sampleRate=48000
   async resume(){}
   async close(){}
   createMediaStreamSource(){return {connect(){}}}
   createScriptProcessor(){return {connect(){}}}
  },
  localVad:f=>{frame=f;return {ready:Promise.resolve(),reset(){}}},
  desktopSpeech:{enabled:()=>!!verify,open:async()=>({verifying:true,accept:verify}),close(){}},
  voice:true,serial:0,phase:'idle',setIcon(){},err:e=>{throw e},
  cancelTurn(){ctx.serial++},begin:p=>{ctx.status(p);return ++ctx.serial},
  status:p=>{ctx.phase=p;ctx.voiceStatus()},
  resampleFrames:frames=>new Float32Array(frames.length*512),wav:p=>p,api:asr,
  send:text=>{sent.push({text,now});ctx.status('ask')},toast:m=>warnings.push(m)
 })
 const mockVad=ctx.localVad
 for(const name of ['vad','turn','voice'])vm.runInContext(fs.readFileSync('ui/'+name+'.js','utf8'),ctx)
 ctx.localVad=mockVad
 ctx.startVoice(false)
 const flush=()=>new Promise(resolve=>setImmediate(resolve))
 await flush()
 async function frames(count,score){
  for(let i=0;i<count;i++){
   now+=32
   const p=typeof score==='function'?score(i):score
   frame({samples:new Float32Array(512).fill(p ? .045:0),echo:false},p)
   if(now%192===0)tick()
   for(const [fn,at] of tasks)if(at<=now&&tasks.delete(fn))fn()
   await flush()
   hints.push(el.voiceHint.textContent)
  }
 }
 await frames(speechFrames,.97)
 await frames(verify?42:20,0)
 assert.equal(ctx.phase,'asr')
 return {ctx,frames,sent,hints,warnings}
}
;(async()=>{
 const a=await scenario()
 // One stray speech-positive frame every 128 ms never constitutes a new word.
 await a.frames(500,i=>i%4===0 ? .82:0)
 assert.equal(a.sent.length,1,'isolated noise must not defer a finished question indefinitely')
 assert(a.sent[0].now<2000)
 console.log('PASS: continuous isolated VAD spikes, delivered once at',a.sent[0].now,'ms')
 const bursts=await scenario()
 await bursts.frames(500,i=>i%4<2 ? .82:0)
 assert.equal(bursts.sent.length,1)
 assert(bursts.sent[0].now<1700)
 console.log('PASS: repeated two-frame noise bursts capped at',bursts.sent[0].now,'ms')
 let late
 const b=await scenario({asr:()=>late ? Promise.resolve({text:'重新说的内容。'}):new Promise(resolve=>{late=resolve})})
 await b.frames(460,0)
 assert.equal(b.ctx.phase,'asr','a short request must still be active at 14.7 s')
 await b.frames(15,0)
 assert.equal(b.ctx.phase,'idle')
 assert(b.hints.some(h=>h.includes('识别服务')))
 assert(b.warnings.some(h=>h.includes('超时')))
 assert.equal(b.sent.length,0)
 await b.frames(20,.97)
 late({text:'过时的内容'})
 await b.frames(60,0)
 assert.deepEqual(b.sent.map(item=>item.text),['重新说的内容。'])
 console.log('PASS: after timeout only the new turn reached chat')
 const c=await scenario({verify:()=>new Promise(()=>{})})
 await c.frames(240,0)
 assert.equal(c.ctx.phase,'asr')
 await c.frames(16,0)
 assert.equal(c.ctx.phase,'idle')
 assert(c.warnings.some(h=>h.includes('声纹')))
 assert.equal(c.sent.length,0)
 console.log('PASS: stalled transcription and speaker verification release the conversation')
 const long=await scenario({speechFrames:408,asr:()=>new Promise(()=>{})})
 await long.frames(805,0)
 assert.equal(long.ctx.phase,'asr','long recordings must still be active at 25.8 s')
 await long.frames(15,0)
 assert.equal(long.ctx.phase,'idle')
 assert(long.warnings.some(h=>h.includes('超时')))
 console.log('PASS: long recording gets a separate 26 s timeout')
 const slowCloud=deferred()
 const slow=await scenario({asr:()=>slowCloud.promise,asrTimeoutSeconds:[20,30]})
 await slow.frames(530,0)
 assert.equal(slow.ctx.phase,'asr')
 slowCloud.resolve({text:'你好热狗'})
 await slow.frames(12,0)
 assert.equal(slow.sent[0].text,'你好热狗')
 assert.equal(slow.warnings.length,0)
 console.log('PASS: slow provider returns a valid result after the old 13 s limit')

 // The speaker check takes 5.12 s. Only the time after it counts as ASR.
 const voice=deferred(),afterVoice=deferred()
 let requests=0
 const d=await scenario({verify:()=>voice.promise,asr:()=>{requests++;return afterVoice.promise}})
 await d.frames(160,0)
 assert.equal(requests,0)
 assert(d.hints.at(-1).includes('声纹'))
 voice.resolve(true)
 await d.frames(60,0)
 assert.equal(requests,1)
 assert(!d.hints.some(h=>h.includes('正在等识别服务返回')),'verification time leaked into ASR hint')
 await d.frames(12,0)
 assert.match(d.hints.at(-1),/正在等识别服务返回 · 2 秒/)
 await d.frames(270,0)
 afterVoice.resolve({text:'声纹核对后的问题。'})
 await d.frames(12,0)
 assert.deepEqual(d.sent.map(s=>s.text),['声纹核对后的问题。'])
 assert.deepEqual(d.warnings,[])
 console.log('PASS: speaker verification does not consume the ASR timer')

 // The second recording spends 5 s in the queue and 11 s in transit.
 const first=deferred(),second=deferred()
 let count=0
 const queued=await scenario({asr:()=>++count===1?first.promise:second.promise})
 await queued.frames(20,.97)
 await queued.frames(180,0)
 assert.equal(count,1)
 assert.match(queued.hints.at(-1),/1\s*段/,'show the number of queued phrases')
 first.resolve({text:'帮我想个名字'})
 await queued.frames(60,0)
 assert.equal(count,2)
 assert(!queued.hints.at(-1).includes('正在等识别服务返回'),'old request age carried across queue')
 await queued.frames(12,0)
 assert.match(queued.hints.at(-1),/正在等识别服务返回 · 2 秒/)
 await queued.frames(273,0)
 second.resolve({text:'要好记。'})
 await queued.frames(12,0)
 assert.deepEqual(queued.sent.map(s=>s.text),['帮我想个名字，要好记。'])
 assert.deepEqual(queued.warnings,[])
 console.log('PASS: queued phrases have independent request timers and stay in order')

 // A timeout can race with a new utterance already being recorded.
 let attempts=0
 const overlap=await scenario({asr:()=>++attempts===1?new Promise(()=>{}):Promise.resolve({text:'新问题。'})})
 await overlap.frames(450,0)
 await overlap.frames(36,.97)
 assert.equal(overlap.ctx.phase,'record')
 await overlap.frames(70,0)
 assert.equal(attempts,2)
 assert.deepEqual(overlap.sent.map(s=>s.text),['新问题。'])
 console.log('PASS: a timeout does not discard speech in progress')

 const offline=deferred()
 const network=await scenario({asr:()=>offline.promise})
 offline.reject(Error('无法连接识别服务，请检查网络'))
 await network.frames(12,0)
 assert.equal(network.ctx.phase,'idle')
 assert(network.warnings.some(h=>h.includes('网络')))
 assert(!network.warnings.some(h=>h.includes('超时')))
 assert.equal(network.sent.length,0)
 console.log('PASS: connection failure is not a timeout')
})().catch(e=>{console.error(e);process.exitCode=1})
