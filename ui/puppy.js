'use strict'
// Both tabs share one puppy so SVG references and animation state stay unique.
const puppy=(()=>{
 const get=id=>document.getElementById(id),dog=get('puppy')
 const still=matchMedia('(prefers-reduced-motion: reduce)')
 const looks={
  calm:['Round','Round',0,0], bored:['Dull','Dull',-4,4],
  listen:['Round','Round',5,-6], happy:['Smile','Smile',-3,-3],
  sad:['Sad','Sad',-6,6], surprised:['Big','Big',0,-11],
  angry:['Grumpy','Grumpy',0,9], playful:['Round','Wink',7,-4],
  sweet:['Sweet','Sweet',-6,-4], sleepy:['Closed','Closed',6,5],
  comfort:['Closed','Closed',-4,0], thinking:['Round','Round',8,-5],
  blink:['Wink','Round',-5,-3], neutral:['Round','Round',0,0]
 }
 let frame=0,boredTimer,level=0
 function mouth(open){
  level=open
  if(typeof jawOutput==='function')jawOutput(open)
  const jaw=get('pJaw'),tongue=get('pTongue')
  if(open<.05){
   jaw.removeAttribute('d');tongue.removeAttribute('d')
   return
  }
  const rounded=dog.dataset.look==='surprised'
  const w=(rounded?10:14)+open*4,h=6+open*20
  const x=160-w,r=160+w,b=177+h
  jaw.setAttribute('d',`M${x} 177 Q151 184 160 175 Q169 184 ${r} 177 C${r} ${b+9} ${x} ${b+9} ${x} 177Z`)
  const t=w*.67,y=177+h*.77
  tongue.setAttribute('d',`M${160-t} ${y} Q160 ${y-h*.45} ${160+t} ${y} Q160 ${y+Math.min(13,h*.45)} ${160-t} ${y}`)
 }
 function pose(name,intensity=55){
  if(!Object.hasOwn(looks,name))name='calm'
  const [left,right,tilt,dy]=looks[name],strength=Math.min(1,Math.max(0,intensity/100))
  dog.dataset.look=name
  dog.style.setProperty('--tilt',tilt*(.75+.45*strength)+'deg')
  dog.style.setProperty('--wag',Math.round(950-610*strength)+'ms')
  dog.style.setProperty('--blush',String(name==='sweet'||name==='happy' ? .66+.34*strength:.54))
  dog.setAttribute('aria-label','热狗 · '+({calm:'安静休息',bored:'发呆',listen:'认真听'}[name]||moods[name]||'平静'))
  for(const [side,eye] of [['L',left],['R',right]]){
   const el=get('pEye'+side)
   el.setAttribute('href','#p'+eye+'Eye')
   el.setAttribute('transform',name==='angry'&&side==='R'?'scale(-1 1)':name==='thinking'?'translate(-4 -5)':'translate(0 0)')
  }
  const slope=name==='sad'||name==='comfort'?-9:name==='angry'?12:0
  get('pBrowL').setAttribute('d',`M103 ${108+dy-slope/2} Q111 ${102+dy} 122 ${106+dy+slope/2}`)
  const offset=dy+(name==='thinking'?11:0)
  get('pBrowR').setAttribute('d',`M198 ${106+offset+slope/2} Q209 ${102+offset} 217 ${108+offset-slope/2}`)
  get('pSmile').setAttribute('d',name==='sad'||name==='angry'?'M143 181Q160 169 177 181':name==='surprised'?'M149 177Q160 173 171 177':'M140 175Q150 186 160 175Q170 186 180 175')
 }
 function rest(phase,waiting,greeting){
  cancelAnimationFrame(frame);clearTimeout(boredTimer)
  mouth(0)
  if(!voice||document.hidden||$('panel').open){pose('calm');return}
  if(greeting){pose('happy',85);return}
  if(phase==='ask'||phase==='tts'){pose('thinking');return}
  if(phase==='record'||phase==='asr'){pose('listen');return}
  pose('calm')
  if(still.matches)return
  const drift=()=>{
   pose('bored')
   boredTimer=setTimeout(()=>{pose('calm');boredTimer=setTimeout(drift,9500)},3600)
  }
  boredTimer=setTimeout(drift,waiting?4600:8000)
 }
 // Decode on a separate path. This never reroutes or delays the audio element.
 async function envelope(blob,onDecoded){
  if(!window.OfflineAudioContext||blob.size>8*1024*1024)return null
  const decoder=new OfflineAudioContext(1,1,16000)
  const buffer=await decoder.decodeAudioData(await blob.arrayBuffer())
  const pcm=buffer.getChannelData(0),size=Math.round(buffer.sampleRate/30)
  onDecoded(pcm)
  const values=new Float32Array(Math.ceil(pcm.length/size))
  let peak=.015
  for(let i=0;i<values.length;i++){
   let sum=0
   const end=Math.min(pcm.length,(i+1)*size)
   for(let j=i*size;j<end;j++)sum+=pcm[j]*pcm[j]
   values[i]=Math.sqrt(sum/size);peak=Math.max(peak,values[i])
  }
  return t=>{
   const rms=values[Math.floor(t*30)]||0
   return Math.min(1,Math.sqrt(Math.max(0,rms/peak-.025))*1.25)
  }
 }
 function talk(mood,intensity,audio,blob,utter,owner,analyser){
  clearTimeout(boredTimer);cancelAnimationFrame(frame)
  pose(mood,intensity)
  let read,origin=performance.now(),last=0
  if(blob)envelope(blob,pcm=>{
   if(owner&&audio&&!audio.paused&&!audio.ended)owner.reference={audio,pcm}
  }).then(fn=>{read=fn}).catch(()=>{})
  if(still.matches){mouth(.34);return}
  if(analyser){
   const samples=new Float32Array(analyser.fftSize)
   read=()=>{
    analyser.getFloatTimeDomainData(samples)
    let sum=0
    for(const sample of samples)sum+=sample*sample
    return Math.min(1,Math.sqrt(sum/samples.length)*12)
   }
  }
  if(utter)utter.onboundary=()=>{origin=performance.now()}
  function step(now){
   if(now-last>=30){
    last=now
    const t=audio?audio.currentTime:(now-origin)/1000
    const simulated=(.5+.49*Math.sin(t*27))*(.77+.22*Math.sin(t*11))
    const open=audio?.paused?0:read?read(t):simulated
    mouth(open<.04?0:level*.32+open*.68)
   }
   frame=requestAnimationFrame(step)
  }
  frame=requestAnimationFrame(step)
 }
 return {rest,talk}
})()
