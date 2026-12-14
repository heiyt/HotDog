// Kaldi-compatible 80-bin filterbank, mono 16 kHz, 25 ms frames.
const windowFn=Float64Array.from({length:400},(_,i)=>(.5-.5*Math.cos(2*Math.PI*i/399))**.85)
const mel=hz=>Math.log1p(hz/700)
const banks=Array.from({length:80},(_,i)=>{
 const bins=[]
 for(let j=0;j<256;j++){
  const x=81*(mel(j*16000/512)-mel(20))/(mel(8000)-mel(20))
  const w=1-Math.abs(x-i-1)
  if(w>0)bins.push([j,w])
 }
 return bins
})
const transform=fftPlan(512)
function features(pcm,normalize=true){
 const t=1+Math.floor((pcm.length-400)/160)
 const data=new Float32Array(t*80),means=new Float64Array(80)
 const re=new Float64Array(512),im=new Float64Array(512)
 for(let n=0;n<t;n++){
  const base=n*160
  re.fill(0);im.fill(0)
  let mean=0
  for(let i=0;i<400;i++)mean+=pcm[base+i]/400
  for(let i=0;i<400;i++){
   re[i]=windowFn[i]*(pcm[base+i]-mean-.97*(pcm[base+Math.max(i-1,0)]-mean))
  }
  transform(re,im)
  for(let i=0;i<256;i++)re[i]=re[i]**2+im[i]**2
  for(let i=0;i<80;i++){
   let sum=0
   for(const [bin,w] of banks[i])sum+=re[bin]*w
   data[n*80+i]=Math.log(Math.max(1.1920929e-7,sum))
   means[i]+=data[n*80+i]/t
  }
 }
 if(normalize)for(let i=0;i<data.length;i++)data[i]-=means[i%80]
 return new ort.Tensor('float32',data,[1,t,80])
}
