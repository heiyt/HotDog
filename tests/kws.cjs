// Run with local 16k or 22k mono test WAVs. Intercept all page traffic.
const fs=require('node:fs'),{chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright')
const {pinyin}=require('../ui/pinyin-pro.js')
;(async()=>{
 const browser=await chromium.launch({channel:process.env.TEST_BROWSER||'msedge',headless:true})
 try{
 const page=await browser.newPage()
 page.on('console',m=>console.log(m.text().slice(0,500)))
 await page.route('**/*',route=>{
  const {pathname}=new URL(route.request().url())
  if(pathname==='/')return route.fulfill({body:'<!DOCTYPE html><body>test</body>',contentType:'text/html'})
  if(pathname==='/kws.js')return route.fulfill({body:['fft','fbank','kws'].map(n=>fs.readFileSync('ui/'+n+'.js','utf8')).join('\n'),contentType:'text/javascript'})
  if(!/^\/(kws-[a-z]+\.(onnx|txt)|ort\.wasm\.min\.js|ort-wasm\.wasm)$/.test(pathname))return route.abort()
  return route.fulfill({path:'audio'+pathname})
 })
 await page.goto('http://127.0.0.1:7891/')
 const files=process.argv.slice(2)
 if(!files.length)throw Error('Pass WAV files as arguments')
 const clips=files.map(path=>fs.readFileSync(path).toString('base64'))
 const syllables=pinyin(process.env.WORD||'你好热狗',{type:'array',toneSandhi:false})
 const results=await page.evaluate(async({clips,syllables})=>{
  const w=new Worker('/kws.js')
  function run(data){
   return new Promise((res,rej)=>{
    w.onmessage=e=>e.data.error?rej(Error(e.data.error)):res(e.data)
    w.onerror=e=>rej(Error(e.message))
    w.postMessage(data)
   })
  }
  await run({syllables})
  const ctx=new OfflineAudioContext(1,1,16000),results=[]
  for(const clip of clips){
   const raw=(await ctx.decodeAudioData(Uint8Array.from(atob(clip),x=>x.charCodeAt(0)).buffer)).getChannelData(0)
   const pcm=new Float32Array(raw.length+24000)
   pcm.set(raw,8000)
   w.postMessage({reset:true})
   const start=performance.now()
   const {found}=await run({pcm})
   results.push({found,ms:Math.round(performance.now()-start)})
  }
  w.terminate()
  return results
 },{clips,syllables})
 console.log(syllables)
 results.forEach(({found,ms},i)=>console.log(files[i].split(/[\\/]/).pop(),ms,found))
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
