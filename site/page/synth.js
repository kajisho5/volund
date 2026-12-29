// VOLUND: the song, computed as you listen. No recordings. The page and the audio thread run this same file
(()=>{'use strict';
const TAU=Math.PI*2,B=32,f32=n=>new Float32Array(n),clamp=(x,a=0,b=1)=>x<a?a:x>b?b:x,mix=(a,b,t)=>a+(b-a)*t,frac=x=>x-Math.floor(x);
const sq=v=>{const x=2*v-1;return x*Math.abs(x)};               // gentle near the middle, strong at the ends
// ---- Every value the song uses: id, name, start, how it moves by itself, what it means
// how it moves: ['s',amount,bars] a slow wave, ['b',amount,beats] a hand that turns and holds, 'x' the filter sweep of the song
const RATIO=[1,1.5,2,3,3.5,4,5,7,9,11],ETIME=[1,1.5,2,3,4,6],pick=(list,v)=>list[Math.min(list.length-1,Math.floor(v*list.length))];
const LIST=[
['cut','Cutoff',.96,'x',v=>130*(17000/130)**v,'Hz'],['res','Resonance',.15,['s',.10,3],v=>.6*16**v,'Q'],
['tilt','Tilt',.5,['s',.22,4],v=>12*sq(v),'dB'],['air','Air',.5,['s',.24,3],v=>14*sq(v),'dB'],
['f1','Low point',.33,['b',.07,2],v=>20*1000**v,'Hz'],['g1','Low gain',.5,['b',.24,2],v=>13*sq(v),'dB'],
['f2','Mid point',.62,['b',.07,2],v=>20*1000**v,'Hz'],['g2','Mid gain',.5,['b',.24,2],v=>13*sq(v),'dB'],
['f3','High point',.86,['b',.04,4],v=>20*1000**v,'Hz'],['g3','High gain',.5,['b',.24,4],v=>13*sq(v),'dB'],
['foc','Focus',.5,['b',.34,2],v=>120*70**v,'Hz'],['focg','Focus gain',.36,['s',.12,2],v=>17*v*v,'dB'],
['lowx','Low split',.45,['s',.25,3],v=>20*1000**(.16+.30*v),'Hz'],['highx','High split',.55,['s',.25,2],v=>20*1000**(.58+.32*v),'Hz'],
['kpitch','Kick pitch',.4,['b',.06,4],v=>(v-.4)*30,'st'],['klen','Kick length',.45,['s',.10,4],v=>.155*4**((v-.45)*1.7),'s'],['kdrive','Kick drive',.3,['s',.14,3],v=>1.8*5**((v-.3)*1.5),'x'],
['stone','Clap tone',.5,['b',.16,2],v=>2**(3*sq(v)),'x'],['slen','Clap length',.4,['s',.10,2],v=>.075*8**((v-.4)*1.5),'s'],
['hlen','Hat length',.35,['s',.18,2],v=>.030*5**((v-.35)*1.7),'s'],['htone','Hat tone',.5,['s',.22,3],v=>7500*2**(1.6*sq(v)),'Hz'],
['bdrive','Bass drive',.3,['s',.20,4],v=>1.7*6**((v-.3)*1.4),'x'],['blen','Bass length',.4,['s',.18,2],v=>.21*3.5**((v-.4)*1.5),'s'],
['wave','Waveform',.5,['s',.30,4],v=>v*100,'%'],['even','Even partials',.85,['s',.15,3],v=>v*100,'%'],['det','Detune',.4,['s',.20,3],v=>22*v,'ct'],['pcut','Pad tone',.5,['s',.16,4],v=>4200*2**((v-.5)*4.4),'Hz'],
['swell','Attack',.10,['s',.08,4],v=>.015*70**v,'s'],['strum','Strum',.10,['s',.09,2],v=>.16*v,'s'],
['fm','Bell brightness',.35,['b',.16,2],v=>12**((v-.35)*1.5),'x'],['ratio','Bell ratio',.45,'c',v=>pick(RATIO,v),'x'],['ldec','Bell length',.4,['s',.16,2],v=>.30*5**((v-.4)*1.8),'s'],['latk','Bell attack',.06,['s',.05,2],v=>.0015+.25*v*v,'s'],['oct','Octaves',.5,['s',.26,3],v=>v*200,'%'],
['trans','Transpose',.5,'c',v=>Math.round((v-.5)*24),'st'],['voic','Voicing',.08,['b',.08,4],v=>Math.floor(v*6.99),'n'],['tune','Fine tune',.5,'c',v=>Math.round((v-.5)*200),'ct'],['prog','Chords',0,'c',v=>Math.min(3,Math.floor(v*4)),'n1'],['mel','Melody',0,'c',v=>Math.min(3,Math.floor(v*4)),'n1'],
['swing','Swing',.10,['s',.10,4],v=>v*50,'%'],['loose','Loose',.12,['s',.10,3],v=>v*100,'%'],['dens','Hits',.45,['b',.24,4],v=>3+Math.floor(v*9.99),'n'],['rot','Rotate',0,['b',.0,4],v=>Math.floor(v*15.99),'n'],
['etime','Echo time',.55,'c',v=>pick(ETIME,v)*125,'ms'],['efb','Echo feedback',.42,['s',.18,3],v=>.93*v,'%1'],['elev','Echo level',.34,['s',.16,2],v=>v*v*1.6,'%1'],
['rsize','Room size',.5,['s',.20,4],v=>2.9*3.4**((v-.5)*2),'s'],['rmix','Room level',.5,['s',.16,3],v=>v*200,'%'],['rtone','Room tone',.5,['s',.24,2],v=>5200*2**((v-.5)*3.6),'Hz'],
['width','Width',.5,['s',.20,3],v=>v*200,'%'],['pan','Pan depth',.16,['s',.12,2],v=>v*100,'%'],['panr','Pan speed',.4,['s',.10,4],v=>.12*24**v,'Hz'],['haas','Spread',.10,['s',.10,3],v=>.024*v,'s'],
['drive','Drive',.32,['b',.20,1],v=>.5+8*v*v,'x'],['fold','Fold',.12,['b',.12,1],v=>1+6*v,'x'],['crush','Crush',.04,['s',.04,2],v=>48000/(1+15*v*v),'Hz'],['ringf','Ring',.4,['s',.20,2],v=>60*40**v,'Hz'],['ringd','Ring depth',.05,['s',.05,3],v=>v*100,'%'],['wow','Wow',.16,['s',.12,3],v=>v*100,'%'],['crack','Crackle',.18,['s',.12,2],v=>v*100,'%'],
['phf','Phaser',.5,['s',.34,2],v=>300*18**v,'Hz'],['phr','Phaser speed',.4,['s',.14,4],v=>.08*30**v,'Hz'],['phd','Phaser depth',.32,['s',.18,3],v=>v*100,'%'],
['lfos','LFO shape',.2,['s',.20,4],v=>v*100,'%'],['lfod','LFO depth',.30,['s',.16,3],v=>v*100,'%'],['gate','Gate',.12,['s',.12,4],v=>v*100,'%'],['gatel','Gate length',.55,['s',.22,2],v=>8+.90*v*100,'%'],['grain','Grains',.06,['s',.06,2],v=>v*100,'%'],['gsize','Grain size',.4,['s',.24,3],v=>.012*14**v,'s'],
['thr','Threshold',.72,['b',.12,2],v=>-36+36*v,'dB'],['rat','Ratio',.55,['b',.20,2],v=>1+9*v,':1'],['atk','Attack',.10,['b',.09,2],v=>.0005*160**v,'s'],['rel','Release',.40,['b',.16,2],v=>.13*8**((v-.4)*1.5),'s'],['ceil','Ceiling',.80,['s',.10,2],v=>-14*(1-v),'dB'],['loud','Loudness',.5,['s',.12,4],v=>12*sq(v),'dB'],
['blend','Blend',.5,['s',.16,2],v=>v*100,'%'],
['lk','Kick level',.75,['b',.05,2],v=>40*Math.log10(Math.max(v,.01)/.75),'dB'],['ls','Clap level',.75,['b',.05,2],v=>40*Math.log10(Math.max(v,.01)/.75),'dB'],['lb','Bass level',.75,['b',.06,2],v=>40*Math.log10(Math.max(v,.01)/.75),'dB'],['lp','Pad level',.75,['b',.07,2],v=>40*Math.log10(Math.max(v,.01)/.75),'dB'],['ll','Bell level',.75,['b',.07,2],v=>40*Math.log10(Math.max(v,.01)/.75),'dB'],['lh','Hat level',.75,['b',.08,2],v=>40*Math.log10(Math.max(v,.01)/.75),'dB'],
['perc','Percussion',.42,['s',.10,3],v=>v*100,'%'],['sea','Sea',.12,['s',.12,2],v=>v*100,'%'],
['hard','Shape',0,'c',v=>v>.5?'Hard':'Soft',''],['on','Drums',1,'c',v=>v>.5?'On':'Off',''],['byp','Bypass',0,'c',v=>v>.5?'On':'Off',''],['cross','Split depth',0,'c',v=>v*100,'%']];
const ID={};LIST.forEach((p,n)=>ID[p[0]]=n);const NP=LIST.length,MAP=LIST.map(p=>p[4]);
const rnd=(a,b)=>{let h=Math.imul(a|0,374761393)^Math.imul(b+7|0,668265263);h=Math.imul(h^h>>>13,1103515245);return((h^h>>>16)>>>0)/4294967296};
const ease=x=>{x=clamp(x);return x*x*(3-2*x)};
const DIP=[[0,.30,.26],[.5,.30,.58],[1,.30,.20],[1.5,.30,.74],[2,.30,.12],[2.5,.30,.40]];
// T: seconds as if the song ran at 120 BPM, so every song moves with its own bars. o: the song
const auto=(n,T,o=TUNES[0])=>{const p=LIST[n],c=o.at[p[0]]??p[2],m=p[3];if(m=='c'||o.still)return c;
 if(m=='x'&&o.cut)return o.cut(T);if(m!='x'&&o.move!==undefined&&o.move!=1)return clamp(c+(auto(n,T,{...o,move:1})-c)*o.move);
 if(m=='x'){const u=T%16,t=u-8;if(t<0){const q=T%4-3;return q<0?.96:.96-.22*Math.sin(Math.PI*q)**2}if(t>=4)return .96;let v=.96;for(const[a,l,to]of DIP)if(t>=a)v=mix(v,to,ease((t-a)/l));return t<3?v:mix(v,.96,((t-3)/.98>1?1:(t-3)/.98)**1.35)}
 if(m[0]=='s')return clamp(c+m[1]*Math.sin(TAU*(T/(2*m[2])+n*.618034)));
 const e=m[2]*.5,x=T/e+(n&1?.5:0),k=Math.floor(x),at=q=>2*frac(rnd(n,3)+((q%64+64)%64)*.6180339)-1;return clamp(c+m[1]*mix(at(k-1),at(k),ease((x-k)*e/.21)))};
const show=(n,v)=>{const x=MAP[n](v),u=LIST[n][5],f=(y,d)=>(y<0?'−':'')+Math.abs(y).toFixed(d),s=(y,d)=>(y>0&&+y.toFixed(d)!==0?'+':'')+f(+y.toFixed(d)===0?0:y,d);
 return typeof x=='string'?x:u=='Hz'?x>=1e4?f(x/1000,1)+' kHz':x>=1e3?f(x/1000,2)+' kHz':x>=100?f(x,0)+' Hz':f(x,1)+' Hz':u=='dB'?s(x,1)+' dB':u=='s'?x>=1?f(x,2)+' s':x>=.1?f(x*1000,0)+' ms':f(x*1000,1)+' ms':u=='st'?s(x,n==ID.trans?0:1)+' st':u=='ct'?s(x,0)+' cents':u=='%'?f(x,0)+'%':u=='%1'?f(x*100,0)+'%':u=='ms'?f(x,0)+' ms':u=='n'?f(x,0):u=='n1'?f(x+1,0)+' of 4':u==':1'?f(x,1)+':1':u=='Q'?'Q '+f(x,1):'×'+f(x,x<10?2:1)};
// ---- The score: 8 bars at 120 BPM. chord, bass, melody (do re mi so, typed as "gain" in the film)
const BAR=[[[36,48,55,59,62,64],48,[60,62,64,67,71,67,64,62]],[[43,50,55,57,59,62],43,[59,62,67,69,71,69,67,62]],[[45,52,55,59,60,64],45,[60,62,64,67,69,72,67,64]],[[41,48,52,55,57,64],41,[60,62,64,67,72,69,67,64]],
[[36,48,55,59,62,64],48,[60,62,64,67,71,67,64,62]],[[43,50,55,57,60,62],43,[60,62,67,69,74,71,67,62]],[[45,52,55,59,60,64],45,[60,62,64,67,69,72,76,72]],[[41,48,52,55,57,64],41,[60,62,64,67,72,76,72,69]]];
const ORDER=[[0,1,2,3,4,5,6,7],[2,3,0,1,6,7,4,5],[3,0,1,2,7,4,5,6],[3,1,2,0,7,5,6,4]];
const row=s=>[...s.replace(/ /g,'')].map(c=>c=='.'?0:1),GRID=(...r)=>Uint8Array.from(r.flatMap(row));
// ---- The songs. bars: chord, bass, 8 melody notes (0 is a rest). grid: kick, clap, hat, bass on 16 steps. walk: the bass line.
// at: where the values start. parts: what plays in a bar. gain: levels the songs with each other, dB
const HOUSE=GRID('x...x...x...x...','....x.......x...','.xxx.xxx.xxx.xxx','..xx..xx..xx..xx');
const TUNES=[
 {name:'First Light',bpm:120,bars:BAR,grid:HOUSE,at:{},gain:0},
 {name:'Nocturne',bpm:84,gain:1.5,move:.6,
  bars:[[[38,50,53,57,60,64],38,[74,0,0,72,0,69,0,65]],[[38,50,53,57,60,64],38,[0,64,65,0,69,0,0,0]],[[46,53,57,60,62,65],46,[70,0,0,69,0,65,0,62]],[[48,52,55,57,62,64],48,[0,64,67,0,69,0,0,0]],
   [[43,50,53,57,58,62],43,[74,0,70,0,69,0,65,0]],[[45,52,55,60,64,67],45,[67,0,0,64,0,0,60,0]],[[46,53,57,60,62,69],46,[65,0,69,0,72,0,74,0]],[[45,49,55,61,65],45,[73,0,0,0,69,0,0,0]]],
  grid:GRID('x......x..x.....','....x.......x...','x.x.x.x.x.x.xxx.','x......x..x.....'),walk:[0,0,0,0,0,0,0,12,0,0,7,0,0,0,0,0],
  cut:T=>.84+.05*Math.sin(TAU*T/32),at:{swing:.62,loose:.42,crack:.46,wow:.44,wave:.34,det:.34,pcut:.42,swell:.40,strum:.42,kdrive:.12,klen:.62,kpitch:.34,slen:.52,stone:.38,hlen:.28,htone:.36,lh:.62,ls:.70,blen:.86,bdrive:.16,perc:.12,fm:.24,ratio:.25,ldec:.72,latk:.10,oct:.10,rsize:.62,rmix:.62,rtone:.36,etime:.75,efb:.50,elev:.42,drive:.22,fold:.02,phd:.20,lfod:.10,gate:0,grain:0,thr:.84,crush:.02,ringd:0,pan:.10,air:.42,lp:.80,ll:.80}},
 {name:'Forge',bpm:134,gain:-.6,
  bars:[[[41,53,56,60,63],41,[65,68,72,65,75,72,68,65]],[[41,53,56,60,63],41,[65,68,72,77,75,72,70,68]],[[41,53,56,61,65],41,[65,68,73,65,77,73,68,65]],[[41,53,58,61,65],41,[65,70,73,77,75,73,70,68]],
   [[41,53,56,60,63],41,[65,68,72,65,75,72,68,65]],[[41,53,56,60,63],41,[65,68,72,77,80,77,75,72]],[[37,49,53,56,60],37,[68,72,75,68,77,75,72,68]],[[39,51,55,58,61],39,[70,73,75,79,77,75,73,70]]],
  grid:GRID('x...x...x...x...','....x.......x...','..x...x...x...x.','.xxx.xxx.xxx.xxx'),alt:GRID('x...x...x...x.x.','....x..x....x..x','..x...x...x.xxxx','.xxx.xxx.xxx.xxx'),walk:[0,0,0,12,0,0,0,0,0,0,12,0,0,3,0,-2],
  parts:b=>(b&15)>11?(b&15)==15?'cbpl':'hbpl':'kchbpl',cut:T=>{const u=T/2%16;return u<8?mix(.46,.97,ease(u/7)):u<12?.97:mix(.50,.97,ease((u-12)/4))},
  at:{kdrive:.58,klen:.40,kpitch:.44,slen:.46,stone:.60,hlen:.44,htone:.58,bdrive:.56,blen:.26,wave:.92,even:.4,det:.62,pcut:.50,swell:.02,gate:.80,gatel:.38,fm:.62,ratio:.45,ldec:.20,latk:0,oct:.54,etime:.25,efb:.58,elev:.36,rsize:.44,rmix:.44,drive:.44,fold:.16,thr:.50,rat:.72,rel:.34,swing:.04,loose:.04,crack:.03,wow:.02,dens:.62,perc:.52,res:.34,lp:.62,ll:.62,lk:.80,crush:.02,grain:.04,sea:.05}},
 {name:'Drift',bpm:66,gain:1.8,move:.7,
  bars:[[[44,51,55,58,60,67],44,[0,79,0,0,75,0,0,72]],[[41,48,56,58,63,67],41,[0,0,70,0,0,72,0,0]],[[37,49,53,60,63,67],37,[0,77,0,0,75,0,0,68]],[[39,51,56,58,65,70],39,[0,0,74,0,0,70,0,0]],
   [[44,51,55,58,60,67],44,[0,79,0,82,0,0,75,0]],[[36,48,55,58,63,67],36,[0,0,74,0,75,0,0,70]],[[37,49,56,60,65,67],37,[0,77,0,0,80,0,0,79]],[[39,51,55,58,65,70],39,[0,0,82,0,0,79,0,77]]],
  grid:GRID('................','................','................','x...............'),parts:()=>'bpl',cut:T=>.80+.12*Math.sin(TAU*T/48),
  at:{swell:1,strum:.95,det:.50,wave:.30,pcut:.50,lfod:.28,lfos:.05,phd:.55,blen:1,bdrive:.10,lb:.62,perc:0,sea:.62,crack:.08,fm:.22,ratio:.15,ldec:.95,latk:.32,oct:.20,rsize:.92,rmix:.92,rtone:.44,etime:.92,efb:.66,elev:.56,width:.74,haas:.5,wow:.40,drive:.20,fold:0,gate:0,grain:.02,crush:0,ringd:0,thr:1,loose:.3,lp:.86,ll:.78,pan:.3,panr:.1}},
 {name:'Sprint',bpm:172,gain:0,
  bars:[[[45,52,55,59,60,64],45,[64,0,67,71,0,72,71,0]],[[45,52,55,59,60,64],45,[67,0,64,0,60,64,0,59]],[[41,52,55,57,60,64],41,[64,0,67,72,0,71,67,0]],[[41,52,55,57,60,67],41,[69,0,67,0,64,60,0,64]],
   [[38,50,53,57,60,64],38,[65,0,69,72,0,76,74,0]],[[38,50,53,57,60,64],38,[72,0,69,0,65,69,0,64]],[[40,52,55,59,62,66],40,[67,0,71,74,0,78,74,0]],[[43,50,55,59,62,64],43,[76,0,74,0,71,67,0,71]]],
  grid:GRID('x.........x.....','....x.......x...','x.x.x.x.x.x.x.x.','x..x..x...x..x..'),alt:GRID('x.........xx....','....x..x.x..x..x','x.x.x.x.x.x.xxxx','x..x..x...x..x..'),walk:[0,0,0,0,0,0,12,0,0,0,0,0,0,7,0,0],
  parts:b=>(b&31)>23&&(b&31)<28?'hbpl':'kchbpl',cut:T=>{const u=T/2%32;return u<24?.97:u<28?mix(.52,.80,ease((u-24)/4)):.97},
  at:{kdrive:.48,klen:.22,kpitch:.52,slen:.36,stone:.42,ls:.82,hlen:.22,htone:.62,lh:.66,bdrive:.62,blen:.44,wave:.60,det:.58,pcut:.46,swell:.22,fm:.44,ratio:.35,ldec:.34,oct:.42,etime:.25,efb:.46,elev:.38,rsize:.50,rmix:.48,drive:.34,thr:.70,rel:.30,swing:.06,loose:.08,crack:.05,wow:.05,dens:.30,perc:.34,gate:0,grain:.05,lp:.70,lb:.80,crush:.02}},
];
const barOf=(s,val,o)=>o.bars[ORDER[MAP[ID.prog](val(ID.prog))][(s>>4)&7]];
// bells of sixteenth s: [note, loudness, length, brightness, pan]
const bells=(s,val,o)=>{const bar=barOf(s,val,o),k=(s&15)>>1,m=bar[2],odd=s&1,late=(s>>7)&1,way=MAP[ID.mel](val(ID.mel)),u=val(ID.oct),pan=.5*Math.sin(s*.2125),out=[];
 const note=way==0?m[k]:way==1?m[7-k]:way==2?bar[0][Math.min(bar[0].length-1,2+(k&3))]+(k>3?12:0):[0,3,6].includes(k)?m[k]:0;if(!note)return out;
 if(!odd){out.push([note,.21,1,.55,pan]);if(late)out.push([note+12,.11*u*2,.73,1.1,-pan]);if(u>.6)out.push([note-12,.20*(u-.6)*2.5,1.2,.4,0])}else if(u>.02)out.push([note+12,.075*u*2,.53,1,-pan]);return out};
const euclid=(h,n)=>{const a=new Uint8Array(n);for(let j=0;j<n;j++)a[j]=(j*h)%n<h?1:0;return a};
// ---- Building blocks
const SN=f32(4098);for(let i=0;i<4098;i++)SN[i]=Math.sin(TAU*i/4096);
const sin=p=>{p=(p-Math.floor(p))*4096;const i=p|0;return SN[i]+(SN[i+1]-SN[i])*(p-i)};
const th=x=>x>3?1:x<-3?-1:x*(27+x*x)/(27+9*x*x);
class Filter{constructor(r){this.r=r;this.a=this.b=this.c=this.m0=this.m1=this.m2=0;this.p=this.q=0}
 set(f,k,m0,m1,m2,s=1){const g=Math.tan(Math.PI*Math.min(f,this.r*.47)/this.r)*s;this.a=1/(1+g*(g+k));this.b=g*this.a;this.c=g*this.b;this.m0=m0;this.m1=m1;this.m2=m2;return this}
 low(f,q=.7071){return this.set(f,1/q,0,0,1)} high(f,q=.7071){return this.set(f,1/q,1,-1/q,-1)} band(f,q){return this.set(f,1/q,0,1/q,0)}
 bell(f,q,db){const A=10**(db/40);return this.set(f,1/(q*A),1,(A*A-1)/(q*A),0)}
 up(f,db){const A=10**(db/40);return this.set(f,1.4142,A*A,1.4142*(1-A)*A,1-A*A,Math.sqrt(A))} down(f,db){const A=10**(db/40);return this.set(f,1.4142,1,1.4142*(A-1),A*A-1,1/Math.sqrt(A))}
 same(o){this.a=o.a;this.b=o.b;this.c=o.c;this.m0=o.m0;this.m1=o.m1;this.m2=o.m2}
 run(x){let{a,b,c,m0,m1,m2,p,q}=this;for(let i=0;i<B;i++){const v=x[i],w=v-q,y=a*p+b*w,z=q+b*p+c*w;p=2*y-p;q=2*z-q;x[i]=m0*v+m1*y+m2*z}this.p=p;this.q=q}
 into(x,o){let{a,b,c,m0,m1,m2,p,q}=this;for(let i=0;i<B;i++){const v=x[i],w=v-q,y=a*p+b*w,z=q+b*p+c*w;p=2*y-p;q=2*z-q;o[i]=m0*v+m1*y+m2*z}this.p=p;this.q=q}}
const FR=[.97,.85,.70,.50,.30,.15,.05,0];
// "for how much of the time was the sound above this loudness": 8 loudness values from a count
const shares=(h,n,out,at)=>{let sum=0,top=-1,k=7;for(let i=0;i<n;i++)sum+=h[i];if(sum<1e-6){for(let j=0;j<8;j++)out[at+j]=0;return}
 for(let i=n-1;i>=0;i--)if(h[i]>sum*2e-3){top=i;break}out[at+7]=(top+1)/n;let up=0;k=6;for(let i=n-1;i>=0&&k>=0;i--){const v=h[i]/sum;while(k>=0&&up+v>=FR[k]){out[at+k]=(i+1-(FR[k]-up)/Math.max(v,1e-9))/n;k--}up+=v}while(k>=0)out[at+k--]=0;for(let j=6;j>=0;j--)if(out[at+j]>out[at+j+1])out[at+j]=out[at+j+1]};
const ROWS=732,COL=ROWS+64+NP;
const REF=[45.5,47.2,49.2,50.4,50.7,49.6,51.2,48.7,43.5,35.1,36.3,32.8,30.9,28.7,27.6,23.0,14.4,15.2,16.0,16.8,16.9,16.4,15.4,15.9,18.1,18.8];
class Song{
 constructor(rate=48000,T=0,tune=0){this.rate=rate;this.pickTune(tune);this.mine=new Float64Array(NP).fill(NaN);this.cur=new Float64Array(NP);this.grid=Uint8Array.from(this.o.grid);this.col=null;this.seed=20261224;this.reset(T)}
 val(n){const m=this.mine[n];return m===m?m:auto(n,this.U,this.solo?{...this.o,still:true}:this.o)}
 pickTune(n){this.tune=n;this.o=TUNES[n]||TUNES[0];this.six=15/this.o.bpm;this.N0=0;this.want=null}
 // another song: the old one fades out in 40 ms, then the new one starts from its first bar
 load(n){if(n!==this.tune||this.want!=null)this.want=n}
 swap(){const N=this.N,g=this.want;this.pickTune(g);this.N0=N;this.U=0;this.step=this.n12=0;this.grid.set(this.o.grid);for(let n=0;n<NP;n++)this.cur[n]=this.val(n);for(const v of this.pad){v.on=false;v.e=0}for(const v of this.lead)v.e=0;for(const v of this.bass)v.n=0;for(const k of this.kick)k.c=0,k.t=1e9;this.clap.t=1e9;this.clap.y=0;for(const h of this.hat)h.e=0;this.crash.e=0;this.crash.s=0;this.eL.fill(0);this.eR.fill(0);this.ef=[0,0];for(const d of this.dl)d.fill(0);this.ds.fill(0);this.gs=null;this.fade=0;this.ed=MAP[ID.etime](this.cur[ID.etime])/1000*this.rate*120/this.o.bpm;this.swapped?.(N/this.rate)}
 set(n,v){this.mine[n]=v==null?NaN:clamp(v)}
 back(){this.mine.fill(NaN);this.grid.set(this.o.grid)}
 noise(){let s=this.seed;s^=s<<13;s^=s>>>17;s^=s<<5;this.seed=s;return s*4.656613e-10}
 reset(T){const r=this.rate,F=()=>new Filter(r);T=Math.max(0,T);this.N=Math.round(T*r/B)*B;this.T=this.N/r;this.U=(this.N-this.N0)/r*this.o.bpm/120;this.k=0;for(let n=0;n<NP;n++)this.cur[n]=this.val(n);
  this.step=Math.ceil(this.U*8-1e-6);this.n12=Math.ceil(this.U*6-1e-6);this.colN=Math.floor(this.T*60);
  this.kick=[0,1].map(()=>({t:1e9,p:0,a:0,b:0,c:0,g:0,off:1}));this.kn=0;this.clap={t:1e9,x:0,y:0,g:0};this.hat=[0,1].map(()=>({e:0,c:0,l:0,r:0,t:1e9}));this.hn=0;this.tick=[0,1,2].map(()=>({t:1e9,p:0,f:0,e:0,c:0,g:0,q:0}));
  this.bass=[0,1,2].map(()=>({t:1e9,p:0,f:0,g:0,n:0,m:0}));this.bn=0;this.pad=Array.from({length:14},()=>({t:1e9,e:0,m:0,g:0,on:false,w:0,p:f32(6)}));this.pn=0;this.lead=Array.from({length:18},()=>({t:1e9,p:0,m:0,f:0,l:0,r:0,e:0,c:0,i:0,j:0,k:0,h:0,n:0,a:0,R:1,g:0}));this.ln=0;this.crash={t:1e9,e:0,s:0,p:0,g:0};
  for(const v of this.pad)for(let i=0;i<6;i++)v.p[i]=.5+.5*this.noise();
  this.buf={};for(const k of['K','CL','CR','HL','HR','BS','PL','PR','LL','LR','ML','MR','RL','RR','EL','ER','OL','OR','X','Y','NL','NR','DL','DR','WL','WR'])this.buf[k]=f32(B);
  const two=()=>[F(),F()];this.f={kc:F(),ch:two(),cl:two(),hh:two(),hi:two(),pl:two(),ph:two(),cr:two(),c1:two(),c2:two(),k1:F(),k2:F(),t1:two(),t2:two(),air:two(),e1:two(),e2:two(),e3:two(),fo:two(),x1:two(),x2:two(),sea:two(),dc:two(),lo:two()};
  for(const f of this.f.ph)f.high(70);for(const f of this.f.dc)f.high(24);for(const f of this.f.lo)f.high(30);this.f.kc.band(5000,.7);
  this.ph=f32(12);this.phase={lfo:0,pan:0,ph:0,ring:0,wow:0,sea:0};this.gateG=1;this.duck=0;this.duckE=0;this.gr=0;this.ho=[0,0];this.hc=0;
  const L=s=>Math.round(s*r);this.wowN=L(.05);this.wowL=f32(this.wowN);this.wowR=f32(this.wowN);this.wi=0;this.eN=L(1.6);this.eL=f32(this.eN);this.eR=f32(this.eN);this.ei=0;this.ed=MAP[ID.etime](this.cur[ID.etime])/1000*r*120/this.o.bpm;this.ef=[0,0];
  this.dl=[1433,1601,1867,2053,2251,2399,2617,2797].map(n=>f32(Math.round(n*r/48000)));this.di=new Int32Array(8);this.ds=f32(8);this.rh=[0,0,0,0];
  this.gN=L(.6);this.gL=f32(this.gN);this.gR=f32(this.gN);this.gi=0;this.gs=null;this.gx=0;this.fade=0;this.wide=1;this.tm=1;
  // for the pictures
  const n=4096;this.r={mono:f32(n),lo:f32(n),so:f32(n),wl:f32(n),wr:f32(n),d4:f32(1024),d8:f32(1024)};this.ri=0;this.r4=0;this.r8=0;this.a={d1:F(),d2:F(),e1:F(),e2:F(),lo:F(),so:F(),s2:F(),wl:F(),wr:F()};this.a.d1.low(1900,.54);this.a.d2.low(1900,1.31);this.a.e1.low(420,.54);this.a.e2.low(420,1.31);this.a.lo.low(160,.6);this.a.so.low(900,.6);this.a.s2.low(1500,.7);this.a.wl.low(1100,.7);this.a.wr.low(1100,.7);
  this.hs=Array.from({length:8},()=>f32(64));this.hw=f32(128);this.hb=Array.from({length:26},()=>f32(64));this.pun=f32(26);this.stem=f32(4);this.sp=f32(4);this.ms=0;this.cc=[1e-9,1e-9,1e-9];this.pl=f32(48);this.fft=0;this.lv=f32(26);
  // starting in the middle of a bar: the chord of this bar is already ringing
  const bar=Math.floor(this.U/2),el=(this.U-bar*2)*120/this.o.bpm;if(el>0&&!this.solo){this.chord(barOf(bar*16,n=>this.cur[n],this.o)[0],0);for(const v of this.pad)if(v.on){v.t=1;v.e=Math.min(1,el/this.now(ID.swell))}}}
 // ---- What happens on sixteenth s, at sample `at` of this block
 fire(s,at){const o=this.o,x=s&15,q=x&3,g=o.alt&&(s>>4&3)==3?o.alt:this.grid,c=this.cur,has=o.parts?o.parts(s>>4):'kchbpl',L=c[ID.loose],hum=()=>Math.round((.5+.5*this.noise())*L*.022*this.rate),vel=()=>1-L*.6*(.5+.5*this.noise()),val=n=>c[n],on=c[ID.on]>.5,bar=s>>4;
  if(on&&g[x]&&has.includes('k'))this.boom(at+hum(),vel());if(on&&g[16+x]&&has.includes('c'))this.snap(at+hum(),.42*vel());if(on&&g[32+x]&&has.includes('h'))this.tss(at+hum(),q==2,(q==2?.30:q==1?.13:.17)*vel(),q==2?.15:q==1?-.35:q==3?.4:0);
  if(on&&(bar&15)==15&&x>7&&has.includes('c'))this.snap(at,.06+.022*(x-7));
  if(g[48+x])this.low(barOf(s,val,o)[1]+(o.walk?o.walk[x]:0),at+hum(),(q==2?1:q==0?.95:.6)*vel(),x);
  if(x==0){this.chord(barOf(s,val,o)[0],at);if((bar&15)==0&&s>0&&has.includes('k'))Object.assign(this.crash,{t:-at,e:1,s:1,p:0,g:.30})}
  // a touched chord or voicing answers on the next eighth note, not on the next bar
  else if(!(x&1)&&(this.mine[ID.prog]>=0||this.mine[ID.voic]>=0)&&this.kp!==this.now(ID.prog)*8+this.now(ID.voic))this.chord(barOf(s,val,o)[0],at);
  for(const[m,v,d,b,p]of bells(s,val,o))this.bell(m,v*vel(),d,b,p,at+hum());
  if(on&&c[ID.perc]>.02){const h=MAP[ID.dens](c[ID.dens]),o=MAP[ID.rot](c[ID.rot]);if(euclid(h,16)[(x+16-o)&15])this.tk(0,1318.5,.018,at);if(!(x&1)&&euclid(Math.max(1,Math.round(h*.43)),8)[((x>>1)+8-(o>>1))&7])this.tk(2,523.25,.06,at)}
  const G=c[ID.grain];if(G>.09&&rnd(s,11)<G*1.05)this.gs={n:Math.max(200,Math.round(MAP[ID.gsize](c[ID.gsize])*this.rate)),at:(this.gi-Math.round(MAP[ID.gsize](c[ID.gsize])*this.rate)+this.gN*4)%this.gN,t:0,l:Math.round(this.rate*this.six)};}
 boom(at,g){const o=this.kick[this.kn],k=this.kick[this.kn^=1];o.off=.985;Object.assign(k,{t:-at,p:0,a:1,b:1,c:1,g,off:1});this.duckE=1;this.duckT=-at}
 snap(at,g){Object.assign(this.clap,{t:-at,g})}
 tss(at,open,g,pan){const h=this.hat[this.hn^=1],l=MAP[ID.hlen](this.cur[ID.hlen])*(open?1.5:.53);Object.assign(h,{t:-at,e:1,c:Math.exp(-1/(l*this.rate)),l:g*Math.cos((pan+1)*Math.PI/4)*1.414,r:g*Math.sin((pan+1)*Math.PI/4)*1.414})}
 tk(i,f,l,at){const c=this.cur[ID.perc];Object.assign(this.tick[i],{t:-at,p:0,f:f/this.rate,e:1,c:Math.exp(-1/(l*this.rate)),g:.20*c*c*(i==2?1.6:1),q:i})}
 low(m,at,g){const b=this.bass[this.bn=(this.bn+1)%3];Object.assign(b,{t:-at,p:0,m,g:.46*g,n:Math.round(MAP[ID.blen](this.cur[ID.blen])*this.rate)})}
 chord(ns,at){this.kp=this.now(ID.prog)*8+this.now(ID.voic);for(const v of this.pad)v.on=false;const up=MAP[ID.voic](this.cur[ID.voic]),st=MAP[ID.strum](this.cur[ID.strum])*this.rate;ns.forEach((m,i)=>{const v=this.pad[this.pn=(this.pn+1)%14];v.t=-at-Math.round(i*st);v.e=0;v.m=m+(i<up?12:0);v.g=(m<50?.8:1)/20.8*1.05*1.55;v.on=true})}
 bell(m,g,d,b,pan,at){const v=this.lead[this.ln=(this.ln+1)%18],r=this.rate,c=this.cur,l=MAP[ID.ldec](c[ID.ldec])*d,br=c[ID.fm];Object.assign(v,{t:-at,p:0,m,l:g*1.05*Math.cos((pan+1)*Math.PI/4)*1.414,r:g*1.05*Math.sin((pan+1)*Math.PI/4)*1.414,g:g/.21,e:1,c:Math.exp(-1/(l*r)),i:b*MAP[ID.fm](br)/TAU,j:Math.exp(-1/(.04*(1+3*Math.max(0,br-.35))*r)),k:.22,h:Math.exp(-1/(.08*r)),n:Math.round(Math.min(3,Math.max(1.1,l*4))*r),a:Math.round(Math.max(.0015,MAP[ID.latk](c[ID.latk])-.0009)*r),R:pick(RATIO,c[ID.ratio])})}
 key(m){this.bell(m-this.now(ID.trans),.34,1.5,.7,0,0)} now(n){return MAP[n](this.cur[n])}
 // ---- 32 samples
 block(L,R,o){const r=this.rate,c=this.cur,b=this.buf,f=this.f,N=this.N,T=this.T=N/r,M0=N-this.N0,U=this.U=M0/r*this.o.bpm/120;
  if((this.k++&3)==0)for(let n=0;n<NP;n++){const v=this.val(n);c[n]+=(v-c[n])*(LIST[n][3]=='c'&&n!=ID.cross?1:.22)}
  const L16=r*this.six,sw=c[ID.swing]*.5;if(this.solo)this.step=this.n12=1e9;for(;;){const at=this.step*L16+(this.step&1?sw*L16:0)-M0;if(at>=B)break;this.fire(this.step++,Math.max(0,Math.round(at)))}
  for(;;){const at=this.n12*L16*4/3-M0;if(at>=B)break;const j=this.n12++%12,h=MAP[ID.dens](c[ID.dens]);if(c[ID.on]>.5&&c[ID.perc]>.02&&euclid(Math.max(2,Math.round(h*.7)),12)[(j+12-Math.floor(c[ID.rot]*11.99))%12])this.tk(1,1568,.012,Math.max(0,Math.round(at)))}
  const lev=n=>{const v=c[n]/.75;return v*v},tm=2**((this.now(ID.trans)+this.now(ID.tune)/100)/12);this.tm+=(tm-this.tm)*.2;const tune=this.tm;
  const{K,CL,CR,HL,HR,BS,PL,PR,LL,LR,ML,MR,RL,RR,EL,ER,OL,OR,X,Y,NL,NR,DL,DR,WL,WR}=b;for(const k in b)b[k].fill(0);let s=this.seed;for(let i=0;i<B;i++){s^=s<<13;s^=s>>>17;s^=s<<5;NL[i]=s*8.06e-10;s^=s<<13;s^=s>>>17;s^=s<<5;NR[i]=s*8.06e-10}this.seed=s;
  // kick
  {const pm=2**(this.now(ID.kpitch)/12)/r,ca=Math.exp(-1/(this.now(ID.klen)*r)),c1=Math.exp(-1/(.021*r)),c2=Math.exp(-1/(.09*r)),dr=this.now(ID.kdrive),g=.92*lev(ID.lk)*(1.8/dr)**.25,att=1/(.0004*r),cc=Math.exp(-1/(.004*r));let any=false;
   for(const k of this.kick){if(k.c<2e-4&&k.t>0||k.t>4e8)continue;let{t,p,a,b:q,c:e,g:v,off}=k;for(let i=0;i<B;i++,t++){if(t<0)continue;a*=c1;q*=c2;e*=ca*off;p+=pm*(47+170*a+32*q);K[i]+=g*v*th(dr*sin(p)*e)*(t*att<1?t*att:1);if(t<900){X[i]+=NL[i]*.55*v*g*cc**t;any=true}}Object.assign(k,{t,p,a,b:q,c:e})}
   if(any){f.kc.run(X);for(let i=0;i<B;i++){K[i]+=X[i]*.30;X[i]=0}}}
  // clap
  {const k=this.clap;if(k.t<r*.03||k.y>2e-4){const l=Math.exp(-1/(this.now(ID.slen)*r)),q=Math.exp(-1/(.007*r)),g=k.g*lev(ID.ls)*1.05,t1=Math.round(.011*r),t2=Math.round(.021*r),t3=Math.round(.03*r);let{t,x,y}=k;for(let i=0;i<B;i++,t++){if(t<0)continue;if(t==0){x=1;y=0}if(t==t1||t==t2)x+=1;if(t==t3)y=1;x*=q;y*=l;const e=(x+y)*g;CL[i]=NL[i]*e;CR[i]=NR[i]*e}k.t=t;k.x=x;k.y=y;
    const z=this.now(ID.stone);f.ch[0].high(900*z);f.ch[1].same(f.ch[0]);f.cl[0].low(6200*Math.sqrt(z));f.cl[1].same(f.cl[0]);f.ch[0].run(CL);f.ch[1].run(CR);f.cl[0].run(CL);f.cl[1].run(CR)}}
  // hats and ticks
  {let any=false;const g=.9*lev(ID.lh);for(const h of this.hat){if(h.e<2e-4)continue;any=true;let{t,e}=h;const{c:k,l,r:q}=h;for(let i=0;i<B;i++,t++){if(t<0)continue;e*=k;HL[i]+=NL[i]*e*l*g;HR[i]+=NR[i]*e*q*g}h.t=t;h.e=e}
   if(any||this.hc-->0){if(any)this.hc=40;const z=this.now(ID.htone);f.hh[0].high(z,.6);f.hh[1].same(f.hh[0]);f.hi[0].high(z*.9,1.2);f.hi[1].same(f.hi[0]);f.hh[0].run(HL);f.hh[1].run(HR);f.hi[0].run(HL);f.hi[1].run(HR)}
   for(const k of this.tick){if(k.e<2e-4)continue;let{t,p,e}=k;const pl=k.q==1?.4:k.q==2?1.1:1.35,pr=k.q==1?1.35:k.q==2?.9:.4;for(let i=0;i<B;i++,t++){if(t<0)continue;e*=k.c;p+=k.f;const y=sin(p)*e*k.g;HL[i]+=y*pl;HR[i]+=y*pr}k.t=t;k.p=p;k.e=e}}
  // bass
  {const dr=this.now(ID.bdrive),g=lev(ID.lb)*(1.7/dr)**.3,ra=1/(.004*r),rr=1/(.05*r);for(const k of this.bass){if(k.t>=k.n)continue;let{t,p}=k;const q=440*2**((k.m-69)/12)/r*tune;for(let i=0;i<B;i++,t++){if(t<0||t>=k.n)continue;p+=q;const e=Math.min(1,t*ra,(k.n-t)*rr);BS[i]+=th(dr*sin(p)+.4*dr/1.7*sin(2*p))*e*k.g*g}k.t=t;k.p=p}}
  // pad: up to 14 notes, 3 waves each side
  {const at=1/(this.now(ID.swell)*r),rel=1/(.3*r),d=this.now(ID.det)/8.8*9,u=c[ID.wave],rich=Math.min(1,u*2),ev=c[ID.even]*(1-ease(u*2-1)),g0=lev(ID.lp),ga=rich,gs=1-rich,sq2=ev<.995;
   for(const v of this.pad){if(v.t<0){v.t+=B;if(v.t<0)continue}if(!v.on&&v.e<=0)continue;const e0=v.e,e1=v.on?Math.min(1,e0+at*B):Math.max(0,e0-rel*B),st=(e1-e0)/B,base=440*2**((v.m-69)/12)/r*tune;v.e=e1;const g=v.g*g0;
    for(let j=0;j<6;j++){const O=j<3?PL:PR,dt=base*2**((j%3==0?-d:j%3==1?d*.12:d)*(j<3?-1:1)/1200),inv=1/dt;let p=v.p[j],e=e0*g;const ds=st*g;for(let i=0;i<B;i++){p+=dt;if(p>=1)p-=1;let w=2*p-1;if(p<dt){const q=p*inv;w-=2*q-q*q-1}else if(p>1-dt){const q=(p-1)*inv;w-=q*q+2*q+1}
      if(sq2){let z=p+.5;if(z>=1)z-=1;let y=2*z-1;if(z<dt){const q=z*inv;y-=2*q-q*q-1}else if(z>1-dt){const q=(z-1)*inv;y-=q*q+2*q+1}w=w*ev+(w-y)*.8*(1-ev)}
      if(gs>.001)w=w*ga-SN[p*4096|0]*gs*.9;e+=ds;O[i]+=w*e}v.p[j]=p}}
   // LFO on the pad filter, then the phaser
   this.phase.lfo=U%1;const x=frac(U),m=c[ID.lfos],sn=Math.sin(TAU*x),tr=Math.asin(clamp(sn*.9995,-1,1))/1.5708,sr=Math.tanh(sn*9),lf=m<.5?mix(sn,tr,m*2):mix(tr,sr,m*2-1),D=c[ID.lfod]**1.6;this.lf=(this.lf||0)+(lf-(this.lf||0))*.25;
   f.pl[0].low(clamp(this.now(ID.pcut)*2**(this.lf*D*3.2),120,18000),.7+D*2);f.pl[1].same(f.pl[0]);f.pl[0].run(PL);f.pl[1].run(PR);f.ph[0].run(PL);f.ph[1].run(PR);
   const pd=c[ID.phd];this.phase.ph=frac(this.phase.ph+this.now(ID.phr)*B/r);for(let ch=0;ch<2;ch++){const O=ch?PR:PL,z=this.ph,o0=ch*6,fc=clamp(this.now(ID.phf)*2**(1.3*Math.sin(TAU*(this.phase.ph+ch*.13))*(.3+.7*pd)),80,12000),t=Math.tan(Math.PI*fc/r),a=(t-1)/(t+1),fb=.55*pd,w=.5*Math.min(1,pd*1.4);let y=z[o0+4];for(let i=0;i<B;i++){const dry=O[i];let v=dry+y*fb;for(let j=0;j<4;j++){const n=a*v+z[o0+j];z[o0+j]=v-a*n;v=n}y=v;O[i]=dry*(1-w)+v*w}z[o0+4]=y}}
  // bells
  {const g=lev(ID.ll);for(const v of this.lead){if(v.t>=v.n||v.e<1e-4)continue;let{t,p,e,i:I,k:h}=v;const q=440*2**((v.m-69)/12)/r*tune,ia=1/v.a,rr=1/(.02*r);for(let i=0;i<B;i++,t++){if(t<0)continue;if(t>=v.n)break;p+=q;e*=v.c;I*=v.j;h*=v.h;const y=(sin(p+I*sin(v.R*p))+h*sin(2*p))*e*Math.min(1,t*ia,(v.n-t)*rr)*g;LL[i]+=y*v.l;LR[i]+=y*v.r}v.t=t;v.p=p;v.e=e;v.i=I;v.k=h}
   const F=c[ID.fold];if(F>.01){const d=1+6*F,w=Math.min(1,F*2.5),z=.318/d**.25;for(let i=0;i<B;i++){LL[i]=mix(LL[i],z*sin(d*LL[i]*.5),w);LR[i]=mix(LR[i],z*sin(d*LR[i]*.5),w)}}}
  // a bar line once every 16 bars
  {const k=this.crash;if(k.e>3e-4||k.t<0){const ce=Math.exp(-1/(.5*r)),cs=Math.exp(-1/(.65*r)),cp=Math.exp(-1/(.12*r));for(let i=0;i<B;i++,k.t++){if(k.t<0)continue;k.e*=ce;k.s*=cs;const u=Math.min(1,k.t/(.002*r));k.p+=(36+54*Math.exp(-k.t/(.12*r)))/r;X[i]=NL[i]*k.e*u*.7*k.g;Y[i]=NR[i]*k.e*u*.7*k.g;K[i]+=sin(k.p)*k.s*u*k.g}f.cr[0].band(1500,.35);f.cr[1].same(f.cr[0]);f.cr[0].run(X);f.cr[1].run(Y);for(let i=0;i<B;i++){HL[i]+=X[i];HR[i]+=Y[i]}}}
  // the kick pushes the music down (Threshold, Ratio, Attack, Release)
  {const ta=this.now(ID.atk)*r,cr=Math.exp(-1/(this.now(ID.rel)*r)),over=clamp(-this.now(ID.thr)/10,0,1.6),dep=clamp((1-1/this.now(ID.rat))*over*.95,0,.97);let e=this.duckE,t=this.duckT||0,a=this.duck;const ka=1-Math.exp(-1/ta);for(let i=0;i<B;i++,t++){if(t>=0)e*=cr;a+=((t>=0?e:0)-a)*(e>a?ka:1);WL[i]=1-dep*a}this.duckE=e;this.duckT=t;this.duck=a;this.pump=dep*a}
  // sends, before the music is processed: room and echo
  {const w=this.now(ID.rmix)/100*.55,q=this.now(ID.elev);for(let i=0;i<B;i++){const d=WL[i],dl=.45+.55*d;RL[i]=(K[i]*.05+CL[i]*.25+HL[i]*.08+PL[i]*.35*d+LL[i]*.45*dl)*w;RR[i]=(K[i]*.05+CR[i]*.25+HR[i]*.08+PR[i]*.35*d+LR[i]*.45*dl)*w;EL[i]=(LL[i]+CL[i]*.35+PL[i]*.12*d)*q;ER[i]=(LR[i]+CR[i]*.35+PR[i]*.12*d)*q;DL[i]=K[i]+BS[i]+CL[i]+HL[i]+PL[i]*d+LL[i]*dl;DR[i]=K[i]+BS[i]+CR[i]+HR[i]+PR[i]*d+LR[i]*dl;ML[i]=PL[i]*d+LL[i]*dl;MR[i]=PR[i]*d+LR[i]*dl}}
  this.tap(K,CL,CR,BS,PL,PR,ML,MR);
  // grains: a slice of the last moment, again and again
  {const gl=this.gL,gr=this.gR,n=this.gN;let j=this.gi,g=this.gs;for(let i=0;i<B;i++){gl[j]=ML[i];gr[j]=MR[i];if(g){const k=g.t%g.n,a=(g.at+k)%n,e=Math.min(1,k/60,(g.n-k)/60),w=Math.min(1,g.t/90,(g.l-g.t)/90);ML[i]=mix(ML[i],gl[a]*e*1.1,w);MR[i]=mix(MR[i],gr[a]*e*1.1,w);if(++g.t>=g.l)g=this.gs=null}if(++j>=n)j=0}this.gi=j}
  // gate, ring, crush, pan, width, wow and spread
  {const G=c[ID.gate],gd=Math.min(1,Math.max(0,G-.02)*1.15),len=this.now(ID.gatel)/100,rd=c[ID.ringd]**1.5*.9,rf=this.now(ID.ringf)/r,hold=1+15*c[ID.crush]**2,wd=c[ID.width]*2,pd=c[ID.pan]*.95;this.phase.pan=frac(this.phase.pan+this.now(ID.panr)*B/r);const an=Math.sin(TAU*this.phase.pan)*pd,pl=Math.min(1,1-an),pr=Math.min(1,1+an);let q=this.gateG,rp=this.phase.ring,[h0,h1]=this.ho,hc=this.hq||0;const ks=1-Math.exp(-1/(.0015*r));
   for(let i=0;i<B;i++){const x=frac((M0+i)/L16),open=x<len?1:1-gd;q+=(open-q)*ks;let l=ML[i]*q,m=MR[i]*q;if(rd>.0005){rp+=rf;const z=1-rd+rd*sin(rp)*1.4;l*=z;m*=z}if(hold>1.02){if(--hc<=0){hc+=hold;h0=l;h1=m}l=h0;m=h1}ML[i]=l;MR[i]=m}this.gateG=q;this.phase.ring=rp%1e6;this.ho=[h0,h1];this.hq=hc;
   const w=c[ID.wow]**1.5,bl=this.wowL,br=this.wowR,n=this.wowN,hs=this.now(ID.haas)*r*Math.min(1,c[ID.haas]*4);this.phase.wow=T;const dep=w*.0026*r,a0=dep*(1+Math.sin(TAU*.7*T)*.8+Math.sin(TAU*5.3*T)*.12),a1=dep*(1+Math.sin(TAU*.7*(T+B/r))*.8+Math.sin(TAU*5.3*(T+B/r))*.12);this.hs1=(this.hs1??hs)+(hs-(this.hs1??hs))*.08;let j=this.wi;for(let i=0;i<B;i++){bl[j]=ML[i];br[j]=MR[i];const d=2+mix(a0,a1,i/B),d2=d+this.hs1,rd1=(buf,d)=>{let p=j-d;if(p<0)p+=n;if(p>=n)p=0;const k=p|0,u=p-k;return buf[k]+(buf[k+1>=n?0:k+1]-buf[k])*u};const l=rd1(bl,d),m=rd1(br,d2),M=(l+m)*.5,S=(l-m)*.5*wd;ML[i]=(M+S)*pl;MR[i]=(M-S)*pr;if(++j>=n)j=0}this.wi=j;this.r.wl.set(ML,this.ri);this.r.wr.set(MR,this.ri)}
  // drive: the curve drawn in the Drive window
  {const d=this.now(ID.drive),k=mix(Math.tanh(d),1,.5),g=1/Math.sqrt(d/k),hard=c[ID.hard]>.5,G=1.9;for(let i=0;i<B;i++){const a=(ML[i]+BS[i])*G*d,z=(MR[i]+BS[i])*G*d;OL[i]=(hard?clamp(a*.8,-1,1):th(a))/k*g/G*1.02;OR[i]=(hard?clamp(z*.8,-1,1):th(z))/k*g/G*1.02}}
  // echo
  {const n=this.eN,a=this.eL,z=this.eR,to=Math.min(this.now(ID.etime)/1000*r*120/this.o.bpm,n-4),fb=this.now(ID.efb);let j=this.ei,d=this.ed,[u,v]=this.ef;const k=1-Math.exp(-TAU*5200/r);for(let i=0;i<B;i++){d+=(to-d)*.00045;let p=j-d;if(p<0)p+=n;if(p>=n)p=0;const q=p|0,w=p-q,q1=q+1>=n?0:q+1,l=a[q]+(a[q1]-a[q])*w,m=z[q]+(z[q1]-z[q])*w;u+=(l-u)*k;v+=(m-v)*k;a[j]=EL[i]+v*fb;z[j]=ER[i]*.6+u*fb;OL[i]+=u;OR[i]+=v;RL[i]+=u*.10;RR[i]+=v*.10;if(++j>=n)j=0}this.ei=j;this.ed=d;this.ef=[u,v]}
  // room: 8 echoes feeding each other
  {const t60=this.now(ID.rsize),kd=1-Math.exp(-TAU*this.now(ID.rtone)*1.25/r),kh=1-Math.exp(-TAU*210/r),D=this.dl,I=this.di,S=this.ds,g=this.rg||(this.rg=f32(8)),h=this.rh;for(let k=0;k<8;k++)g[k]=10**(-3*D[k].length/(r*t60));const norm=.30*Math.sqrt(2.9/t60)**.7,v=this.rv||(this.rv=f32(8));
   for(let i=0;i<B;i++){h[0]+=(RL[i]-h[0])*kh;h[1]+=(RR[i]-h[1])*kh;const l=RL[i]-h[0],m=RR[i]-h[1];let sum=0;for(let k=0;k<8;k++){const y=D[k][I[k]];S[k]+=(y-S[k])*kd;v[k]=S[k]*g[k];sum+=v[k]}sum*=.25;for(let k=0;k<8;k++){D[k][I[k]]=v[k]-sum+(k&1?m:l)*(k&2?-1:1)+1e-20;if(++I[k]>=D[k].length)I[k]=0}const d=.35+.65*WL[i];OL[i]+=(v[0]-v[2]+v[4]-v[6])*norm*d*1.9;OR[i]+=(v[1]-v[3]+v[5]-v[7])*norm*d*1.9}}
  // drums against music
  {const x=c[ID.blend],gd=clamp(2-2*x),gm=clamp(2*x);for(let i=0;i<B;i++){OL[i]=OL[i]*gm+(CL[i]+HL[i])*gd;OR[i]=OR[i]*gm+(CR[i]+HR[i])*gd;X[i]=K[i]*gd}}
  // the filter: the kick keeps half of itself
  {const fc=this.now(ID.cut),q=this.now(ID.res),w=ease((c[ID.cut]-.90)/.06)*ease((.5-c[ID.res])/.2),A=f.c1,C=f.c2;A[0].low(fc,Math.max(.54,q*.7));A[1].same(A[0]);C[0].low(fc,Math.max(1.1,q));C[1].same(C[0]);f.k1.same(A[0]);f.k2.same(C[0]);const lv=1/Math.sqrt(Math.max(1,q*.55));for(let ch=0;ch<2;ch++){const O=ch?OR:OL;Y.set(O);A[ch].run(Y);C[ch].run(Y);for(let i=0;i<B;i++)O[i]=mix(Y[i]*lv,O[i],w)}Y.set(X);f.k1.run(Y);f.k2.run(Y);for(let i=0;i<B;i++){const k=X[i]*.45+.55*mix(Y[i],X[i],w);OL[i]+=k;OR[i]+=k}}
  // sea and crackle
  if(!this.solo){const S=c[ID.sea];if(S>.02){this.phase.sea+=B/r*.18;const w=(.5-.5*Math.cos(TAU*this.phase.sea))**2,g=S*S*.55*(.12+w);for(let i=0;i<B;i++){X[i]=NL[i]*g;Y[i]=NR[i]*g}f.sea[0].low(300+2600*w,.6);f.sea[1].same(f.sea[0]);f.sea[0].run(X);f.sea[1].run(Y);for(let i=0;i<B;i++){OL[i]+=X[i];OR[i]+=Y[i]}}
   const C=c[ID.crack];if(C>.02){const rate=.00001+.0009*C*C;let e=this.ce||0,v=this.cv||0;for(let i=0;i<B;i++){if((NL[i]*.5773+1)*.5<rate){e=(.10+.5*Math.abs(NR[i]))*C*(.35+1.2*C);v=NR[i]>0?1:-1}e*=.80;const y=e*v+NR[i]*C*C*.0035;OL[i]+=y;OR[i]+=y*.8}this.ce=e;this.cv=v}}
  // tone
  {const two=(p,k)=>{p[1].same(p[0]);p[0].run(OL);p[1].run(OR)},t=this.now(ID.tilt);if(Math.abs(t)>.05){f.t1[0].down(700,-t*.5);two(f.t1);f.t2[0].up(900,t*.5);two(f.t2)}const a=this.now(ID.air);if(Math.abs(a)>.05){f.air[0].up(8500,a);two(f.air)}
   const e=(p,F,G,q)=>{const g=this.now(G);if(Math.abs(g)>.05){p[0].bell(this.now(F),q,g);two(p)}};e(f.e1,ID.f1,ID.g1,.8);e(f.e2,ID.f2,ID.g2,1.1);e(f.e3,ID.f3,ID.g3,.8);const g=this.now(ID.focg);if(g>.05){f.fo[0].bell(this.now(ID.foc),2.6,g);two(f.fo)}
   const Z=c[ID.cross];if(Z>.01){f.x1[0].low(this.now(ID.lowx),.6);f.x1[1].same(f.x1[0]);f.x2[0].high(this.now(ID.highx),.6);f.x2[1].same(f.x2[0]);for(let ch=0;ch<2;ch++){const O=ch?OR:OL;f.x1[ch].into(O,X);f.x2[ch].into(O,Y);for(let i=0;i<B;i++){const m=O[i]-X[i]-Y[i];O[i]=mix(O[i],X[i]*1.15+Y[i]*1.25+th(m*3.4)*.16,Z)}}}}
  // loudness, ceiling, out
  {const by=c[ID.byp]>.5?1:0;this.by=(this.by||0)+(by-(this.by||0))*.1;const w=this.by,g=.625*10**((this.now(ID.loud)+this.o.gain)/20),ce=10**(this.now(ID.ceil)/20),up=Math.min(1.9,(.80/ce)**.75);f.dc[0].run(OL);f.dc[1].run(OR);let pk=0,fa=this.fade;const mono=X;for(let i=0;i<B;i++){const l=OL[i]*(1-w)*g+DL[i]*.56*w,m=OR[i]*(1-w)*g+DR[i]*.56*w,a=Math.abs(l),z=Math.abs(m);if(a>pk)pk=a;if(z>pk)pk=z;OL[i]=ce*th(l/ce)*up*.955;OR[i]=ce*th(m/ce)*up*.955;mono[i]=(OL[i]+OR[i])*.5;if(this.want!=null)fa=Math.max(0,Math.min(fa,1)-1/(.04*r));else if(fa<1)fa+=1/(.06*r);const q=fa<1?fa:1;L[o+i]=OL[i]*q;R[o+i]=OR[i]*q}this.fade=fa;const gr=clamp((20*Math.log10(Math.max(pk/ce,1e-4))+3)/12);this.gr=Math.max(gr,this.gr*Math.exp(-B/r/.23));this.watch(mono,OL,OR)}
  this.N+=B;if(this.N*60>=(this.colN+1)*r)this.column();if(this.want!=null&&this.fade<=0)this.swap()}
 run(L,R,n){for(let i=0;i<n;i+=B)this.block(L,R,i)}
 // ---- For the pictures: listen to every sample
 tap(K,CL,CR,BS,PL,PR,ML,MR){const u=this.bits||(this.bits=new Uint32Array((this.fl=f32(1)).buffer)),fl=this.fl,h=this.hs,S=[K,K,CL,CR,BS,BS,PL,PR],pk=this.sp;for(let k=0;k<8;k++){const x=S[k],H=h[k];let m=0;for(let i=0;i<B;i++){const a=Math.abs(x[i]);if(a>m)m=a;fl[0]=a*.60;const q=((u[0]&0x7fffffff)>>>20)-952;if(q>=0)H[q>63?63:q]++}if(m>pk[k>>1])pk[k>>1]=m}}
 watch(m,l,rr){const r=this.r,q=this.ri,A=this.a,H=this.hw,X=this.wx||(this.wx=f32(B)),Y=this.wy||(this.wy=f32(B));let ms=this.ms,[a,b,c]=this.cc;const k=1-Math.exp(-1/(.12*this.rate)),k2=1-Math.exp(-1/(.10*this.rate));for(let i=0;i<B;i++){const x=m[i];r.mono[q+i]=x;const z=Math.abs(x)*142|0;H[z>127?127:z]++;ms+=(x*x-ms)*k;a+=(l[i]*rr[i]-a)*k2;b+=(l[i]*l[i]-b)*k2;c+=(rr[i]*rr[i]-c)*k2}this.ms=ms;this.cc=[a,b,c];
  X.set(m);A.lo.run(X);r.lo.set(X,q);X.set(m);A.so.run(X);A.s2.run(X);r.so.set(X,q);X.set(r.wl.subarray(q,q+B));A.wl.run(X);Y.set(r.wr.subarray(q,q+B));A.wr.run(Y);
  const P=this.pl;for(let i=0;i<B;i+=2){const M=(X[i]+Y[i])*.5,S=(Y[i]-X[i])*.5,e=M*M+S*S,n=Math.min(47,Math.max(0,(Math.atan2(S,Math.abs(M)+1e-9)/Math.PI+.5)*48|0));P[n]+=e}r.wl.set(X,q);r.wr.set(Y,q);
  X.set(m);A.d1.run(X);A.d2.run(X);for(let i=0;i<B;i+=4)r.d4[this.r4++&1023]=X[i];A.e1.run(X);A.e2.run(X);for(let i=0;i<B;i+=8)r.d8[this.r8++&1023]=X[i];this.ri=(q+B)&4095;
  this.fft+=B;if(this.fft*240>=this.rate){this.fft-=this.rate/240;this.bands()}}
 bands(){const Z=this.z||(this.z={re:f32(512),im:f32(512),w:Float32Array.from({length:256},(_,i)=>.5-.5*Math.cos(TAU*i/255)),W:Float32Array.from({length:512},(_,i)=>.5-.5*Math.cos(TAU*i/511)),pA:f32(257),pB:f32(257),pC:f32(257)}),{re,im,w,W,pA,pB,pC}=Z,r=this.r;
  re.fill(0);im.fill(0);for(let i=0;i<256;i++){re[i]=r.d8[(this.r8-256+i)&1023]*w[i];im[i]=r.d4[(this.r4-256+i)&1023]*w[i]}fft(re,im);for(let k=0;k<=256;k++){const j=(512-k)&511,a=re[k]+re[j],b=im[k]-im[j],c=im[k]+im[j],d=re[j]-re[k];pA[k]=(a*a+b*b)*.25*64;pB[k]=(c*c+d*d)*.25*16}
  im.fill(0);for(let i=0;i<512;i++)re[i]=r.mono[(this.ri-512+i)&4095]*W[i];fft(re,im);for(let k=0;k<=256;k++)pC[k]=re[k]*re[k]+im[k]*im[k];
  const lv=this.lv,q=Math.exp(-1/240/.16);for(let k=0;k<26;k++){const lo=38*1.256923**k,hi=lo*1.256923,p=k<9?pA:k<16?pB:pC,df=this.rate/(k<9?4096:k<16?2048:512),i0=lo/df,i1=hi/df;let e=0;if(i1-i0<2){const c=Math.sqrt(i0*i1),i=c|0;e=(p[i]+(p[i+1]-p[i])*(c-i))*Math.max(1,i1-i0)}else for(let i=Math.ceil(i0);i<i1;i++)e+=p[i];
   const d=10*Math.log10(e+1e-9);this.raw=this.raw||f32(26);this.raw[k]=d;const v=clamp((d-(REF[k]||0)+21)/21);lv[k]=v;this.pun[k]=Math.max(v,this.pun[k]*q);const h=this.hb[k],x=v*63,i=x|0,u=x-i;h[i]+=1-u;if(u>0)h[i+1]+=u}}
 // 1/60 s of everything, as one column of numbers
 column(){const v=this.vv||(this.vv=f32(COL)),r=this.r,q=this.ri,S=this.r,c=this.cur;v.fill(0);
  const keep=Math.exp(-1/60/.11);for(let k=0;k<26;k++){shares(this.hb[k],64,v,k*8);const h=this.hb[k];for(let i=0;i<64;i++)h[i]*=keep}
  const ks=Math.exp(-1/60/.16);for(let k=0;k<8;k++){shares(this.hs[k],64,v,208+k*8);const h=this.hs[k];for(let i=0;i<64;i++)h[i]*=ks}
  shares(this.hw,128,v,272);for(let i=0;i<128;i++)this.hw[i]*=.42;
  v[280]=c[ID.cut];v[281]=c[ID.cut];v[282]=Math.exp(-frac(this.U*2)*5);
  let z=q-512-240,best=1e9,at=z;for(let i=-420;i<420;i++){const a=S.lo[(z+i)&4095],b=S.lo[(z+i+1)&4095];if(a<0&&b>=0&&Math.abs(i)<best){best=Math.abs(i);at=z+i}}for(let i=0;i<128;i++)v[283+i]=.5+.5*clamp(S.so[(at-480+Math.round(i*960/127))&4095]*1.16,-1,1);
  for(let i=0;i<96;i++){const j=(q-1080+Math.round(i*1040/95))&4095;v[411+i]=.5+.5*clamp(S.wl[j]*2.1,-1,1);v[507+i]=.5+.5*clamp(S.wr[j]*2.1,-1,1)}
  const tr=this.now(ID.trans),put=(m,a)=>{const n=m+tr-36;if(n>=0&&n<48&&a>.002)v[603+n]=Math.max(v[603+n],clamp((20*Math.log10(a)+24)/24)**1.25)};for(const n of this.lead)if(n.t>0&&n.t<n.n)put(n.m,n.e*n.g*Math.min(1,n.t/n.a));for(const n of this.pad)if(n.e>0)put(n.m,.34*n.e*(1-.5*this.pump));for(const n of this.bass)if(n.t>0&&n.t<n.n)put(n.m,.85*Math.min(1,n.g/.46));
  let top=1e-9;const P=this.pl,Q=this.plo||(this.plo=f32(48));for(let i=0;i<48;i++)Q[i]=((P[i-2]||0)+3*(P[i-1]||0)+4*P[i]+3*(P[i+1]||0)+(P[i+2]||0))/12;for(let i=0;i<48;i++)if(Q[i]>top)top=Q[i];this.plt=Math.max(top,(this.plt||0)*.985);for(let i=0;i<48;i++){v[651+i]=clamp((10*Math.log10(Q[i]/this.plt+1e-9)+30)/30);P[i]*=.55}
  const[a,b,d]=this.cc;v[699]=.5+.5*clamp(a/Math.sqrt(b*d+1e-12),-1,1);v[700]=clamp((10*Math.log10(this.ms+1e-9)+34)/28);v[701]=Math.max(this.gr,this.pump*.0);
  for(let k=0;k<26;k++)v[702+k]=this.pun[k];const F=[.09,.10,.05,.05],G=[1,.60,.70,.72];for(let k=0;k<4;k++){const x=Math.min(1,this.sp[k]/G[k]);this.stem[k]=Math.max(x,this.stem[k]*Math.exp(-1/60/F[k]));this.sp[k]=0;v[728+k]=this.stem[k]**.85}
  for(let i=0;i<64;i++)v[ROWS+i]=this.grid[i];for(let n=0;n<NP;n++)v[ROWS+64+n]=c[n];
  const out=new Uint8Array(COL);for(let i=0;i<COL;i++)out[i]=clamp(v[i])*255+.5;const n=this.colN;this.colN=Math.floor(this.N*60/this.rate);if(this.col)this.col(n,out)}
}
const fft=(re,im)=>{const n=512;for(let i=1,j=0;i<n;i++){let b=n>>1;for(;j&b;b>>=1)j^=b;j^=b;if(i<j){let t=re[i];re[i]=re[j];re[j]=t;t=im[i];im[i]=im[j];im[j]=t}}
 for(let l=2;l<=n;l<<=1){const h=l>>1,s=4096/l;for(let k=0;k<h;k++){const wr=SN[(k*s+1024)&4095],wi=-SN[k*s];for(let i=k;i<n;i+=l){const j=i+h,x=re[j]*wr-im[j]*wi,y=re[j]*wi+im[j]*wr;re[j]=re[i]-x;im[j]=im[i]-y;re[i]+=x;im[i]+=y}}}};
Object.assign(Song,{TUNES,LIST,ID,NP,ROWS,COL,auto,show,MAP,euclid,B});
globalThis.Song=Song;if(typeof module!=='undefined'&&module.exports)module.exports=Song;
if(typeof registerProcessor==='function')registerProcessor('song',class extends AudioWorkletProcessor{
 constructor(o){super();const p=o.processorOptions||{};const s=this.s=new Song(sampleRate,0,p.tune||0);s.solo=!!p.solo;if(p.N0)s.N0=Math.round(p.N0*sampleRate/B)*B;if(p.mine)p.mine.forEach((v,n)=>s.set(n,v));if(p.grid)s.grid.set(p.grid);s.reset(p.T||0);s.swapped=t=>this.port.postMessage(['base',t]);s.col=(n,a)=>this.port.postMessage([n,a],[a.buffer]);this.first=true;this.on=true;
  this.port.onmessage=e=>{const[k,a,b]=e.data;if(k=='set')s.set(a,b);else if(k=='grid')s.grid[a]=b;else if(k=='key')s.key(a);else if(k=='back')s.back();else if(k=='tune')s.load(a);else if(k=='end')this.on=false}}
 process(_,[o]){if(this.first){this.first=false;this.port.postMessage(['at',currentTime,this.s.T])}this.s.run(o[0],o[1]||o[0],o[0].length);return this.on}})
})();
