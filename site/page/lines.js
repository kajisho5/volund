// The lines behind the page: 96 lines on the GPU that keep changing shape. Every shape is a formula, and the song moves it.
// 0 word, 1 wave, 2 knob, 3 horizon, 4 strings, 5 sphere, 6 torus, 7 broken blocks, 8 at rest
const Lines=(()=>{'use strict';
const L=96,ROWS=96,BANDS=64,KEEP=720;
// 26 bands made into 64 on one smooth curve
const SMOOTH=Array.from({length:BANDS},(_,k)=>{const x=k/(BANDS-1)*25,i=Math.floor(x),t=x-i,b=[(1-t)**3/6,(3*t**3-6*t*t+4)/6,(-3*t**3+3*t*t+3*t+1)/6,t**3/6];return b.map((w,j)=>[Math.min(25,Math.max(0,i-1+j)),w])});
const FORMS=`
uniform vec4 at0,at1; uniform ivec2 form; uniform vec2 go; uniform vec4 lev,swing; uniform vec3 ptr; uniform vec2 track;
uniform float asp,T,px,beat,loud,val,brk,wide,step_,rise; uniform vec2 view; uniform sampler2D W,H,M;
const float PI=3.14159265,L=96.;
struct Q{vec3 p;float w;float a;};
float hash(float n){return fract(sin(n*127.1)*43758.5453);}
float hash2(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453);}
float noise(vec2 p){vec2 i=floor(p),f=p-i;f=f*f*(3.-2.*f);return mix(mix(hash2(i),hash2(i+vec2(1,0)),f.x),mix(hash2(i+vec2(0,1)),hash2(i+vec2(1,1)),f.x),f.y)*2.-1.;}
float band(float u,float r){u=clamp(u,0.,1.);return (texture(H,vec2(u,r)).r*2.+texture(H,vec2(u-.02,r)).r+texture(H,vec2(u+.02,r)).r)*.25;}
float wav(float s){float d=1./128.;return (texture(W,vec2(s,.5)).r*2.+texture(W,vec2(s-d*.6,.5)).r+texture(W,vec2(s+d*.6,.5)).r)*.25;}
vec3 turn(vec3 p,float a,float b){float c=cos(a),s=sin(a);p.xz=mat2(c,-s,s,c)*p.xz;c=cos(b);s=sin(b);p.yz=mat2(c,-s,s,c)*p.yz;return p;}

Q word(float i,float s,vec4 at){
  float x=(s-.5)*2.08*asp,t=mix(1.,-1.,i),half_=at.z/wide,y=at.y+(t<0.?1.06+at.y:1.06-at.y)*t*(.40+.60*t*t);
  float m=texture(M,vec2((x-at.x)/at.z*.5+.5,(at.y-y)/half_*.5+.5)).r;
  m*=smoothstep(0.,1.,rise*2.4-(x/asp*.5+.5)*1.4);
  float far=length(vec2(x-at.x,(y-at.y)*1.6));
  // a forged pattern: the lines flow around slow knots, and lie flat where the letters are
  float n=noise(vec2(x*.9+T*.05,y*1.7-T*.03)),n2=noise(vec2(x*2.3-T*.06+n,y*3.1+n*1.4));
  float calm=smoothstep(half_*2.6,half_*.9,abs(y-at.y));
  y+=(n*.16+n2*.05)*(1.-calm*.93)*(1.+loud*.5);
  y+=m*(.006+.014*beat);
  y+=beat*.02*sin(far*16.-T*7.)*exp(-far*1.2);
  return Q(vec3(x,y,0.),mix(.0008+.0016*max(n+.2,0.),.0036+.0012*beat,m),mix(.16+.62*max(n+n2*.6,0.),1.,m)*mix(mix(.55,1.,smoothstep(half_,half_*3.,abs(y-at.y))),1.,m));}

// one line, straight (bend 0) or bent into a knob (bend 1). The last line is the thick one
Q curve(float i,float s,vec4 at,float bend){
  float k=i*2.-1.,j=1.-i,main_=smoothstep(1.-1.5/L,1.,i),R=at.z,turn_=max(bend,.0001)*1.5*PI;
  float len=mix(2.08*asp,R*1.5*PI,bend),rho=len/turn_,f=(s-.5)*turn_;
  float w=wav(s)*.62*min(1.,at.z*1.6)*k,u=abs(s-.5)*2.;
  float out_=pow(j,1.5)*1.5,ring=out_*R*(1.+.10*sin(T*.4+j*5.))+band(mix(.05,.95,abs(s-val)),j*.55)*.42*sqrt(j)*(1.-j*.4);
  float n=mix(w,ring,bend);
  vec2 c=vec2(at.x*bend,at.y+R*bend-rho);
  // far lines close the circle, so they look like sound going out
  vec2 p=c+vec2(sin(f),cos(f))*(rho+n);
  float on=1.-smoothstep(val-.0015,val+.0015,s);
  float wd=mix(mix(.0009,.0085,main_),mix(.0010,mix(.0024,.030*(R/.6),on),main_),bend);
  float a=mix(mix(.10+.24*abs(k),1.,main_),mix(.75*pow(1.-j,2.6),mix(.55,1.,on),main_),bend);
  a*=mix(1.,mix(smoothstep(1.,.9,u),1.,main_),bend);
  return Q(vec3(p,0.),wd,a);}

Q horizon(float i,float s,vec4 at){
  float x=(s-.5)*2.,d=1.-i,h=band(1.-abs(x)*.98,d),e=exp(-x*x*1.8);
  vec3 p=vec3(x*max(asp,1.)*2.9,h*h*.80*e*(1.-d*.30)+.02*noise(vec2(x*6.,d*9.)),mix(-6.4,.55,i));
  p.y-=.62;p=turn(p,0.,-.13);p.y+=at.y+.62-.55;p.x+=at.x;
  float f=exp(-d*2.0);return Q(p,mix(.0008,.0040,f)*(1.+h),mix(.10,.95,f)*smoothstep(0.,.05,d+.03));}

Q strings(float i,float s,vec4 at){
  s=(s-.5)/view.x+.5; // from edge to edge of the canvas, which is higher than the screen
  float x=(i-.5)*2.08*asp,y=(s-.5)*2.12,a=.16,w=.0008;
  for(int k=0;k<4;k++){float c=at.x+(float(k)-1.5)*at.z,d=x-c,g=exp(-d*d/(.004+at.z*at.z*.05));
    float top=mix(track.x,track.y,lev[k]); // the string is held at its circle, and swings on both sides of it
    float hum=sin(PI*s*float(k==0?1:k==1?5:k==2?2:3))*cos(T*(k==0?47.:k==1?83.:k==2?61.:38.))*smoothstep(.02,.26,abs(y-top));
    float here=1.-step(.5,abs(i*(L-1.)-floor((c/(2.08*asp)+.5)*(L-1.)+.5))); x+=(c-x)*here; x+=g*swing[k]*.085*hum*min(1.,at.z*3.); a+=g*swing[k]*.5;
    float on=smoothstep(track.x-.003,track.x+.003,y)*(1.-smoothstep(top-.003,top+.003,y)),in_=step(track.x,y)*step(y,track.y); w=mix(w,mix(.0016+.0012*in_,.0125*min(1.,at.z*2.6),on),here); a=mix(a,mix(mix(.30,.75,in_),1.,on),here);}
  return Q(vec3(x,y,0.),w,a);}

Q sphere(float i,float s,vec4 at){
  float th=i*PI,ph=s*2.*PI;vec3 n=vec3(sin(th)*cos(ph),cos(th),sin(th)*sin(ph));
  float v=band(.5-.5*cos(ph*3.),abs(n.y)*.45)*sin(th),r=1.+.17*v*v+.05*noise(n.xy*1.3+vec2(T*.25,n.z*1.1))+.035*beat;
  vec3 p=turn(n*r*at.z,T*.22,.42),q=turn(n,T*.22,.42);
  float li=clamp(dot(q,normalize(vec3(-.45,.75,.55)))*.6+.4,0.,1.);
  return Q(p+vec3(at.xy,0.),mix(.0006,.0072,li*li)*min(1.,at.z*1.7),mix(.30,1.,li));}

Q torus(float i,float s,vec4 at){
  i*=(L-1.)/L;float u=i*2.*PI,v=s*2.*PI,r=.40+.12*band(fract(i*2.)<.5?fract(i*2.)*2.:2.-fract(i*2.)*2.,.0);
  vec3 c=vec3(cos(u),0.,sin(u)),n=c*cos(v)+vec3(0,sin(v),0),p=turn((c+n*r)*at.z*.74,T*.16,.62+.1*sin(T*.2)),q=turn(n,T*.16,.62);
  float li=clamp(dot(q,normalize(vec3(-.4,.8,.5)))*.6+.4,0.,1.);
  return Q(p+vec3(at.xy,0.),mix(.0006,.0078,li*li)*min(1.,at.z*1.6),mix(.28,1.,li));}

// what a wrong block length does: the same lines, cut and moved. brk 0 puts them back
Q blocks(float i,float s,vec4 at){
  float x=(s-.5)*2.08*asp,b=floor(s*7.),e=abs(fract(s*7.)-.5)*2.,y=(i-.5)*2.*at.z;
  y+=(.055*sin(x*3.4+i*2.2+T*.9)+.03*sin(x*7.1-T*1.3+i*4.))*(.7+loud);
  y+=brk*(hash(b+3.)-.5)*1.15*at.z+brk*.05*sin(T*13.+b*4.)*beat;
  float cut=1.-step(.02,brk)*step(.925,e);
  return Q(vec3(x,at.y+y,0.),mix(.0009,.0034,pow(1.-abs(i-.5)*2.,1.5)),(.16+.75*pow(1.-abs(i-.5)*2.,1.3))*cut);}

Q rest(float i,float s,vec4 at){float x=(s-.5)*2.08*asp;return Q(vec3(x,at.y+(i-.5)*at.z*2.+.02*sin(x*2.+T*.3+i*7.),0.),.0008,.22);}

Q one(int f,float i,float s,vec4 at){
  if(f==0)return word(i,s,at);if(f==1)return curve(i,s,at,0.);if(f==2)return curve(i,s,at,1.);if(f==3)return horizon(i,s,at);if(f==4)return strings(i,s,at);
  if(f==5)return sphere(i,s,at);if(f==6)return torus(i,s,at);if(f==7)return blocks(i,s,at);return rest(i,s,at);}

Q now(float i,float s){
  Q q;
  if(go.x<=0.){q=one(form.x,i,s,at0);q.a*=at0.w;}
  else if(form.x+form.y==3&&form.x*form.y==2){q=curve(i,s,mix(at0,at1,go.x),form.x==1?go.x:1.-go.x);q.a*=mix(at0.w,at1.w,go.x);}
  else{ // each line leaves a little after the one before it
    float k=clamp(go.x*1.5-.5*(form.x==4||form.y==4?s:abs(i-.5)*2.),0.,1.);k=k*k*(3.-2.*k);
    Q a=one(form.x,i,s,at0),b=one(form.y,i,s,at1);
    q=Q(mix(a.p,b.p,k),mix(a.w,b.w,k),mix(a.a*at0.w,b.a*at1.w,k));q.p.y+=.10*sin(PI*k)*sin(q.p.x*2.6+i*6.+T);}
  if(ptr.z>0.){vec2 d=q.p.xy-ptr.xy;float r=.20;q.p.xy+=d/sqrt(dot(d,d)+.012)*vec2(.25,1.)*ptr.z*.13*exp(-dot(d,d)/(r*r));q.w*=1.+ptr.z*1.6*exp(-dot(d,d)/(r*r*1.6));}
  return q;}
vec2 flat_(vec3 p){return p.xy*3.2/(3.2-p.z);}
`;
const HEAD='#version 300 es\nprecision highp float;precision highp int;precision highp sampler2D;\n';
const LINE=HEAD+FORMS+`
out float e,half_,alpha;
void main(){float i=float(gl_InstanceID)/(L-1.),s=float(gl_VertexID>>1)*step_,side=float(gl_VertexID&1)*2.-1.,d=step_*.5;
  Q q=now(i,s);vec2 a=flat_(now(i,s-d).p),b=flat_(now(i,s+d).p),t=b-a;float l=length(t);t=l>1e-6?t/l:vec2(1,0);
  float w=q.w*3.2/(3.2-q.p.z),thin=max(w,.55*px);alpha=q.a*min(1.,w/thin*1.15);half_=thin/px;e=side*(half_+1.);
  vec2 p=flat_(q.p)+vec2(-t.y,t.x)*side*(thin+px);gl_Position=vec4(p.x/asp,p.y*view.x+view.y,-q.p.z*.11,1.);}`;
const INK=HEAD+`in float e,half_,alpha;uniform vec3 ink;out vec4 o;void main(){float a=alpha*clamp(half_-abs(e)+.5,0.,1.);o=vec4(ink*a,a);}`;
const FILL=HEAD+FORMS+`void main(){float i=(float(gl_InstanceID)+float(gl_VertexID&1))/(L-1.),s=float(gl_VertexID>>1)*step_*2.;Q q=now(i,s);vec2 p=flat_(q.p);gl_Position=vec4(p.x/asp,p.y*view.x+view.y,-q.p.z*.11+.0045,1.);}`;
const NONE=HEAD+`out vec4 o;void main(){o=vec4(0.);}`;
let gl,cv,line,fill,tex,steps=420,lost=false,mask=null;
const cols=Array(KEEP).fill(null),hist=new Uint8Array(BANDS*ROWS),wave=new Float32Array(128),lev=[.75,.75,.75,.75],swing=[0,0,0,0];
const program=(v,f)=>{const p=gl.createProgram();for(const[t,s]of[[gl.VERTEX_SHADER,v],[gl.FRAGMENT_SHADER,f]]){const o=gl.createShader(t);gl.shaderSource(o,s);gl.compileShader(o);if(!gl.getShaderParameter(o,gl.COMPILE_STATUS)&&!gl.isContextLost())throw Error(gl.getShaderInfoLog(o));gl.attachShader(p,o)}
  gl.linkProgram(p);if(!gl.getProgramParameter(p,gl.LINK_STATUS)&&!gl.isContextLost())throw Error(gl.getProgramInfoLog(p));const u={};for(let i=0,n=gl.getProgramParameter(p,gl.ACTIVE_UNIFORMS);i<n;i++){const k=gl.getActiveUniform(p,i).name;u[k]=gl.getUniformLocation(p,k)}return{p,u}};
const texture=(w,h,inside,kind,type)=>{const t=gl.createTexture();gl.bindTexture(gl.TEXTURE_2D,t);for(const k of[gl.TEXTURE_MIN_FILTER,gl.TEXTURE_MAG_FILTER])gl.texParameteri(gl.TEXTURE_2D,k,gl.LINEAR);for(const k of[gl.TEXTURE_WRAP_S,gl.TEXTURE_WRAP_T])gl.texParameteri(gl.TEXTURE_2D,k,gl.CLAMP_TO_EDGE);if(w)gl.texImage2D(gl.TEXTURE_2D,0,inside,w,h,0,kind,type,null);return t};
function start(canvas){cv=canvas;gl=cv.getContext('webgl2',{antialias:false,alpha:true,depth:true,powerPreference:'high-performance'});if(!gl)return false;
  line=program(LINE,INK);fill=program(FILL,NONE);gl.pixelStorei(gl.UNPACK_ALIGNMENT,1);
  tex=[texture(128,1,gl.R16F,gl.RED,gl.FLOAT),texture(BANDS,ROWS,gl.R8,gl.RED,gl.UNSIGNED_BYTE),texture(0)];gl.bindVertexArray(gl.createVertexArray());
  gl.enable(gl.BLEND);gl.blendFunc(gl.ONE,gl.ONE_MINUS_SRC_ALPHA);gl.depthFunc(gl.LEQUAL);if(mask)letters(mask);return true}
// The letters come from the same outlines as the logo. `paths` are [d, x] in units of a twelfth of the letter height
function letters(m){mask=m;if(!gl)return;const c=document.createElement('canvas'),pad=m.pad,s=Math.min(16,2000/(m.w+2*pad));c.width=Math.ceil((m.w+2*pad)*s);c.height=Math.ceil((m.h+2*pad)*s);const g=c.getContext('2d');g.fillStyle='#fff';for(const[d,x]of m.paths){g.setTransform(s,0,0,s,(pad+x)*s,(pad+m.h)*s);g.fill(new Path2D(d),'evenodd')}
  gl.bindTexture(gl.TEXTURE_2D,tex[2]);gl.texImage2D(gl.TEXTURE_2D,0,gl.R8,gl.RED,gl.UNSIGNED_BYTE,c);gl.generateMipmap(gl.TEXTURE_2D);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR_MIPMAP_LINEAR);m.wide=(m.w+2*pad)/(m.h+2*pad);m.grow=(m.w+2*pad)/m.w}
function size(){const d=Math.min(2,devicePixelRatio||1),w=Math.round(cv.clientWidth*d),h=Math.round(cv.clientHeight*d);if(cv.width!=w||cv.height!=h){cv.width=w;cv.height=h}steps=w>1400?480:w>800?400:300}
// One column of numbers per 1/60 second, straight from the song
const column=(n,a)=>{a.row=Uint8Array.from(SMOOTH,s=>s[0][1]*a[702+s[0][0]]+s[1][1]*a[702+s[1][0]]+s[2][1]*a[702+s[2][0]]+s[3][1]*a[702+s[3][0]]);cols[((n%KEEP)+KEEP)%KEEP]=a};
const col=n=>cols[((n%KEEP)+KEEP)%KEEP];
function hear(T,dt){const n=Math.floor(T*60),a=col(n);if(!a)return null;for(let i=0;i<128;i++)wave[i]+=((a[283+i]/127.5-1)-wave[i])*.6;for(let r=0;r<ROWS;r++){const b=col(n-r*2);if(b)hist.set(b.row,r*BANDS);else hist.fill(0,r*BANDS,(r+1)*BANDS)}
  for(let k=0;k<4;k++){const v=a[728+k]/255;swing[k]=v>swing[k]?v:swing[k]*Math.exp(-dt/.35)}return a}
const calmer=x=>x*x*(3-2*x);
/** `v`: {f: which shape, between two; places: [[form, x, y, size, strength]…]; val, lev, track, brk, ptr, ink; tall: the height of the screen; lift: where the canvas begins on the rail} */
function draw(T,dt,v){if(!gl||lost)return;const a=hear(T,dt),w=cv.width,h=cv.height,n=Math.min(v.places.length-1,Math.floor(v.f)),A=v.places[n],B=v.places[Math.min(v.places.length-1,n+1)],k=v.f-n;
  gl.viewport(0,0,w,h);gl.clearColor(0,0,0,0);gl.depthMask(true);gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
  gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,tex[0]);gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,128,1,gl.RED,gl.FLOAT,wave);gl.activeTexture(gl.TEXTURE1);gl.bindTexture(gl.TEXTURE_2D,tex[1]);gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,BANDS,ROWS,gl.RED,gl.UNSIGNED_BYTE,hist);gl.activeTexture(gl.TEXTURE2);gl.bindTexture(gl.TEXTURE_2D,tex[2]);
  const deep=x=>x==3||x==5||x==6,set=q=>{const u=q.u;gl.useProgram(q.p);const f=(k,...x)=>u[k]&&gl['uniform'+x.length+'f'](u[k],...x);
    f('at0',A[1],A[2],A[3],A[4]);f('at1',B[1],B[2],B[3],B[4]);if(u.form)gl.uniform2i(u.form,A[0],B[0]);f('go',calmer(k),k);f('lev',...v.lev);f('swing',...swing);f('ptr',...v.ptr);f('track',...v.track);
    const H=cv.clientHeight,s=h/H;f('asp',w/s/v.tall);f('T',T%600);f('px',2/s/v.tall);f('view',v.tall/H,1-(v.tall-2*v.lift)/H);f('beat',a?a[728]/255:0);f('loud',a?a[700]/255:0);f('val',v.val);f('brk',v.brk);f('wide',mask?mask.wide:6);f('step_',1/steps);f('rise',v.rise);if(u.W)gl.uniform1i(u.W,0);if(u.H)gl.uniform1i(u.H,1);if(u.M)gl.uniform1i(u.M,2)};
  if(deep(A[0])||deep(B[0])){gl.enable(gl.DEPTH_TEST);gl.colorMask(false,false,false,false);set(fill);gl.drawArraysInstanced(gl.TRIANGLE_STRIP,0,steps+2,A[0]==6||B[0]==6?L:L-1);gl.colorMask(true,true,true,true);}else gl.disable(gl.DEPTH_TEST);
  gl.depthMask(false);set(line);gl.uniform3f(line.u.ink,...v.ink);gl.drawArraysInstanced(gl.TRIANGLE_STRIP,0,2*(steps+1),L)}
return{start,size,draw,column,letters,col,lose(x){lost=x},get grow(){return mask?.grow||1},swing}})();
