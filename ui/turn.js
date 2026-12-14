'use strict'

// Only analyse voiced windows. A rising tail is weak evidence in tonal speech.
function tailPitch(pcm,silence){
 const end=pcm.length-Math.floor(silence*16)
 const pitch=[]
 for(let i=Math.max(0,end-7200);i+640<=end;i+=480){
  let energy=0
  for(let j=i;j<i+400;j++)energy+=pcm[j]**2
  if(energy<.0016)continue
  let best=.62,period=0
  for(let lag=44;lag<=220;lag+=2){
   let cross=0,other=0
   for(let j=i;j<i+400;j+=2){
    cross+=pcm[j]*pcm[j+lag];other+=pcm[j+lag]**2
   }
   const score=cross/Math.sqrt(energy*.5*other+1e-12)
   if(score>best+.015){best=score;period=lag}
  }
  if(period)pitch.push(16000/period)
 }
 if(pitch.length<5)return 1
 const median=a=>a.sort((a,b)=>a-b)[1]
 return median(pitch.slice(-3))/median(pitch.slice(0,3))
}
function turnDelay(text,pause,pitch=1){
 const t=normalizeWord(text)
 if(/^(嗯+|好|好的|行|对|停|暂停|停下|别说了|不用了|不要|再见)$/.test(t))return Math.min(480,pause)
 const hanging=/(然后|但是|还有|比如|就是|或者|以及|我想|能不能|帮我|请问|我觉得|因为|如果|那个|呃|我要|我想要|就是想)$/.test(t)
 if(hanging||/[，,、：:…]$/.test(text))return Math.min(3800,pause+650)
 if(/[?!？！]$/.test(text)||/(吗|行不行|对不对|怎么样|多少|几点了|可以了)$/.test(t))return Math.round(pause*.62)
 const factor=pitch>1.16?1.18:pitch<.86 ? .8:1
 return Math.min(3600,Math.round(pause*factor*(/[。.]$/.test(text) ? .82:1)))
}

// Own the model request and every audio segment under one cancellation token.
// Pause dispatch when the mic picks up a possible correction before playback.
function voiceOutput(owner,id,key,text,signal){
 let resume,hold,latest,finished=false,busy=false,offset=0,broken=null,started=false
 let timer,failed,ready=null
 const valid=()=>id===serial&&session===owner&&!signal.aborted
 const out={id,key,text,spoken:'',
  pause(){
   if(!hold)hold=new Promise(resolve=>{resume=resolve})
  },
  release(){
   if(!hold)return false
   resume();hold=resume=null
   if(valid()){status(busy?'tts':'ask');pump()}
   return true
  },
  async wait(){while(hold&&valid())await hold},
  started(line){started=true;out.spoken+=line},
  ended(error){
   busy=false
   if(!valid())return
   if(error){broken=error;ready=null}
   if(!hold)status('ask')
   pump()
  },
  complete(d,error){
   clearTimeout(timer)
   finished=true;failed=error
   if(d)latest=d.messages.at(-1)
   pump()
  }
 }
 signal.addEventListener('abort',()=>{clearTimeout(timer);resume?.()},{once:true})
 owner.output=out
 voiceStatus()
 async function poll(){
  if(!valid()||finished)return
  try{
   const {preview}=await api('progress',{id:key},signal)
   if(!valid()||finished)return
   if(preview){latest=preview;pump()}
  }catch{return} // Final JSON still works if the progress request fails.
  if(valid()&&!finished)timer=setTimeout(poll,110)
 }
 function pump(){
  if(!valid()||hold)return
  if(!failed&&!broken&&latest&&!ready&&latest.text.length>offset){
   const segment={...latest,text:latest.text.slice(offset).trim()}
   offset=latest.text.length
   if(segment.text){
    ready={segment}
    // At most one segment of lookahead, even if synthesis is slow.
    if(data.services.tts.url)ready.audio=api('tts',{text:segment.text,mood:segment.mood,intensity:segment.intensity,expressive:data.expressive},signal)
     .then(blob=>({blob}),error=>({error}))
   }
  }
  if(busy)return
  if(ready&&!failed&&!broken){
   const {segment,audio}=ready;ready=null;busy=true
   speak(segment,null,{out,prefetched:audio})
   return
  }
  if(!finished)return
  owner.output=null
  owner.listen(true,started)
  if(failed||broken)err(Error((failed?'回答失败':'朗读失败')+'，仍在听。'+(failed||broken).message))
 }
 if(data.services.chat.url)timer=setTimeout(poll,75)
 return out
}
