// Render all expressions using only the app assets. No microphone/network.
const {chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright')
const fs=require('fs'),assert=require('node:assert/strict')
;(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true})
 try{
  const page=await browser.newPage({viewport:{width:1000,height:750}})
  const css=fs.readFileSync('ui/style.css','utf8')
  const dog=fs.readFileSync('ui/puppy.svg','utf8')
  const code=fs.readFileSync('ui/puppy.js','utf8')
  await page.setContent('<style>'+css+' body{display:grid;grid-template-columns:repeat(4,250px)}iframe{border:0;width:250px;height:250px}</style>')
  const looks=['calm','bored','happy','sweet','listen','surprised','sad','angry','comfort','playful','thinking','sleepy']
  await page.evaluate(({css,dog,code,looks})=>{
   for(const name of looks){
    const f=document.createElement('iframe')
    f.srcdoc='<style>'+css+' body{display:grid;place-items:center}#puppy{width:100%}*{animation:none!important;transition:none!important}</style>'+dog+'<script>const moods={};'+code.replace('return {rest,talk}','return {pose,mouth}')+';puppy.pose("'+name+'");puppy.mouth('+Number(!['calm','bored','listen','thinking'].includes(name))*.86+')</script>'
    document.body.append(f)
   }
  },{css,dog,code,looks})
  for(const [i,name] of looks.entries()){
   const dog=page.frameLocator('iframe').nth(i).locator('#puppy')
   await dog.waitFor()
   assert.equal(await dog.getAttribute('data-look'),name)
   for(const side of ['L','R'])assert.ok(await dog.locator('#pEye'+side).evaluate(el=>el.getBBox().width>0))
  }
  if(process.env.TEST_SHOTS)await page.screenshot({path:process.env.TEST_SHOTS+'/expressions.png'})
  console.log('PASS: twelve puppy expressions rendered')
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
