'use strict'
const $=id=>document.getElementById(id)
const paths={
 chat:'M21 11.5a9 9 0 0 1-9 9 10 10 0 0 1-4-.9L3 21l1.3-5A9 9 0 1 1 21 11.5ZM8 10h8m-8 4h5',
 wave:'M3 10v4m4-8v12M12 3v18m5-14v10m4-7v4',
 book:'M12 6C8 3 4 4 2 5v14q5-2 10 1 5-3 10-1V5q-6-2-10 1Zm0 0v14',
 save:'M6 3h12v18l-6-4-6 4Z',
 x:'m6 6 12 12M6 18 18 6',
 settings:'M10 3h4l.6 2.2 2.3 1.3 2.1-.7 2 3.4-1.6 1.5v2.6l1.6 1.5-2 3.4-2.1-.7-2.3 1.3L14 21h-4l-.6-2.2-2.3-1.3-2.1.7-2-3.4 1.6-1.5v-2.6L3 9.2l2-3.4 2.1.7 2.3-1.3ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z',
 mic:'M9 6a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0ZM5 11v1a7 7 0 0 0 14 0v-1M12 19v3',
 send:'M12 20V4m-7 7 7-7 7 7',speaker:'M3 9h4l5-4v14l-5-4H3ZM16 9q3 3 0 6m3-9q6 6 0 12',
 mute:'M3 9h4l5-4v14l-5-4H3Zm13 1 5 5m-5 0 5-5',stop:'M6 6h12v12H6Z'
}
const icon=i=>'<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="'+paths[i]+'"/></svg>'
document.querySelectorAll('[data-i]').forEach(b=>b.innerHTML=icon(b.dataset.i))
for(let i=0;i<23;i++){
 const b=document.createElement('i')
 b.style.setProperty('--h',Math.round(7+Math.sin(i*Math.PI/22)*26)+'px')
 b.style.animationDelay=-i*.37+'s';$('wave').append(b)
}
const token=document.querySelector('meta[name=hotdog-token]').content
const moods={happy:'开心',sad:'难过',surprised:'惊讶',angry:'生气',playful:'俏皮',sweet:'撒娇',sleepy:'困倦',comfort:'安慰',thinking:'思考',neutral:'平静',blink:'眨眼'}
const cosy='FunAudioLLM/CosyVoice2-0.5B'
let data,voice=false,autoRead=false,phase='idle',serial=0,controller=null,questionId='',capture,playback,pulseTimer,toastTimer
const Recognition=window.SpeechRecognition||window.webkitSpeechRecognition
async function api(route,body={},signal){
 if(window.hotdogRequest)return window.hotdogRequest(route,body,signal)
 const binary=body instanceof Blob
 const r=await fetch('/api/'+route,{method:'POST',headers:{'X-HotDog':token,'Content-Type':binary?'audio/wav':'application/json'},body:binary?body:JSON.stringify(body),signal})
 if(!r.ok)throw Error((await r.json()).error||'操作失败')
 return route==='tts'?r.blob():r.json()
}
function err(e){
 if(e.name==='AbortError')return
 const msg=e.message==='Failed to fetch'?'本机服务连接中断，请重新打开热狗':e.message
 if($('panel').open)$('panelError').textContent=msg
 else toast(msg)
}
function toast(msg){
 clearTimeout(toastTimer);$('toast').textContent=msg;$('toast').hidden=false
 toastTimer=setTimeout(()=>$('toast').hidden=true,4400)
}
function setIcon(id,k){$(id).firstElementChild.innerHTML=icon(k)}
function status(next){
 phase=next
 if(next!=='speaking')puppy.rest(next,session?.waiting??true,session?.greeting)
 const busy=next!=='idle',rec=next==='record',saying=next==='speaking'
 voiceStatus()
 document.body.classList.toggle('speaking',saying)
 $('voice').classList.toggle('active',rec||saying)
 for(const id of ['send','mic']){
  const stop=busy&&id==='send'
  setIcon(id,stop?'stop':id==='send'?'send':'mic')
  $(id).classList.toggle('busy',stop)
  if(rec&&id!=='send'){setIcon(id,'send');$(id).classList.add('busy')}
  $(id).title=stop?'停止':rec?'结束并发送':id==='send'?'发送':'语音输入'
  $(id).setAttribute('aria-label',$(id).title)
 }
 $('hint').textContent=rec?'再次点击话筒完成输入':busy?({prepare:'准备中',asr:'正在识别',ask:'思考中',tts:'准备朗读',speaking:'正在朗读'})[next]:'Enter 发送 · Shift + Enter 换行'
}
// Keep start/stop ordered. Drop intermediate jaw samples instead of queuing them.
let motionTail=Promise.resolve(),jawBusy=false,jawAt=0,jawValue=-1
function motion(action,mood,level){
 if(action==='mouth_start')jawValue=-1
 motionTail=motionTail.then(()=>api('motion',{action,mood,level})).catch(()=>{})
 return motionTail
}
function jawOutput(open){
 if(!data?.hardware.boardV1||jawBusy||phase!=='speaking')return
 const now=performance.now(),level=Math.round(open*20)*5
 if(level===jawValue||now-jawAt<90)return
 jawValue=level;jawAt=now;jawBusy=true
 motion('mouth',undefined,level).finally(()=>{jawBusy=false})
}
function hardware(hw){
 const label=hw.mode==='模拟'?'表情模拟':hw.mode
 $('hw').textContent=label+' · '+(hw.ok?(moods[hw.action]||({mouth_start:'说话',mouth_stop:'闭嘴'})[hw.action]||'待机'):'写入失败')
 $('board').textContent=hw.mode==='模拟'?'当前仅模拟动作，不会驱动舵机。':hw.mode+' · '+hw.action+(hw.ok?' · 已请求，未确认执行':' · 写入失败')
 if(hw.boardV1)$('board').textContent+=hw.power?' · 整机 '+hw.power.currentMa+' mA / '+(hw.power.powerMw/1000).toFixed(3)+' W':' · 暂无有效功耗读数'
}
function node(tag,text,cls){
 const el=document.createElement(tag)
 if(text!==undefined)el.textContent=text
 if(cls)el.className=cls
 return el
}
function tool(i,title,fn){
 const b=node('button');b.type='button';b.innerHTML='<b data-i>'+icon(i)+'</b>'
 b.setAttribute('aria-label',title);b.title=title;b.onclick=fn;return b
}
// A static portrait shares the puppy art but keeps its own gradient definitions
// even while the animated full-size puppy is inside a hidden tab.
const chatPortrait=(()=>{
 const dog=$('puppy'),face=dog.cloneNode(false)
 face.setAttribute('viewBox','25 7 270 224')
 face.append(dog.querySelector('defs').cloneNode(true),$('pHead').cloneNode(true))
 face.querySelectorAll('.pCue').forEach(el=>el.remove())
 return 'data:image/svg+xml;charset=utf-8,'+encodeURIComponent(new XMLSerializer().serializeToString(face))
})()
function addMessage(m,pending=false){
 const user=m.role==='user',article=node('article',undefined,m.role),stamp=node('div',undefined,'stamp')
 if(!user){
  const avatar=new Image(30,26)
  avatar.className='chatDog';avatar.alt='';avatar.src=character.portrait||chatPortrait
  stamp.append(avatar)
 }
 stamp.append(node('strong',user?'我':data.name))
 if(!user && m.mood)stamp.append(node('em',(moods[m.mood]||'平静')+(m.intensity?' '+m.intensity:'')))
 stamp.append(node('time',new Date(m.at).toLocaleTimeString('zh-CN',{hour:'2-digit',minute:'2-digit',hour12:false})))
 if(!pending){
  stamp.append(tool('save','存入记忆',()=>remember(m.text)))
 }
 article.append(stamp,node('div',m.text,'bubble'))
 if(!user&&!pending&&m.source)article.append(node('div',m.source,'replySource'))
 $('history').append(article)
}
function bottom(){const s=$('scroll');s.scrollTop=s.scrollHeight}
function updateMode(){
 if(!data)return
 const seed=voice&&usingSeed()
 const url=data.services.chat.url
 const missing=seed?!data.keyed.seeduplex:deepseek(url)&&!data.keyed.chat
 $('mode').textContent=missing?'缺少密钥':seed?'豆包实时语音':url?(deepseek(url)?'DeepSeek':'API 模式'):'未配置模型'
 $('mode').classList.toggle('online',!missing&&(seed||!!url))
}
let unreadableKeys=false
function show(d){
 const old=data?.messages
 data=d
 const online=!!d.services.chat.url
 updateMode()
 if(d.keyError!==undefined)unreadableKeys=d.keyError
 if(d.keyError)toast('无法解密原有密钥。请检查账户和文件权限后重启，或在设置中重新填写。')
 $('brand').textContent=$('brand').title=d.name||'热狗'
 $('hello').textContent='嗨，我是'+d.name
 $('input').placeholder='和'+d.name+'说点什么…'
 $('intro').textContent=online?'今天想聊点什么？':'请先在设置中配置对话模型并保存。'
 $('suggest').hidden=!online
 $('suggest').firstChild.textContent='你好，'+d.name
 if(!session)voiceStatus()
 document.body.dataset.mood=d.mood
 $('welcome').hidden=!!d.messages.length
 $('chatTitle').textContent=(d.messages.find(m=>m.role==='user')||d.messages[0])?.text.slice(0,48)||'新聊天'
 // A full history can contain hundreds of SVG portraits. Rebuilding all
 // of them on every voice result can stall the microphone's main thread.
 if(session?.seed&&old&&old.length<d.messages.length&&
   old.every((m,i)=>m.at===d.messages[i].at&&m.text===d.messages[i].text&&m.role===d.messages[i].role)){
  for(const m of d.messages.slice(old.length))addMessage(m)
 }else{
  $('history').replaceChildren();d.messages.forEach(m=>addMessage(m))
 }
 hardware(d.hardware);bottom()
}
function begin(next){
 cancelTurn()
 controller=new AbortController();status(next)
 return serial
}
function stop(){endVoice()}
function cancelTurn(){
 serial++
 const pending=!!questionId
 if(session)session.output=null
 controller?.abort();controller=null
 if(questionId){api('cancel',{id:questionId}).catch(()=>{});questionId=''}
 const c=capture;capture=null;c?.cancel()
 if(playback)playback()
 if((pending||phase==='ask')&&data)show(data)
 status('idle')
}
function finish(id,e){
 if(id!==serial)return
 if(e)err(e)
 status('idle')
}
async function send(text,replace){
 text=text.trim();if(!text||!data)return
 const id=begin('ask');questionId=crypto.randomUUID?.()||String(Date.now())+'-'+id
 const out=session&&desktopAudio?voiceOutput(session,id,questionId,text,controller.signal):null
 $('input').value='';resize()
 $('welcome').hidden=true
 addMessage({role:'user',text,at:Date.now()},true)
 addMessage({role:'assistant',text:'正在想…',at:Date.now()},true);bottom()
 try{
  const d=await api('chat',{text,id:questionId,voice:!!session,speak:!!session||autoRead,stream:!!out,replace},controller.signal)
  if(id!==serial)return
  if(out)await out.wait()
  if(id!==serial)return
  questionId=''
  show(d)
  if(session&&d.hangup){
   await speak(d.messages.at(-1),null,{farewell:true})
   return
  }
  if(out){out.complete(d);return}
  status('idle')
  if(session||autoRead)await speak(d.messages.at(-1))
 }catch(e){
  if(id!==serial)return
  questionId='';show(data)
  if(out){out.complete(null,e);return}
  if(session){session.listen();err(Error('回答失败，仍在听。'+e.message));return}
  $('input').value=text;resize();finish(id,e)
 }
}
async function speak(message,preview=null,{greeting=false,farewell=false,out,prefetched}={}){
 const {text,mood='neutral',intensity=55}=message||{}
 if(!text){toast('还没有可以朗读的回复');return}
 const id=out?out.id:begin('tts')
 if(out)status('tts')
 const expressive=preview?$('expressive').checked:data.expressive
 if(preview)preview.info.textContent='正在合成试听…'
 const owner=session
 let url,audio,utter,timeout,blob,done=false
 let started=false
 function start(){
  if(id!==serial||done||started)return
  started=true;out?.started(text);status('speaking')
  if(preview){preview.info.textContent='正在试听 · '+moods[mood];return}
  motion('mouth_start',mood)
  if(owner||data.hardware.boardV1)puppy.talk(mood,intensity,audio,blob,utter,owner)
  document.body.dataset.mood=mood
  clearInterval(pulseTimer);pulseTimer=setInterval(()=>motion('pulse'),1500)
 }
 function end(e,natural=false){
  if(done)return
  done=true;clearTimeout(timeout);clearInterval(pulseTimer)
  playback=null
  if(audio){audio.onended=audio.onerror=audio.onplaying=null;audio.pause();URL.revokeObjectURL(url)}
  if(utter){utter.onboundary=utter.onend=utter.onerror=utter.onstart=null;window.speechSynthesis.cancel()}
  if(started&&!preview){motion('mouth_stop');document.body.dataset.mood=data.mood}
  if(preview)preview.info.textContent=e?e.message:natural?'试听完成，点「保存设置」应用。':'已停止试听'
  if(owner)owner.reference=null
  if(greeting)owner.greeting=false
  if(out){out.ended(e);return}
  if(farewell){
   // Explicit stop, tab changes and interruptions invalidate this callback.
   if(id===serial&&session===owner&&(natural||e)){
    standby()
    if(e)toast('未能播放道别语，已结束对话')
   }
   return
  }
  finish(id,preview||owner?null:e)
  if(!preview&&session&&id===serial){
   if(greeting&&e){controller?.abort();session.listen();toast('已唤醒，未能播放问候语')}
   else if(e){controller?.abort();session.listen();err(Error('朗读失败，仍在听。'+e.message))}
   else if(natural)session.listen(true,true)
  }
 }
 playback=()=>end()
 timeout=setTimeout(()=>end(Error('朗读超时，已停止')),greeting?5500:farewell?10000:180000)
 try{
  if(preview||data.services.tts.url){
   if(prefetched){
    const result=await prefetched
    if(result.error)throw result.error
    blob=result.blob
   }else blob=(greeting&&owner.greetingBlob)||await api('tts',{text,mood,intensity,preview:preview?.endpoint,expressive},controller.signal)
   if(out)await out.wait()
   if(id!==serial||done)return
   if(greeting)owner.greetingBlob=blob
   url=URL.createObjectURL(blob);audio=new Audio(url)
   audio.onplaying=start;audio.onended=()=>end(null,true);audio.onerror=()=>end(Error('无法播放合成音频'))
   if(out)out.committed=true
   await audio.play()
  }else{
   if(!window.speechSynthesis)throw Error('请配置语音合成接口或安装中文语音包')
   utter=new SpeechSynthesisUtterance(text);utter.lang='zh-CN'
   if(expressive){
    const [pitch,rate]=({happy:[.14,.09],playful:[.16,.08],sweet:[.14,-.08],comfort:[-.03,-.14],sad:[-.12,-.15],sleepy:[-.1,-.21],angry:[-.06,.08],surprised:[.2,.07],thinking:[0,-.1]})[mood]||[0,0]
    utter.pitch=1+pitch*intensity/100;utter.rate=1+rate*intensity/100
   }
   utter.onstart=start;utter.onend=()=>end(null,true);utter.onerror=()=>end(Error('浏览器无法朗读，请配置合成接口或中文语音包'))
   if(out)out.committed=true
   window.speechSynthesis.speak(utter)
  }
 }catch(e){end(e)}
}
function wav(samples){
 const buf=new ArrayBuffer(44+samples.length*2),v=new DataView(buf)
 const str=(i,s)=>[...s].forEach((c,j)=>v.setUint8(i+j,c.charCodeAt(0)))
 str(0,'RIFF');v.setUint32(4,buf.byteLength-8,true);str(8,'WAVEfmt ')
 v.setUint32(16,16,true);v.setUint16(20,1,true);v.setUint16(22,1,true)
 v.setUint32(24,16000,true);v.setUint32(28,32000,true);v.setUint16(32,2,true);v.setUint16(34,16,true)
 str(36,'data');v.setUint32(40,buf.byteLength-44,true)
 samples.forEach((s,i)=>v.setInt16(44+2*i,Math.max(-1,Math.min(1,s))*32767,true))
 return new Blob([buf],{type:'audio/wav'})
}
function recognized(id,text){
 if(id!==serial)return
 if(!text.trim())return finish(id,Error('没有听清，请再试一次'))
 $('input').value+=text;resize();$('input').focus();finish(id)
}
function browserVoice(id){
 if(!Recognition)throw Error('此浏览器不支持语音识别，请在设置中配置转写接口')
 if(!allowBrowserVoice()){finish(id);return}
 const engine=new Recognition()
 engine.lang='zh-CN';engine.continuous=false;engine.interimResults=false
 let timer,ended=false
 const close=(e,text='')=>{
  if(ended)return
  ended=true;clearTimeout(timer);capture=null
  try{engine.abort()}catch{}
  if(e)finish(id,e);else recognized(id,text)
 }
 engine.onresult=e=>close(null,e.results[0][0].transcript)
 engine.onerror=()=>close(Error('浏览器识别失败，请检查麦克风、网络或配置转写接口'))
 engine.onend=()=>close(Error('没有听到语音，请重试'))
 engine.onstart=()=>{if(id===serial&&!ended)status('record')}
 capture={cancel:()=>close(Error('已取消')),finish:()=>{
  try{status('asr');engine.stop()}catch(e){close(e)}
 }}
 timer=setTimeout(()=>close(Error('语音输入超时')),60000)
 try{engine.start()}catch(e){close(e)}
}
async function record(){
 if(phase==='record')return capture?.finish()
 const id=begin('prepare')
 let stream,ctx,source,rec,timer,released=false
 function release(){
  if(released)return
  released=true;clearTimeout(timer)
  if(rec)rec.onaudioprocess=null
  stream?.getTracks().forEach(t=>t.stop())
  rec?.disconnect();source?.disconnect();ctx?.close().catch(()=>{})
 }
 try{
  if(!data.services.asr.url){browserVoice(id);return}
  if(!navigator.mediaDevices)throw Error('浏览器不能访问麦克风，请使用本机地址打开')
  capture={cancel:release}
  timer=setTimeout(()=>{
   if(id!==serial)return
   release();capture=null;finish(id,Error('麦克风准备超时，请检查授权和设备'))
  },60000)
  const acquired=await navigator.mediaDevices.getUserMedia({audio:{channelCount:1,echoCancellation:true,noiseSuppression:true}})
  if(released||id!==serial){acquired.getTracks().forEach(t=>t.stop());return}
  stream=acquired
  ctx=new AudioContext();await ctx.resume()
  if(released||id!==serial){release();return}
  clearTimeout(timer)
  const frames=[]
  source=ctx.createMediaStreamSource(stream);rec=ctx.createScriptProcessor(2048,1,1)
   rec.onaudioprocess=e=>{
   if(id!==serial||phase!=='record')return
   const samples=e.inputBuffer.getChannelData(0).slice()
   frames.push(samples)
  }
  source.connect(rec);rec.connect(ctx.destination)
  const complete=async()=>{
   if(id!==serial||phase!=='record')return
   capture=null;status('asr');release()
   try{
    if(frames.length<2)throw Error('录音太短，请再说一次')
    const r=await api('asr',encodeFrames(frames,ctx.sampleRate),controller.signal);recognized(id,r.text)
   }catch(e){finish(id,e)}
  }
  capture={cancel:release,finish:complete}
  timer=setTimeout(complete,60000);status('record')
 }catch(e){
  if(released||id!==serial)return
  release();capture=null;finish(id,e.name==='NotAllowedError'?Error('请允许访问麦克风'):e)
 }
}

function tab(on){
 if(on===voice)return
 $('toast').hidden=true
 stop();voice=on;updateMode()
 document.querySelector(on?'.voiceArt':'.mascot').append($('puppy'))
 $('voice').hidden=!on;$('chat').hidden=on
 $('chatTab').classList.toggle('selected',!on);$('voiceTab').classList.toggle('selected',on)
 if(on)standby();else bottom()
}
function resize(){const t=$('input');t.style.height='auto';t.style.height=Math.min(145,t.scrollHeight)+'px'}
$('input').oninput=resize
$('input').onkeydown=e=>{if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){e.preventDefault();if(phase!=='ask')send(e.target.value)}}
$('send').onclick=()=>phase==='idle'?send($('input').value):stop()
$('auto').onclick=()=>{
 autoRead=!autoRead
 setIcon('auto',autoRead?'speaker':'mute');$('auto').setAttribute('aria-pressed',autoRead)
 if(!autoRead&&playback)stop()
 toast(autoRead?'将自动朗读文字回复':'已关闭自动朗读')
}
$('chatTab').onclick=()=>tab(false);$('voiceTab').onclick=()=>tab(true)
$('mic').onclick=()=>record()
$('record').onclick=toggleVoice
$('suggest').onclick=e=>{if(e.target.tagName==='BUTTON')send(e.target.textContent)}
let switchingChat=false
async function changeChat(route,id){
 if(switchingChat||!data)return
 if(phase!=='idle'||session)return toast('请先结束当前对话或停止播放')
 if(route!=='chat-delete'&&$('input').value.trim()&&!confirm('切换聊天会清空未发送的输入，继续吗？'))return
 switchingChat=true
 try{
  const next=await api(route,{id})
  show(next)
  if(route==='chat-delete')await listChats()
  else{
   $('conversationList').close()
   $('input').value='';resize();bottom()
  }
 }catch(e){alert(e.message)}
 finally{switchingChat=false}
}
async function listChats(){
 try{
  const items=await api('chats')
  const box=$('pastChats')
  box.replaceChildren()
  if(!items.length)box.append(node('p','暂无其他聊天','help'))
  for(const item of items){
   const row=node('div')
   const open=action(item.title,()=>changeChat('chat-open',item.id))
   open.append(node('small',new Date(item.at).toLocaleString()))
   const remove=action('删除',()=>{
    if(confirm('删除这段聊天？删除后无法恢复。'))changeChat('chat-delete',item.id)
   })
   remove.className='removeChat'
   row.append(open,remove);box.append(row)
  }
  if(!$('conversationList').open)$('conversationList').showModal()
 }catch(e){err(e)}
}
$('newChat').onclick=()=>changeChat('chat-new')
$('switchChat').onclick=listChats
$('closeChats').onclick=()=>$('conversationList').close()

let syncTimer,syncing=false
function onEditorReturn(){
 clearTimeout(syncTimer)
 syncTimer=setTimeout(syncNotes,450)
}
async function syncNotes(){
 if(!data||document.hidden||syncing||session||phase!=='idle')return
 const visible=$('panel').open&&!$('memPanel').hidden
 if(visible&&($('notes').querySelector('textarea')||!$('notePreview').hidden))return
 syncing=true
 try{
  const result=await api('memory-sync')
  if(result?.conflict){
   if(visible)$('fileHelp').textContent='文件已清空或两边都有修改，请点「预览导入」确认。'
   else toast('记忆文件有待确认的修改，请打开记忆查看')
  }else if(result?.memories){
   data.memories=result.memories
   if(visible){renderNotes();$('fileHelp').textContent='已同步 '+result.memories.length+' 条记忆'}
   else toast('已同步记忆文件')
  }
 }catch(e){err(e)}
 finally{syncing=false}
}
window.addEventListener('focus',onEditorReturn)
document.addEventListener('visibilitychange',()=>{if(!document.hidden)onEditorReturn()})
const noteHelp=$('fileHelp').textContent
function closePreview(){
 $('notePreview').replaceChildren()
 $('notePreview').hidden=true
 $('panelError').textContent=''
}
function noteError(e){
 err(e)
 $('panelError').scrollIntoView({block:'nearest'})
}
async function openNotes(choice){
 closePreview()
 try{
  const result=await api('memory-open',{choice})
  if(result.conflict){
   const box=$('notePreview')
   box.hidden=false
   box.append(node('p','文件和当前记忆不同。若已在外部修改，可直接点「预览导入」。'),
    action('继续编辑文件',()=>openNotes('resume')),
    action('用当前记忆覆盖文件',()=>{
     if(confirm('覆盖记忆.txt？文件中未导入的修改会丢失。'))openNotes('refresh')
    }),action('取消',closePreview))
   return
  }
  if(window.HotDogAndroid)window.HotDogAndroid.openNotes()
  $('fileHelp').textContent=noteHelp+(window.HotDogAndroid?'':' 文件位置 '+result.path)
 }catch(e){noteError(e)}
}
$('openNotes').onclick=()=>openNotes('')
$('previewNotes').onclick=async()=>{
 closePreview()
 try{
  const preview=await api('memory-preview')
  const {current,edited}=preview,box=$('notePreview')
  box.hidden=false
  if(JSON.stringify(current)===JSON.stringify(edited)){
   box.append(node('p','文件与当前记忆相同。'),action('关闭',closePreview))
   return
  }
  const removed=current.filter(x=>!edited.includes(x))
  box.append(node('strong','导入后共 '+edited.length+' 条记忆'))
  function list(items){
   const ol=node('ol')
   for(const text of items)ol.append(node('li',text))
   box.append(ol)
  }
  list(edited)
  if(removed.length){box.append(node('strong','将移除的旧内容'));list(removed)}
  const apply=action('确认替换记忆',async()=>{
   if(!edited.length&&!confirm('文件为空，确定清空所有记忆？'))return
   try{show(await api('memory-apply',preview));renderNotes();$('fileHelp').textContent='已导入 '+edited.length+' 条记忆。'}
   catch(e){noteError(e)}
  })
  apply.className='primary'
  box.append(apply,action('取消',closePreview))
 }catch(e){noteError(e)}
}
function renderNotes(){
 closePreview()
 $('fileHelp').textContent=noteHelp
 $('notes').replaceChildren()
 $('empty').hidden=data.memories.length>0
 for(const text of [...data.memories].reverse()){
  const row=node('li')
  const edit=action('编辑',()=>{
   closePreview()
   const input=node('textarea')
   input.rows=3;input.value=text;input.setAttribute('aria-label','编辑记忆')
   row.className='editing'
   row.replaceChildren(input,action('保存',async()=>{
    try{show(await api('memory-edit',{old:text,text:input.value}));renderNotes()}
    catch(e){noteError(e)}
   }),action('取消',renderNotes))
   input.focus()
  })
  edit.classList.add('editNote')
  row.append(node('span',text,'noteText'),edit)
  row.append(tool('x','忘记',async()=>{
   if(!confirm('忘记这条记忆？相关聊天仍会保留。'))return
   try{show(await api('forget',{text}));renderNotes()}catch(e){err(e)}
  }));$('notes').append(row)
 }
}
async function remember(text){
 try{show(await api('remember',{text}));$('note').value='';renderNotes()
  if(!$('panel').open)toast('已存入记忆')
 }catch(e){err(e)}
}
$('newNote').onsubmit=e=>{e.preventDefault();remember($('note').value)}
const services={chat:['对话模型','chat/completions'],asr:['语音识别','audio/transcriptions'],tts:['语音合成','audio/speech']}
function deepseek(url){try{return new URL(url).hostname==='api.deepseek.com'}catch{return false}}
function fields(id){
 const p={}
 for(const k of ['url','model','voice','key'])p[k]=$(id+k)?.value.trim()||''
 p.key=p.key.replace(/^Bearer\s+/i,'')
 return p
}
function action(text,fn){
 const b=node('button',text,'smallAction');b.type='button';b.onclick=fn;return b
}
function addToneSettings(section,info){
 const toggle=node('label',undefined,'loop')
 const check=node('input');check.type='checkbox';check.id='expressive';check.checked=data.expressive!==false
 toggle.append(check,'情绪朗读')
 section.append(toggle,node('p','CosyVoice2 跟随每条回复的情绪和强度。其他云端模型按原文朗读。','help'))
 const samples={happy:'你回来啦！今天过得怎么样？',comfort:'辛苦了，先歇一会儿，我陪你。',sweet:'再陪我聊一小会儿，好不好呀？'}
 section.append(node('strong','试听语气'))
 const row=node('div',undefined,'samples')
 for(const [mood,text] of Object.entries(samples)){
  row.append(action(moods[mood],()=>{
   if($('ttskey').dataset.remove==='1'){info.textContent='请重新填写密钥后试听。';return}
   const endpoint=fields('tts')
   if(!endpoint.url){info.textContent='请先填写上方的语音合成接口。';return}
   speak({text,mood,intensity:78},{endpoint,info})
  }))
 }
 row.append(action('停止',stop))
 section.append(row,node('p','试听会使用上方填写的接口发送一条固定短句，可能产生少量费用。','help'))
}
const micGrant=window.webkit?.messageHandlers?.resetHotDogMic
if(micGrant){
 $('resetMic').hidden=false
 $('resetMic').onclick=()=>{
  if(data.voice.startVoice&&data.voice.seedWord)return noteError(Error('请先取消登录后自动打开语音并保存，再重置麦克风授权。'))
  if(!confirm('重置授权后会刷新页面，未保存的设置会丢失。继续吗？'))return
  micGrant.postMessage('reset')
 }
}
function voiceEngineSettings(){
 const choice=$('voiceEngine'),key=$('seeduplexkey'),remove=$('removeSeedKey')
 const boot=$('startVoice')
 boot.checked=!!data.voice.startVoice
 $('startHelp').textContent='开启后直接进入语音页。有唤醒词时允许自动打开麦克风在本地等待，留空则等你点按钮。'+(window.HotDogAndroid?
  '开机后点通知进入，需允许通知和麦克风权限。':
  '豆包密钥会加密保存在本机，关闭自启后仍可使用。')
 if(window.HotDogAndroid)$('startTitle').textContent='打开热狗进入语音页，开机时通知我'
 $('engineChoice').hidden=false
 choice.value=usingSeed()?'seeduplex':'classic'
 const voice=$('seedVoice')
 voice.replaceChildren(...data.seedVoices.map(([id,label])=>new Option(label,id)))
 voice.value=data.voice.seedVoice
 key.value='';delete key.dataset.remove
 function refresh(){
  const seed=choice.value==='seeduplex'
  $('voiceOptions').dataset.engine=choice.value
  $('seedSettings').hidden=!seed
  $('pauseSeconds').disabled=seed
  const stored=data.keyed.seeduplex&&key.dataset.remove!=='1'
  remove.hidden=!stored
  key.placeholder=stored?'••••••••  留空沿用原密钥':'粘贴豆包语音 API Key'
  $('seedKeyState').textContent=key.value?'点「保存设置」应用新密钥':key.dataset.remove==='1'?'点「保存设置」移除密钥':stored?'已设置密钥':'尚未设置密钥'
 }
 choice.onchange=()=>{desktopAudio.selectMode(choice.value==='seeduplex');refresh()}
 desktopAudio.selectMode(choice.value==='seeduplex')
 key.oninput=()=>{delete key.dataset.remove;refresh()}
 remove.onclick=()=>{key.value='';key.dataset.remove='1';boot.checked=false;refresh()}
 refresh()
}
let powerTimer
function panel(mem){
 if(!data)return
 if(phase==='ask'&&!session?.seed)return toast('请先等回复完成或点停止')
 stop();$('panelError').textContent=''
 $('memPanel').hidden=!mem;$('config').hidden=mem
 $('title').textContent=mem?'我的记忆':'设置'
 if(mem)renderNotes()
 else{
  if(data.hardware.boardV1){
   clearInterval(powerTimer)
   ping()
   powerTimer=setInterval(ping,2000)
  }
  desktopAudio?.panel()
  if(desktopAudio)voiceEngineSettings()
  $('waitSeconds').value=data.voice.waitSeconds
  $('pauseSeconds').value=data.voice.pauseMs/1000
  $('wakeWord').value=data.voice.wakeWord
  $('bargeIn').checked=data.voice.interrupt
  $('sensitivity').value=data.voice.sensitivity
  $('engineHelp').textContent=data.services.asr.url?'外放时若误触发打断，请降低灵敏度或使用耳机。':'使用设备内置识别时，分句和打断能力取决于系统，灵敏度仅对配置了识别接口的模式生效。'
  $('nickname').value=data.name;$('persona').value=data.persona
  $('providers').replaceChildren()
  for(const [id,[title,path]] of Object.entries(services)){
   const p=data.services[id],section=node('details')
   const stored='已设置密钥'
   const summary=node('summary',title+'  ·  '+(data.keyed[id]?stored:p.url?'未设置密钥':'未配置'))
   section.append(summary)
   if(id==='chat'){
    section.append(action('填入 DeepSeek 预设',()=>{
     const url='https://api.deepseek.com/chat/completions'
     if($('chaturl').value&&!deepseek($('chaturl').value))$('chatkey').value=''
     $('chaturl').value=url;$('chatmodel').value='deepseek-flash'
     $('chaturl').dispatchEvent(new Event('input'))
     $('chatkey').focus()
    }))
   }else{
    section.append(action('填入硅基流动预设',()=>{
     const url='https://api.siliconflow.cn/v1/'+path
     if($(id+'url').value&&$(id+'url').value.trim()!==url)$(id+'key').value=''
     $(id+'url').value=url
     $(id+'model').value=id==='asr'?'FunAudioLLM/SenseVoiceSmall':cosy
     if(id==='tts')$('ttsvoice').value=cosy+':diana'
     $(id+'url').dispatchEvent(new Event('input'))
     $(id+'key').focus()
    }))
   }
   for(const [k,label] of Object.entries({url:'接口完整地址',model:'模型',voice:'音色',key:'API Key'})){
    if(k==='voice'&&id!=='tts')continue
    const l=node('label',label),input=node('input')
    input.id=id+k;input.type=k==='key'?'password':'text';input.value=p[k]||''
    input.autocomplete=k==='key'?'new-password':'off'
    input.placeholder=k==='url'?'https://…/v1/'+path:k==='key'?(data.keyed[id]?'••••••••  留空沿用原密钥':'粘贴 API Key'):'服务商提供的'+label
    l.append(input);section.append(l)
   }
   $('providers').append(section)
   const key=$(id+'key'),url=$(id+'url')
   const result=node('p','','help')
   result.setAttribute('role','status')
   const changed=()=>{
    result.textContent=''
    const reuse=data.keyed[id]&&url.value.trim()===p.url&&key.dataset.remove!=='1'
    key.placeholder=reuse?'••••••••  留空沿用原密钥':'粘贴 API Key'
    summary.textContent=title+'  ·  '+(key.value?'待保存':key.dataset.remove==='1'?'保存后删除':reuse?stored:url.value?'未设置密钥':'未配置')
   }
   url.oninput=changed
   key.oninput=()=>{delete key.dataset.remove;changed()}
   $(id+'model').oninput=changed
   if(data.keyed[id])section.append(action('移除密钥',()=>{
    key.value='';key.dataset.remove='1';changed()
    result.textContent='点「保存设置」后删除，关闭设置可取消。'
   }))
   if(id==='chat'){
    const test=action('测试连接',async()=>{
     if(key.dataset.remove==='1'){result.textContent='请先保存删除操作，或重新填写密钥。';return}
     const p=fields('chat')
     test.disabled=true;result.textContent='正在请求模型…'
     try{
      const reply=await api('test-chat',{services:{chat:p}})
      if(JSON.stringify(fields('chat'))===JSON.stringify(p))result.textContent='已收到模型回复：'+reply.reply+'。请点「保存设置」应用配置。'
     }catch(e){result.textContent=e.message}
     finally{test.disabled=false}
    })
    section.append(test,node('p','测试会向上面的地址发送一句固定短句，可能产生少量费用。不会发送聊天记录和记忆。','help'))
   }
   if(id==='asr'&&desktopAudio){
    const models=node('datalist');models.id='asrModels'
    for(const name of ['FunAudioLLM/SenseVoiceSmall','TeleAI/TeleSpeechASR']){
     const option=node('option');option.value=name;models.append(option)
    }
    section.append(models)
    $('asrmodel').setAttribute('list',models.id)
   }
   if(id==='tts')addToneSettings(section,result)
   section.append(result)
  }
 }
 $('panel').showModal();$('panel').scrollTop=0
}
$('settings').onclick=()=>panel(false);$('memory').onclick=()=>{
 panel(true)
 if($('panel').open&&!$('memPanel').hidden)openNotes('')
}
$('close').onclick=()=>$('panel').close()
$('panel').onclose=()=>{
 clearInterval(powerTimer)
 desktopAudio?.close()
 if(playback)stop()
 $('seeduplexkey').value=''
 $('providers').replaceChildren()
 standby()
}
$('config').onsubmit=async e=>{
 e.preventDefault()
 const p={},removeKeys={}
 for(const id of Object.keys(services)){
  p[id]=fields(id)
  removeKeys[id]=$(id+'key').dataset.remove==='1'
 }
 try{
  const prefs={waitSeconds:Number($('waitSeconds').value),pauseMs:Math.round(1000*Number($('pauseSeconds').value)),wakeWord:$('wakeWord').value.trim(),interrupt:$('bargeIn').checked,sensitivity:Number($('sensitivity').value)}
  if(desktopAudio){
   prefs.engine=$('voiceEngine').value
   prefs.seedVoice=$('seedVoice').value
   prefs.startVoice=prefs.engine==='seeduplex'&&$('startVoice').checked
   prefs.seedWord=prefs.engine==='seeduplex'?$('seedWord').value.trim():data.voice.seedWord
   const key=$('seeduplexkey')
   p.seeduplex={key:key.value.trim().replace(/^Bearer\s+/i,'')}
   removeKeys.seeduplex=key.dataset.remove==='1'
   if(prefs.startVoice&&!p.seeduplex.key&&(!data.keyed.seeduplex||removeKeys.seeduplex))throw Error('请先填入豆包语音密钥，再开启自动启动')
   desktopAudio.validate(p.asr.url,prefs.engine==='seeduplex')
   if(prefs.engine==='seeduplex'){
    prefs.pauseMs=data.voice.pauseMs
    prefs.wakeWord=data.voice.wakeWord
    prefs.interrupt=data.voice.interrupt
    prefs.sensitivity=data.voice.sensitivity
   }
  }
  const replaceUnreadableKeys=unreadableKeys&&Object.keys(p).some(id=>p[id].key||removeKeys[id])
  if(replaceUnreadableKeys&&!confirm('热狗无法解密原有密钥。继续会覆盖所有无法读取的密钥，未重新填写的将丢失。要继续保存吗？'))return
  show(await api('settings',{voice:prefs,name:$('nickname').value,persona:$('persona').value,services:p,removeKeys,replaceUnreadableKeys,expressive:$('expressive').checked}))
  if(replaceUnreadableKeys)unreadableKeys=false
  desktopAudio?.save(usingSeed())
  if(window.HotDogAndroid)window.HotDogAndroid.bootNotice(!!data.voice.startVoice)
  $('panel').close()
  if(usingSeed())toast(data.keyed.seeduplex?'已保存 · 豆包实时语音':'已保存 · 尚未设置豆包语音密钥')
  else toast(deepseek(p.chat.url)&&!data.keyed.chat?'缺少 DeepSeek 密钥，请重新填写':Object.values(data.keyed).some(Boolean)?'设置已保存 · 密钥重启后仍可用':'设置已保存')
 }catch(e){err(e);$('panelError').scrollIntoView({block:'nearest'})}
}
$('clear').onclick=async()=>{
 if(!confirm('清空当前聊天？其他聊天和已保存的记忆会保留。'))return
 try{show(await api('clear'));$('panel').close()}catch(e){err(e)}
}
$('exit').onclick=async()=>{
 if(window.HotDogAndroid){stop();window.HotDogAndroid.closeApp();return}
 try{
  stop();await api('exit');clearInterval(heartbeat);clearInterval(powerTimer)
  $('panel').onclose=null
  $('panel').close()
  document.body.replaceChildren(node('p','热狗已退出，可以关闭窗口了。'))
  window.webkit?.messageHandlers?.closeHotDog?.postMessage('exit')
 }catch(e){err(e)}
}
$('motions').onclick=e=>{if(e.target.dataset.action){motion(e.target.dataset.action);setTimeout(ping,300)}}
async function ping(){
 try{
  const hw=await api('ping')
  if($('hw'))hardware(hw)
 }catch{if($('mode'))$('mode').textContent='连接中断'}
}
const heartbeat=setInterval(ping,12000)
document.addEventListener('visibilitychange',()=>{
 if(document.hidden){if(session||phase!=='idle')stop()}
 else if(!session)standby()
})
window.addEventListener('pagehide',()=>{stop()})
status('idle')
character.init()
api('state').then(d=>{
 show(d)
 onEditorReturn()
 if(voice)standby()
 else if(usingSeed()&&d.voice.startVoice)tab(true)
}).catch(err)
