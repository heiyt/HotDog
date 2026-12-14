'use strict'
const el=id=>document.getElementById(id)
const token=document.querySelector('meta[name=hotdog-token]').content
const send=(path,body,signal)=>fetch(path,{method:'POST',headers:{'X-HotDog':token,'Content-Type':'application/json'},body:JSON.stringify(body),signal})
const output=el('result')
el('url').oninput=()=>{el('key').value=''}
el('form').oninput=()=>{output.textContent='等待测试'}
let busy=false
el('form').onsubmit=async e=>{
 e.preventDefault()
 if(busy)return
 const payload={url:el('url').value.trim(),model:el('model').value.trim(),key:el('key').value.trim().replace(/^Bearer\s+/i,'')}
 const controls=document.querySelectorAll('input,button')
 busy=true;controls.forEach(c=>c.disabled=true)
 const started=performance.now(),controller=new AbortController()
 const update=()=>{output.textContent='正在识别 · '+Math.floor((performance.now()-started)/1000)+' 秒'}
 update()
 const timer=setInterval(update,1000),limit=setTimeout(()=>controller.abort(),38000)
 try{
  const r=await send('/check',payload,controller.signal)
  const d=await r.json()
  if(!r.ok)throw Error(d.error)
  output.textContent='耗时 '+(d.elapsedMs/1000).toFixed(2)+' 秒，识别为「'+d.text+'」。'+
   (d.elapsedMs>d.shortLimit*1000?'已超过正式版普通录音等待上限。':d.elapsedMs>5000?'响应较慢，可选择其他模型再试。':'')
 }catch(e){
  output.textContent=controller.signal.aborted?'测试超时':e.name==='TypeError'?'测试服务已退出，请重新打开。':e.message
 }finally{
  clearInterval(timer);clearTimeout(limit)
  busy=false;controls.forEach(c=>c.disabled=false)
 }
}
el('exit').onclick=async()=>{
 el('key').value=''
 await send('/exit',{}).catch(()=>{})
 el('form').hidden=true;output.textContent='已退出，可以关闭窗口了。'
}
window.addEventListener('pagehide',()=>{el('key').value=''})
