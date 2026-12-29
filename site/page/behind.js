/** `<v-behind hold="…"></v-behind>`: a picture behind the words, moved by the browser and not by a script.
 *  After the finger has left, Safari on an iPhone tells a page where it is only once in 4 to 7 frames. A picture that a script moves to follow the words falls behind them, then jumps.
 *  In the sections that `hold` selects, the canvas stands still on the screen. Everywhere else it goes with the page. Both happen without a script.
 *  Draw on its `canvas`. Call `place(now)` once a frame, then draw. Everything is placed on the rail, which is as high as the screen and lies on it while the picture stands still:
 *  a point at `y` on the rail is at `y - lift` on the canvas, and a word at `y` on the screen is at `y - rail` on the rail. */
class Behind extends HTMLElement{
  connectedCallback(){
    if(this.rail)return;this.canvas=document.createElement('canvas');this.rail=document.createElement('div');this.rail.append(this.canvas);this.append(this.rail);this.setAttribute('aria-hidden','true');
    // more than the screen, so that there is picture left on both sides until the script hears of the next step
    Object.assign(this.style,{position:'absolute',left:0,top:0,width:'100%',zIndex:this.style.zIndex||0,pointerEvents:'none'});Object.assign(this.rail.style,{position:'sticky',top:0,height:'100svh'});Object.assign(this.canvas.style,{position:'absolute',left:0,width:'100%',height:'calc(100lvh + 600px)'});
    this.lift=-300;this.canvas.style.top='-300px';this.free=false;this.speed=this.when=0;this.seen=null;this.at=-1;new ResizeObserver(()=>this.measure()).observe(document.body);
    addEventListener('touchstart',()=>this.free=false,{passive:true});for(const n of['touchend','touchcancel'])addEventListener(n,e=>this.free=!e.touches.length,{passive:true});this.measure();
  }
  /** The stretches of the page where the picture stands still. It lets go when the next section has come up a quarter of the screen, and takes hold again when 30 % is left to go. */
  measure(){
    const high=this.rail.offsetHeight,zero=document.body.getBoundingClientRect().top,all=document.body.offsetHeight,runs=[];
    for(const e of this.hasAttribute('hold')?document.querySelectorAll(this.getAttribute('hold')):[]){const r=e.getBoundingClientRect(),a=r.top-zero,b=r.bottom-zero,last=runs.at(-1);last&&a-last[1]<high*.55?last[1]=Math.max(last[1],b):runs.push([a,b])}
    this.runs=runs.map(([a,b])=>[a<high*.3?0:a-high*.3,Math.min(all,b+high*.25)]);this.at=-1;
  }
  place(now){
    const high=this.rail.offsetHeight,tall=this.canvas.clientHeight,paper=document.body.getBoundingClientRect(),y=-paper.top;
    // how far the page has gone since it last said where it was: the speed before, getting slower. 0.025 s is the way to the screen
    let gone=(now-this.when)/1e3;if(this.seen===null)this.seen=y;
    if(y!==this.seen){this.speed=gone>0&&gone<.2?(y-this.seen)/gone*(1-gone):0;this.seen=y;this.when=now;gone=0}gone+=.025;
    const ahead=this.free&&gone<.2?this.speed*gone*(1-gone):0;
    if(this.runs.length){let k=0;while(k<this.runs.length-1&&y+high/2>(this.runs[k][1]+this.runs[k+1][0])/2)k++;if(k!==this.at){this.at=k;this.style.top=this.runs[k][0]+'px';this.style.height=this.runs[k][1]-this.runs[k][0]+'px'}}
    else if(this.at<0){this.at=0;this.style.height=high+'px'}
    // put the canvas back over the screen when little is left on one side, with more of it on the side the page is going to. It must not make the page longer
    const rail=this.rail.getBoundingClientRect().top,end=paper.bottom-tall,over=high-tall;let top=rail+this.lift;
    if(top>Math.min(-140,end)||top<over+140){const want=Math.round(Math.min(Math.abs(rail)<1?-300:top>-140?-400:-200,end));if(want!==top){this.lift+=want-top;top=want;this.canvas.style.top=this.lift+'px'}}
    return this.now={rail,lift:this.lift,high,tall,ahead,held:Math.abs(rail)<1};
  }
  /** Where an element is on the canvas. Say `still` when it stands still on the screen too, inside something sticky */
  spot(e,still){const r=e.getBoundingClientRect(),{rail,lift,ahead,held}=this.now;return{x:r.left,y:r.top-rail-lift-ahead*(held-!!still),width:r.width,height:r.height}}
}
customElements.define('v-behind',Behind);
