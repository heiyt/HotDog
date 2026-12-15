// Optional development test. Uses only fake sound/capture devices and a temporary profile.
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
(async()=>{
 const browser=await chromium.launch({channel:process.env.TEST_BROWSER||'msedge',headless:true,
  args:['--use-fake-device-for-media-stream','--use-fake-ui-for-media-stream','--disable-background-networking','--autoplay-policy=no-user-gesture-required']})
 try {
 const page=await browser.newPage({viewport:{width:1152,height:760}})
 const errors=[]
 page.on('pageerror',e=>{errors.push(e.message);console.log('pageerror',e.message)})
 page.setDefaultTimeout(6500)
 page.on('console',m=>{if(['error','log'].includes(m.type()))console.log(m.text().slice(0,260))})
 await page.addInitScript(()=>{
  navigator.mediaDevices.getUserMedia=async()=>{
   const ctx=new AudioContext({sampleRate:48000}),dest=ctx.createMediaStreamDestination()
   await ctx.resume()
   window.mic=dest.stream
   window.playSample=i=>{
    const sound=ctx.createBufferSource()
    const pcm=window.pcm[i]
    sound.buffer=ctx.createBuffer(1,pcm.length,16000)
    sound.buffer.copyToChannel(pcm,0)
    sound.connect(dest);sound.start()
   }
   if(window.enrolling)setTimeout(()=>playSample(0),250)
   window.testSpeech=(volume=1)=>{
    const b=ctx.createBufferSource(),g=ctx.createGain()
    b.buffer=window.fixture;g.gain.value=volume
    b.connect(g);g.connect(dest);b.start()
   }
   window.noise=(seconds=2.5,start=0)=>{
    const b=ctx.createBufferSource(),n=48000*seconds
    b.buffer=ctx.createBuffer(1,n,48000)
    const v=b.buffer.getChannelData(0)
    for(let i=0;i<n;i++){
     const t=i/48000
     v[i]=(.03+.018*Math.sin(11*t))*Math.sin(t*600)+(.018+.012*Math.sin(9*t))*(Math.sin(1643*t)+Math.sin(2463*t))
    }
    b.connect(dest);b.start(ctx.currentTime+start)
   }
   return dest.stream
  }
 })
 await page.goto(process.argv[2])
 await page.waitForSelector('#mode.online')
 if(await page.textContent('#brand')!=='热狗')throw Error('brand')
 if(await page.locator('#welcome .mascot #puppy').count()!==1)throw Error('missing chat puppy')
 const snap=async name=>{if(process.env.TEST_SHOTS) await page.screenshot({path:process.env.TEST_SHOTS+'/'+name+'.png'})}
 await snap('welcome')
 await page.evaluate(async data=>{
  const ctx=new OfflineAudioContext(1,1,16000)
  window.fixture=await ctx.decodeAudioData(Uint8Array.from(atob(data),c=>c.charCodeAt(0)).buffer)
 },require('fs').readFileSync('tests/voice-fixture.wav').toString('base64'))
 if(process.env.VERBOSE_AUDIO)await page.evaluate(()=>{
  new MutationObserver(()=>console.log(document.getElementById('voice').dataset.phase,document.getElementById('voiceHint').textContent,document.getElementById('toast').textContent)).observe(document.getElementById('voice'),{attributeFilter:['data-phase']})
 })
 const phase=s=>page.waitForFunction(v=>document.querySelector('#voice').dataset.phase===v,s,{timeout:9000})
 const mode=s=>page.waitForFunction(v=>{
  const el=document.querySelector('#voice')
  return el.dataset.state===v&&el.dataset.phase==='idle'
   &&document.querySelector('#phase').textContent===(v==='waiting'?'等待唤醒':'对话中')
 },s,{timeout:9500})
 const waiting=()=>mode('waiting'),talking=()=>mode('conversation')
 const look=async name=>{
  const current=await page.getAttribute('#puppy','data-look')
  if(current!==name)throw Error('puppy: expected '+name+', got '+current)
 }
 const mouth=open=>page.waitForFunction(o=>!!document.querySelector('#pJaw').getAttribute('d')===o,open,{timeout:1700})
 const released=async()=>{
  if(!await page.evaluate(()=>mic.getTracks().every(t=>t.readyState==='ended')))throw Error('mic leaked')
 }
 const say=()=>page.evaluate(()=>testSpeech())
 const configure=async wake=>{
  await page.click('#settings')
  if(!await page.locator('#waitSeconds').isVisible())await page.click('#voiceOptions summary')
  await page.fill('#waitSeconds','5');await page.fill('#pauseSeconds','0.5')
  await page.fill('#wakeWord',wake);await page.click('#config .save')
  await page.waitForSelector('#panel',{state:'hidden'})
 }
 if(process.argv.includes('--short')){
  const words=['嗯','好','停','不要']
  const clips=words.map(word=>require('fs').readFileSync(process.env.TEST_AUDIO+'/short-'+word+'.wav').toString('base64'))
  const result=await page.evaluate(async clips=>{
   const ctx=new OfflineAudioContext(1,1,16000)
   const w=new Worker('/vad-worker.js')
   await new Promise((resolve,reject)=>{w.onmessage=resolve;w.onerror=reject})
   const report=[]
   for(const clip of clips){
    const samples=(await ctx.decodeAudioData(Uint8Array.from(atob(clip),c=>c.charCodeAt(0)).buffer)).getChannelData(0)
    const gate=modelGate(),barge=modelGate()
    w.postMessage({reset:true})
    let duration=0,max=0,peak=0,detected=false,cut=0,interrupted=false
    for(let i=-16000;i<samples.length;i+=512){
     const pcm=Float32Array.from({length:512},(_,j)=>(samples[i+j]||0)*.18)
     const rms=Math.sqrt(pcm.reduce((a,v)=>a+v*v,0)/512)
     const score=await new Promise((resolve,reject)=>{
      w.onmessage=e=>e.data.error?reject(Error(e.data.error)):resolve(e.data.score)
      w.postMessage({id:i,pcm})
     })
     duration=gate(rms,score,false,false,2,false,false)?duration+32:Math.max(0,duration-64)
     peak=Math.max(peak,score);max=Math.max(max,duration)
     if(duration>=gate.needed)detected=true
     cut=barge(rms/.18,score,false,true,2,false,false)?cut+32:Math.max(0,cut-64)
     if(cut>=barge.needed)interrupted=true
    }
    report.push({peak,max,detected,interrupted})
   }
   w.terminate()
   return report
  },clips)
  console.log(words,result)
  if(result.some(r=>!r.detected))throw Error('short phrase missed')
  if(!result[2].interrupted||!result[3].interrupted)throw Error('short interrupt missed')
  return
 }
 if(process.argv.includes('--advanced')){
  await configure('你好热狗')
  const phrases=['测试分句','原问题','改一下','选电机','省电一点','好','停','照常回答','']
  const audio=[]
  await page.route('**/api/asr',route=>route.fulfill({json:{text:phrases.shift()}}))
  page.on('request',r=>{if(r.url().endsWith('/api/tts'))audio.push(r.postDataJSON().text)})
  await page.click('#voiceTab');await waiting();await page.click('#record');await talking()
  const utter=async()=>{await page.waitForTimeout(365);await say();await phase('record')}
  await utter();await phase('speaking')
  if(!await page.evaluate(()=>!!questionId))throw Error('first playback too late')
  await talking()
  if(audio.join('|')!=='第一句。|第二句！')throw Error('sentence playback '+audio)
  console.log('PASS: first audio started before final content, no tags or duplicated words')
  for(const state of ['ask','tts']){
   await utter();await phase(state);await say();await phase('record')
   await phase('speaking');await talking()
  }
  await utter();await phase('speaking');await say();await phase('record');await talking()
  await utter();await phase('ask');await say();await phase('record');await phase('asr')
  if(audio.length!==6)throw Error('spoke while user was talking')
  await phase('speaking');await talking()
  if(phrases.length||errors.length||audio.length!==7)throw Error(JSON.stringify({phrases,errors,audio}))
  console.log('PASS: corrections during model and synthesis, short stop during playback')
  phrases.push('我得去开会了','拜拜')
  await utter();await phase('speaking');await waiting()
  if(audio.length!==8||audio.at(-1)!=='你好，我得去开会了')throw Error('model farewell '+audio)
  await page.click('#chatTab');await configure('');await page.click('#voiceTab')
  await page.route('**/api/tts',r=>r.fulfill({status:503,json:{error:'模拟道别语合成失败'}}))
  await page.click('#record');await talking();await utter();await waiting();await released()
  if(audio.length!==9||audio.at(-1)!=='好，下次见！'||errors.length)throw Error('failed farewell '+audio)
  console.log('PASS: model farewell, failed synthesis closes microphone without wake word')
  return
 }
 if(process.argv.includes('--noise')){
  await configure('你好热狗')
  await page.click('#settings');await page.fill('#waitSeconds','25');await page.fill('#pauseSeconds','1.3')
  await page.click('#config .save');await page.waitForSelector('#panel',{state:'hidden'})
  let asr=0,questions=0,tts=0,cancels=0,combined=''
  page.on('request',r=>{if(r.url().endsWith('/api/cancel'))cancels++})
  await page.route('**/api/asr',async route=>{
   const n=++asr
   if(n===4)await page.waitForTimeout(3600)
   if(n>3)return route.fulfill({json:{text:['帮我选电机','要安静一点','还要省电'][n-4]}})
   return route.continue()
  })
  await page.route('**/api/chat',async route=>{
   questions++
   if(questions===4)combined=route.request().postDataJSON().text
   if(questions===2)return route.fulfill({status:503,json:{error:'模拟模型掉线'}})
   const response=await route.fetch()
   await page.waitForTimeout(1300)
   return route.fulfill({response})
  })
  await page.route('**/api/tts',async route=>{
   if(++tts===2)return route.fulfill({status:503,json:{error:'模拟朗读掉线'}})
   return route.fulfill({contentType:'audio/wav',body:require('fs').readFileSync('tests/voice-fixture.wav')})
  })
  await page.click('#voiceTab');await waiting();await page.click('#record');await talking()
  const baseline=await page.evaluate(async()=>{
   const w=new Worker('/vad-worker.js')
   await new Promise((resolve,reject)=>{
    w.onmessage=e=>e.data.error?reject(Error(e.data.error)):resolve()
    w.onerror=reject
   })
   const result={}
   for(const [name,fn] of Object.entries({
    fan:t=>(.03+.018*Math.sin(11*t))*Math.sin(t*600),
    tone:t=>.04*Math.sin(t*1850),
    chord:t=>(.055+.024*Math.sin(t*9))*(Math.sin(1643*t)+Math.sin(2463*t)),
    speech:(t,i)=>fixture.getChannelData(0)[i]||0
   })){
    w.postMessage({reset:true})
    const gate=modelGate(),old=speechDetector(32)
    let peak=0,run=0,oldPeak=0,oldRun=0
    for(let id=0;id<156;id++){
     const pcm=Float32Array.from({length:512},(_,j)=>fn((id*512+j)/16000,id*512+j))
     const rms=Math.sqrt(pcm.reduce((s,v)=>s+v*v,0)/512)
     const p=await new Promise((resolve,reject)=>{
      w.onmessage=e=>e.data.error?reject(Error(e.data.error)):resolve(e.data.score)
      w.postMessage({id,pcm})
     })
     run=gate(rms,p,false,false,2,false,false)?run+32:Math.max(0,run-64)
     oldRun=old(pcm,rms,null,false,false,2).loud?oldRun+32:Math.max(0,oldRun-64)
     peak=Math.max(peak,run);oldPeak=Math.max(oldPeak,oldRun)
    }
    result[name]={oldPeak,peak}
   }
   w.terminate()
   return result
  })
  console.log('Gate evidence (ms)',baseline)
  if(['fan','tone','chord'].some(k=>baseline[k].peak>=128)||baseline.speech.peak<128)throw Error('speech/noise classification')
  const start=Date.now()
  await page.evaluate(()=>{testSpeech();noise(8,.52)})
  await phase('record');await phase('ask')
  const elapsed=Date.now()-start
  if(elapsed>4200)throw Error('slow sentence boundary '+elapsed)
  await phase('speaking')
  // Feed a delayed, attenuated copy of the TTS back to the microphone.
  await page.waitForTimeout(95);await page.evaluate(()=>testSpeech(.6))
  await talking();await page.waitForTimeout(Math.max(0,8700-(Date.now()-start)))
  await talking()
  if(cancels||asr!==1||questions!==1||tts!==1)throw Error(JSON.stringify({cancels,asr,questions,tts}))
  console.log('PASS: continuous noise through ASR, thinking and playback; delayed echo; ms to ask',elapsed)
  await say();await phase('record')
  await page.waitForFunction(()=>document.querySelector('#toast').textContent.includes('模拟模型掉线'))
  await talking()
  await say();await phase('record')
  await page.waitForFunction(()=>document.querySelector('#toast').textContent.includes('模拟朗读掉线'))
  await talking()
  // A second and third sentence during slow recognition must join the first.
  for(let i=0;i<3;i++){
   await say();await phase('record');await phase('asr')
  }
  await phase('speaking');await talking()
  if(combined!=='帮我选电机，要安静一点，还要省电')throw Error('unexpected combined turn: '+combined)
  console.log('PASS: three phrases, one ordered model request during slow transcription')
  await page.click('#chatTab');await released()
  if(errors.length||asr!==6||questions!==4||tts!==3)throw Error(JSON.stringify({errors,asr,questions,tts}))
  console.log('PASS: remained in conversation after both model and TTS failures')
  return
 }
 await configure('你好热狗')
 let asrCount=0
 await page.route('**/api/asr',async route=>{
  const idx=++asrCount
  const res=await route.fetch()
  if(idx===12)await page.waitForTimeout(16500).catch(()=>{})
  if(idx===2||idx===10)await page.waitForTimeout(900)
  await route.fulfill({response:res}).catch(()=>{})
 })
 await page.click('#voiceTab');await waiting();await look('calm');await mouth(false);await snap('waiting')
 if(!await page.evaluate(()=>mic.active))throw Error('wake not armed')
 await page.evaluate(()=>noise(2.1))
 await page.waitForTimeout(2350);await waiting()
 if(asrCount!==0)throw Error('noise triggered standby')
 await say();await phase('record');await waiting()
 // A quiet short trigger followed by speech before recognition returns.
 await page.evaluate(()=>testSpeech(.32));await phase('asr');await say()
 await phase('speaking');await look('happy');await mouth(true);await snap('voice')
 await mouth(false);await mouth(true)
 await say();await phase('record')
 await mouth(false);await look('listen')
 if(await page.evaluate(()=>document.body.classList.contains('speaking')))throw Error('still speaking')
 await phase('speaking');await look('comfort');await talking();await mouth(false);await look('calm');await waiting()
 await page.waitForTimeout(300)
 await say();await phase('record');await waiting()
 await say();await phase('speaking')
 await say();await phase('record');await phase('speaking')
 if(await page.getAttribute('#voice','data-state')!=='conversation')throw Error('hung up during farewell')
 await look('happy');await mouth(true);await mouth(false);await mouth(true)
 await waiting();await mouth(false)
 if(!await page.evaluate(()=>mic.active))throw Error('farewell did not re-arm wake')
 console.log('PASS: spoken farewell finished before re-arming wake')
 await page.waitForTimeout(300)
 await say();await phase('record');await waiting()
 await say();await phase('record');await phase('speaking')
 await look('happy');await mouth(true)
 if(!await page.locator('#voiceHint').getByText('嗯，我在！').count())throw Error('missing greeting')
 await page.click('#record');await waiting();await mouth(false)
 await page.waitForTimeout(300)
 await say();await phase('asr');await page.click('#record');await talking()
 await page.waitForTimeout(1200);await talking()
 await page.click('#record');await waiting()
 await page.click('#record');await talking()
 await page.click('#chatTab');await released()
 const history=await page.innerText('#history')
 if(await page.locator('#puppy').count()!==1||!(await page.locator('.assistant .chatDog').count()))throw Error('chat avatar')
 await page.locator('.assistant .chatDog').first().evaluate(img=>img.decode())
 if(!history.includes('吃饭了吗')||history.includes('过期')||history.includes('旁人')||history.includes('你好，热狗，')||!history.includes('拜拜')||history.split('好，下次见！').length!==2)throw Error(history)
 await page.fill('#input','你好');await page.press('#input','Enter')
 await page.waitForFunction(()=>document.querySelectorAll('.assistant .bubble')[4]?.textContent==='你好，你好')
 await snap('chat')
 await configure('')
 await page.click('#voiceTab');await waiting();await released()
 await page.click('#record');await talking()
 await page.evaluate(()=>{testSpeech();noise(3.6,.52)});await phase('record')
 await page.waitForFunction(()=>document.querySelector('#voice').dataset.phase==='idle',null,{timeout:3400})
 await waiting();await released()
 if(asrCount!==11)throw Error('persistent fan kept re-triggering ASR '+asrCount)
 await page.click('#record');await talking();await say();await phase('asr')
 await page.waitForFunction(()=>document.querySelector('#voiceHint').textContent.includes('正在等识别服务返回'),null,{timeout:4000})
 await page.waitForFunction(()=>document.querySelector('#toast').textContent.includes('识别服务超时'),null,{timeout:15500})
 await talking()
 await page.waitForFunction(()=>document.querySelector('#voice').dataset.state==='waiting',null,{timeout:22000})
 await page.waitForTimeout(1250)
 await waiting();await released()
 if((await page.textContent('#history')).includes('迟到'))throw Error('late ASR accepted')
 console.log('PASS: audio-driven mouth with silence, greetings, fan noise endpoint, timed-out ASR')
 await page.click('#chatTab')
 if(process.env.TEST_AUDIO)await checkModels(page)
await page.route('**/api/memory-open',r=>r.fulfill({json:{path:'记忆.txt'}}))
 await page.click('#memory');await page.fill('#note','下午散步');await page.click('#newNote button')
 await page.locator('#notes').getByText('下午散步').waitFor()
 await page.click('#close')
 await page.click('#settings');await snap('settings')
 if(await page.getByText('测试语音识别',{exact:true}).count())throw Error('unexpected diagnostic UI')
 await page.click('#providers details:nth-of-type(3) summary')
 await page.locator('.samples').getByText('撒娇').click()
 await page.getByText('试听完成',{exact:false}).waitFor()
 await page.getByText('填入硅基流动预设').last().click()
 if(await page.inputValue('#ttsvoice')!=='FunAudioLLM/CosyVoice2-0.5B:diana')throw Error('tts preset')
 await page.click('#close')
 for (const [width,height] of [[360,700],[640,360],[800,480],[320,480],[390,350]]){
  await page.setViewportSize({width,height});await page.click('#voiceTab')
  for(const id of ['#puppy','#record','#chatTab','#input','#send']){
   if(id==='#input')await page.click('#chatTab')
   const box=await page.locator(id).boundingBox()
   if(!box||box.x<0||box.x+box.width>width+1||box.y+box.height>height+1)throw Error('overflow '+id+' '+width)
  }
 }
 // Exercise error paths without sending further requests to the provider.
 await page.setViewportSize({width:860,height:680})
 await configure('你好热狗')
 await page.route('**/api/asr',r=>r.fulfill({json:{text:'你好热狗'}}))
 let attempts=0
 await page.route('**/api/tts',r=>{
  attempts++
  return r.fulfill({status:503,json:{error:'测试语音服务不可用'}})
 })
 await page.click('#voiceTab');await waiting()
 await page.waitForFunction(()=>document.querySelector('#puppy').dataset.look==='bored')
 await say();await phase('record')
 await page.waitForFunction(()=>document.querySelector('#toast').textContent.includes('未能播放问候'))
 await talking();await mouth(false)
 if(attempts!==1)throw Error('greeting retried')
 await page.evaluate(()=>mic.getAudioTracks()[0].dispatchEvent(new Event('ended')))
 await waiting();await released()
 await page.click('#record');await talking()
 await page.click('#settings');await released();await page.click('#close')
 await waiting()
 await page.evaluate(()=>{
  Object.defineProperty(document,'hidden',{value:true,configurable:true})
  document.dispatchEvent(new Event('visibilitychange'))
 })
 await released()
 await page.evaluate(()=>{
  delete document.hidden
  document.dispatchEvent(new Event('visibilitychange'))
 })
 await waiting()
 await page.click('#chatTab');await released()
 console.log('PASS: bored pose, failed greeting, device disconnect, settings and hidden tab recovery')
 if(errors.length)throw Error(errors.join(';'))
 console.log('PASS: barge-in, wake, automatic hangup, timeout, chat, memory, 5 viewport sizes')
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
async function checkModels(page){
 const fs=require('fs')
 const waves=['speaker1_a','speaker1_b','speaker2_a'].map(s=>fs.readFileSync(process.env.TEST_AUDIO+'/'+s+'.wav').toString('base64'))
 const stats=await page.evaluate(async waves=>{
  const ctx=new AudioContext({sampleRate:16000})
  const samples=await Promise.all(waves.map(async w=>(await ctx.decodeAudioData(Uint8Array.from(atob(w),c=>c.charCodeAt(0)).buffer)).getChannelData(0)))
  window.pcm=samples
  await ctx.close()
  const w=new Worker('/speaker.js')
  const vectors=[]
  for(const pcm of samples) vectors.push(await new Promise((resolve,reject)=>{
   w.onmessage=e=>e.data.error?reject(Error(e.data.error)):resolve(e.data.embedding)
   w.onerror=e=>reject(Error(e.message));w.postMessage({id:1,pcm})
  }))
  w.terminate()
  const score=v=>v.reduce((s,x,i)=>s+x*vectors[0][i],0)
  desktopAudio.panel()
  $('enhance').checked=true;desktopAudio.save()
  const n=await desktopAudio.open()
  const a=samples[0],pcm=Float32Array.from({length:a.length*3},(_,i)=>a[Math.floor(i/3)])
  let count=0,peak=0
  for(let i=0;i+1024<=pcm.length;i+=1024){
   const {samples,prob}=n.filter.process(pcm.subarray(i,i+1024))
   if(prob>.48)count++
   peak=Math.max(peak,...samples)
  }
  n.close()
  const music=await desktopAudio.open()
  let before=0,after=0,trigger=0
  for(let block=0;block<160;block++){
   const chord=Float32Array.from({length:1024},(_,i)=>{
    const t=(i+block*1024)/48000
    return .05*[261.63,329.63,392].reduce((s,hz)=>s+Math.sin(2*Math.PI*hz*t),0)
   })
   const out=music.filter.process(chord)
   if(block>30){
    before+=chord.reduce((s,x)=>s+x*x,0)
    after+=out.samples.reduce((s,x)=>s+x*x,0)
    if(out.prob>.48)trigger++
   }
  }
  // A sustained instrumental chord continues under real speech.
  const inMix=new Float32Array(1024*Math.floor(pcm.length/1024)),outMix=new Float32Array(inMix.length)
  let voiceBlocks=0
  for(let i=0;i<inMix.length;i+=1024){
   for(let j=i;j<i+1024;j++){
    const t=(j+160*1024)/48000
    inMix[j]=pcm[j]+.05*[261.63,329.63,392].reduce((s,hz)=>s+Math.sin(2*Math.PI*hz*t),0)
   }
   const result=music.filter.process(inMix.subarray(i,i+1024))
   outMix.set(result.samples,i)
   if(result.prob>.48)voiceBlocks++
  }
  function chordPower(buffer){
   return [261.63,329.63,392].reduce((total,hz)=>{
    let x=0,y=0
    for(let i=0;i<buffer.length;i++){
     const phase=2*Math.PI*hz*i/48000
     x+=buffer[i]*Math.cos(phase);y+=buffer[i]*Math.sin(phase)
    }
    return total+x*x+y*y
   },0)
  }
  const overlapDb=10*Math.log10(chordPower(outMix)/chordPower(inMix))
  music.close();$('enhance').checked=false;desktopAudio.save()
  return {same:score(vectors[1]),other:score(vectors[2]),count,peak,chordDb:10*Math.log10(after/before),trigger,overlapDb,voiceBlocks}
 },waves)
 console.log('Local audio model checks',stats)
 if(!(stats.same>.36&&stats.other<.36&&stats.count>10&&stats.peak>0&&stats.chordDb< -6&&stats.overlapDb< -3&&stats.voiceBlocks>10))throw Error('audio models')
 await page.click('#settings')
 await page.evaluate(()=>{window.enrolling=true})
 await page.click('#enrollVoice')
 await page.waitForFunction(()=>document.querySelector('#onlyMe').checked,null,{timeout:22000})
 await page.evaluate(()=>{window.enrolling=false})
 await page.fill('#waitSeconds','30')
 await page.fill('#pauseSeconds','1.3')
 await page.check('#enhance')
 await snapSettings()
 async function snapSettings(){
  if(process.env.TEST_SHOTS)await page.screenshot({path:process.env.TEST_SHOTS+'/filters.png'})
 }
 await page.click('#config .save')
 await page.waitForSelector('#panel',{state:'hidden'})
 await page.click('#voiceTab')
 await page.click('#record')
 await page.waitForFunction(()=>document.querySelector('#voice').dataset.state==='conversation'&&document.querySelector('#voice').dataset.phase==='idle')
 let verifiedRequests=0
 page.on('request',r=>{if(r.url().endsWith('/api/asr'))verifiedRequests++})
 await page.evaluate(()=>playSample(2))
 await page.waitForFunction(()=>document.querySelector('#voiceHint').textContent.includes('未匹配'),null,{timeout:15000})
 if(verifiedRequests!==0)throw Error('Non-matching sample reached ASR')
 await page.evaluate(()=>playSample(1))
 await page.waitForFunction(()=>document.querySelector('#voice').dataset.phase==='speaking',null,{timeout:15000})
 if(verifiedRequests!==1)throw Error('Matching sample ASR requests: '+verifiedRequests)
 await page.click('#chatTab');await page.click('#settings');await page.click('#forgetVoice')
 if(!await page.locator('#onlyMe').isDisabled())throw Error('voiceprint still enabled')
 await page.uncheck('#enhance');await page.click('#config .save')
 await page.waitForSelector('#panel',{state:'hidden'})
 console.log('PASS: enrollment, rejected other voice locally, accepted matching speech, deleted profile')
}
