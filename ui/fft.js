'use strict'
// In-place radix-2 transform. Shared by the real-time denoiser and the embedding worker.
function fftPlan(n){
 const half=n/2,bits=Math.log2(n)
 const cos=Float64Array.from({length:half},(_,i)=>Math.cos(Math.PI*i/half))
 const sin=Float64Array.from({length:half},(_,i)=>-Math.sin(Math.PI*i/half))
 const reverse=Uint16Array.from({length:n},(_,i)=>{
  let v=0
  for(let b=0;b<bits;b++){v=(v<<1)|(i&1);i>>=1}
  return v
 })
 return (re,im,inverse=false)=>{
  for(let i=0;i<n;i++){
   const j=reverse[i]
   if(j>i){
    const r=re[i],s=im[i]
    re[i]=re[j];im[i]=im[j];re[j]=r;im[j]=s
   }
  }
  for(let step=1;step<n;step*=2){
   for(let start=0;start<n;start+=2*step){
    for(let j=0;j<step;j++){
     const a=start+j,b=a+step,k=j*half/step
     const w=inverse?-sin[k]:sin[k]
     const x=re[b]*cos[k]-im[b]*w,y=re[b]*w+im[b]*cos[k]
     re[b]=re[a]-x;im[b]=im[a]-y;re[a]+=x;im[a]+=y
    }
   }
  }
  if(inverse)for(let i=0;i<n;i++){re[i]/=n;im[i]/=n}
 }
}
