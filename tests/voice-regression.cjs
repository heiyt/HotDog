// Deterministic audio lifecycle tests. No real microphone, credentials or clock.
const assert=require('node:assert/strict')
const fs=require('node:fs'),vm=require('node:vm')
const flush=()=>new Promise(resolve=>setImmediate(resolve))
function load(name,ctx){
 vm.runInContext(fs.readFileSync('ui/'+name+'.js','utf8'),ctx,{filename:name+'.js'})
}
function environment(){
 const nodes={},warnings=[],captures=[]
 const ctx=vm.createContext({
  now:0,voice:true,phase:'idle',warnings,captures,document:{hidden:false,addEventListener(){}},
  data:{services:{asr:{url:'mock'}},voice:{waitSeconds:20,pauseMs:900,wakeWord:''}},
  performance:{now:()=>ctx.now},confirm:()=>true,
  setInterval:f=>{ctx.tick=f;return 1},clearInterval:()=>{ctx.tick=null},clearTimeout(){},
  $:id=>nodes[id]??={style:{removeProperty(){}},dataset:{},setAttribute(){},querySelector:()=>ctx.$('save')},
  status:p=>{ctx.phase=p},cancelTurn:()=>ctx.status('idle'),err:e=>warnings.push(e.message),
  navigator:{mediaDevices:{getUserMedia:()=>new Promise(resolve=>captures.push(resolve))}},
  AudioContext:class{
   async resume(){}
   async close(){this.state='closed'}
  }
 })
 ctx.window=ctx
 return ctx
}

async function startup(){
 const ctx=environment()
 load('voice',ctx)
 ctx.startVoice(false)
 await flush()
 assert.equal(ctx.captures.length,1)
 ctx.now+=61000;ctx.tick()
 assert.equal(ctx.phase,'idle','no callback from the permission prompt')
 assert.equal(ctx.tick,null)
 assert.match(ctx.warnings.pop(),/麦克风/)
 ctx.startVoice(false)
 await flush()
 let stops=0
 ctx.captures[0]({getTracks:()=>[{stop:()=>stops++}]})
 await flush()
 assert.equal(stops,1)
 assert.equal(ctx.phase,'prepare','late stream must not change the next session')
 ctx.endVoice()
 ctx.data.services.asr.url=''
 ctx.Recognition=class{start(){} abort(){ctx.aborted=true}}
 ctx.startVoice(false)
 ctx.now+=61000;ctx.tick()
 assert.equal(ctx.phase,'idle','device recognizer never fired onstart')
 assert(ctx.aborted)
 ctx.Recognition=class{constructor(){throw Error('unsupported recognizer')}}
 ctx.startVoice(false)
 assert.equal(ctx.tick,null)
 assert.equal(ctx.warnings.pop(),'unsupported recognizer')
}

async function enrollment(){
 const ctx=environment()
 Object.assign(ctx,{playback:false,localStorage:{getItem:()=>'null'},addEventListener(){}})
 load('desktop',ctx)
 const audio=vm.runInContext('desktopSpeech',ctx)
 ctx.$('sensitivity').parentElement={firstChild:{}}
 const get=ctx.$
 ctx.$('voiceOptions').insertAdjacentHTML=()=>{ctx.$=get}
 ctx.$=id=>id==='enhance'?null:get(id)
 audio.panel()
 const enroll=ctx.$('enrollVoice').onclick
 const first=enroll();await flush()
 assert(ctx.$('save').disabled)
 await enroll() // Cancel before the browser grants microphone permission.
 assert.equal(ctx.$('save').disabled,false)
 const second=enroll();await flush()
 let stops=0
 const stale={getTracks:()=>[{stop:()=>stops++}]}
 ctx.captures[0](stale);await first
 assert.equal(stops,1)
 assert(ctx.$('save').disabled,'late microphone must not reset current enrollment')
 audio.close()
 ctx.captures[1](stale);await second
 assert.equal(stops,2)
 assert.equal(ctx.$('save').disabled,false)
}

async function duplex(){
 const ctx=environment()
 let stopped=0,closed=0,port,worker
 const messages=[]
 const track={stop(){stopped++}}
 const channel={readyState:1,close(){closed++},send(){}}
 Object.assign(ctx,{
  Worker:class{
   constructor(){worker=this}
   postMessage(msg){messages.push(msg)}
   terminate(){worker=null}
  },AbortController,WebSocket:{OPEN:1},setTimeout,
  clearTimeout,HotDogAndroid:true,hotdogDuplex:()=>channel,
  desktopAudio:{async open(){return {filter:{process(){throw Error('filter failed')}},close(){}}},close(){}},
  AudioContext:class{
   state='running'
   sampleRate=48000
   audioWorklet={async addModule(){}}
   createAnalyser(){return {connect(){}}}
   createMediaStreamSource(){return {connect(){},disconnect(){}}}
   async close(){}
  },
  AudioWorkletNode:class{
   constructor(){this.port=port={close(){}}}
   disconnect(){}
   connect(){}
  }
 })
 ctx.navigator.mediaDevices.getUserMedia=async()=>({getAudioTracks:()=>[track],getTracks:()=>[track]})
 load('seed-input',ctx)
 load('seed',ctx)
 assert.throws(()=>ctx.keywordListener('热狗'))
 assert.equal(worker,undefined,'failed pronunciation setup leaked a worker')
 ctx.pinyinPro={pinyin:()=>['rè','gǒu']}
 const listener=ctx.keywordListener('热狗',null,()=>{},()=>{},ctx.err)
 await worker.onmessage({data:{ready:true}})
 for(let i=0;i<256;i++){
  listener.feed(new Float32Array(320).fill(i))
  if(i%16===15)await worker.onmessage({data:{id:i+1}})
 }
 listener.close()
 assert.equal(worker,null)
 assert.equal(messages.length,17)
 for(let i=1;i<=16;i++){
  assert.equal(messages[i].pcm[0],16*(i-1))
  assert.equal(messages[i].pcm.at(-1),16*i-1)
 }
 const session=ctx.startSeedDuplex({onPhase(){},onError:ctx.err})
 await flush()
 const receive=port.onmessage
 receive({data:new Float32Array(960)})
 receive({data:new Float32Array(960)})
 session.close()
 assert.equal(stopped,1)
 assert.equal(closed,1)
 assert.deepEqual(ctx.warnings,['filter failed'])
 assert.equal(ctx.tick,null)
}

function pcm(){
 const ctx=environment()
 load('voice',ctx)
 const frame=Float32Array.from({length:512},(_,i)=>i/512)
 const res=ctx.resampleFrames([frame,frame],16000)
 assert.equal(res.length,1024)
 assert.deepEqual([...res],[...frame,...frame])
 res[1]=0;assert.notEqual(frame[1],0)
 assert.equal(ctx.resampleFrames([],16000).length,0)
 const max=ctx.resampleFrames(Array(2000).fill(frame),16000)
 assert.equal(max.length,960000)
 assert.equal(max.at(-1),frame[(max.length-1)%512])
 assert.deepEqual([...ctx.resampleFrames([Float32Array.of(0,1,2,-3,-2,-1)],48000)],[1,-2])
}

;(async()=>{
 await startup()
 await enrollment()
 await duplex()
 pcm()
 console.log('PASS: startup timeout, late permissions, enrollment cancellation, duplex cleanup and PCM framing')
})().catch(e=>{console.error(e);process.exitCode=1})
