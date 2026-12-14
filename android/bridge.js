// Loaded only from the bundled Android assets. No local TCP port is opened.
(() => {
 let sequence=0
 const pending=new Map()
 // The Android connection stays in Rust. Drain events on microphone ticks
 // after session creation, so slow rendering cannot queue unlimited audio.
 window.hotdogDuplex=()=>{
  const id=++sequence
  let timer,active=true
  const channel={
   readyState:1,bufferedAmount:0,
   send(value){
    if(value==='close'){channel.close();return}
    const command=typeof value==='string'?value:btoa(String.fromCharCode(...new Uint8Array(value)))
    pump(command)
   },
   close(){
    if(!active)return
    active=false;channel.readyState=3;clearInterval(timer)
    try{window.HotDogAndroid.seed(id,'close')}catch{}
   }
  }
  function pump(command){
   if(!active)return
   try{
    const events=JSON.parse(window.HotDogAndroid.seed(id,command))
    for(const event of events){
     if(!active)return
     if(event.type==='ready')clearInterval(timer)
     const data=typeof event==='string'?Uint8Array.from(atob(event),c=>c.charCodeAt(0)).buffer:JSON.stringify(event)
     channel.onmessage?.({data})
    }
   }catch{channel.onerror?.()}
  }
  queueMicrotask(()=>{if(active){timer=setInterval(()=>pump(''),20);pump('start')}})
  return channel
 }
 window.hotdogResult=(id,ok,b64)=>{
  const callback=pending.get(id)
  if(callback)callback(ok,b64)
 }
 window.hotdogRequest=async(route,body,signal)=>{
  let value
  if(body instanceof Blob){
   const bytes=new Uint8Array(await body.arrayBuffer())
   let s=''
   for(let i=0;i<bytes.length;i+=8192)s+=String.fromCharCode(...bytes.subarray(i,i+8192))
   value=btoa(s)
  }else value=JSON.stringify(body)
  return new Promise((resolve,reject)=>{
   const id=++sequence
   const clear=()=>{pending.delete(id);signal?.removeEventListener('abort',abort)}
   const abort=()=>{clear();reject(new DOMException('已停止','AbortError'))}
   if(signal?.aborted)return abort()
   signal?.addEventListener('abort',abort)
   pending.set(id,(ok,b64)=>{
    clear()
    try{
     const bytes=Uint8Array.from(atob(b64),c=>c.charCodeAt(0))
     if(!ok)throw Error(new TextDecoder().decode(bytes))
     resolve(route==='tts'?new Blob([bytes],{type:'audio/mpeg'}):JSON.parse(new TextDecoder().decode(bytes)))
    }catch(e){reject(e)}
   })
   try{window.HotDogAndroid.post(id,route,value)}catch(e){clear();reject(e)}
  })
 }
})();
