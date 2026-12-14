'use strict'
// Input/output are always 20 ms. The optional voiceprint path delays all
// packets equally and never forwards an undecided block while inference runs.
function seedSpeakerGate(accept,fail){
 const packets=[],silence=new ArrayBuffer(640)
 let index=0,inFlight=0,closed=false,missed=0
 const block=20,look=15,delay=52
 const window=new Float32Array((block+look*2)*320)
 function process(pcm,buffer){
  const packet={buffer,pass:false,done:false}
  packets.push(packet)
  window.copyWithin(0,320)
  window.set(pcm,window.length-320)
  if(++index>=block+look&&(index-look)%block===0){
   // 400 ms of speech with 300 ms of context on either side.
   const group=packets.slice(-block-look,-look)
   const voiced=window.subarray(320*look,320*(look+block)).some(v=>Math.abs(v)>.009)
   if(!voiced){
    for(const p of group)p.done=true
   }else if(inFlight<2){
    inFlight++
    accept(window.slice()).then(ok=>{
     if(closed)return
     for(const p of group){p.pass=ok;p.done=true}
    },e=>{if(!closed)fail(e)}).finally(()=>inFlight--)
   }
  }
  if(packets.length<=delay)return silence
  const out=packets.shift()
  if(!out.done){
   if(++missed>=60)fail(Error('本机声纹比对太慢，通话已停止。可关闭声纹筛选后重试'))
   return silence
  }
  missed=0
  return out.pass?out.buffer:silence
 }
 return {process,close(){closed=true;window.fill(0);packets.length=0}}
}

function keywordListener(word,verify,onReady,wake,fail){
 const syllables=window.pinyinPro.pinyin(word,{type:'array',toneSandhi:false})
 const worker=new Worker('/kws.js')
 const maxHistory=verify?230:16
 const history=[],limit=word.length===2 ? .48 : word.length===3 ? .72 : 1.0
 let active=true,loaded=false,checking=false,received=0,seq=0
 let timer=setTimeout(()=>error(),18000)
 function close(){
  if(!active)return
  active=false;worker.terminate();clearTimeout(timer);history.length=0
 }
 function error(){
  if(!active)return
  close()
  fail(Error('本地唤醒模型不可用，请换一个常用中文唤醒词或点麦克风开始'))
 }
 worker.onerror=error
 worker.onmessage=async({data})=>{
  if(!active)return
  if(data.error)return error()
  if(data.ready){clearTimeout(timer);loaded=true;onReady();return}
  received=data.id
  const hit=data.found
  if(checking||!hit||hit.score>limit||hit.frames<word.length*1.5)return
  checking=true
  if(verify){
   // The encoder needs right context. Include a small margin around the
   // detected word but not arbitrary conversation preceding it.
   const end=history.length-(seq-received)
   const frames=history.slice(Math.max(0,end-hit.frames*2-24),end)
   const pcm=new Float32Array(frames.length*320)
   frames.forEach((f,i)=>pcm.set(f,i*320))
   try{
    if(!await verify(pcm)){checking=false;return}
   }catch(e){if(active)fail(e);return}
  }
  if(active){close();wake()}
 }
 try{worker.postMessage({syllables})}catch(e){close();throw e}
 function feed(pcm){
  if(!active||!loaded)return
  history.push(pcm)
  if(history.length>maxHistory)history.shift()
  if(++seq%16)return
  if(seq-received>96){error();return}
  const samples=new Float32Array(5120)
  for(let i=0;i<16;i++)samples.set(history[history.length-16+i],320*i)
  worker.postMessage({pcm:samples,id:seq},[samples.buffer])
 }
 return {feed,close}
}

function microphonePacket(data,filter){
 if(!filter){
  const pcm=Float32Array.from(new Int16Array(data),n=>n/32768)
  return {pcm,buffer:data}
 }
 // RNNoise expects 48 kHz mono. Downsample only after the two 10 ms
 // suppression passes, keeping the original 20 ms network clock.
 const samples=filter.process(data).samples,pcm=new Float32Array(320),out=new DataView(new ArrayBuffer(640))
 for(let i=0;i<320;i++){
  const j=i*3
  pcm[i]=(samples[j]+samples[j+1]+samples[j+2])/3
  out.setInt16(2*i,Math.max(-32768,Math.min(32767,Math.round(pcm[i]*32768))),true)
 }
 return {pcm,buffer:out.buffer}
}
