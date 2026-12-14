const fs=require('fs'),vm=require('vm'),assert=require('node:assert/strict')
const ctx=vm.createContext({})
for(const name of ['vad','turn','voice'])vm.runInContext(fs.readFileSync('ui/'+name+'.js','utf8'),ctx)
const {turnDelay,tailPitch,modelGate}=ctx
for(let offset=0;offset<512;offset+=16){
 const tone=Float32Array.from({length:512},(_,i)=>.02*Math.sin((i+offset)*2*Math.PI*380/16000))
 assert(!ctx.hasSpeechBand(tone))
 const harmonics=tone.map((v,i)=>v+.004*Math.sin(i*2*Math.PI*1600/16000))
 assert(ctx.hasSpeechBand(harmonics))
}
const quiet=modelGate(),noisy=modelGate()
for(let i=0;i<120;i++){
 quiet(.0005,.02,false,false,2,false,false)
 noisy(.016,.02,false,false,2,false,false)
}
for(let i=0;i<2;i++)assert(quiet(.003,.93,false,false,2,false,false))
assert.equal(quiet.needed,64)
assert(!noisy(.003,.93,false,false,2,false,false))
assert(!noisy(.04,.68,false,false,2,false,false))
assert(noisy(.04,.94,false,false,2,false,false))
assert(!quiet(.04,.99,false,true,2,false,true))
assert(!quiet(.15,.2,false,false,2,false,false))
assert(noisy.needed>=128)
const armed=modelGate()
let run=0
for(const p of [.658,.760,.708,.617,.482,.393,.533,.264]){
 run=armed(.04,p,true,false,2,false,false)?run+32:Math.max(0,run-64)
 assert(run<armed.needed,'short tonal burst triggered standby')
}
for(let i=0;i<2;i++)assert(armed(.04,.95,true,false,2,false,false))
assert.equal(armed.needed,64)
for(const word of ['嗯','好','停','不要'])assert(turnDelay(word,1300)<500)
assert(turnDelay('然后。',1300)>1300)
assert(turnDelay('现在几点？',1300)<1300)
assert(turnDelay('我想',500)<turnDelay('我想',2000))
const sample=up=>Float32Array.from({length:7200},(_,i)=>.12*Math.sin(2*Math.PI*i/16000*(i<3600?170:up?220:130)))
assert(tailPitch(sample(true),0)>1.16)
assert(tailPitch(sample(false),0)<.86)
assert.equal(tailPitch(new Float32Array(500),200),1)
assert(turnDelay('明天出发',1300,1.25)>turnDelay('明天出发',1300,.8))
console.log('PASS: adaptive floor, high-confidence short onset, echo rejection, pitch and sentence delays')
