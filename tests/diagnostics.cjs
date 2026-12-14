// Test the separately built binary with a loopback provider only.
const {chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright')
const {spawn}=require('node:child_process')
const {once}=require('node:events')
const fs=require('node:fs'),http=require('node:http'),assert=require('node:assert/strict')
;(async()=>{
 const sample=fs.readFileSync('tests/voice-fixture.wav')
 const normal=fs.readFileSync('dist/热狗-6.0/热狗.exe')
 const binary=process.env.HOTDOG_DIAGNOSTIC_EXE||'dist/语音测试版/热狗语音测试.exe'
 assert(!normal.includes(sample))
 assert(!normal.includes(Buffer.from('测试语音识别')))
 assert(!normal.includes(Buffer.from('/api/test-asr')))
 assert(fs.readFileSync(binary).includes(sample))
 const requests=[]
 const server=http.createServer(async(req,res)=>{
  const parts=[]
  for await(const chunk of req)parts.push(chunk)
  requests.push({body:Buffer.concat(parts),auth:req.headers.authorization})
  res.writeHead(200,{'Content-Type':'application/json'});res.end(JSON.stringify({text:'你好热狗'}))
 })
 server.listen(0,'127.0.0.1');await once(server,'listening')
 const proc=spawn(binary,['--no-open'],{windowsHide:true})
 let browser
 try{
  const url=String((await once(proc.stdout,'data'))[0]).trim()
  assert.match(url,/^http:\/\/127\.0\.0\.1:\d+$/)
  assert.notEqual(url,'http://127.0.0.1:17833')
  browser=await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking']})
  const page=await browser.newPage({viewport:{width:840,height:770}})
  page.setDefaultTimeout(6000)
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  await page.goto(url)
  if(process.env.TEST_SHOTS)await page.screenshot({path:process.env.TEST_SHOTS+'/asr-tool.png'})
  assert.equal(requests.length,0)
  await page.fill('#url','http://127.0.0.1:'+server.address().port+'/asr')
  await page.fill('#key','mock-key')
  await page.click('#check')
  await page.getByText('识别为「你好热狗」',{exact:false}).waitFor()
  assert.equal(requests.length,1)
  assert.equal(requests[0].auth,'Bearer mock-key')
  assert(requests[0].body.includes(sample))
  assert(!requests[0].body.includes(Buffer.from('mock-key')))
  assert.deepEqual(errors,[])
  await page.fill('#url','http://localhost:1000')
  assert.equal(await page.inputValue('#key'),'')
  await page.click('#exit')
  await page.getByText('已退出',{exact:false}).waitFor()
  console.log('PASS: independent local tool, isolated port, one built-in clip, no test controls or sample in the release')
 }finally{
  await browser?.close()
  server.close()
  if(proc.exitCode===null)proc.kill()
 }
})().catch(e=>{console.error(e);process.exitCode=1})
