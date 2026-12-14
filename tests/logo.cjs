// Render our vector mark at the actual Windows shell sizes.
const fs=require('node:fs')
const {chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright')
;(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true})
 try{
  const page=await browser.newPage()
  const svg=fs.readFileSync('ui/icon.svg','utf8')
  const sizes=[16,24,32,48,64,128,256]
  const table=Buffer.alloc(6+sizes.length*16)
  table.writeUInt16LE(1,2);table.writeUInt16LE(sizes.length,4)
  const data=[table]
  let pos=table.length
  for(const [i,size] of sizes.entries()){
   const png=Buffer.from(await page.evaluate(async({svg,size})=>{
    const img=new Image()
    img.src='data:image/svg+xml;charset=utf-8,'+encodeURIComponent(svg)
    await img.decode()
    const canvas=document.createElement('canvas')
    canvas.width=canvas.height=size
    canvas.getContext('2d').drawImage(img,0,0,size,size)
    return canvas.toDataURL().split(',')[1]
   },{svg,size}),'base64')
   const off=6+i*16
   table[off]=table[off+1]=size%256
   table.writeUInt16LE(1,off+4);table.writeUInt16LE(32,off+6)
   table.writeUInt32LE(png.length,off+8);table.writeUInt32LE(pos,off+12)
   data.push(png);pos+=png.length
   if(size===256)fs.writeFileSync('docs/icon.png',png)
  }
  fs.writeFileSync('ui/icon.ico',Buffer.concat(data))
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
