// Run the packaged app on a private loopback port and a new profile.
const {chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright')
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path')
const {spawn}=require('node:child_process'),{once}=require('node:events')
;(async()=>{
 const env=Object.fromEntries(Object.entries(process.env).filter(([k])=>!/^(HOTDOG_|XIAOWEI_)/.test(k)))
 const dir=fs.mkdtempSync(path.join(require('node:os').tmpdir(),'hotdog-skin-'))
 const server=require('node:net').createServer().listen(0,'127.0.0.1')
 await once(server,'listening')
 const port=server.address().port
 server.close();await once(server,'close')
 const proc=spawn(process.argv[2],['--no-open','--port',String(port),'--data-dir',dir],{env,windowsHide:true})
 let browser
 try{
  browser=await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking']})
  const page=await browser.newPage({viewport:{width:390,height:760}})
  page.setDefaultTimeout(6000)
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  await page.route('**/*',r=>new URL(r.request().url()).port===String(port)?r.continue():r.abort())
  await page.goto('http://127.0.0.1:'+port+'/')
  await page.waitForFunction(()=>!!data)
  assert(await page.evaluate(()=>document.querySelector('nav').getBoundingClientRect().bottom<=document.querySelector('header').getBoundingClientRect().bottom))
  assert.equal(await page.textContent('#brand'),'热狗')
  const name='小麦与它的机器人朋友们一起去海边看星星'
  await page.click('#settings')
  await page.fill('#nickname',name)
  await page.click('#config .save')
  await page.waitForSelector('#panel',{state:'hidden'})
  assert.equal(await page.textContent('#brand'),name)
  await page.reload()
  await page.waitForFunction(()=>!!data)
  assert.equal(await page.textContent('#brand'),name)
  assert.equal(await page.getAttribute('#brand','title'),name)
  for(const [width,height] of [[320,640],[360,720],[320,420],[568,320],[691,640],[800,600],[1280,720]]){
   await page.setViewportSize({width,height})
   assert(await page.evaluate(()=>{
    const rect=s=>document.querySelector(s).getBoundingClientRect()
    const nav=rect('nav'),brand=rect('.brand'),actions=rect('.actions')
    return rect('#brand').width>0&&brand.right<=actions.left&&actions.right<=innerWidth&&
     (nav.top>=Math.max(brand.bottom,actions.bottom)||(brand.right<=nav.left&&nav.right<=actions.left))
   }), 'overlapping header at '+width+'x'+height)
  }
  await page.setViewportSize({width:390,height:760})
  async function settings(){
   await page.click('#settings')
   if(!await page.isVisible('#importSkin'))await page.click('#characters summary')
   await page.waitForSelector('#importSkin:enabled')
  }
  const files=['character.json','body.svg','icon.svg'].map(name=>path.resolve('characters/薄荷猫',name))
  await settings()
  await page.setInputFiles('#skinFiles',files)
  await page.waitForSelector('#puppy.custom',{state:'attached'})
  assert.equal(await page.textContent('#skinName'),'薄荷猫')
  await page.click('#close')
  await page.reload()
  await page.waitForSelector('#puppy.custom')
  assert(await page.evaluate(()=>document.querySelector('.mark').naturalWidth>0))
  await page.click('#voiceTab')
  assert.equal(await page.textContent('#brand'),name)
  await page.evaluate(()=>{puppy.talk('happy',80);})
  await page.waitForSelector('#puppy[data-look=happy] #pJaw[d]')
  if(process.env.TEST_SHOTS)await page.screenshot({path:process.env.TEST_SHOTS+'/mint.png'})
  await page.evaluate(()=>puppy.rest('idle',true))
  assert.equal(await page.getAttribute('#pJaw','d'),null)
  await page.click('#chatTab')
  await settings()
  const payloads=files.map(f=>({name:path.basename(f),mimeType:'text/plain',buffer:fs.readFileSync(f)}))
  payloads[1].buffer=Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 320"><script/></svg>')
  await page.setInputFiles('#skinFiles',payloads)
  await page.waitForFunction(()=>$('skinInfo').textContent.includes('不支持'))
  assert.equal(await page.textContent('#skinName'),'薄荷猫')
  await page.click('#resetSkin')
  await page.waitForFunction(()=>!$('puppy').classList.contains('custom'))
  assert(!fs.existsSync(path.join(dir,'character.json')))
  await page.click('#close')
  await page.fill('#input','记住：喜欢蓝色')
  await page.click('#send')
  await page.waitForFunction(()=>data.messages.length===2)
  await page.click('#newChat')
  await page.waitForFunction(()=>!data.messages.length)
  await page.reload()
  await page.waitForFunction(()=>!!data)
  assert.deepEqual(await page.evaluate(()=>data.memories),['喜欢蓝色'])
  await page.click('#switchChat')
  await page.getByText('记住：喜欢蓝色',{exact:false}).first().click()
  await page.waitForFunction(()=>data.messages.length===2)
  assert.equal(await page.textContent('#chatTitle'),'记住：喜欢蓝色')
  let opens=0
  await page.route('**/api/memory-open',r=>{opens++;return r.fulfill({json:{path:'记忆.txt'}})})
  await page.click('#memory')
  await page.waitForFunction(()=>$('fileHelp').textContent.includes('文件位置'))
  assert.equal(opens,1)
  await page.route('**/api/memory-sync',r=>r.fulfill({json:{memories:['编辑器已保存']}}))
  await page.evaluate(()=>window.dispatchEvent(new Event('focus')))
  await page.locator('#notes .noteText').filter({hasText:'编辑器已保存'}).waitFor()
  await page.click('#close')
  console.log('PASS: manual chat, reload, switch back and editor focus sync')
  // Pending audio resume must not leak the microphone on tab changes.
  await page.evaluate(()=>{
   data.services.asr.url='mock'
   window.stops=0
   navigator.mediaDevices.getUserMedia=async()=>({getTracks:()=>[{stop(){window.stops++}}]})
   window.AudioContext=class{resume(){window.waitingResume=true;return new Promise(()=>{})}close(){return Promise.resolve()}}
   record()
  })
  await page.waitForFunction(()=>window.waitingResume)
  await page.click('#voiceTab')
  assert.equal(await page.evaluate(()=>window.stops),1)
  assert.deepEqual(errors,[])
  console.log('PASS: character import, persisted animation, reject unsafe data, reset, stalled recorder release')
 }finally{
  await browser?.close()
  if(proc.exitCode===null){proc.kill();await once(proc,'exit')}
  for(const name of ['character.json','.hotdog.lock','state.json']){
   if(fs.existsSync(path.join(dir,name)))fs.unlinkSync(path.join(dir,name))
  }
  fs.rmdirSync(dir)
 }
})().catch(e=>{console.error(e);process.exitCode=1})
