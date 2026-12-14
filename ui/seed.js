'use strict'
// One call, one microphone and one loopback socket. Rust owns the remote
// connection and the API key. No browser speech service or fallback path.
function startSeedDuplex({word,onWake,onPhase,onEnd,onError,onState,onLevel}){
 let context,mic,input,node,analyser,socket,ready=false,closed=false
 let listener,tools,gate,hangTimer,woke=false,voiceFrames=0
 const pending=[]
 let timer,probe,lastFrame=0,nextAudio=0,finished=false,farewell=false,phase='',mood='neutral'
 const request=new AbortController(),sources=new Set()
 function stopAudio(){
  clearTimeout(hangTimer)
  for(const src of sources){
   src.onended=null
   try{src.stop()}catch{}
   src.disconnect()
  }
  sources.clear();nextAudio=0;finished=farewell=false
 }
 function close(){
  if(closed)return
  closed=true;request.abort()
  listener?.close();gate?.close();tools?.close();desktopAudio.close();pending.length=0
  clearTimeout(timer);clearInterval(probe)
  if(node){node.port.onmessage=null;node.port.close();node.disconnect()}
  input?.disconnect()
  mic?.getTracks().forEach(t=>t.stop())
  stopAudio()
  if(context&&context.state!=='closed')context.close().catch(()=>{})
  if(socket){
   socket.onerror=socket.onmessage=socket.onclose=null
   if(socket.readyState===WebSocket.OPEN)socket.send('close')
   socket.close()
  }
 }
 function fail(e){
  if(closed)return
  close()
  onError(e.name==='NotAllowedError'?Error('请允许麦克风权限，再点一下开始'):e)
 }
 function watchdog(ms,message){
  clearTimeout(timer)
  timer=setTimeout(()=>fail(Error(message)),ms)
 }
 function setPhase(next,mood='happy'){
  if(phase===next||closed)return
  phase=next
  onPhase(next,mood,55,analyser)
 }
 function drained(){
  if(closed||!finished||sources.size)return
  finished=false
  clearTimeout(timer)
  if(farewell){
   // Let a new onset ("等一下") revoke the hangup, including the extra
   // local delay when speaker verification is enabled.
   hangTimer=setTimeout(()=>{close();onEnd('farewell')},gate?1550:480)
  }
  else setPhase('idle')
 }
 function play(buf){
  clearTimeout(hangTimer)
  if(!buf.byteLength||buf.byteLength%2)throw Error('Seeduplex 播放数据不完整')
  const pcm=new DataView(buf),audio=context.createBuffer(1,buf.byteLength/2,24000)
  const samples=audio.getChannelData(0)
  for(let i=0;i<samples.length;i++)samples[i]=pcm.getInt16(i*2,true)/32768
  if(nextAudio-context.currentTime>75)throw Error('语音播放积压，请重新开始')
  const src=context.createBufferSource()
  src.buffer=audio;src.connect(analyser)
  sources.add(src)
  src.onended=()=>{sources.delete(src);src.disconnect();drained()}
  const at=Math.max(context.currentTime+.008,nextAudio||context.currentTime+.04)
  nextAudio=at+audio.duration
  src.start(at)
  setPhase('speaking',mood)
  watchdog((nextAudio-context.currentTime)*1000+15000,'Seeduplex 回复中断，请重新开始')
 }
 function receive({data}){
  if(closed)return
  try{
   if(data instanceof ArrayBuffer){play(data);return}
   const e=JSON.parse(data)
   switch(e.type){
    case 'ready':
     ready=true;lastFrame=performance.now();clearTimeout(timer);setPhase('idle')
     if(woke&&voiceFrames<4){
      socket.send('greet')
      pending.length=0
     }
     break
    case 'record':
     stopAudio();setPhase('record')
     watchdog(30000,'收音超时，请重新开始')
     break
    case 'ask':
     if(!sources.size)setPhase('ask')
     watchdog(25000,'Seeduplex 暂时没有回复，请重新开始')
     break
    case 'idle':
     stopAudio();clearTimeout(timer);setPhase('idle')
     break
    case 'mood':mood=e.value;break
    case 'state':
     onState(e.data)
     break
    case 'done':
     finished=true;farewell=e.hangup===true;drained()
     break
    case 'closed':
     close();onEnd('closed')
     break
    case 'error':fail(Error(e.message));break
   }
  }catch(e){fail(e)}
 }
 async function open(){
  if(!navigator.mediaDevices?.getUserMedia||!window.AudioWorkletNode)
   throw Error('当前浏览器不支持实时录音，请使用新版 Edge 或 Chromium')
  context=new AudioContext({sampleRate:48000,latencyHint:'interactive'})
  if(context.sampleRate!==48000)throw Error('当前设备不支持 48 kHz 录音')
  await context.audioWorklet.addModule('/seed-mic.js')
  if(closed)return
  tools=await desktopAudio.open(true)
  if(closed){tools.close();return}
  if(tools.verifying)gate=seedSpeakerGate(tools.accept,fail)
  mic=await navigator.mediaDevices.getUserMedia({audio:{channelCount:1,echoCancellation:true,noiseSuppression:true,autoGainControl:true}})
  if(closed){mic.getTracks().forEach(t=>t.stop());return}
  mic.getAudioTracks()[0].onended=()=>fail(Error('麦克风已断开'))
  // During cold starts browsers may suspend Web Audio until capture is granted.
  if(context.state!=='running'){
   watchdog(4500,'浏览器暂停了音频，点一下语音页再试')
   await context.resume()
   if(closed)return
   watchdog(20000,'语音模块启动超时，请重新打开语音页')
  }
  analyser=context.createAnalyser()
  analyser.fftSize=1024;analyser.connect(context.destination)
  input=context.createMediaStreamSource(mic)
  node=new AudioWorkletNode(context,'seed-mic',{numberOfInputs:1,numberOfOutputs:1,channelCount:1,channelCountMode:'explicit',processorOptions:{denoise:!!tools.filter}})
  node.onprocessorerror=()=>fail(Error('实时录音中断，请重新开始'))
  let count=0
  node.port.onmessage=({data})=>{
   if(closed)return
   try{capture(data)}catch(e){fail(e)}
  }
  function capture(data){
   lastFrame=performance.now()
   const {pcm,buffer}=microphonePacket(data,tools.filter)
   if(listener){listener.feed(pcm);return}
   const rms=Math.sqrt(pcm.reduce((a,v)=>a+v*v,0)/320)
   if(++count%4===0)onLevel(Math.min(1,rms*10))
   if(!ready&&!woke)return
   const packet=gate?gate.process(pcm,buffer):buffer
   if(closed)return
   if(!ready){
    if(rms>.012)voiceFrames++
    if(pending.length>=150){fail(Error('唤醒后连接较慢，请点麦克风重新开始'));return}
    pending.push(packet);return
   }
   if(socket.readyState!==WebSocket.OPEN)return
   if(socket.bufferedAmount>16000){fail(Error('音频上传积压，请重新开始'));return}
   // Preserve speech that began while connecting, then drain any latency
   // during silence. Never send two frames at once.
   if(pending.length){
    pending.push(packet)
    if(pending.length>1&&pending.slice(0,3).every(b=>new Int16Array(b).every(n=>Math.abs(n)<110)))pending.shift()
    socket.send(pending.shift())
   }else socket.send(packet)
  }
  if(word){
   listener=keywordListener(word,tools.verifying?tools.accept:null,
    ()=>{clearTimeout(timer);setPhase('idle')},
    ()=>{listener=null;woke=true;phase='prepare';onWake();connect().catch(fail)},fail)
  }
  input.connect(node);node.connect(context.destination)
  lastFrame=performance.now()
  probe=setInterval(()=>{
   if(performance.now()-lastFrame>2500)fail(Error('麦克风输入中断，请重新开始'))
  },500)
  if(!word)await connect()
 }
 async function connect(){
  if(closed)return
  watchdog(18000,'连接 Seeduplex 超时，请检查网络')
  if(window.HotDogAndroid){
   socket=window.hotdogDuplex()
  }else{
   const {port,ticket}=await api('seed',{},request.signal)
   if(closed)return
   socket=new WebSocket('ws://127.0.0.1:'+port+'/call',ticket)
  }
  socket.binaryType='arraybuffer'
  socket.onmessage=receive
  socket.onerror=()=>fail(Error('无法连接热狗本机语音服务，请重新打开热狗'))
  socket.onclose=()=>fail(Error('Seeduplex 连接已断开，点麦克风重新开始'))
 }
 onPhase('prepare')
 watchdog(60000,'麦克风未就绪，请检查权限')
 open().catch(fail)
 return {close}
}
