'use strict'
// One foreground microphone per session. Its lifetime is independent of a
// single ASR, chat or playback request so speech can pre-empt a reply.
const desktopAudio=typeof desktopSpeech==='undefined'?null:desktopSpeech
let session=null
const normalizeWord=text=>text.normalize('NFKC').toLowerCase().replace(/[^\p{L}\p{N}]/gu,'')
// Separate the two user-facing modes from the transient capture/playback phases.
function wakeMatcher(word){
 const wanted=normalizeWord(word),length=[...wanted].length
 const sounds=s=>window.pinyinPro.pinyin(s,{type:'array',toneType:'none'}).join('/')
 const phonetic=/^\p{Script=Han}{2,}$/u.test(wanted)?sounds(wanted):null
 const matches=s=>s===wanted||(phonetic&&/^\p{Script=Han}+$/u.test(s)&&sounds(s)===phonetic)
 let prefix='',expires=0
 function match(text,now=performance.now()){
  if(!wanted)return null
  const chars=[],ends=[]
  let n=0
  for(const ch of text){
   n+=ch.length
   for(const c of normalizeWord(ch)){chars.push(c);ends.push(n)}
  }
  const norm=chars.join(''),previous=now<expires?prefix:''
  prefix=''
  const starts=[0]
  // Only allow a short greeting at the beginning, never search arbitrary speech.
  const intro=norm.match(/^(?:喂|嘿|嗨|哎|诶|唉|嗯|啊|哈喽|哈啰|hello|hey|hi|你好|您好){1,2}/u)
  if(intro){
   const first=intro[0].match(/^(?:哈喽|哈啰|hello|hey|hi|你好|您好|.)/u)[0]
   starts.push(first.length,intro[0].length)
  }
  for(const start of new Set(starts)){
   for(const lead of previous?[previous,'']:['']){
    const end=start+length-[...lead].length
    if(end<=start||end>chars.length)continue
    const piece=lead+chars.slice(start,end).join('')
    if(!matches(piece))continue
    if(/[a-z0-9]$/.test(wanted)&&/^[a-z0-9]/i.test(text.slice(ends[end-1])))continue
    const tail=text.slice(ends[end-1]).replace(/^[\s,，。！!、:：?？…~～]+/u,'').trim()
    return /^(?:啊|呀|哎|嘛|哈|呢|啦|哦|喂|嗯)$/u.test(normalizeWord(tail))?'':tail
   }
   const part=chars.slice(start).join('')
   if(part&&wanted.startsWith(part)&&part!==wanted){prefix=part;expires=now+2800}
  }
  return null
 }
 return match
}
function usingSeed(){
 return !!desktopAudio&&data?.voice?.engine==='seeduplex'
}
function voiceStatus(){
 const talking=!!session&&!session.waiting
 const seed=usingSeed()
 const box=$('voice')
 box.dataset.state=talking?'conversation':'waiting'
 box.dataset.phase=phase
 const title=talking?'对话中':seed&&!session?.waiting?'等待开始':'等待唤醒'
 if($('phase').textContent!==title)$('phase').textContent=title
 const hint={prepare:'正在打开麦克风…',idle:'我在听',record:'在听你说',asr:'正在识别，可以继续说',ask:'想一想…',tts:'准备回答…',speaking:session?.cfg.interrupt?'正在说话，可以直接插话':'正在说话'}
 if(session?.output&&!session.output.committed)hint.ask=hint.tts='正在想，可以继续说'
 if(session?.asrHint)hint.asr=session.asrHint
 $('voiceHint').textContent=talking?(session.greeting?'嗯，我在！':hint[phase]):session?
  (phase==='prepare'?'正在打开麦克风…':'说「'+session.cfg.wakeWord+'」或点麦克风开始'):
  (data?.voice.wakeWord?'麦克风未开启，点一下直接对话':'点麦克风直接对话，或在设置中添加唤醒词')
 if(seed){
  const seedHint={prepare:'正在连接豆包…',idle:'我在听',record:'在听你说',ask:'想一想…',speaking:'正在说话，可以直接插话'}
  $('voiceHint').textContent=talking?seedHint[phase]||'豆包实时语音':session?.waiting?
   (phase==='prepare'?'正在准备本地唤醒…':'说「'+session.word+'」或点麦克风开始'):
   data.keyed.seeduplex?'点麦克风，开始豆包实时语音':'请在设置 → 语音对话中填写豆包语音密钥'
 }
 const label=talking?(seed?'结束对话':'结束对话，返回等待唤醒'):'直接开始语音对话'
 $('record').title=label
 $('record').setAttribute('aria-label',label)
 setIcon('record',talking?'stop':'mic')
}
function endVoice(){
 const old=session
 session=null
 old?.close()
 cancelTurn()
}
function standby(){
 if(!voice||!data||document.hidden||$('panel').open)return
 if(usingSeed()){
  if(session?.waiting)return
  endVoice()
  const word=data.voice.seedWord??desktopAudio.seedPrefs().word
  if(word&&data.keyed.seeduplex)seedConversation(data.voice,word)
  return
 }
 if(!data.voice.wakeWord){endVoice();return}
 if(session)session.switchMode(true)
 else startVoice(true)
}
function toggleVoice(){
 if(!session)startVoice(false)
 else if(session.waiting)session.switchMode(false)
 else standby()
}
// Estimate the local noise floor even during a recording. Stationary hum or
// hiss can be louder than the original onset threshold for the entire turn.
function speechDetector(dt){
 const size=Math.ceil(630/dt),history=[]
 let floor=.002,stable=false,broadband=0
 return (samples,rms,prob,waiting,playing,sensitivity)=>{
  let delta=0
  for(let i=1;i<samples.length;i++)delta+=(samples[i]-samples[i-1])**2
  // Broadband static has much less correlation between neighboring samples
  // than voiced speech. Do not let a continuous hiss reset the end timer.
  const hiss=rms>.001&&delta>samples.length*rms*rms*1.1
  broadband=hiss?broadband+dt:0
  history.push(rms)
  if(history.length>size)history.shift()
  if(history.length===size){
   const sorted=history.slice().sort((a,b)=>a-b)
   const low=sorted[Math.floor(.15*size)],high=sorted[Math.floor(.85*size)]
   stable=high<low*1.40+.0002
   if(stable)floor=low
   else if(low<floor)floor+=.3*(low-floor)
  }
  if(rms<floor*.6)floor=.65*floor+.35*rms
  const min=playing?[0,.055,.031,.018][sensitivity]:waiting ? .007:.012
  const threshold=Math.max(min*(prob==null?1:.65),floor*(playing?2.3:1.65))
  const noise=broadband>=65||stable&&rms<floor*1.5
  return {noise,loud:!noise&&rms>threshold&&(prob==null||prob>(playing ? .64:waiting ? .36:.48))}
 }
}
function seedConversation(cfg,word=''){
 if(!data.keyed.seeduplex){toast('请在设置 → 语音对话中填写豆包语音控制台 API Key');return}
 cancelTurn()
 let call,idleTimer,pulse
 const s={cfg,seed:true,word,waiting:!!word,close,switchMode(){
  if(!active())return
  endVoice()
  seedConversation(cfg)
 }}
 const active=()=>session===s
 function quiet(){
  if(!pulse)return
  clearInterval(pulse);pulse=null
  motion('mouth_stop')
  document.body.dataset.mood=data.mood
 }
 function close(){
  clearTimeout(idleTimer);quiet()
  $('voice').style.removeProperty('--level')
  call?.close()
 }
 function onPhase(next,mood='happy',intensity=55,analyser){
  if(!active()||phase===next)return
  clearTimeout(idleTimer)
  if(next!=='speaking')quiet()
  status(next)
  if(next==='idle'&&!s.waiting){
   idleTimer=setTimeout(()=>{
    if(!active()||phase!=='idle')return
    standby()
    toast('等待 '+cfg.waitSeconds+' 秒没有收到新问题，已结束对话')
   },cfg.waitSeconds*1000)
  }else if(next==='speaking'){
   document.body.dataset.mood=mood
   motion('mouth_start',mood)
   puppy.talk(mood,intensity,null,null,null,s,analyser)
   pulse=setInterval(()=>motion('pulse'),1500)
  }
 }
 function onError(e){
  if(!active())return
  endVoice()
  err(e?.name==='NotAllowedError'?Error('请允许麦克风权限，再点击开始'):e instanceof Error?e:Error(String(e)))
 }
 session=s
 status('prepare')
 try{
  call=startSeedDuplex({
   word,onPhase,onError,
   onWake(){if(active()){s.waiting=false;status('prepare')}},
   onEnd(reason){if(active()){if(reason==='farewell')standby();else endVoice()}},
   onState(d){
    if(!active())return
    show(d)
    if(d.memoryError)toast(d.memoryError)
   },
   onLevel(level){if(active())$('voice').style.setProperty('--level',String(Math.min(1,Math.max(0,level))))}
  })
  if(!active())call?.close()
 }catch(e){onError(e)}
}
function startVoice(waiting){
 if(!voice||session||!data||document.hidden||$('panel').open)return
 if(usingSeed()){
  if(!waiting)seedConversation(data.voice)
  return
 }
 if(desktopAudio&&data.services.asr.url==='https://api.siliconflow.cn/v1/audio/transcriptions'&&data.keyed?.asr===false){
  toast('请在设置 → 语音识别中重新填写硅基流动 API Key')
  return
 }
 cancelTurn()
 const cfg=data.voice
 const s={cfg,waiting,close,listen,switchMode},active=()=>session===s
 session=s
 let matchWake=wakeMatcher(cfg.wakeWord),clearFrames=()=>{}
 let timer,restart,release=()=>{},deadline=0,guardUntil=0
 let currentEngine,collectTimer,greetingTimer,transcript='',lastReply='',interrupted=false
 function stopGreeting(){
  clearTimeout(greetingTimer)
  s.greeting=false
 }
 function greet(){
  s.greeting=true
  listen()
  // Give speech captured while the wake request was pending first priority.
  greetingTimer=setTimeout(()=>{
   if(!active()||s.waiting||!s.greeting||phase!=='idle')return
   speak({text:'嗯，我在！',mood:'happy',intensity:68},null,{greeting:true})
  },320)
 }
 let audioTools,hearing=false,errors=0,watchInput=()=>{}
 const cloud=!!data.services.asr.url
 const startupDeadline=performance.now()+60000
 const limit=()=>performance.now()+cfg.waitSeconds*1000
 function close(){
  discardBatch();stopGreeting()
  clearInterval(timer);clearTimeout(restart);clearTimeout(collectTimer)
  const engine=currentEngine;currentEngine=null
  if(engine){try{engine.abort()}catch{}}
  release();desktopAudio?.close()
  $('voice').style.removeProperty('--level')
 }
 function fail(error){
  if(!active())return
  endVoice()
  err(error.name==='NotAllowedError'?Error('请允许麦克风权限，再点击开始'):error)
 }
 function listen(reset=true,echoGuard=false){
  if(!active())return
  hearing=false;interrupted=false
  if(s.output?.release())return
  if(reset||!deadline)deadline=limit()
  if(echoGuard)guardUntil=performance.now()+280
  status('idle')
 }
 function switchMode(waiting){
  if(!active()||s.waiting===waiting)return
  discardBatch();stopGreeting()
  s.waiting=waiting
  // A button tap invalidates recognition already in flight, including pending
  // browser transcripts. An old utterance can never start a new turn.
  matchWake=wakeMatcher(cfg.wakeWord)
  clearFrames();clearTimeout(collectTimer);transcript='';lastReply=''
  if(phase==='prepare'){voiceStatus();return}
  cancelTurn()
  guardUntil=waiting?performance.now()+260:0
  listen()
  if(!cloud){
   const engine=currentEngine;currentEngine=null
   clearTimeout(restart)
   try{engine?.abort()}catch{}
   restart=setTimeout(openBrowser,120)
  }
 }
 function tick(){
  if(active()&&phase==='prepare'&&performance.now()>=startupDeadline){
   fail(Error('麦克风未就绪，请检查权限后重试'))
   return
  }
  if(active())watchInput()
  if(active()&&phase==='asr'&&batch)recognitionHint(batch)
  if(!active()||s.waiting||phase!=='idle'||performance.now()<deadline)return
  standby()
  toast('等待 '+cfg.waitSeconds+' 秒没有收到新问题，已返回等待唤醒')
 }
 function canHear(){
  if(!active()||document.hidden||performance.now()<guardUntil)return false
  if(s.output&&(phase==='ask'||phase==='tts'))return !s.output.committed||cfg.interrupt
  return phase==='idle'||phase==='record'||(phase==='asr'&&!!batch)||(phase==='speaking'&&(cfg.interrupt||s.greeting))||(phase==='tts'&&s.greeting)
 }
 function onset(){
  if(!canHear())return false
  const greeting=s.greeting
  stopGreeting()
  if(phase==='asr'&&batch)clearTimeout(commitTimer)
  else if(s.output&&!s.output.committed)s.output.pause()
  else if(phase!=='idle'&&phase!=='record'){
   interrupted=true
   lastReply=greeting?'嗯我在':s.output?.spoken||data.messages.at(-1)?.text||''
   cancelTurn()
  }
  hearing=true
  status('record')
  return true
 }
 function receive(value){
  if(!active())return
  hearing=false
  let text=value.trim()
  if(!normalizeWord(text))return listen(false)
  // Reject an exact, long speaker echo rather than sending it as a new prompt.
  const norm=normalizeWord(text)
  if((lastReply==='嗯我在'&&['嗯我在','我在'].includes(norm))||(lastReply&&norm.length>=6&&normalizeWord(lastReply).includes(norm))){
   lastReply='';return listen(false)
  }
  lastReply=''
  if(s.waiting){
   const tail=matchWake(text)
   if(tail===null)return listen(false)
   s.waiting=false
   if(!normalizeWord(tail))return greet()
   text=tail
  }
  if(desktopAudio){
   const stop=/^(停|停下|暂停|别说了|别说话|停止)$/.test(norm)
   if(stop||((interrupted||s.output)&&norm==='不要')){
    cancelTurn();listen();return
   }
   if(s.output&&!/^(再见|拜拜|挂断|结束对话)$/.test(norm)){
    const previous=s.output
    send(previous.text+'，'+text,previous.key)
    return
   }
  }
  interrupted=false
  send(text)
 }
 // Capturing a new phrase must not invalidate the ASR result for the last
 // one. One queue per turn keeps requests ordered and bounded on slow links.
 let batch=null,commitTimer
 function discardBatch(){
  clearTimeout(commitTimer)
  batch?.request?.abort()
  batch=null;s.asrHint=''
 }
 function current(b){return active()&&batch===b&&b.id===serial}
 function recognitionHint(b){
  if(!desktopAudio||phase!=='asr'||!current(b))return
  const elapsed=Math.floor((performance.now()-b.started)/1000)
  const progress=!b.running?'听到了，可以补充':b.verifying?'正在核对声纹…':
   elapsed>=2?'正在等识别服务返回 · '+elapsed+' 秒':'已收音，正在转文字…'
  const hint=b.queue.length?progress+' · 还有 '+b.queue.length+' 段排队':progress
  if(s.asrHint!==hint){s.asrHint=hint;voiceStatus()}
 }
 // Weak, intermittent VAD positives are not a new utterance. Give a real
 // onset time to reach the threshold once, never a sliding deadline.
 function due(b){
  return Math.max(b.commitAt,Math.min(b.candidateUntil,b.commitAt+160))
 }
 function settle(b){
  if(!current(b)||b.running||b.queue.length||hearing)return
  recognitionHint(b)
  clearTimeout(commitTimer)
  commitTimer=setTimeout(()=>{
   if(!current(b)||hearing||b.running||b.queue.length)return
   if(due(b)>performance.now()){settle(b);return}
   batch=null;s.asrHint=''
   if(b.parts.length){
    receive(b.parts.join('，').replace(/([。！？!?,，])，/gu,'$1'))
   }else if(b.woke)greet()
   else{
    listen(false)
    if(b.unmatched)$('voiceHint').textContent=s.waiting?'声纹未匹配，请再说一次或点麦克风':'已略过未匹配的声音'
   }
  },Math.max(0,due(b)-performance.now()))
 }
 function transcribe(frames,rate,silence,remaining,trailing){
  if(!active())return
  hearing=false
  if(!batch){
   batch={id:s.output?serial:begin('asr'),queue:[],parts:[],candidateUntil:0,count:0}
  }
  status('asr')
  const b=batch
  b.commitAt=performance.now()+remaining
  b.candidateUntil=0
  if(++b.count>10||b.queue.length>=4){
   discardBatch();cancelTurn();clearFrames();listen()
   toast('识别服务积压，请稍后再说一次')
   return
  }
  const pcm=resampleFrames(frames,rate)
  b.queue.push({pcm,silence,queued:performance.now(),ended:performance.now()-trailing,waiting:s.waiting})
  drain(b)
 }
 // Each timer belongs to one stage. Queueing and speaker verification never
 // consume the HTTP budget. Abort also settles a stalled local worker.
 async function stage(b,verifying,budget,run){
  const request=new AbortController()
  b.request=request;b.verifying=verifying;b.started=performance.now()
  recognitionHint(b)
  let timeout
  const cancelled=new Promise((_,reject)=>{
   request.signal.addEventListener('abort',()=>reject(Error(verifying?'声纹核对超时，请再说一次':'识别服务超时，请再说一次')),{once:true})
   timeout=setTimeout(()=>request.abort(),budget)
  })
  try{
   return await Promise.race([run(request.signal),cancelled])
  }finally{
   clearTimeout(timeout)
   b.request=null
  }
 }
 async function drain(b){
  if(b.running){recognitionHint(b);return}
  b.running=true
  while(current(b)&&b.queue.length){
   const {pcm,silence,queued,ended,waiting}=b.queue.shift()
   try{
    if(performance.now()-queued>30000)throw Error('识别排队超时，请再说一次')
    if(audioTools?.verifying){
     const clip=pcm.subarray(0,Math.max(0,pcm.length-Math.max(0,silence-220)*16))
     const keep=await stage(b,true,8000,()=>audioTools.accept(clip))
     if(!current(b))return
     if(!keep){b.unmatched=true;continue}
    }
    const audio=wav(pcm),long=pcm.length>192000
    const limit=(data.asrTimeoutSeconds||[13,24])[long?1:0]
    const r=await stage(b,false,limit*1000+(desktopAudio?2000:1000),
     signal=>api('asr',audio,signal))
    if(!current(b))return
    let part=r.text.trim()
    if(s.waiting){
     const tail=matchWake(part)
     if(tail===null)continue
     b.woke=true;s.waiting=false;part=tail;voiceStatus()
    }
    if(normalizeWord(part)){
     b.parts.push(part)
     if(desktopAudio&&!waiting&&!b.queue.length)
      b.commitAt=ended+turnDelay(part,cfg.pauseMs,tailPitch(pcm,silence))
    }
   }catch(e){
    if(!current(b))return
    if(e.message.includes('没有识别到语音'))continue
    const reason=e.message==='Failed to fetch'?'本机服务连接中断，请重新打开热狗':e.message
    // Fatal configuration errors must not send another microphone sample.
    if(/缺少|HTTP 40[01234]|密钥|未返回 text|检查接口配置|地址.*结尾|页面已失效/.test(reason)){
     fail(e);return
    }
    // Do not submit an incomplete batch. Leave an ongoing new recording alone:
    // it will start its own batch instead of inheriting the failed request.
    discardBatch()
    if(!hearing)listen()
    toast(reason)
    return
   }
  }
  b.running=false
  // Time spent waiting for ASR already counts toward the end-of-turn pause.
  if(!desktopAudio)b.commitAt=Math.max(b.commitAt,performance.now()+200)
  settle(b)
 }
 function openBrowser(){
  if(!active())return
  if(!Recognition){fail(Error('当前设备没有可用的语音识别，请在设置中配置语音识别接口'));return}
  let engine
  try{engine=new Recognition()}catch(e){fail(e);return}
  currentEngine=engine
  engine.lang='zh-CN';engine.continuous=false;engine.interimResults=true
  let accepted=false,ignore=false,startedAt=0,changedAt=0,stoppingAt=0,interim=''
  const pause=s.waiting?Math.min(600,cfg.pauseMs):cfg.pauseMs
  const valid=()=>active()&&currentEngine===engine
  const arm=()=>{
   if(!valid()||accepted||ignore)return
   if(!onset()){ignore=true;return}
   clearTimeout(collectTimer)
   accepted=true;startedAt=changedAt=performance.now()
  }
  engine.onstart=()=>{if(valid()&&phase==='prepare')listen()}
  engine.onspeechstart=()=>{if(phase!=='speaking')arm()}
  engine.onresult=e=>{
   if(!valid())return
   if(!accepted&&phase==='speaking'){
    const sample=normalizeWord(e.results[e.resultIndex]?.[0]?.transcript||'')
    if(!sample||normalizeWord(s.greeting?'嗯我在':data.messages.at(-1)?.text||'').includes(sample))return
   }
   arm()
   if(!accepted)return
   errors=0
   let partial=''
   for(let i=e.resultIndex;i<e.results.length;i++){
    const piece=e.results[i][0].transcript
    if(e.results[i].isFinal){transcript+=piece;changedAt=performance.now()}
    else partial+=piece
   }
   if(interim!==partial){interim=partial;changedAt=performance.now()}
  }
  engine.onerror=e=>{
   if(!valid())return
   if(e.error==='no-speech'||e.error==='aborted')return
   if(e.error==='not-allowed'||e.error==='service-not-allowed'||++errors>=2)
    fail(Error('设备语音识别不可用，请检查权限或配置语音识别接口'))
  }
  function complete(forced=false){
   if(!valid())return
   currentEngine=null
   if(forced)try{engine.abort()}catch{}
   if(accepted){
    if(!transcript)listen(false)
    else collectTimer=setTimeout(()=>{
     if(!active())return
     const t=transcript;transcript='';receive(t)
    },stoppingAt?0:desktopAudio&&!s.waiting?turnDelay(transcript,pause):pause)
   }
   restart=setTimeout(openBrowser,240)
  }
  engine.onend=()=>complete()
  watchInput=()=>{
   if(!valid()||!accepted)return
   const now=performance.now()
   if(stoppingAt){
    if(now-stoppingAt>1300)complete(true)
    return
   }
   // A noisy device recognizer may keep the microphone open after its
   // text stops changing. Ask for a final result, then release if stalled.
   const limit=transcript||interim?Math.max(850,pause):5000
   if(now-changedAt>=limit||now-startedAt>=(s.waiting?12000:30000)){
    stoppingAt=now
    try{engine.stop()}catch{complete(true)}
   }
  }
  try{engine.start()}catch(e){fail(e)}
 }
 async function openStream(){
  if(!navigator.mediaDevices?.getUserMedia)throw Error('当前环境无法访问麦克风')
  const enhanced=desktopAudio?.enabled()
  const context=new AudioContext(desktopAudio?{sampleRate:48000}:{})
  let stream,source,processor,vad
  const rate=desktopAudio?16000:context.sampleRate
  const dt=desktopAudio?32:1024*1000/rate
  const gate=desktopAudio?modelGate():speechDetector(dt)
  release=()=>{
   vad?.close();audioTools?.close();audioTools=null
   if(processor)processor.onaudioprocess=null
   processor?.disconnect();source?.disconnect()
   stream?.getTracks().forEach(track=>track.stop())
   if(context.state!=='closed')context.close().catch(()=>{})
  }
  await context.resume()
  if(!active())return
  if(desktopAudio){
   if(context.sampleRate!==48000)throw Error('当前设备不支持 48 kHz 录音')
   vad=localVad(({samples,echo},prob)=>handle(samples,prob,echo),fail)
   await vad.ready
   if(!active())return
  }
  if(enhanced){
   audioTools=await desktopAudio.open()
   if(!active()){release();return}
  }
  stream=await navigator.mediaDevices.getUserMedia({audio:{channelCount:1,echoCancellation:true,noiseSuppression:true,autoGainControl:!desktopAudio}})
  if(!active()){release();return}
  stream.getAudioTracks()[0].onended=()=>fail(Error('麦克风已断开'))
  source=context.createMediaStreamSource(stream)
  processor=context.createScriptProcessor(1024,1,1)
  let frames=[],lead=[],duration=0,silence=0,voiced=0,run=0,recorded=0,minLevel=0,maxLevel=0
  let lastMeter=0,lastInput=performance.now()
  watchInput=()=>{
   if(hearing&&performance.now()-lastInput>2500){
    clearFrames();if(batch){status('asr');settle(batch)}else listen(false)
    toast('麦克风输入中断，请检查音频设备')
   }
  }
  clearFrames=()=>{vad?.reset();frames=[];lead=[];duration=silence=voiced=run=recorded=0;hearing=false}
  processor.onaudioprocess=event=>{
   if(!active())return
   const raw=event.inputBuffer.getChannelData(0)
   const filtered=audioTools?.filter?.process(raw)
   const samples=filtered?.samples||raw
   if(vad)vad.feed(raw,samples,s.reference)
   else handle(samples,filtered?.prob,false)
  }
  function handle(samples,prob,echo){
   if(!active())return
   let energy=0
   for(const v of samples)energy+=v*v
   const rms=Math.sqrt(energy/samples.length)
   const now=performance.now();lastInput=now
   if(now-lastMeter>65){
    $('voice').style.setProperty('--level',String(vad&&prob<.43?0:Math.min(1,rms*10)))
    lastMeter=now
   }
   detect(samples,rms,prob,echo)
  }
  function detect(samples,rms,prob,echo){
   if(!canHear()){lead=[];voiced=0;return}
   const playing=phase==='speaking'||!!s.output?.committed
   const {loud:detected,noise}=vad
    ?{loud:gate(rms,prob,s.waiting,playing,cfg.sensitivity,hearing,echo),noise:false}
    :gate(samples,rms,prob,s.waiting,playing,cfg.sensitivity)
   const loud=detected&&(!vad||!s.waiting||hearing||hasSpeechBand(samples))
   if(playing&&echo){lead=[];voiced=0;return}
   if(!hearing){
    // Keep the beginning of the word while rejecting short clicks.
    lead.push(samples.slice())
    if(lead.length*dt>(s.waiting?480:360))lead.shift()
    voiced=loud?voiced+dt:Math.max(0,voiced-2*dt)
    if(batch&&loud&&voiced>=64)batch.candidateUntil=performance.now()+128
    // An abrupt start or stop of a steady tone may span two VAD blocks.
    // Require more evidence for a wake phrase than for an in-call “嗯”.
    const needed=vad?Math.max(gate.needed,s.waiting||s.output&&!playing?128:0):(playing?165:s.waiting?80:105)
    if(voiced<needed||!onset())return
    recorded=voiced;run=voiced;minLevel=maxLevel=rms
    frames=lead;lead=[];duration=frames.length*dt;silence=voiced=0
   }else{
    frames.push(samples.slice());duration+=dt
    recorded+=dt;minLevel=Math.min(minLevel,rms);maxLevel=Math.max(maxLevel,rms)
    run=loud?run+dt:0
    // Ignore isolated taps during the user's trailing pause.
    silence=run>=65?0:silence+dt
    if(noise&&recorded>=630&&maxLevel<minLevel*1.25){
     // A stationary sound from the very first frame is not a spoken turn.
     clearFrames();if(batch){status('asr');settle(batch)}else listen(false)
     return
    }
   }
   const pause=s.waiting?Math.min(680,cfg.pauseMs):cfg.pauseMs
   // A voiceprint needs enough audio. Keep the user's full pause window
   // before sending a recording for speaker verification.
   const segment=vad&&!audioTools?.verifying?Math.min(!s.waiting&&recorded-silence<450?416:608,pause):pause
   if(silence>=segment||duration>=(s.waiting?12000:30000)){
    const utterance=frames,trailing=silence;frames=[];duration=silence=voiced=0
    const trim=Math.max(0,Math.floor((trailing-260)/dt))
    if(trim)utterance.length-=trim
    // Preserve recurrent VAD context across adjacent phrases and ASR.
    // Reset only when the session or wake mode changes.
    transcribe(utterance,rate,trailing-trim*dt,Math.max(0,pause-trailing),trailing)
   }
  }
  source.connect(processor);processor.connect(context.destination)
  listen()
 }
 status('prepare')
 timer=setInterval(tick,200)
 if(!cloud&&desktopAudio?.enabled())fail(Error('已开启桌面语音增强，请配置语音识别接口或关闭增强'))
 else if(cloud)openStream().catch(fail)
 else if(Recognition&&allowBrowserVoice())openBrowser()
 else if(!Recognition)fail(Error('请在设置里配置语音识别，当前设备未提供内置识别'))
 else endVoice()
}
function encodeFrames(frames,rate){return wav(resampleFrames(frames,rate))}
function resampleFrames(frames,rate){
 if(!frames.length)return new Float32Array()
 const size=frames[0].length,ratio=rate/16000
 const samples=new Float32Array(Math.min(960000,Math.floor(frames.length*size/ratio)))
 // The VAD already returns 16 kHz mono. Concatenate its fixed-size blocks directly.
 if(rate===16000){
  let offset=0
  for(const frame of frames){
   const left=samples.length-offset
   if(left<=0)break
   samples.set(frame.length<=left?frame:frame.subarray(0,left),offset)
   offset+=frame.length
  }
  return samples
 }
 for(let i=0;i<samples.length;i++){
  const lo=Math.floor(i*ratio),hi=Math.min(frames.length*size,Math.max(lo+1,Math.floor((i+1)*ratio)))
  let sum=0
  for(let j=lo;j<hi;j++)sum+=frames[Math.floor(j/size)][j%size]
  samples[i]=sum/(hi-lo)
 }
 return samples
}
let browserConsent=false
function allowBrowserVoice(){
 if(!browserConsent)browserConsent=confirm('将使用设备语音识别，录音可能发送至其服务商。启用唤醒词后，待唤醒期间也会识别声音。允许本次使用吗？')
 return browserConsent
}
