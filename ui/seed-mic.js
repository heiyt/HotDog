// Fixed 48 kHz AudioContext. Keep decimator state across 128-sample render
// blocks and emit exactly one little-endian 16 kHz PCM packet every 20 ms.
class SeedMic extends AudioWorkletProcessor {
 constructor(options){
  super()
  if(options.processorOptions?.denoise)this.raw=new Float32Array(960)
  this.frame=new DataView(new ArrayBuffer(640))
  this.n=this.offset=this.phase=0
  this.history=new Float32Array(32)
  // Windowed sinc, 7 kHz cutoff. Filter before downsampling by three.
  this.taps=Float32Array.from({length:31},(_,i)=>{
   const x=i-15
   return (x?Math.sin(2*Math.PI*7000*x/48000)/(Math.PI*x):14000/48000)*
    (.54-.46*Math.cos(2*Math.PI*i/30))
  })
 }
 process(inputs){
  const a=inputs[0]?.[0]
  if(!a)return true
  if(this.raw){
   for(const sample of a){
    this.raw[this.n++]=sample
    if(this.n===960){
     this.port.postMessage(this.raw,[this.raw.buffer])
     this.raw=new Float32Array(960);this.n=0
    }
   }
   return true
  }
  for(const sample of a){
   this.history[this.offset]=sample
   this.offset=(this.offset+1)&31
   if(++this.phase<3)continue
   this.phase=0
   let y=0
   for(let i=0;i<31;i++)y+=this.history[(this.offset-1-i)&31]*this.taps[i]
   this.frame.setInt16(this.n*2,Math.max(-32768,Math.min(32767,Math.round(y*32768))),true)
   if(++this.n===320){
    const b=this.frame.buffer
    this.port.postMessage(b,[b])
    this.frame=new DataView(new ArrayBuffer(640));this.n=0
   }
  }
  return true
 }
}
registerProcessor('seed-mic',SeedMic)
