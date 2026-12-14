'use strict'
// Untrusted artwork stays inside image resources. The app alone animates the face.
const character=(()=>{
 const tags=new Set('svg defs g path circle ellipse rect line polygon polyline linearGradient radialGradient stop title desc'.split(' '))
 const ns='http://www.w3.org/2000/svg'
 let portrait=''
 async function picture(text){
  if(typeof text!=='string'||!text.length||text.length>131072||/<!|<\?/.test(text))throw Error('请使用不含声明的纯 SVG 图形')
  const doc=new DOMParser().parseFromString(text,'image/svg+xml'),root=doc.documentElement
  if(root.localName!=='svg'||root.getAttribute('viewBox')!=='0 0 320 320'||doc.getElementsByTagName('*').length>1000)throw Error('SVG 画布需为 0 0 320 320，最多 1000 个元素')
  for(const el of doc.querySelectorAll('*')){
   if(el.namespaceURI!==ns||!tags.has(el.localName))throw Error('图形含不支持的元素 '+el.localName)
   for(const a of el.attributes){
    if(/^(on|style|href|src)|:/i.test(a.name)||(/url\s*\(/i.test(a.value)&&!/^url\(#[\w-]+\)$/.test(a.value)))throw Error('图形不能含脚本、样式表或外部链接')
   }
  }
  root.setAttribute('width','320');root.setAttribute('height','320')
  const src='data:image/svg+xml;charset=utf-8,'+encodeURIComponent(new XMLSerializer().serializeToString(root))
  const img=new Image()
  img.src=src
  await img.decode()
  return src
 }
 function anchor(values,x,y){
  if(!Array.isArray(values)||values.length!==3||!values.every(Number.isFinite))throw Error('五官坐标应为 [横坐标, 纵坐标, 缩放]')
  const [cx,cy,k]=values
  if(cx<0||cx>320||cy<0||cy>320||k<.25||k>2)throw Error('五官坐标或比例超出范围')
  return 'translate('+cx+' '+cy+') scale('+k+') translate('+(-x)+' '+(-y)+')'
 }
 async function prepare({rig,body,icon}){
  if(rig?.version!==1||typeof rig.name!=='string'||!rig.name.trim()||rig.name.length>32)throw Error('请检查 character.json 的名称和格式版本')
  return {name:rig.name,eyes:anchor(rig.eyes,160,137),mouth:anchor(rig.mouth,160,177),body:await picture(body),icon:await picture(icon)}
 }
 function apply(skin){
  const dog=$('puppy')
  if(skin)$('pSkin').setAttribute('href',skin.body)
  else $('pSkin').removeAttribute('href')
  dog.classList.toggle('custom',!!skin)
  for(const [id,transform] of [['pEyes',skin?.eyes],['pMouth',skin?.mouth],['pTear',skin?.eyes]]){
   if(transform)$(id).setAttribute('transform',transform)
   else $(id).removeAttribute('transform')
  }
  $('skinName').textContent=skin?.name||'默认小狗'
  portrait=skin?.icon||''
  $('skinPreview').src=document.querySelector('.mark').src=portrait||'/icon.svg'
  for(const el of document.querySelectorAll('.chatDog'))el.src=portrait||chatPortrait
 }
 async function run(work){
  const buttons=[$('importSkin'),$('resetSkin')]
  buttons.forEach(b=>b.disabled=true)
  try{await work()}catch(e){$('skinInfo').textContent='形象未更改。'+e.message}
  finally{buttons.forEach(b=>b.disabled=false)}
 }
 function init(){
  const picker=$('skinFiles')
  $('importSkin').onclick=()=>picker.click()
  picker.onchange=()=>{
   const files=Array.from(picker.files)
   picker.value=''
   if(!files.length)return
   run(async()=>{
    if(files.length!==3)throw Error('请同时选中 character.json、body.svg、icon.svg')
    async function read(name,max){
     const file=files.find(f=>f.name===name)
     if(!file||file.size>max)throw Error('找不到 '+name+' 或文件过大')
     return (await file.text()).trim()
    }
    const skin={rig:JSON.parse(await read('character.json',4096)),body:await read('body.svg',131072),icon:await read('icon.svg',131072)}
    const view=await prepare(skin)
    await api('character',{op:'save',skin})
    apply(view)
    $('skinInfo').textContent='已应用新形象。可继续导入，或恢复默认小狗。'
   })
  }
  $('resetSkin').onclick=()=>run(async()=>{
   await api('character',{op:'reset'})
   apply(null)
   $('skinInfo').textContent='已恢复默认小狗。'
  })
  return run(async()=>{
   const saved=await api('character',{op:'get'})
   if(saved)apply(await prepare(saved))
  })
 }
 return {init,get portrait(){return portrait}}
})()
