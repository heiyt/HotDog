'use strict'
// Desktop only. No recording or inference takes place on page load.
const desktopSpeech=(()=>{
 const key='hotdog.audio.v1'
 let prefs={},worker,requestId=0,abortEnrollment
 const pending=new Map()
 try{prefs=JSON.parse(localStorage.getItem(key))||{}}catch{}
 function shutdown(){
  worker?.terminate();worker=null
  for(const task of pending.values())task.reject(Error('声纹处理已停止'))
  pending.clear()
 }
 function embed(pcm){
  if(!worker){
   worker=new Worker('/speaker.js')
   worker.onerror=shutdown
   worker.onmessage=({data:{id,error,embedding}})=>{
    const task=pending.get(id)
    if(!task)return
    pending.delete(id)
    if(error)task.reject(Error('本机声纹模型加载或计算失败'))
    else task.resolve(embedding)
   }
  }
  return new Promise((resolve,reject)=>{
   const id=++requestId
   const timer=setTimeout(shutdown,30000)
   pending.set(id,{resolve:v=>{clearTimeout(timer);resolve(v)},reject:e=>{clearTimeout(timer);reject(e)}})
   worker.postMessage({id,pcm})
  })
 }
 // Track stationary tones only during gaps in speech. Sine windows with
 // 50% overlap reconstruct unity gain without discontinuities at the edges.
 function stationaryFilter(){
  const n=2048,hop=n/2,fft=fftPlan(n)
  const win=Float64Array.from({length:n},(_,i)=>Math.sin(Math.PI*(i+.5)/n))
  const prev=new Float32Array(hop),tail=new Float32Array(hop)
  const noise=new Float64Array(n),re=new Float64Array(n),im=new Float64Array(n)
  let last=0
  return (samples,prob)=>{
   if(samples.length!==hop)return samples
   for(let i=0;i<hop;i++){
    re[i]=prev[i]*win[i];re[hop+i]=samples[i]*win[hop+i]
   }
   prev.set(samples);im.fill(0);fft(re,im)
   const speech=Math.max(last,prob)>.28
   last=prob
   for(let i=0;i<n;i++){
    const power=re[i]**2+im[i]**2
    if(!speech)noise[i]+=.10*(power-noise[i])
    const gain=Math.sqrt(Math.max(speech ? .06 : .012,1-1.25*noise[i]/(power+1e-10)))
    re[i]*=gain;im[i]*=gain
   }
   fft(re,im,true)
   for(let i=0;i<hop;i++){
    samples[i]=tail[i]+re[i]*win[i]
    tail[i]=re[hop+i]*win[hop+i]
   }
   return samples
  }
 }
 // 48 kHz, 480 samples per RNNoise call. Carry partial frames across callbacks.
 async function denoiser(){
  const {default:create}=await import('/rnnoise.js')
  const m=await create({locateFile:()=>'/rnnoise.wasm'})
  const state=m._rnnoise_create(0),ptr=m._malloc(480*4)
  m.HEAPF32.fill(0,ptr/4,ptr/4+480)
  const suppress=stationaryFilter()
  let at=0,prob=0
  return {
   process(samples){
    const buf=m.HEAPF32.subarray(ptr/4,ptr/4+480)
    const out=new Float32Array(samples.length)
    for(let i=0;i<samples.length;i++){
     out[i]=buf[at]/32768
     buf[at++]=samples[i]*32768
     if(at===480){
      prob=Math.max(prob*.82,m._rnnoise_process_frame(state,ptr,ptr))
      at=0
     }
    }
    return {samples:suppress(out,prob),prob}
   },
   close(){m._free(ptr);m._rnnoise_destroy(state)}
  }
 }
 const seedPrefs=()=>prefs.seed||{}
 async function open(seed=false){
  const options=seed?seedPrefs():prefs
  const profile=options.only?prefs.vector:null
  if(options.only&&!profile)throw Error('请先录入声纹')
  if(profile)await embed()
  const filter=options.noise?await denoiser():null
  return {
   verifying:!!profile,
   filter,
   async accept(pcm){
    if(!profile)return true
    if(pcm.length<6400)return false
    const vec=await embed(pcm.slice(0,80000))
    return vec.reduce((sum,v,i)=>sum+v*profile[i],0)>=(options.threshold||.36)
   },
   close(){filter?.close()}
  }
 }
 function store(next){
  localStorage.setItem(key,JSON.stringify(next));prefs=next
 }
 function refresh(){
  $('forgetVoice').hidden=!prefs.vector
  $('onlyMe').disabled=!prefs.vector
  $('enrollVoice').textContent=prefs.vector?'重新录入':'录入声纹'
  $('voiceNote').textContent=prefs.vector?'声纹已保存在此浏览器。':'请在安静环境里连续说话 6 秒。'
 }
 async function enroll(){
  if(abortEnrollment){abortEnrollment();return}
  let context,stream,source,tap,stopped=false,timer,finish,timeout
  const release=()=>{
   if(tap)tap.onaudioprocess=null
   tap?.disconnect();source?.disconnect()
   stream?.getTracks().forEach(track=>track.stop())
   if(context&&context.state!=='closed')context.close().catch(()=>{})
   clearInterval(timer);clearTimeout(timeout)
  }
  // Permission requests can remain pending indefinitely. Restore the controls
  // immediately, and never let a late permission result reset a newer session.
  function restore(){
   if(abortEnrollment!==cancel)return
   abortEnrollment=null
   $('forgetVoice').disabled=$('config').querySelector('.save').disabled=false
   $('enrollVoice').textContent=prefs.vector?'重新录入':'录入声纹'
   if(stopped)refresh()
  }
  function cancel(){stopped=true;finish?.();release();shutdown();restore()}
  abortEnrollment=cancel
  if(playback)stop()
  $('enrollVoice').textContent='取消录入'
  $('forgetVoice').disabled=$('config').querySelector('.save').disabled=true
  $('voiceNote').textContent='正在打开麦克风…'
  try{
   context=new AudioContext({sampleRate:48000})
   await context.resume()
   if(stopped)return
   stream=await navigator.mediaDevices.getUserMedia({audio:{channelCount:1,echoCancellation:true,noiseSuppression:true}})
   if(stopped)return
   source=context.createMediaStreamSource(stream);tap=context.createScriptProcessor(1024,1,1)
   const frames=[]
   tap.onaudioprocess=e=>frames.push(e.inputBuffer.getChannelData(0).slice())
   source.connect(tap);tap.connect(context.destination)
   let left=6
   const label=()=>{$('voiceNote').textContent='请连续说话，还剩 '+left+' 秒'}
   label()
   timer=setInterval(()=>{if(--left>0)label()},1000)
   await new Promise(resolve=>{finish=resolve;timeout=setTimeout(resolve,6000)})
   release()
   if(stopped)return
   const pcm=frames.length?resampleFrames(frames,context.sampleRate):new Float32Array()
   let voiced=0
   for(let i=0;i+320<=pcm.length;i+=320){
    let sum=0
    for(let j=0;j<320;j++)sum+=pcm[i+j]**2
    if(sum/320>.0001)voiced++
   }
   if(voiced<100)throw Error('有效声音太短，请靠近麦克风重新录入')
   $('voiceNote').textContent='正在本机生成声纹…'
   const vector=await embed(pcm)
   if(stopped)return
   store({...prefs,vector})
   $('onlyMe').checked=true
   refresh()
  }catch(e){
   if(!stopped)$('voiceNote').textContent=e.name==='NotAllowedError'?'请允许麦克风权限':e.message
  }finally{
   release();restore()
  }
 }
 function panel(){
  if(!$('enhance')){
   $('sensitivity').parentElement.firstChild.textContent='人声检测与打断灵敏度'
   $('voiceOptions').insertAdjacentHTML('beforeend',`
   <div id="audioFilters"><h4>桌面语音增强 · 实验</h4>
   <p class="help" id="filterInfo"></p>
   <label class="loop"><input id="enhance" type="checkbox">降低背景音乐和环境噪声</label>
   <label class="loop"><input id="onlyMe" type="checkbox">只识别与我声纹匹配的片段</label>
   <label>声纹筛选<select id="matchLevel"><option value="0.25">宽松</option><option value="0.36">标准</option><option value="0.5">严格</option></select></label>
   <p class="help">两种语音模式共用一份声纹。仅在此浏览器保存特征，不保存录音。录入或删除立即生效。多人同时说话可能串音，无法用于身份认证。</p>
   <button type="button" class="smallAction" id="enrollVoice">录入声纹</button> <button type="button" class="smallAction" id="forgetVoice">删除声纹</button>
   <p class="help" id="voiceNote" role="status"></p></div>`)
   $('enrollVoice').onclick=enroll
   $('forgetVoice').onclick=()=>{
    store({...prefs,vector:null,only:false,seed:{...seedPrefs(),only:false}})
    $('onlyMe').checked=false;refresh();shutdown()
   }
  }
  $('seedWord').value=data.voice.seedWord??seedPrefs().word??''
  selectMode(false)
 }
 function selectMode(seed){
  const options=seed?seedPrefs():prefs
  $('filterInfo').textContent=seed?'声纹筛选会在本机先核对声音，约增加 1 秒延迟，短句可能漏听。未通过的片段替换为静音，误判的声音仍可能上传。':'先配置语音识别接口。音乐和重叠人声可能残留，旁人仍可能打断播放。'
  $('enhance').checked=!!options.noise
  $('onlyMe').checked=!!options.only&&!!prefs.vector
  $('matchLevel').value=String(options.threshold||.36)
  refresh()
 }
 function validate(asr,seed=false){
  if(abortEnrollment)throw Error('请先完成声纹录入')
  if(seed){
   const word=$('seedWord').value.trim()
   if(word&&!/^\p{Script=Han}{2,8}$/u.test(word))throw Error('请用 2–8 个汉字作为本地唤醒词，推荐「你好热狗」')
   return
  }
  if(!asr&&($('enhance').checked||$('onlyMe').checked))throw Error('桌面语音增强需要填写语音识别接口')
 }
 function save(seed=false){
  const options={noise:$('enhance').checked,only:$('onlyMe').checked,threshold:Number($('matchLevel').value)}
  if(seed)store({...prefs,seed:{...options,word:$('seedWord').value.trim()}})
  else store({...prefs,...options})
 }
 function close(){abortEnrollment?.();shutdown()}
 document.addEventListener('visibilitychange',()=>{if(document.hidden)close()})
 window.addEventListener('pagehide',close)
 return {open,panel,selectMode,save,validate,close,seedPrefs,enabled:()=>prefs.noise||prefs.only}
})()
