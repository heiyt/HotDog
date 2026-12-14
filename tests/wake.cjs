// Run both desktop and Android copies of the shared wake matcher without a mic.
const fs=require('node:fs'),vm=require('node:vm'),assert=require('node:assert/strict')
const sandbox={}
sandbox.window=sandbox
vm.runInNewContext(['ui/pinyin-pro.js','ui/voice.js'].map(f=>fs.readFileSync(f,'utf8')).join('\n'),sandbox)
const match=sandbox.wakeMatcher
for(const [word,speech,tail] of [
 ['你好热狗','你好，热狗！',''],['你好热狗','喂，你好热购，讲个故事。','讲个故事。'],
 ['你好热狗','嘿！你好热狗呀！',''],['热狗','你好，热狗，吃饭了吗？','吃饭了吗？'],
 ['小鱼','嗨，小雨，下午好','下午好'],['你好热狗','我跟他说你好热狗',null],
 ['你好热狗','你好',null],['你好热狗','热狗',null],['你好热狗','你好热茶',null],
 ['Hot Dog','HEY, hot dog! Hello!','Hello!'],['Hot Dog','Hot Dogs',null],
 ['','热狗',null],['小鱼','小猫',null],['你好热狗','你好吗',null]
])assert.equal(match(word)(speech,100),tail,speech)
const split=match('你好热狗')
assert.equal(split('你好',0),null)
assert.equal(split('热狗，晚上好',1000),'晚上好')
assert.equal(split('你好',2000),null)
assert.equal(split('热狗',6500),null)
assert.equal(split('你好',7000),null)
assert.equal(split('你在吗',7500),null)
assert.equal(split('热狗',8000),null)
console.log('PASS: greeting, homophones, punctuation, custom names, split wake, expiry, negative cases')
// Exercise the browser-recognition fallback with no network or actual microphone.
let engine,now=10000,heartbeat
const spoken=[],nodes={},sent=[],timers=new Map()
Object.assign(sandbox,{
 document:{hidden:false},voice:true,phase:'idle',performance:{now:()=>now},
 data:{services:{asr:{url:''}},voice:{wakeWord:'你好热狗',waitSeconds:25,pauseMs:1300,interrupt:true}},
 $:id=>nodes[id]??={style:{removeProperty(){}},dataset:{},setAttribute(){}},
 setIcon(){},confirm:()=>true,
 setInterval:f=>{heartbeat=f;return 1},clearInterval(){},setTimeout:(f,ms)=>{timers.set(f,ms);return f},clearTimeout:f=>timers.delete(f),
 status(next){sandbox.phase=next;sandbox.voiceStatus()},cancelTurn(){sandbox.status('idle')},
 speak:msg=>spoken.push(msg.text),send:t=>sent.push(t),err:e=>{throw e},
 Recognition:class{
  start(){engine=this;this.onstart()}
  stop(){this.stopped=true}
  abort(){this.aborted=true}
  say(text){
   this.onspeechstart()
   this.onresult({resultIndex:0,results:[{isFinal:true,0:{transcript:text}}]})
   this.onend()
  }
 }
})
function drain(){
 for(const f of [...timers.keys()]){
  if(timers.delete(f))f()
 }
}
sandbox.standby()
assert.equal(nodes.phase.textContent,'等待唤醒')
engine.say('别人提到你好热狗');drain()
assert.deepEqual(sent,[])
engine.say('嘿，你好热购');drain()
assert.equal(nodes.phase.textContent,'对话中')
drain();assert.deepEqual(spoken,['嗯，我在！'])
engine.say('你好热狗是我的唤醒词');drain()
assert.deepEqual(sent,['你好热狗是我的唤醒词'])
sandbox.standby();drain()
engine.say('你好热狗，不应送出')
sandbox.toggleVoice();drain()
assert.equal(nodes.phase.textContent,'对话中')
assert.equal(sent.length,1)
sandbox.endVoice();drain()
assert.equal(nodes.phase.textContent,'等待唤醒')
console.log('PASS: device recognizer, dialogue text preservation, stale result discarded')
// An engine that never delivers onend must not hold the UI in record mode.
sandbox.startVoice(false)
const stalled=engine
stalled.onspeechstart()
now+=5200;heartbeat()
assert.ok(stalled.stopped)
now+=1500;heartbeat();drain()
assert.ok(stalled.aborted)
assert.notEqual(stalled,engine)
assert.equal(nodes.voice.dataset.phase,'idle')
stalled.say('旧的转写结果');drain()
assert.equal(sent.length,1)
engine.onspeechstart()
engine.onresult({resultIndex:0,results:[{isFinal:true,0:{transcript:'正常对话'}}]})
now+=1500;heartbeat()
now+=1600;heartbeat();drain()
assert.deepEqual(sent,['你好热狗是我的唤醒词','正常对话'])
sandbox.endVoice()
const gate=sandbox.speechDetector(1000*1024/48000)
let seed=7
for(let i=0;i<220;i++){
 const noise=Float32Array.from({length:1024},()=>{
  seed=(Math.imul(seed,1664525)+1013904223)>>>0
  return (seed/2147483648-1)*.12
 })
 const rms=Math.sqrt(noise.reduce((a,x)=>a+x*x,0)/noise.length)
 const result=gate(noise,rms,null,false,false,2)
 if(i>5)assert.equal(result.loud,false)
}
console.log('PASS: stalled device recognition recovery, late callbacks, broadband hiss')
