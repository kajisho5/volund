// The plugin on the audio thread: the same Rust code the plugin is built from, compiled to WebAssembly.
// Where WebAssembly is switched off, plain.js (the same code as ordinary JavaScript) is loaded first
registerProcessor('blade',class extends AudioWorkletProcessor{
 constructor(o){super();const{code,values}=o.processorOptions;
  this.x=code?new WebAssembly.Instance(new WebAssembly.Module(code),{}).exports:globalThis.PLAIN();
  this.x.v_start(sampleRate);values.forEach((v,i)=>this.x.v_turn(i,v));this.at=this.x.v_sound();this.n=0;this.on=true;
  this.heard=[0,1,2,3].map(()=>new Float32Array(1024));
  this.port.onmessage=e=>{const[k,a,b]=e.data;if(k=='turn')this.x.v_turn(a,b);else if(k=='end')this.on=false}}
 process([from],[to]){const N=to[0].length,L=from[0],m=new Float32Array(this.x.memory.buffer,this.at,4096*4);
  for(let i=0;i<N;i++){m[i]=L?L[i]*.5:0;m[4096+i]=L?(from[1]||L)[i]*.5:0}
  this.x.v_run(N);
  for(let i=0;i<N;i++){const l=m[8192+i],r=m[12288+i];to[0][i]=l*.8;if(to[1])to[1][i]=r*.8}
  for(let c=0;c<4;c++)this.heard[c].set(m.subarray(4096*c,4096*c+N),this.n);this.n+=N;
  if(this.n+N>1024){this.port.postMessage([this.n,...this.heard]);this.n=0}
  return this.on}});
// One of the six synths, also VOLUND's Rust code. It plays by itself, with or without the song
registerProcessor('synth',class extends AudioWorkletProcessor{
 constructor(o){super();const{code,which,values}=o.processorOptions;
  this.x=code?new WebAssembly.Instance(new WebAssembly.Module(code),{}).exports:globalThis.PLAIN();this.at=this.x.v_sound();
  this.pick(which,values);this.on=true;this.now=0;this.todo=[];this.born={};this.live=new Set();this.fade=1;this.next=null;this.quiet=1e9;this.n=0;this.heard=[0,1].map(()=>new Float32Array(1024));
  this.port.onmessage=e=>{const[k,a,b]=e.data;
   if(k=='note'){if(b>0){this.born[a]=this.now;this.press(a,b)}else{
     // a quick tap still sounds: the key stays down for at least 90 ms
     const wait=(this.born[a]??-1e9)+.09*sampleRate-this.now;if(wait>0)this.add([[this.now+wait,a,0]]);else this.press(a,0)}}
   else if(k=='phrase'){this.hush();this.port.postMessage(['on']);this.add(a.map(([t,key,f])=>[this.now+t*sampleRate,key,f]).concat([[this.now+b*sampleRate,-1,0]]))}
   else if(k=='hush')this.hush();else if(k=='turn'){if(this.next)this.next[1][a]=b;else this.x.s_turn(a,b)}
   else if(k=='pick'){this.hush();this.next=[a,b]}else if(k=='end')this.on=false}}
 pick(which,values){this.x.s_start(which,sampleRate);values.forEach((v,i)=>this.x.s_turn(i,v))}
 press(key,f){f>0?this.live.add(key):this.live.delete(key);this.x.s_note(key,f);this.quiet=0}
 add(list){this.todo=this.todo.concat(list).sort((a,b)=>a[0]-b[0])}
 hush(){this.todo=[];for(const k of this.live)this.x.s_note(k,0);this.live.clear();this.port.postMessage(['still'])}
 process(_,[to]){const N=to[0].length;
  while(this.todo.length&&this.todo[0][0]<this.now+N){const[,k,f]=this.todo.shift();if(k<0)this.port.postMessage(['done']);else{this.press(k,f);this.port.postMessage(['lit',k,f])}}
  this.now+=N;const m=new Float32Array(this.x.memory.buffer,this.at,4096*4);
  if(this.quiet<sampleRate*.5||this.next){this.x.s_run(N);let top=0;
   for(let i=0;i<N;i++){this.fade+=((this.next?0:1)-this.fade)*(this.next?.004:.02);
    for(let c=0;c<2;c++){let v=m[4096*(2+c)+i]*this.fade;const a=v<0?-v:v;if(a>top)top=a;if(a>.7)v=(v<0?-1:1)*(.7+.3*Math.tanh((a-.7)/.3));this.heard[c][this.n+i]=v;(to[c]||to[0])[i]=v}}
   this.quiet=top>2e-5?0:this.quiet+N;this.n+=N;
   if(this.n+N>1024){this.port.postMessage([this.n,...this.heard]);this.n=0}
   if(this.next&&this.fade<.002){const[w,v]=this.next;this.next=null;this.pick(w,v)}}
  return this.on}});
