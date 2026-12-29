// Puts the page together: one song, one set of lines, one real plugin and the parts, all on one clock
{
const $=i=>document.getElementById(i),all=q=>[...document.querySelectorAll(q)],root=document.documentElement,clamp=(x,a=0,b=1)=>Math.min(b,Math.max(a,x)),smooth=x=>x*x*(3-2*x);
const calm=matchMedia('(prefers-reduced-motion:reduce)'),keep=(k,v)=>{try{if(v===undefined)return localStorage.getItem(k);localStorage.setItem(k,v)}catch{return null}};
// English and Japanese are two pages with addresses of their own. build.js has put the words in
const L=root.lang=='ja'?1:0;
let night=keep('volund-theme')!='light',x=null,file=0,open=100;
const say=k=>SAYS[k][L];

// ---- Words
function words(){
  $('mode').textContent=say(night?'light':'dark');
  $('menu').querySelector('ul').innerHTML=PLACES.map(p=>`<li><a href="#${p[0]}">${p[1+L]}</a></li>`).join('');$('mode2').textContent=$('mode').textContent;
  told();strings.forEach((s,k)=>{s.name.textContent=SAYS.knobs[2*k+L];s.e.setAttribute('aria-label',SAYS.knobs[2*k+L])});playing();figures();show();for(const p of pieces)if(p.e){p.cv.setAttribute('aria-label',p.e.name[L]+'. '+say('part'))}}
const figures=()=>{for(const i of all('[data-fig]'))i.src=`/figures/${i.dataset.fig}-${L?'ja':'en'}-${night?'dark':'light'}.svg`};
// the other language opens at the same place
for(const k of['lang','lang2'])$(k).addEventListener('click',e=>{let id='';for(const s of all('main>section[id]'))if(s.getBoundingClientRect().top<innerHeight*.5)id=s.id;if(id&&id!='top')e.currentTarget.hash=id});
const theme=on=>{night=on;root.toggleAttribute('data-night',on);$('mode').textContent=say(on?'light':'dark');figures();for(const p of pieces)p.stale=true};
$('mode').onclick=()=>{keep('volund-theme',night?'light':'dark');theme(!night);$('mode2').textContent=$('mode').textContent};
// The list of everything on the page, from anywhere on it. The section on the screen is marked
{const m=$('menu'),links=()=>[...m.querySelectorAll('li a')];
 $('list').onclick=()=>{let here=null;for(const a of links())if(document.querySelector(a.hash).getBoundingClientRect().top<innerHeight*.5)here=a;for(const a of links())a===here?a.setAttribute('aria-current','true'):a.removeAttribute('aria-current');m.showModal()};
 $('shut').onclick=()=>m.close();m.addEventListener('click',e=>{const a=e.target.closest('ul a');if(!a)return;e.preventDefault();m.close();document.querySelector(a.hash).scrollIntoView({behavior:'instant'})});
 $('mode2').onclick=()=>$('mode').click()}

// ---- The song. Before Play it is computed silently here; after Play the same file runs on the audio thread, through the plugin
let song,play=null,box=null,est=0,sound=0;const RATE=48000,LEFT=new Float32Array(32),RIGHT=new Float32Array(32),mine=Array(Song.NP).fill(null);
let tune=0,base=0;const make=T=>{const s=new Song(RATE,0,tune);s.N0=Math.round(base*RATE/32)*32;mine.forEach((v,n)=>s.set(n,v));s.reset(T);s.col=column;s.swapped=t=>base=t;return s};
// The lines listen to the synth too. On its own it takes the place of the silent song
const column=(n,a)=>{if(SY.hot>0)SY.draw(a,!!play?.on);Lines.column(n,a)};
const memory=()=>new Float32Array(x.memory.buffer,sound,4096*4);
function quiet(dt){const to=song.N/song.rate+dt;let n=0;while(song.N/song.rate<to&&n<4064){song.block(LEFT,RIGHT,0);if(x){const m=memory();for(let i=0;i<32;i++){m[n+i]=LEFT[i]*.5;m[4096+n+i]=RIGHT[i]*.5}}n+=32}if(x&&n){x.v_run(n);if(SY.hot<=0)x.v_hear(n,RATE)}}
const tell=(k,a,b)=>{play?.tell([k,a,b]);if(!play?.on){if(k=='set')song.set(a,b);else if(k=='key')song.key(a)}};
const put=(n,v)=>{mine[n]=v;tell('set',n,v)};
const clock=dt=>{if(play?.on){const m=play.T+play.ctx.currentTime-play.at-Math.max(play.ctx.outputLatency||play.ctx.baseLatency||0,.03);if(Math.abs(m-est)>.25)est=m;else{est+=dt;est+=(m-est)*.06}return est}if(!calm.matches)quiet(dt);return est=song.N/song.rate-1.5/60};
const playing=()=>{for(const b of all('.play')){b.textContent=say(play?'stop':'play');b.setAttribute('aria-pressed',!!play)}all('.songs button').forEach((b,n)=>b.setAttribute('aria-checked',n==tune))};
const Ctx=window.AudioContext||window.webkitAudioContext;
// The context is made before the first touch, asleep, with all of its code loaded, so that the first key sounds at once
function context(){if(!Ctx)throw Error('no audio');try{if(navigator.audioSession)navigator.audioSession.type='playback'}catch{}return box||(box=new Ctx({latencyHint:'interactive'}))}
const files=async()=>{const ctx=context();await ready;return ctx.files||(ctx.files=(async()=>{if(!CODE_OF_VOLUND)await ctx.audioWorklet.addModule('/plain.js');await ctx.audioWorklet.addModule('/synth.js');await ctx.audioWorklet.addModule('/blade.js')})().catch(e=>{ctx.files=null;throw e}))};
async function begin(){
  SY.hush();const ctx=context(),woke=ctx.resume(),p={ctx,on:false,T:0,at:0,tell(){},turn(){}};play=p;playing();
  await Promise.race([woke,new Promise((_,no)=>setTimeout(()=>no(Error('blocked')),4000))]);await files();if(play!==p)return;
  const s=new AudioWorkletNode(ctx,'song',{numberOfInputs:0,outputChannelCount:[2],processorOptions:{T:Math.max(0,est),N0:base,tune,mine:[...mine]}}),b=new AudioWorkletNode(ctx,'blade',{outputChannelCount:[2],processorOptions:{code:CODE_OF_VOLUND,values:[...values()]}});
  p.out=ctx.createGain();s.connect(b).connect(p.out).connect(ctx.destination);p.tell=m=>s.port.postMessage(m);p.turn=(i,v)=>b.port.postMessage(['turn',i,v]);
  s.port.onmessage=e=>{if(play!==p)return;const[k,a,c]=e.data;if(k=='at'){p.at=a;p.T=c;p.on=true}else if(k=='base')base=a;else column(k,a)};
  b.port.onmessage=e=>{if(play!==p||document.hidden)return;const[n,...c]=e.data,m=memory();c.forEach((a,i)=>m.set(a.subarray(0,n),4096*i));x.v_hear(n,ctx.sampleRate)};
  p.end=()=>{s.port.postMessage(['end']);b.port.postMessage(['end']);s.disconnect();b.disconnect()}}
function halt(){const p=play;play=null;playing();song=make(Math.max(0,est));if(p?.out){p.out.gain.setTargetAtTime(0,p.ctx.currentTime,.02);setTimeout(()=>{p.end?.();p.out.disconnect()},140)}}
const start=()=>begin().catch(e=>{console.error(e);halt();const t=document.querySelector('[data-t=lead]');t.textContent=say('nosound')});
for(const b of all('.play'))b.onclick=()=>play?halt():start();
// Another song starts from its first bar. Choosing one also plays it
function choose(n){tune=(n+Song.TUNES.length)%Song.TUNES.length;if(play)play.tell(['tune',tune]);else{base=Math.max(0,est);song=make(base);start()}playing()}
Song.TUNES.forEach((t,n)=>{const b=document.createElement('button');b.type='button';b.setAttribute('role','radio');b.innerHTML=`<b>${t.name}</b><i>${t.bpm} BPM</i>`;b.onclick=()=>choose(n);document.querySelector('.songs').append(b)});
for(const b of all('.next'))b.onclick=()=>choose(tune+1);
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&play&&play.ctx.state!='running')play.ctx.resume()});

// ---- The lines. Each section names its shape; between two sections the shape is on its way from one to the other
const scenes=all('[data-scene]'),state={f:0,places:[],val:.25,lev:[.75,.75,.75,.75],track:[-.8,.6],brk:1,ptr:[0,0,0],ink:[1,1,1],rise:calm.matches?1:0,tall:1,lift:0},behind=document.querySelector('v-behind'),M=[76,77,78,79];let tops=[],vh=1,vw=1,seen=0,tall=0,lines=false,span=[0,0],under_=0;
const phone=()=>vw<=1000||vw<vh;
function lay(){vw=root.clientWidth;const c=behind.canvas;vh=state.tall=c.clientHeight-600;Lines.size();const a=vw/vh,p=phone(),g=Lines.grow;tall=innerHeight;
  // where each shape stands: x, y, size, strength. 1 is half the height of the screen
  const at=[[0,p?.24:.10,a*(p?.70:.90)*g,1],[0,p?.10:-.02,.6,1],p?[0,.02,Math.min(.6,a*.76),1]:[a*.38,-.03,.64,1],[0,p?-.42:-.34,1,.9],p?[0,0,a*.47,1]:[-a*.36,0,a*.25,1],p?[0,-.06,a*.80,1]:[a*.42,0,.74,1],p?[0,-.02,a*.92,1]:[a*.36,0,.84,1],[0,p?.40:.34,p?.30:.42,1],[0,0,1.02,.5]];
  state.places=scenes.map(e=>[+e.dataset.scene,...at[+e.dataset.scene]||[0,0,1,0]]);
  scenes.forEach((e,n)=>{if(e.dataset.scene==9)state.places[n]=[8,0,0,1.02,0];if('far' in e.dataset)state.places[n]=[3,0,p?-.70:-.72,1,.30];if('low' in e.dataset){state.places[n]=[1,0,0,p?.42:.5,1];under_=n}});state.places[scenes.length-1]=[0,0,p?.16:.12,a*(p?.70:.92)*g,1];behind.measure();
  tops=scenes.map(e=>e.getBoundingClientRect().top+scrollY);const k=scenes.findIndex(e=>e.dataset.scene==2);span=[tops[k],tops[k]+scenes[k].offsetHeight];
  const K=at[2],r=K[2]*vh/2,b=$('knob');Object.assign(b.style,{left:vw/2+K[0]*vh/2-r+'px',top:vh/2-K[1]*vh/2-r+'px',width:2*r+'px',height:2*r+'px'});b.style.setProperty('--r',r+'px');
  // the circles move between the heading and the text on a phone, and over most of the screen on a computer
  const mix=$('mixer').firstElementChild,[head,text]=mix.children,high=p?head.offsetTop+head.offsetHeight+46:tall*.20,low=p?Math.max(high+90,text.offsetTop-100):tall*.76;state.track=[1-2*low/vh,1-2*high/vh];
  strings.forEach((s,k)=>{Object.assign(s.e.style,{left:vw/2+(at[4][0]+(k-1.5)*at[4][2])*vh/2+'px',top:high+'px',height:low-high+'px'});s.long=low-high;s.high=high;s.was=-1});under()}
// What stands still is placed on the rail, and what goes with the page is placed by where it is. `ahead` is what an iPhone has not told us yet
function scenery(T,dt,now){const at=behind.place(now),y=scrollY+at.ahead;let f=0;state.lift=at.lift;
  {const b=behind.spot($('board')),low=b.y+b.height+at.lift;state.places[under_][2]=(vh/2-low)/(vh/2)-(phone()?.30:.36)}
  if(state.rise<1)state.rise=Math.min(1,state.rise+dt/1.7);for(let n=1;n<tops.length;n++)f+=clamp((tall*.96-(tops[n]-y))/(tall*.72));
  if(Math.abs(f-seen)>1.4)seen=f-Math.sign(f-seen)*1.2;seen+=(f-seen)*(calm.matches?1:1-Math.exp(-dt/.14));if(Math.abs(f-seen)<.0005)seen=f;state.f=seen;
  const near=n=>Math.max(0,...scenes.map((e,i)=>+e.dataset.scene==n&&i<scenes.length-1?1-Math.abs(seen-i)*2.6:0));
  // on a phone the heading passes over the same place, so the numbers wait until it has stopped
  const still=n=>!phone()||scenes.some(e=>+e.dataset.scene==n&&Math.abs(e.firstElementChild.getBoundingClientRect().top)<vh*.1);
  $('knob').classList.toggle('on',near(2)>.3&&still(2));$('strings').classList.toggle('on',near(4)>.3&&still(4));demo(dt,near(4)>.9&&still(4));root.classList.toggle('down',y>vh*.5);
  // until it is touched, the knob is wound up by scrolling
  if(x&&!touched.drive&&!calm.matches){const u=clamp((y-span[0]+tall*.3)/(span[1]-span[0])),v=near(2)>0?.25+.42*Math.sin(Math.PI*smooth(u)):.25;if(Math.abs(values()[3]-v)>.0005){x.w_use(0);x.w_set(3,v);turned()}}
  const v=x?values()[3]:.25;state.val+=(v-state.val)*(1-Math.exp(-dt/.05));const t=(state.val*24).toFixed(1),b=$('knob').firstChild;if(b.textContent!=t){b.textContent=t;b.style.fontWeight=Math.round(240+state.val*520);$('knob').setAttribute('aria-valuenow',t);$('knob').setAttribute('aria-valuetext',t+' dB')}
  const a=Lines.col(Math.floor(T*60));for(let k=0;k<4;k++){const v=mine[M[k]]??(a?a[Song.ROWS+64+M[k]]/255:.75);state.lev[k]+=(v-state.lev[k])*(1-Math.exp(-dt/.05));strings[k].show(state.lev[k])}
  const c=scenes.findIndex(e=>e.dataset.scene==7),u=clamp((y-tops[c])/(scenes[c].offsetHeight-tall)),brk=1-smooth(clamp((u-.42)/.4));state.brk+=(brk-state.brk)*(calm.matches?1:1-Math.exp(-dt/.10));if(Math.abs(brk-state.brk)<.0005)state.brk=brk;
  const p=state.ptr;p[2]+=((finger||hover?pull:0)-p[2])*(1-Math.exp(-dt/.18));if(p[2]<.002)p[2]=0;p[0]+=(aim[0]-p[0])*(1-Math.exp(-dt/.05));p[1]+=(aim[1]+at.rail/(vh/2)-p[1])*(1-Math.exp(-dt/.05));
  const ink=night?.955:.045;for(let k=0;k<3;k++)state.ink[k]+=(ink-state.ink[k])*(1-Math.exp(-dt/.10));Lines.draw(T,dt,state)}
// The lines part around the pointer. Held down on the first screen, it closes and opens the filter of the song
let aim=[0,0],hover=false,pull=.55;const touched={};
const point=e=>{aim=[(e.clientX-vw/2)/(vh/2),(vh/2-e.clientY)/(vh/2)]};
addEventListener('pointermove',e=>{if(e.pointerType=='mouse'){point(e);hover=!e.target.closest?.('.piece,.field,.fit,.code,.hand,figure,#synths')}},{passive:true});document.addEventListener('pointerleave',()=>hover=false);
{const h=$('top');let id=null;h.style.touchAction='pan-y';h.addEventListener('pointerdown',e=>{if(e.target.closest('a,button')||e.button)return;id=e.pointerId;point(e);state.ptr[0]=aim[0];state.ptr[1]=aim[1];pull=1;hover=true});
 addEventListener('pointermove',e=>{if(e.pointerId!==id)return;point(e);put(0,.30+.70*clamp(e.clientX/vw));put(1,.15+.4*clamp(1-e.clientY/vh))});
 for(const n of['pointerup','pointercancel'])addEventListener(n,e=>{if(e.pointerId!==id)return;id=null;pull=.55;hover=e.pointerType=='mouse';put(0,null);put(1,null)})}

// ---- Two parts made of the lines themselves: the knob and the four strings
const touch_=k=>{touched[k]=true;$('reset').hidden=false};
// both change the song, so letting go of them starts it. A browser lets sound begin when a finger is lifted, not when it lands
const hearit=()=>{if(!play)start()};
// Until someone touches the mixer, the circles show what they do: each goes down and comes back, once
let showing=undefined;
function demo(dt,near){if(calm.matches||touched.mix)return;if(showing===undefined&&near)showing=0;if(typeof showing!='number')return;const was=showing;showing+=dt;for(let k=0;k<4;k++){const u=(showing-.5-k*.28)/1.1;if(u>0&&u<1)put(M[k],.75-.34*Math.sin(Math.PI*u)**2);else if(u>=1&&(was-.5-k*.28)/1.1<1)put(M[k],null)}if(showing>2.6)showing=null}
{const b=$('knob');let from=null;const to=v=>{if(!x)return;touch_('drive');x.w_use(0);x.w_set(3,clamp(v));turned()};
 b.addEventListener('pointerdown',e=>{if(e.button)return;from=[e.pointerId,e.clientX,e.clientY,values()[3]];b.setPointerCapture(e.pointerId)});
 b.addEventListener('pointermove',e=>{if(e.pointerId!==from?.[0])return;const d=(e.clientX-from[1])-(e.pointerType=='mouse'?e.clientY-from[2]:0);if(Math.abs(d)>2)to(from[3]+d/(e.shiftKey?1600:420))});
 for(const n of['pointerup','pointercancel'])b.addEventListener(n,e=>{if(e.pointerId!==from?.[0])return;const far=Math.abs(e.clientX-from[1]);from=null;if(n=='pointerup'&&far>6)hearit()});
 b.addEventListener('dblclick',()=>to(.25));b.addEventListener('keydown',e=>{const d={ArrowRight:1,ArrowUp:1,ArrowLeft:-1,ArrowDown:-1}[e.key];if(d){e.preventDefault();to(values()[3]+d*(e.shiftKey?.005:.025))}else if(e.key=='Home'||e.key=='End'){e.preventDefault();to(e.key=='End'?1:0)}})}
const strings=M.map((n,k)=>{const e=document.createElement('div');e.className='string';e.innerHTML='<span><b></b></span><i><svg viewBox="-12 -12 24 24" aria-hidden="true"><path d="M-4 -3.6L0 -7.6L4 -3.6M-4 3.6L0 7.6L4 3.6"/></svg></i>';e.tabIndex=0;e.setAttribute('role','slider');e.setAttribute('aria-orientation','vertical');e.setAttribute('aria-valuemin',0);e.setAttribute('aria-valuemax',100);$('strings').append(e);
 const s={e,name:e.firstChild.firstChild,text:e.firstChild.appendChild(document.createTextNode('')),was:-1,show(v){s.level=v;const t=Song.show(n,v);if(t!==s.was){s.was=t;s.text.data=t;e.lastChild.style.top=(1-v)*s.long+'px';e.setAttribute('aria-valuenow',Math.round(v*100));e.setAttribute('aria-valuetext',t)}}};
 const to=v=>{showing=null;touch_('mix');put(n,clamp(v))};let id=null,off=0,from=0;
 const level=q=>1-(q.clientY-s.high)/s.long;
 e.addEventListener('pointerdown',q=>{if(q.button)return;id=q.pointerId;from=q.clientY;e.setPointerCapture(id);e.classList.add('held');off=e.lastChild.contains(q.target)?s.level-level(q):0;to(level(q)+off)});e.addEventListener('pointermove',q=>{if(q.pointerId===id)to(level(q)+off)});for(const n of['pointerup','pointercancel'])e.addEventListener(n,q=>{if(q.pointerId!==id)return;id=null;e.classList.remove('held');if(n=='pointerup'&&Math.abs(q.clientY-from)>6)hearit()});
 e.addEventListener('dblclick',()=>put(n,null));e.addEventListener('keydown',q=>{const d={ArrowRight:1,ArrowUp:1,ArrowLeft:-1,ArrowDown:-1}[q.key];if(d){q.preventDefault();to((mine[n]??.75)+d*.03)}});return s});
$('reset').onclick=()=>{for(const k in touched)delete touched[k];for(let n=0;n<Song.NP;n++)if(mine[n]!=null)put(n,null);if(x){x.w_use(0);x.w_usual();turned();SY.usual();for(const p of pieces)if(p.n!==undefined)x.v_reset(p.n)}$('reset').hidden=true};

// ---- Anything painted by VOLUND itself: the window of the plugin, and the parts
const pieces=[],OVER=0,DOWN=1,MOVE=2,UP=3,LEAVE=4,WHEEL=5;let CODE_OF_VOLUND=null;
class Piece{
  constructor(cv,kind){this.cv=cv;this.o=kind;this.awake=false;this.taps=0;this.last=-9;this.stale=true;cv.piece=this;pieces.push(this)}
  fit(){if(!x||!this.cv.clientWidth)return;this.stale=false;const wide=this.cv.clientWidth,d=Math.min(2,devicePixelRatio||1,2300/wide);this.o.look(this,this.o.zoom(this.cv,d),night?1:0);[this.w,this.h]=this.o.size(this);this.cv.width=this.w;this.cv.height=this.h;this.cx=this.cv.getContext('2d')}
  frame(dt){if(this.stale)this.fit();if(!this.w)return;this.o.step(this,dt);const at=this.o.paint(this);if(!at)return;const[a,b,c,d]=new Uint32Array(x.memory.buffer,this.o.rect(),4);this.cx.putImageData(new ImageData(new Uint8ClampedArray(x.memory.buffer,at,this.w*this.h*4),this.w,this.h),0,0,a,b,c-a,d-b)}
  where(e){const r=this.cv.getBoundingClientRect();return[(e.clientX-r.left)/r.width*this.w,(e.clientY-r.top)/r.height*this.h]}
  touch(ph,e,wheel=0){const p=this.where(e);if(ph==DOWN){this.taps=e.timeStamp-this.last<420&&this.taps==1?2:1;this.last=e.timeStamp;this.from=p}this.o.touch(this,ph,p,this.from||p,wheel,this.taps||1,e.shiftKey?1:0)}
}
// Some looks need a window of another shape, so the canvas takes the shape the window asks for
const shape=(cv,full=532)=>{const w=x.w_wide(),h=x.w_tall();cv.style.width=Math.min(100,w/full*100)+'%';cv.style.aspectRatio=w+'/'+h};
const PLUGIN={zoom:(cv,d)=>{x.w_use(0);shape(cv);return cv.clientWidth*d/x.w_wide()},look(p,z,dark){x.w_use(0);x.w_open(dark,z)},size:()=>[x.w_width(),x.w_height()],step:(p,dt)=>{x.w_use(0);x.w_step(dt)},paint:()=>x.w_paint(),rect:()=>x.w_rect(),grabs:(p,a)=>{x.w_use(0);return x.w_grabs(...a)},
  touch(p,ph,a,f,wheel,taps,fine){const was=[...values()];x.w_touch(ph,...a,...f,wheel,taps,fine);if(values().some((v,i)=>v!==was[i]))touch_('drive');turned()},key(p,c,fine){x.w_use(0);const u=x.w_key(c,fine);if(c<6)touch_('drive');turned();return u}};
const PART={zoom:(cv,d)=>cv.clientWidth*d/cv.piece.e.w,look(p,z,dark){if(p.n===undefined)p.n=x.v_open(p.g,p.i,dark,z);else x.v_look(p.n,dark,z);p.z=z},size:p=>[x.v_width(p.n),x.v_height(p.n)],step:(p,dt)=>x.v_step(p.n,dt),
  paint(p){const at=x.v_paint(p.n);return new Uint32Array(x.memory.buffer,x.v_rect(),5)[4]?at:0},rect:()=>x.v_rect(),grabs:(p,a)=>x.v_grabs(p.n,a[0]/p.z,a[1]/p.z),
  touch(p,ph,a,f,wheel,taps,fine){const u=a[0]/p.z,v=a[1]/p.z;x.v_touch(p.n,ph,u,v,0,wheel,taps,fine);if(ph==MOVE&&(finger?.grab||mouse))touch_('parts')},key(p,c,fine){touch_('parts');return x.v_key(p.n,c,fine)}};
// Water, light and grains, as wide as the screen. They are computed smaller than the screen when a frame takes too long
const WILD={...PART,zoom(cv,d){const p=cv.piece,r=cv.parentNode,w=r.clientWidth,h=r.clientHeight,k=+cv.parentNode.dataset.k||1,u=h*k/(phone()?400:290);p.wide=w/u+32;p.high=h*k/u+16;p.q??=1;p.spent=0;p.count=-20;Object.assign(cv.style,{width:p.wide*u+'px',height:p.high*u+'px',left:-16*u+'px',top:-8*u-h*(k-1)/2+'px'});return Math.min(u*d,Math.sqrt(8e5/(p.wide*p.high)))*p.q},
  look(p,z,dark){const key=Math.round(p.wide)+'x'+Math.round(p.high);if(p.key===key)x.v_look(p.n,dark,z);else{if(p.n!==undefined)x.v_close(p.n);const a=new TextEncoder().encode(p.name),at=x.v_words(a.length);new Uint8Array(x.memory.buffer,at,a.length).set(a);p.n=x.n_open(p.wide,p.high,dark,z);p.key=key}p.z=z},
  step(p,dt){p.from_=performance.now();return x.v_step(p.n,dt)},
  paint(p){const at=PART.paint(p);if(at&&++p.count>0){p.spent+=performance.now()-p.from_;if(p.count>=40){if(p.spent/p.count>9&&p.q>.5){p.q*=.8;p.stale=true}p.count=p.spent=0}}return at}};
const values=()=>{x.w_use(0);return new Float64Array(x.memory.buffer,x.w_values(),6)};let sent=[];
function turned(){values().forEach((v,i)=>{if(sent[i]!==v){sent[i]=v;x.v_turn(i,v);play?.turn(i,v)}})}


// ---- The synths. Their sound runs beside the song on the audio thread; here are the window, the keyboard and the names
const SY={at:0,node:null,busy:null,queue:[],hot:0,hit:0,phrase:false,keys:new Map(),ring:new Float32Array(2048),
  tell(...m){if(SY.node)SY.node.port.postMessage(m);else SY.queue.push(m)},
  values(){x.w_use(1);return[...new Float64Array(x.memory.buffer,x.w_values(),x.s_count())]},sent:[],
  turned(){const v=SY.values();v.forEach((a,i)=>{if(SY.sent[i]!==a){SY.sent[i]=a;SY.tell('turn',i,a)}})},
  usual(){x.w_use(1);x.w_usual();SY.turned()},
  make(){return SY.busy||(SY.busy=(async()=>{await files();const ctx=box,node=new AudioWorkletNode(ctx,'synth',{numberOfInputs:0,outputChannelCount:[2],processorOptions:{code:CODE_OF_VOLUND,which:SY.at,values:SY.values()}});
    SY.sent=SY.values();SY.ears=ctx.createAnalyser();SY.ears.fftSize=2048;SY.ears.smoothingTimeConstant=.35;node.connect(ctx.destination);node.connect(SY.ears);
    node.port.onmessage=e=>{const[k,a,b]=e.data;if(k=='lit')light(a,b);else if(k=='on'||k=='done'||k=='still'){SY.phrase=k=='on';for(const n of SY.lit)light(n,0);told()}
      else{SY.hot=.35;const m=memory();m.set(a.subarray(0,k),8192);m.set(b.subarray(0,k),12288);x.s_hear(k,ctx.sampleRate,play?.on?0:1);SY.ring.copyWithin(0,k);for(let i=0;i<k;i++)SY.ring[2048-k+i]=(a[i]+b[i])*.5}};
    SY.node=node;for(const m of SY.queue.splice(0))node.port.postMessage(m)})().catch(e=>{SY.busy=null;throw e}))},
  // from a click or a key. A browser lets sound begin only there
  wake(){const ctx=context();SY.rest=0;if(ctx.state!='running')ctx.resume().catch(()=>{});SY.make().catch(e=>{console.error(e);$('about').textContent=say('nosound')})},
  hush(){if(SY.node||SY.queue.length){SY.queue.length=0;SY.tell('hush')}SY.phrase=false;told()},
  // 26 bands and the wave of what the synth plays now, in the place of the song's
  draw(a,mixed){const F=SY.freq||(SY.freq=new Float32Array(1024)),w=SY.ring;SY.ears?.getFloatFrequencyData(F);const df=box.sampleRate/2048;for(let k=0;k<26;k++){const lo=38*1.256923**k/df,hi=lo*1.256923;let e=-200;for(let i=Math.floor(lo);i<=Math.ceil(hi)&&i<1024;i++)if(F[i]>e)e=F[i];const v=clamp((e+82)/52)*255;a[702+k]=mixed?Math.max(a[702+k],v):v}
    if(mixed)return;let at=600;for(let i=600;i<1000;i++)if(w[i]<0&&w[i+1]>=0){at=i;break}let top=.12;for(let i=0;i<1024;i++)top=Math.max(top,Math.abs(w[at+i]||0));for(let i=0;i<128;i++)a[283+i]=127.5+127*clamp(w[at+Math.round(i*7.55)]/Math.max(top,.35)*.9,-1,1);a[282]=Math.max(0,SY.hit)*255;for(let i=0;i<4;i++)a[728+i]=0;a[700]=clamp(top*1.4)*255}};
SY.lit=new Set();const board=()=>$('board').piece,light=(k,f)=>{f>0?SY.lit.add(k):SY.lit.delete(k);if(f>0)SY.hit=1;const p=board();if(p?.n!==undefined)x.k_note(p.n,k,f)};
const press=(k,f)=>{SY.wake();if(SY.phrase)SY.hush();SY.tell('note',k,f);light(k,f)},lift=k=>{if([...SY.keys.values()].includes(k))return;SY.tell('note',k,0);light(k,0)};
function told(){all('.names button').forEach((b,n)=>b.setAttribute('aria-checked',n==SY.at));$('phrase').textContent=say(SY.phrase?'hush':'phrase');$('about').textContent=SYNTHS[SY.at].say[L];$('synth').setAttribute('aria-label',SYNTHS[SY.at].name+'. '+say('synth'));$('board').setAttribute('aria-label',say('board'))}
function phrase(){const s=SYNTHS[SY.at],b=60/s.bpm;if(play)halt();SY.wake();for(const k of SY.lit)light(k,0);SY.tell('phrase',s.notes.flatMap(([t,k,l,f])=>[[t*b,k,f],[(t+l)*b,k,0]]),s.beats*b);SY.phrase=true;told()}
function swap(n,sound){if(!x)return;SY.at=n;x.s_open(n,night?1:0,1);SY.sent=SY.values();SY.tell('pick',n,SY.sent);$('synth').piece.stale=true;const p=board();if(p){p.oct=null;p.stale=true}if(sound)phrase();else told()}
const SYNTH={...PLUGIN,zoom:(cv,d)=>{x.w_use(1);shape(cv,1);return cv.clientWidth*d/x.w_wide()},look(p,z,dark){x.w_use(1);x.w_open(dark,z)},step:(p,dt)=>{x.w_use(1);x.w_step(dt)},grabs:(p,a)=>{x.w_use(1);return x.w_grabs(...a)},
  touch(p,ph,a,f,wheel,taps,fine){const was=SY.values();x.w_touch(ph,...a,...f,wheel,taps,fine);if(SY.values().some((v,i)=>v!==was[i])){touch_('synth');SY.turned()}},key(p,c,fine){const was=SY.values(),u=x.w_key(c,fine);if(SY.values().some((v,i)=>v!==was[i])){touch_('synth');SY.turned()}return u}};
// Four octaves on a wide screen, ten large keys on a phone. The letters start one octave up
const typing=matchMedia('(hover:hover) and (pointer:fine)'),LETTERS='awsedftgyhujkolp;';
const BOARD={zoom(cv,d){const p=cv.piece,small=cv.clientWidth<700,u=small?1.14:1.3,tall=cv.clientHeight/u;p.lay=[small?10:cv.clientWidth<1000?21:28,cv.clientWidth/u,tall];p.shift=small?0:12;if(p.oct==null)p.oct=SYNTHS[SY.at].oct[small?1:0];return u*d},
  look(p,z,dark){if(p.n!==undefined)x.v_close(p.n);p.z=z;p.n=x.k_open(p.lay[0],p.oct,p.lay[1],p.lay[2],typing.matches?p.shift:-1,dark,z);for(const k of SY.lit)x.k_note(p.n,k,.6);$('lower').disabled=p.oct<=0;$('higher').disabled=p.oct>=(p.lay[0]>10?4:6)},
  size:PART.size,step:PART.step,paint:PART.paint,rect:PART.rect,grabs:()=>true,touch(){},key:()=>0};
{const cv=$('board'),find=e=>{const p=cv.piece,r=cv.getBoundingClientRect(),z=p.lay[1]/r.width,v=x.k_find(p.n,(e.clientX-r.left)*z,clamp((e.clientY-r.top)*z,15,p.lay[2]-33));return v<0?null:[Math.floor(v/1000),.35+.65*(v%1000)/999]};
 cv.addEventListener('pointerdown',e=>{if(e.button||cv.piece?.n===undefined)return;e.preventDefault();if(document.activeElement!==cv)document.activeElement?.blur?.();try{cv.setPointerCapture(e.pointerId)}catch{}const k=find(e);SY.keys.set(e.pointerId,k?k[0]:null);if(k)press(...k)});
 cv.addEventListener('pointermove',e=>{if(!SY.keys.has(e.pointerId))return;const k=find(e),was=SY.keys.get(e.pointerId);if(!k||k[0]===was)return;SY.keys.set(e.pointerId,k[0]);if(was!=null)lift(was);press(...k)});
 for(const n of['pointerup','pointercancel','lostpointercapture'])cv.addEventListener(n,e=>{if(!SY.keys.has(e.pointerId))return;const k=SY.keys.get(e.pointerId);SY.keys.delete(e.pointerId);if(k!=null)lift(k);if(n=='pointerup')SY.wake()});
 // one finger going up or down moves the page (touch-action in the style); with two or more it is a chord, and the page stays
 cv.addEventListener('touchmove',e=>{if(e.touches.length>1&&e.cancelable)e.preventDefault()},{passive:false});
 // letters, while the keyboard is on the screen
 addEventListener('keydown',e=>{const p=cv.piece;if(e.repeat||e.metaKey||e.ctrlKey||e.altKey||!p?.awake||p.n===undefined||e.target.closest?.('.piece,.field,#window,#synth,#file'))return;const i=LETTERS.indexOf(e.key.toLowerCase()),r=cv.getBoundingClientRect();if(i<0||r.top>vh-60||r.bottom<60)return;const k=12*(p.oct+1)+p.shift+i,id='k'+e.code;if(SY.keys.has(id))return;SY.keys.set(id,k);press(k,.75)});
 addEventListener('keyup',e=>{const id='k'+e.code,k=SY.keys.get(id);if(k===undefined)return;SY.keys.delete(id);lift(k)});
 addEventListener('blur',()=>{const all=[...SY.keys.values()];SY.keys.clear();for(const k of all)if(k!=null)lift(k)});
 const go=d=>()=>{const p=cv.piece;if(!p||p.n===undefined)return;for(const k of[...SY.lit])light(k,0);p.oct+=d;p.stale=true};$('lower').onclick=go(-1);$('higher').onclick=go(1)}
SYNTHS.forEach((s,n)=>{const b=document.createElement('button');b.type='button';b.setAttribute('role','radio');b.textContent=s.name;b.onclick=()=>swap(n,true);document.querySelector('.names').append(b)});
$('phrase').onclick=()=>SY.phrase?SY.hush():phrase();

// A finger that goes sideways takes hold of the part, and one that goes up or down moves the page.
// Every part here can be moved sideways, so no part ever stops the page
let finger=null,mouse=null;const spot=(p,f,t)=>({clientX:f.clientX,clientY:f.clientY,timeStamp:t,shiftKey:false});
document.addEventListener('touchstart',e=>{const p=e.target.piece;if(!p||!p.w||p.o===BOARD||finger||e.touches.length>1)return;const f=e.changedTouches[0],grab=!!p.o.grabs(p,p.where(f));p.cv.focus({preventScroll:true});finger={id:f.identifier,p,grab,sure:false,x:f.clientX,y:f.clientY};p.touch(DOWN,spot(p,f,e.timeStamp))},{passive:false});
document.addEventListener('touchmove',e=>{if(!finger)return;const f=[...e.changedTouches].find(f=>f.identifier===finger.id);if(!f)return;const dx=Math.abs(f.clientX-finger.x),dy=Math.abs(f.clientY-finger.y);
  if(finger.grab&&!finger.sure&&dx>=dy)finger.sure=true;
  if(finger.sure){if(e.cancelable)e.preventDefault()}else if(Math.hypot(dx,dy)>10){const{p}=finger;finger=null;return p.touch(LEAVE,spot(p,f,e.timeStamp))}else return;finger.p.touch(MOVE,spot(finger.p,f,e.timeStamp))},{passive:false});
const off=ph=>e=>{if(!finger)return;const f=[...e.changedTouches].find(f=>f.identifier===finger.id);if(!f)return;const{p}=finger;finger=null;if(e.cancelable)e.preventDefault();p.touch(ph,spot(p,f,e.timeStamp))};
document.addEventListener('touchend',off(UP),{passive:false});document.addEventListener('touchcancel',off(LEAVE));
document.addEventListener('pointerdown',e=>{const p=e.target.piece;if(!p||!p.w||p.o===BOARD||e.pointerType=='touch'||e.button)return;e.preventDefault();p.cv.focus({preventScroll:true});p.cv.setPointerCapture(e.pointerId);mouse=p;p.touch(DOWN,e)});
document.addEventListener('pointermove',e=>{const p=mouse||e.target.piece;if(p&&p.w&&e.pointerType!='touch')p.touch(mouse?MOVE:OVER,e)});
document.addEventListener('pointerup',e=>{if(mouse&&e.pointerType!='touch'){const p=mouse;mouse=null;p.touch(UP,e)}});
document.addEventListener('pointercancel',e=>{if(mouse){const p=mouse;mouse=null;p.touch(LEAVE,e)}});
document.addEventListener('pointerout',e=>{const p=e.target.piece;if(p&&p.w&&!mouse&&e.pointerType!='touch')p.touch(LEAVE,e)});
const KEYS={ArrowLeft:0,ArrowRight:1,ArrowUp:2,ArrowDown:3,Home:4,End:5,Enter:6,Escape:7,Backspace:8,Delete:9,Tab:10};
document.addEventListener('keydown',e=>{const p=e.target.piece;if(!p||!p.w||e.isComposing||e.metaKey||e.ctrlKey||e.altKey)return;const c=e.key in KEYS?KEYS[e.key]:e.key.length==1?e.key.codePointAt(0):-1;if(c<0||c==10&&p.o!==PLUGIN&&p.o!==SYNTH)return;if(p.o.key(p,c,e.shiftKey?1:0))e.preventDefault()});

// ---- The code. Every look in it is a button; the window is built again from the new word
const LOOKS={drive:3,shape:5,out:100},chosen={3:'uncurl',5:'waveform',100:'spectrum'},escape=s=>s.replace(/[&<>]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;'}[c]));
// the list of looks stays where it was, or opens at the one in use
let slid=null;
function show(){
  const was=document.querySelector('.choose');if(was)slid=[was.dataset.n,was.scrollLeft];
  const t=CODE[L?'ja':'en'][file];let id='';
  $('file').innerHTML=t.replace(/\s+$/,'').split('\n').map(line=>{const m=line.match(/^id\s*=\s*"([^"]+)"/);if(m)id=m[1];
    if(!file&&/^look/.test(line)){const n=LOOKS[id],mine=line.replace(/"[^"]*"/,`<button type="button" class="pick" data-n="${n}" aria-expanded="${open==n}">"${chosen[n]}"</button>`);return mine+(open==n&&x?`<div class="choose" data-n="${n}" role="radiogroup" aria-label="look">${names_of(n).map(w=>`<button type="button" role="radio" data-w="${w}" aria-checked="${w==chosen[n]}">"${w}"</button>`).join('')}</div>`:'\n')}
    const c=line.match(/^(\s*)(#|\/\/)/)?0:line.search(/\s\/\/ /);return(c==0?`<span class="c">${escape(line)}</span>`:c>0?escape(line.slice(0,c))+`<span class="c">${escape(line.slice(c))}</span>`:escape(line))+'\n'}).join('');
  $('file').setAttribute('aria-labelledby','t'+file);for(const i of[0,1]){$('t'+i).setAttribute('aria-selected',i==file);$('t'+i).tabIndex=i==file?0:-1}under();
  const now=document.querySelector('.choose');if(now){const on=now.querySelector('[aria-checked=true]');now.scrollLeft=slid&&slid[0]==now.dataset.n?slid[1]:on?on.offsetLeft-now.offsetLeft-now.clientWidth*.35:0}}
const read=n=>new TextDecoder().decode(new Uint8Array(x.memory.buffer,x.v_text(),n)),names_of=n=>read(x.w_looks(n)).split(' ');
const under=()=>{const t=$('t'+file),i=document.querySelector('.tabs i');i.classList.toggle('back',file==0);i.style.setProperty('--a',t.offsetLeft+'px');i.style.setProperty('--b',t.parentNode.clientWidth-t.offsetLeft-t.offsetWidth+'px')};
const reveal=()=>{const b=document.querySelector('.pick[aria-expanded=true]');if(b){const f=$('file'),c=document.querySelector('.choose'),whole=c&&c.offsetHeight<f.clientHeight*.7;f.scrollTop=Math.max(0,whole?c.offsetTop+c.offsetHeight-f.offsetTop-f.clientHeight+44:b.offsetTop-f.offsetTop-f.clientHeight*.5)}};
for(const i of[0,1]){$('t'+i).onclick=()=>{file=i;show();$('file').scrollTop=0;if(!i)reveal()};$('t'+i).onkeydown=e=>{if(e.key=='ArrowRight'||e.key=='ArrowLeft'){$('t'+(1-i)).click();$('t'+(1-i)).focus()}}}
$('file').onclick=e=>{const b=e.target.closest('button');if(!b||!x)return;
  if(b.dataset.n){slid=null;document.querySelector('.choose')?.remove();open=open==b.dataset.n?-1:+b.dataset.n;show();document.querySelector(`.pick[data-n="${b.dataset.n}"]`).focus({preventScroll:true})}
  else{const w=b.dataset.w,a=new TextEncoder().encode(w),at=x.v_words(a.length);new Uint8Array(x.memory.buffer,at,a.length).set(a);const p=$('window').piece;if(x.w_look(open,night?1:0,1)){chosen[open]=w;p.fit()}show();document.querySelector(`[data-w="${w}"]`).focus({preventScroll:true})}};
$('copy').onclick=async()=>{const b=$('copy');try{await navigator.clipboard.writeText(COMMANDS[L]);b.textContent=say('copied')}catch{const r=document.createRange();r.selectNodeContents($('commands'));getSelection().removeAllRanges();getSelection().addRange(r)}setTimeout(()=>b.innerHTML=L?JA.copy:english.copy,2000)};

function parts(){x.s_open(SY.at,night?1:0,1);new Piece($('synth'),SYNTH);new Piece($('board'),BOARD);told();const c=JSON.parse(read(x.v_catalog()));for(const d of all('.piece')){const[g,i]=d.dataset.p.split(',').map(Number),e=c[g].entries[i];d.innerHTML='<canvas tabindex="0" role="application"></canvas>';const p=new Piece(d.firstChild,PART);Object.assign(p,{g,i,e});d.firstChild.style.aspectRatio=e.w+'/'+e.h}
  for(const d of all('.field')){d.innerHTML='<canvas tabindex="0" role="application"></canvas>';const p=new Piece(d.firstChild,WILD),e=c.flatMap(g=>g.entries).find(e=>e.name[0]==d.dataset.n);Object.assign(p,{e,name:e.name[0]})}}

// ---- One clock for all of it. Nothing off the screen is computed
const eye=new IntersectionObserver(es=>{for(const e of es)e.target.piece.awake=e.isIntersecting},{rootMargin:'60px 0px'});
let before=performance.now();
// the first time the synths come near, their sound is made ready. After 20 silent seconds the audio sleeps
new IntersectionObserver((es,o)=>{if(es.some(e=>e.isIntersecting)){o.disconnect();SY.make().catch(e=>console.warn(e))}},{rootMargin:'120% 0px'}).observe($('synths'));
function loop(now){const dt=clamp((now-before)/1000,0,.05);before=now;SY.hot-=dt;SY.hit*=Math.exp(-dt/.18);if(box&&!play&&SY.hot<=0&&!SY.phrase&&!SY.keys.size&&box.state=='running'){if((SY.rest=(SY.rest||0)+dt)>20)box.suspend()}else SY.rest=0;const T=clock(dt);if(lines)scenery(T,dt,now);for(const p of pieces)if(p.awake)p.frame(dt);requestAnimationFrame(loop)}
let width=0;addEventListener('resize',()=>{const w=innerWidth;lay();if(w!==width){width=w;for(const p of pieces)p.stale=true}});
new ResizeObserver(()=>lay()).observe(document.querySelector('main'));

const script=src=>new Promise((ok,no)=>{const s=document.createElement('script');s.src=src;s.onload=ok;s.onerror=()=>no(Error(src));document.head.append(s)});
const ready=(async()=>{await new Promise(r=>setTimeout(r,60));
  try{const r=await fetch('/volund.wasm');if(!r.ok)throw Error('volund.wasm '+r.status);const b=await r.arrayBuffer();x=(await WebAssembly.instantiate(b,{})).instance.exports;CODE_OF_VOLUND=b}
  catch(e){console.warn('no WebAssembly here, using plain.js',e);await script('/plain.js');x=PLAIN()}
  x.v_start(RATE);sound=x.v_sound();x.w_open(night?1:0,1);turned();new Piece($('window'),PLUGIN);parts();for(const p of pieces)eye.observe(p.cv);words();reveal();lay()})();
ready.catch(e=>{console.error(e);$('file').insertAdjacentText('afterbegin',say('noplugin')+'\n\n')});

root.toggleAttribute('data-night',night);state.ink=Array(3).fill(night?.955:.045);song=make(14.5);
const letters=()=>{const p=innerWidth<=1000||innerWidth<innerHeight;if(letters.was===p)return;letters.was=p;Lines.letters(p?{w:12,h:12,pad:1.2,paths:[[document.querySelector('.mark path').getAttribute('d'),0]]}:{w:79.849,h:12,pad:1.5,paths:all('#logo path').map(e=>[e.getAttribute('d'),+e.getAttribute('transform').match(/[\d.]+/)[0]])})};
const wake=()=>{lines=Lines.start(behind.canvas);if(!lines){root.classList.add('still');$('logo').removeAttribute('hidden')}};
try{wake()}catch(e){console.error(e)}letters();addEventListener('resize',letters);
behind.canvas.addEventListener('webglcontextlost',e=>{e.preventDefault();Lines.lose(true)});behind.canvas.addEventListener('webglcontextrestored',()=>{Lines.lose(false);wake();lay()});
words();lay();quiet(3.2);width=innerWidth;document.fonts?.ready.then(lay);requestAnimationFrame(loop);
if(window.peek)window.site={pieces,values,state,mine,touched,strings,SY,get tune(){return tune},get base(){return base},get box(){return box},get x(){return x},get play(){return play},get T(){return est},get f(){return seen},ready,Lines,scenes}
}
