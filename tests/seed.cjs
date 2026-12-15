// Driven by the Rust integration test against its temporary loopback server.
// Neither a real voice account nor a physical microphone is used.
const assert=require('node:assert/strict')
const path=require('node:path')
const {chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright')
const key='TEST-ONLY-SEED'

async function main(){
 assert.equal(process.env.HOTDOG_SEED_TEST,'1','Run this test through cargo test')
 const app=new URL(process.argv[2])
 assert(app.protocol==='http:'&&app.hostname==='127.0.0.1'&&app.port,'Expected a local test server')
 const browser=await chromium.launch({channel:process.env.TEST_BROWSER||'msedge',headless:true,
  args:['--use-fake-device-for-media-stream','--use-fake-ui-for-media-stream',
   '--disable-background-networking','--autoplay-policy=no-user-gesture-required']})
 try{
  const page=await browser.newPage({viewport:{width:1152,height:760},serviceWorkers:'block'})
  page.setDefaultTimeout(8000)
  const errors=[],responses=[]
  let starts=0,keyPosts=0
  const inspect=(value,source)=>{if(String(value).includes(key))errors.push('Key leaked in '+source)}
  page.on('pageerror',error=>errors.push(error.message))
  page.on('console',m=>inspect(m.text(),'console'))
  await page.route('**/*',route=>{
   const req=route.request(),url=new URL(req.url())
   if(url.origin!==app.origin||/^\/api\/(?:asr|chat|tts|progress|test-chat)$/.test(url.pathname)){
    errors.push('Blocked external or classic request: '+url.pathname)
    return route.abort()
   }
   if(url.pathname==='/api/seed')starts++
   inspect(req.url(),'URL')
   inspect(JSON.stringify(req.headers()),'headers')
   const body=req.postData()||''
   if(url.pathname==='/api/settings'&&req.postDataJSON()?.services?.seeduplex?.key===key){
    keyPosts++
    inspect(body.replace(key,''),'extra settings field')
   }else inspect(body,'request')
   return route.continue()
  })
  page.on('response',r=>{
   if(new URL(r.url()).pathname.startsWith('/api/')){
    responses.push(r.text().then(body=>inspect(body,'response'),()=>{}))
   }
  })
  page.on('websocket',ws=>{
   for(const event of ['framesent','framereceived'])ws.on(event,({payload})=>inspect(payload,event))
  })
  await page.addInitScript(testKey=>{
   const p=window.probe={tracks:[],sockets:[],phases:[],stops:0,opened:false,errors:[]}
   const media=navigator.mediaDevices
   const capture=media.getUserMedia.bind(media)
   media.getUserMedia=async options=>{
    const stream=await capture(options)
    p.tracks.push(...stream.getAudioTracks())
    return stream
   }
   window.WebSocket=class extends WebSocket{
    constructor(url,protocol){
     if(!/^ws:\/\/127\.0\.0\.1:\d+\/call$/.test(url)||String(protocol).includes(testKey)){
      p.errors.push('Unexpected WebSocket endpoint or credentials')
      throw Error('Invalid test WebSocket')
     }
     super(url,protocol);p.sockets.push(this)
    }
   }
   const originalStop=AudioBufferSourceNode.prototype.stop
   AudioBufferSourceNode.prototype.stop=function(...args){
    p.stops++
    return originalStop.apply(this,args)
   }
   if(window.speechSynthesis)window.speechSynthesis.speak=()=>p.errors.push('Unexpected system TTS')
   window.SpeechRecognition=window.webkitSpeechRecognition=class{
    constructor(){p.errors.push('Unexpected system ASR')}
   }
   document.addEventListener('DOMContentLoaded',()=>{
    const view=document.querySelector('#voice'),jaw=document.querySelector('#pJaw')
    new MutationObserver(()=>{
     const phase=view.dataset.phase
     if(p.phases.at(-1)?.phase!==phase)p.phases.push({phase,at:performance.now()})
    }).observe(view,{attributes:true,attributeFilter:['data-phase']})
    new MutationObserver(()=>{if(jaw.getAttribute('d'))p.opened=true}).observe(jaw,{attributes:true,attributeFilter:['d']})
   })
  },key)

  const snap=async name=>{
   if(process.env.TEST_SHOTS)await page.screenshot({path:path.join(process.env.TEST_SHOTS,name+'.png')})
  }
  const config=async()=>{
   await page.click('#settings')
   if(!await page.isVisible('#voiceEngine'))await page.click('#voiceOptions summary')
  }
  const save=async()=>{
   await page.click('#config .save')
   await page.waitForSelector('#panel',{state:'hidden'})
  }
  const release=async n=>{
   await page.waitForFunction(n=>probe.tracks.length===n&&probe.tracks.every(t=>t.readyState==='ended')
    &&probe.sockets.every(s=>s.readyState===WebSocket.CLOSED),n)
   assert.equal(await page.getAttribute('#voice','data-state'),'waiting')
   assert.equal(await page.getAttribute('#voice','data-phase'),'idle')
   assert.equal(await page.getAttribute('#pJaw','d'),null)
   assert.equal(starts,n)
   await page.waitForTimeout(450)
  }
  const ready=()=>page.waitForSelector('#voice[data-state=conversation][data-phase=idle]')
  await page.route('**/api/memory-open',r=>r.fulfill({json:{path:'记忆.txt'}}))
  await page.goto(app.href)
  await page.waitForFunction(()=>document.querySelector('#mode').textContent==='未配置模型')
  await config()
  assert.equal(await page.inputValue('#voiceEngine'),'classic')
  await page.fill('#wakeWord','你好热狗')
  await save()
  await config()
  await page.selectOption('#voiceEngine','seeduplex')
  assert(!await page.isVisible('#wakeWord'))
  assert.equal(await page.inputValue('#seedVoice'),'zh_female_vv_uranus_bigtts')
  assert.equal(await page.locator('#seedVoice option').count(),4)
  await page.selectOption('#seedVoice','zh_male_m191_uranus_bigtts')
  await page.fill('#seeduplexkey',key)
  await page.fill('#waitSeconds','5')
  await save()
  await config()
  assert.equal(await page.inputValue('#voiceEngine'),'seeduplex')
  assert.equal(await page.inputValue('#seedVoice'),'zh_male_m191_uranus_bigtts')
  assert.equal(await page.inputValue('#seeduplexkey'),'')
  assert(await page.isVisible('#removeSeedKey'))
  await page.locator('#voiceEngine').scrollIntoViewIfNeeded()
  await snap('seed-settings')
  await page.click('#close')
  await page.click('#voiceTab')
  await page.waitForTimeout(450)
  assert.equal(starts,0)
  assert.equal(await page.evaluate(()=>probe.tracks.length),0)

  // Check real playback, interruption and natural farewell completion.
  await page.click('#record')
  await page.waitForFunction(()=>probe.phases.filter(s=>s.phase==='speaking').length>=2)
  await snap('seed-call')
  await page.waitForFunction(()=>probe.stops>0&&document.querySelector('#voice').dataset.phase==='record')
  assert.equal(await page.getAttribute('#pJaw','d'),null)
  await release(1)
  const report=await page.evaluate(()=>({opened:probe.opened,phases:probe.phases}))
  assert(report.opened,'No mouth movement during playback')
  const speaking=report.phases.filter(s=>s.phase==='speaking')
  assert.equal(speaking.length,3)
  assert(report.phases.at(-1).at-speaking[2].at>=550,'Hung up before farewell finished')
  const history=await page.textContent('#history')
  for(const phrase of ['记住了！','下次见！'])assert.equal(history.split(phrase).length,2)
  await page.click('#memory')
  await page.locator('#notes li').filter({hasText:'我喜欢蓝色'}).waitFor()
  await page.click('#close')
  console.log('PASS: realtime playback, interruption, farewell, history and memory')

  await page.click('#record')
  await ready()
  const started=Date.now()
  await page.waitForFunction(()=>document.querySelector('#voice').dataset.state==='waiting')
  assert(Date.now()-started>=4500,'Idle timeout fired early')
  assert.match(await page.textContent('#toast'),/等待 5 秒/)
  await release(2)
  await page.click('#record')
  await page.waitForFunction(()=>document.querySelector('#toast').textContent.includes('鉴权失败'))
  await release(3)
  await page.click('#record')
  await ready()
  if(process.env.HOTDOG_SEED_LONG){
   await page.waitForFunction(()=>document.querySelector('#history').textContent.includes('收到第24次。'),null,{timeout:70000})
   assert.equal((await page.textContent('#history')).split('还在听吗？').length,25)
   console.log('PASS: 24 consecutive turns during one continuous minute of live audio')
  }
  await page.click('#chatTab')
  await release(4)
  console.log('PASS: inactivity timeout, 401 and leaving voice all release microphone and WebSocket')

  // A local keyword must be recognized before any network session starts.
  await config()
  await page.fill('#seedWord','你好热狗')
  await page.selectOption('#seedVoice','zh_female_xiaohe_uranus_bigtts')
  await page.check('#enhance')
  await page.locator('#audioFilters').scrollIntoViewIfNeeded()
  await snap('seed-filters')
  await save()
  await page.evaluate(async wav=>{
   const ctx=new AudioContext({sampleRate:48000})
   await ctx.resume()
   const clip=await ctx.decodeAudioData(Uint8Array.from(atob(wav),x=>x.charCodeAt(0)).buffer)
   navigator.mediaDevices.getUserMedia=async()=>{
    const out=ctx.createMediaStreamDestination()
    probe.tracks.push(...out.stream.getAudioTracks())
    window.sayWake=()=>{
     const src=ctx.createBufferSource()
     src.buffer=clip;src.connect(out);src.start()
    }
    const noise=ctx.createOscillator(),gain=ctx.createGain()
    noise.frequency.value=100;gain.gain.value=.003
    noise.connect(gain);gain.connect(out);noise.start();noise.stop(ctx.currentTime+2)
    return out.stream
   }
  },require('fs').readFileSync('tests/voice-fixture.wav').toString('base64'))
  await page.click('#voiceTab')
  const armed=()=>page.waitForFunction(()=>document.querySelector('#phase').textContent==='等待唤醒'&&document.querySelector('#voice').dataset.phase==='idle')
  await armed()
  await page.waitForTimeout(2350)
  assert.equal(starts,4)
  await snap('seed-armed')
  await page.evaluate(()=>sayWake())
  await page.waitForFunction(()=>probe.sockets.length===5)
  await page.waitForFunction(()=>document.querySelector('#history').textContent.includes('好，下次再聊。'))
  await armed()
  assert.equal(starts,5)
  assert(!(await page.textContent('#history')).includes('嗯，我在'))
  await page.waitForTimeout(750)
  await page.click('#record')
  await ready()
  await page.click('#record')
  await armed()
  await page.click('#chatTab')
  await page.waitForFunction(()=>probe.tracks.every(t=>t.readyState==='ended')&&probe.sockets.every(s=>s.readyState===WebSocket.CLOSED))
  assert.equal(starts,6)
  console.log('PASS: local wake with RNNoise, no standby traffic, one greeting, interrupted farewell, rearm and manual start')
  if(process.env.TEST_AUDIO)await verifyVoice(page)

  await config()
  await page.selectOption('#voiceEngine','classic')
  assert(!await page.isVisible('#seedVoice'))
  assert.equal(await page.inputValue('#wakeWord'),'你好热狗')
  await save()
  await config()
  assert.equal(await page.inputValue('#voiceEngine'),'classic')
  await page.selectOption('#voiceEngine','seeduplex')
  assert.equal(await page.inputValue('#seedVoice'),'zh_female_xiaohe_uranus_bigtts')
  assert(await page.isVisible('#removeSeedKey'))
  await page.click('#removeSeedKey')
  await save()
  await config()
  assert(!await page.isVisible('#removeSeedKey'))
  await page.click('#close')
  await page.click('#voiceTab')
  await page.click('#record')
  assert.equal(starts,6,'Missing credentials must not start a call')
  assert.equal(keyPosts,1)
  await Promise.all(responses)
  inspect(await page.content(),'HTML')
  inspect(await page.evaluate(()=>JSON.stringify([localStorage,sessionStorage])),'storage')
  assert.deepEqual(await page.evaluate(()=>probe.errors),[])
  assert.deepEqual(errors,[])
  console.log('PASS: engine switching, key reuse/removal, no fallback, no key exposure')
  // Simulate a saved profile without touching the host's login registration.
  for(const seedWord of ['你好热狗','']){
   await page.route('**/api/state',async route=>{
    const response=await route.fetch()
    const state=await response.json()
    state.keyed.seeduplex=true
    Object.assign(state.voice,{engine:'seeduplex',startVoice:true,seedWord})
    await route.fulfill({response,json:state})
   },{times:1})
   await page.reload()
   await page.waitForSelector('#voice[data-state=waiting]')
   if(seedWord)await page.waitForFunction(()=>session?.waiting&&probe.tracks.some(t=>t.readyState==='live')&&phase==='idle')
   await page.waitForTimeout(450)
   assert.equal(await page.evaluate(()=>probe.tracks.length),seedWord?1:0)
   assert.equal(starts,6)
   assert.equal(await page.evaluate(()=>probe.sockets.length),0)
  }
  await page.click('#memory')
  await page.locator('#notes li').filter({hasText:'我喜欢蓝色'}).locator('.editNote').click()
  await page.fill('#notes textarea','我喜欢天蓝色')
  await page.locator('#notes').getByText('保存',{exact:true}).click()
  await page.locator('#notes .noteText').filter({hasText:'我喜欢天蓝色'}).waitFor()
  await page.reload()
  await page.click('#memory')
  await page.locator('#notes .noteText').filter({hasText:'我喜欢天蓝色'}).waitFor()
  await page.route('**/api/memory-open',r=>r.fulfill({json:{conflict:true}}))
  await page.click('#openNotes')
  await page.locator('#notePreview').getByText('继续编辑文件').waitFor()
  const current=await page.evaluate(()=>data.memories)
  const edited=['测试记忆 <b>你好</b>']
  await page.route('**/api/memory-preview',r=>r.fulfill({json:{current,edited}}))
  await page.route('**/api/memory-apply',async r=>{
   assert.deepEqual(r.request().postDataJSON(),{current,edited})
   await r.fulfill({json:{...await page.evaluate(()=>data),memories:edited}})
  })
  await page.click('#previewNotes')
  assert.equal(await page.locator('#notePreview ol').first().textContent(),edited[0])
  await page.click('#notePreview .primary')
  await page.locator('#notes .noteText').filter({hasText:edited[0]}).waitFor()
  console.log('PASS: memory file conflict, preview, plain text and apply')
  assert.deepEqual(errors,[])
  console.log('PASS: login with local wake or button only, no standby call, inline memory edit and reload')
 }finally{await browser.close()}
}
async function verifyVoice(page){
 const clips=['speaker1_a','speaker1_b','speaker2_a'].map(n=>require('fs').readFileSync(process.env.TEST_AUDIO+'/'+n+'.wav').toString('base64'))
 const results=await page.evaluate(async clips=>{
  const ctx=new OfflineAudioContext(1,1,16000)
  const [a,b,c]=await Promise.all(clips.map(async clip=>(await ctx.decodeAudioData(Uint8Array.from(atob(clip),x=>x.charCodeAt(0)).buffer)).getChannelData(0)))
  const worker=new Worker('/speaker.js')
  function embed(pcm){return new Promise((resolve,reject)=>{
   worker.onmessage=e=>e.data.error?reject(Error(e.data.error)):resolve(e.data.embedding)
   worker.postMessage({id:1,pcm})
  })}
  const profile=await embed(a)
  const test=async sample=>{
   const scores=[],failures=[]
   const gate=seedSpeakerGate(async pcm=>{
    const vec=await embed(pcm)
    const score=vec.reduce((sum,v,i)=>sum+v*profile[i],0)
    scores.push(Math.round(score*100));return score>=.36
   },e=>failures.push(e.message))
   let passed=0,first=-1
   const start=performance.now()
   for(let i=0;i<220;i++){
    const pcm=new Float32Array(320)
    if(i<160)pcm.set(sample.subarray(i*320,i*320+320))
    const buffer=Int16Array.from(pcm,x=>Math.round(x*32767)).buffer
    const out=gate.process(pcm,buffer)
    if(new Int16Array(out).some(x=>x!==0)){passed++;if(first<0)first=i}
    await new Promise(r=>setTimeout(r,Math.max(0,start+(i+1)*20-performance.now())))
   }
   gate.close()
   return {passed,first,scores,failures}
  }
  const results=[await test(b),await test(c)]
  worker.terminate()
  return results
 },clips)
 console.log('Live speaker filter: enrolled speaker, another speaker',results)
 assert(results[0].first>=52&&results[0].passed>60&&results[1].passed===0)
 for(const r of results)assert.deepEqual(r.failures,[])
}
main().catch(e=>{console.error(e);process.exitCode=1})
