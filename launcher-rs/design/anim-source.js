
(function(){
'use strict';
const OLD_SRC='DATAURL', NEW_SRC='DATAURL';
const W=1000,H=620,CX=500,CY=310,IPX=560,IPY=272;
// ---- timeline (seconds) ----
const T_FROST=0.35,BEATS=[.6,.8,1.15,1.35],T_CRACK=1.5,T_SHATTER=2.0,T_BIRD=3.35,T_IGNITE=4.26,T_TRACE=4.5,T_FILL=4.66,T_FLAP=4.72,T_WAVE=5.12,T_IRIS=5.18,T_DISS=5.22,
  T_DIM=5.75,T_OVER=6.35,T_TITLE=6.42,T_OUT=12.4,T_FLY=T_OUT+.25,T_LAND=T_OUT+.9,T_END=13.8;
const T_HOLD=T_OUT-.001,T_WAIT=3;
const CHAPTERS=[['Attente',-1],['Gel',0],['Éclats',T_SHATTER],['Harfang',T_BIRD],['Onde',T_WAVE],['Bienvenue',T_DIM],['Neige',T_OUT],['Tour',99]];
// ---- math ----
const clamp=(x,a,b)=>x<a?a:x>b?b:x, cl01=x=>x<0?0:x>1?1:x, lerp=(a,b,t)=>a+(b-a)*t;
const sstep=(a,b,x)=>{x=cl01((x-a)/(b-a));return x*x*(3-2*x)};
const eOutC=x=>1-Math.pow(1-x,3), eInC=x=>x*x*x, eIO=x=>x<.5?4*x*x*x:1-Math.pow(-2*x+2,3)/2;
const eOutQ=x=>1-Math.pow(1-x,4), eOutExpo=x=>x>=1?1:1-Math.pow(2,-10*x), eOutQuint=x=>1-Math.pow(1-x,5);
const eOutBack=(x,s=1.70158)=>{const c3=s+1;return 1+c3*Math.pow(x-1,3)+s*Math.pow(x-1,2)};
const D2R=Math.PI/180, TAU=Math.PI*2;
function rng(seed){return function(){seed|=0;seed=seed+0x6D2B79F5|0;let t=Math.imul(seed^seed>>>15,1|seed);t=t+Math.imul(t^t>>>7,61|t)^t;return((t^t>>>14)>>>0)/4294967296}}
const mk=(w,h)=>{const c=document.createElement('canvas');c.width=Math.max(1,Math.ceil(w));c.height=Math.max(1,Math.ceil(h));return c};

// ---- canvas / DPR ----
const cv=document.getElementById('cv'), ctx=cv.getContext('2d');
let S=1;
function resize(){const r=cv.getBoundingClientRect();const dpr=Math.min(2,window.devicePixelRatio||1);cv.width=Math.max(2,Math.round(r.width*dpr));cv.height=Math.max(2,Math.round(r.height*dpr));S=cv.width/W}
new ResizeObserver(resize).observe(cv);resize();
let SHX=0,SHY=0,CZ=1;
// stage transform with camera zoom (about the centre) + shake
function T(a,b,c,d,e,f){const z=CZ;ctx.setTransform(S*z*a,S*z*b,S*z*c,S*z*d,S*(CX+z*(e-CX)+SHX),S*(CY+z*(f-CY)+SHY))}
function T0(){T(1,0,0,1,0,0)}

// ---- palette (cached strings) ----
const COL={night:'#05070a',green:'#3ddc84',mint:'#7dffb2',blue:'#7cc4ff',ice:'#cfe9ff',white:'#ffffff',deep:'#04150c'};
const RGB={white:[255,255,255],ice:[207,233,255],blue:[124,196,255],mint:[125,255,178],green:[61,220,132]};
function glowSprite(rgb,size,hard){const c=mk(size,size),x=c.getContext('2d'),r=size/2,g=x.createRadialGradient(r,r,0,r,r,r);
  const s=`${rgb[0]},${rgb[1]},${rgb[2]}`;
  if(hard){g.addColorStop(0,`rgba(255,255,255,1)`);g.addColorStop(.12,`rgba(${s},.95)`);g.addColorStop(.3,`rgba(${s},.28)`);g.addColorStop(1,`rgba(${s},0)`)}
  else{g.addColorStop(0,`rgba(${s},1)`);g.addColorStop(.25,`rgba(${s},.55)`);g.addColorStop(.55,`rgba(${s},.16)`);g.addColorStop(1,`rgba(${s},0)`)}
  x.fillStyle=g;x.fillRect(0,0,size,size);return c}
const CK=['white','ice','blue','mint','green'];
const SPR=CK.map(k=>glowSprite(RGB[k],48,true));   // particle flakes
const GLO={};CK.forEach(k=>GLO[k]=glowSprite(RGB[k],256,false)); // big soft glows
const DARK=(function(){const c=mk(256,256),x=c.getContext('2d'),g=x.createRadialGradient(128,128,0,128,128,128);g.addColorStop(0,'rgba(3,6,10,.92)');g.addColorStop(.5,'rgba(3,6,10,.62)');g.addColorStop(1,'rgba(3,6,10,0)');x.fillStyle=g;x.fillRect(0,0,256,256);return c})();
// feather textures: tapered S-curved blade, white base -> colour -> clear tip, narrow outer vane, faded trailing vane, barbs + bright rachis
const FW=48,FH=320;
function featherTex(kind,c0,c1,c2){const c=mk(FW,FH),x=c.getContext('2d');
  const pts=[];const N=48;
  for(let i=0;i<=N;i++){const v=i/N;let hw;
    if(kind==='P')hw=Math.pow(Math.sin(Math.PI*Math.min(1,Math.pow(v,.62))),.55)*(v>.8?1-(v-.8)*1.6:1);
    else if(kind==='S')hw=Math.pow(Math.sin(Math.PI*Math.min(1,Math.pow(v,.5)*.5+.5*v)),.3);
    else hw=Math.pow(Math.sin(Math.PI*Math.min(1,Math.pow(v,.45))),.28);
    const cx=FW/2+FW*.07*Math.sin(v*Math.PI*1.2)-FW*.03*v; // S-curve
    pts.push([cx,hw*FW*.46,FH-v*FH])}
  x.beginPath();x.moveTo(pts[0][0],FH);for(const p of pts)x.lineTo(p[0]+p[1]*.62,p[2]);for(let i=pts.length-1;i>=0;i--)x.lineTo(pts[i][0]-pts[i][1],pts[i][2]);x.closePath();
  const g=x.createLinearGradient(0,FH,0,0);g.addColorStop(0,'rgba(255,255,255,0)');g.addColorStop(.05,'rgba(255,255,255,.95)');g.addColorStop(.2,c0);g.addColorStop(.62,c1);g.addColorStop(1,c2);
  x.fillStyle=g;x.fill();
  // trailing-vane alpha falloff
  x.globalCompositeOperation='destination-in';const h=x.createLinearGradient(0,0,FW,0);h.addColorStop(0,'rgba(0,0,0,.42)');h.addColorStop(.5,'rgba(0,0,0,.9)');h.addColorStop(1,'rgba(0,0,0,1)');x.fillStyle=h;x.fillRect(0,0,FW,FH);
  // barbs
  x.globalCompositeOperation='source-atop';x.strokeStyle='rgba(255,255,255,.2)';x.lineWidth=1;
  for(let y=FH*.95;y>10;y-=8){const v=1-y/FH,cx=FW/2+FW*.07*Math.sin(v*Math.PI*1.2)-FW*.03*v;x.beginPath();x.moveTo(cx,y);x.lineTo(FW,y-14);x.moveTo(cx,y);x.lineTo(0,y-18);x.stroke()}
  // rachis
  x.globalCompositeOperation='source-over';const q=x.createLinearGradient(0,FH,0,0);q.addColorStop(0,'rgba(255,255,255,0)');q.addColorStop(.06,'rgba(255,255,255,.95)');q.addColorStop(.85,'rgba(230,248,255,.15)');q.addColorStop(1,'rgba(230,248,255,0)');
  x.strokeStyle=q;x.lineWidth=1.6;x.beginPath();for(let i=0;i<=N;i++){const p=pts[i];i?x.lineTo(p[0],p[2]):x.moveTo(p[0],p[2])}x.stroke();return c}
const FT={
  P:featherTex('P','rgba(170,255,210,.9)','rgba(61,220,132,.6)','rgba(124,196,255,0)'),
  P2:featherTex('P','rgba(190,232,255,.9)','rgba(124,196,255,.6)','rgba(125,255,178,0)'),
  S:featherTex('S','rgba(125,255,178,.85)','rgba(61,220,132,.55)','rgba(124,196,255,.05)'),
  S2:featherTex('S','rgba(207,233,255,.85)','rgba(124,196,255,.55)','rgba(61,220,132,.05)'),
  C:featherTex('C','rgba(235,248,255,.9)','rgba(207,233,255,.55)','rgba(125,255,178,.08)')};
// light ray texture
const RAY=(function(){const c=mk(32,512),x=c.getContext('2d');const g=x.createLinearGradient(0,512,0,0);g.addColorStop(0,'rgba(220,245,255,.9)');g.addColorStop(.3,'rgba(160,220,255,.3)');g.addColorStop(1,'rgba(125,255,178,0)');
  x.fillStyle=g;x.beginPath();x.moveTo(13,512);x.lineTo(19,512);x.lineTo(32,0);x.lineTo(0,0);x.closePath();x.fill();return c})();
// aurora curtain textures: many soft overlapping columns (stretched glow blobs), bright lower hem, mint->ice tops; tiled horizontally
function curtainTex(seed,lo,hi){const CW=1024,CH=256,c=mk(CW,CH),x=c.getContext('2d'),R=rng(seed);x.globalCompositeOperation='lighter';
  const put=(img,cx,y,w,h,a)=>{x.globalAlpha=a;for(const o of [-CW,0,CW])x.drawImage(img,cx+o-w/2,y,w,h)};
  for(let i=0;i<70;i++){const cx=R()*CW,w=24+R()*70,h=150+R()*110;put(GLO[hi],cx,CH-h-10+R()*20,w,h*1.1,.10+R()*.14)}
  for(let i=0;i<80;i++){const cx=R()*CW,w=20+R()*56,h=80+R()*90;put(GLO[lo],cx,CH-h-4,w,h,.12+R()*.18)}
  for(let i=0;i<60;i++){const cx=R()*CW,w=26+R()*60,h=24+R()*30;put(GLO[i%3?lo:'white'],cx,CH-h-8+R()*8,w,h,.12+R()*.16)}
  x.globalAlpha=1;x.globalCompositeOperation='destination-in';const g=x.createLinearGradient(0,0,0,CH);g.addColorStop(0,'rgba(0,0,0,0)');g.addColorStop(.35,'rgba(0,0,0,.55)');g.addColorStop(.86,'rgba(0,0,0,1)');g.addColorStop(1,'rgba(0,0,0,0)');x.fillStyle=g;x.fillRect(0,0,CW,CH);
  return c}
const CURT=[curtainTex(11,'green','blue'),curtainTex(23,'mint','ice'),curtainTex(37,'green','ice')];

// ---- images ----
function loadImg(src){return new Promise(r=>{const i=new Image();i.onload=()=>r(i);i.src=src})}
let OLD,NEW,FROST,TXTGL,shards=[],edges=[],spokes=[],ATLAS=null;

// ---- frost texture (pre-rendered once) ----
function makeFrost(img){
  const c=mk(W,H),x=c.getContext('2d');const R=rng(7);
  x.drawImage(img,0,0,W,H);
  x.globalCompositeOperation='saturation';x.globalAlpha=.75;x.fillStyle='#808080';x.fillRect(0,0,W,H);
  x.globalAlpha=1;x.globalCompositeOperation='screen';x.fillStyle='rgba(70,130,190,.42)';x.fillRect(0,0,W,H);
  x.globalCompositeOperation='lighter';x.fillStyle='rgba(10,36,64,.25)';x.fillRect(0,0,W,H);
  x.globalCompositeOperation='source-over';
  let g=x.createRadialGradient(CX,CY,120,CX,CY,640);g.addColorStop(0,'rgba(220,240,255,.05)');g.addColorStop(.6,'rgba(220,240,255,.18)');g.addColorStop(1,'rgba(235,248,255,.6)');
  x.fillStyle=g;x.fillRect(0,0,W,H);
  x.lineCap='round';
  function br(px,py,a,len,d){const ex=px+Math.cos(a)*len,ey=py+Math.sin(a)*len;x.moveTo(px,py);x.lineTo(ex,ey);
    if(d<=0)return;for(let m=1;m<=3;m++){const f=m/4,qx=px+(ex-px)*f,qy=py+(ey-py)*f,l=len*.42*(1-m*.17);br(qx,qy,a+1.05,l,d-1);br(qx,qy,a-1.05,l,d-1)}
    br(ex,ey,a+(R()-.5)*.5,len*.62,d-1)}
  for(let i=0;i<170;i++){let px,py;const e=R();
    if(e<.25){px=R()*W;py=R()*60}else if(e<.5){px=R()*W;py=H-R()*60}else if(e<.7){px=R()*70;py=R()*H}else if(e<.9){px=W-R()*70;py=R()*H}else{px=R()*W;py=R()*H}
    const a=Math.atan2(CY-py,CX-px)+(R()-.5)*1.6;
    x.beginPath();br(px,py,a,22+R()*38,3);x.strokeStyle=`rgba(236,248,255,${(.16+R()*.2).toFixed(2)})`;x.lineWidth=.6+R()*.7;x.stroke()}
  for(let i=0;i<500;i++){x.fillStyle=`rgba(255,255,255,${(R()*.5).toFixed(2)})`;const s=R()*1.8+.4;x.fillRect(R()*W,R()*H,s,s)}
  return c}

// ---- struck glass: off-centre impact, 13 kinked spokes (8 dominant runners of uneven length), ~40% ring arcs, small branches ----
function makeShards(){
  const R=rng(42),RINGS=[0,34,80,142,218,308,414,536,690,880],NSP=13,NR=RINGS.length;
  const base=[];for(let k=0;k<NSP;k++)base.push(k*TAU/NSP+(R()-.5)*.36);
  const P=[[[IPX,IPY]]];
  for(let j=1;j<NR;j++){const row=[];for(let k=0;k<NSP;k++){const a=base[k]+(R()-.5)*(j>1?.2:.1),r=RINGS[j]*(1+(R()-.5)*.3);row.push([IPX+Math.cos(a)*r*1.06,IPY+Math.sin(a)*r])}P.push(row)}
  const pv=(j,k)=>j===0?P[0][0]:P[j][(k+NSP)%NSP];
  // reach per spoke
  const ord=[...Array(NSP).keys()].sort(()=>0);for(let i=NSP-1;i>0;i--){const j=Math.floor(R()*(i+1));[ord[i],ord[j]]=[ord[j],ord[i]]}
  const reach=new Array(NSP),vein=new Array(NSP).fill(false);
  ord.forEach((k,i)=>{reach[k]=i<8?6+Math.floor(R()*4):2+Math.floor(R()*3);if(i<5)vein[k]=true});
  const E=[];const dI=(x,y)=>Math.hypot(x-IPX,y-IPY);
  const addE=(a,b,kind,v,k)=>{const d0=dI(a[0],a[1]),d1=dI(b[0],b[1]);if(d1<d0)[a,b]=[b,a];E.push({x0:a[0],y0:a[1],x1:b[0],y1:b[1],d0:Math.min(d0,d1),len:Math.hypot(b[0]-a[0],b[1]-a[1]),kind,v,k})};
  spokes=[];
  for(let k=0;k<NSP;k++){const pts=[];for(let j=0;j<NR-1;j++){const a=pv(j,k),b=pv(j+1,k);const prim=j<reach[k];addE(a,b,prim?0:2,prim&&vein[k],k);if(prim)pts.push(a,b);
      // small side branches on visible cracks
      if(prim&&j>0&&R()<.6){const f=.3+R()*.4,sx=a[0]+(b[0]-a[0])*f,sy=a[1]+(b[1]-a[1])*f;let an=Math.atan2(b[1]-a[1],b[0]-a[0])+(R()<.5?-1:1)*(.5+R()*.5);let px=sx,py=sy;
        const ns=2+Math.floor(R()*2);for(let s=0;s<ns;s++){const L=12+R()*18*(1+j*.2);an+=(R()-.5)*.6;const nx=px+Math.cos(an)*L,ny=py+Math.sin(an)*L;addE([px,py],[nx,ny],3,vein[k],k);px=nx;py=ny}}}
    spokes.push({k,vein:vein[k],reach:reach[k]})}
  for(let j=1;j<NR-1;j++)for(let k=0;k<NSP;k++){const vis=j<=Math.min(reach[k],reach[(k+1)%NSP])&&j<=6&&R()<.42;addE(pv(j,k),pv(j,k+1),vis?1:2,false,-1)}
  const polys=[];
  for(let k=0;k<NSP;k++)polys.push([pv(0,0),pv(1,k),pv(1,k+1)]);
  for(let j=1;j<NR-1;j++)for(let k=0;k<NSP;k++){const a=pv(j,k),b=pv(j+1,k),c=pv(j+1,k+1),d=pv(j,k+1);
    if(j<3)polys.push([a,b,c,d]);else if(R()<.5){polys.push([a,b,c]);polys.push([a,c,d]);addE(a,c,2,false,-1)}else{polys.push([a,b,d]);polys.push([b,c,d]);addE(b,d,2,false,-1)}}
  // sort so propagation is cheap; split by kind
  edges=E;
  const out=[];
  for(const p of polys){
    let x0=1e9,y0=1e9,x1=-1e9,y1=-1e9;for(const v of p){x0=Math.min(x0,v[0]);y0=Math.min(y0,v[1]);x1=Math.max(x1,v[0]);y1=Math.max(y1,v[1])}
    if(x1<0||y1<0||x0>W||y0>H)continue;
    const bx=Math.floor(Math.max(0,x0))-2,by=Math.floor(Math.max(0,y0))-2,bw=Math.ceil(Math.min(W,x1))-bx+2,bh=Math.ceil(Math.min(H,y1))-by+2;
    if(bw<4||bh<4)continue;
    let cx=0,cy=0;for(const v of p){cx+=v[0];cy+=v[1]}cx/=p.length;cy/=p.length;
    const mkS=(lit)=>{const c=mk(bw,bh),x=c.getContext('2d');x.translate(-bx,-by);x.beginPath();x.rect(0,0,W,H);x.clip();
      x.beginPath();x.moveTo(p[0][0],p[0][1]);for(let i=1;i<p.length;i++)x.lineTo(p[i][0],p[i][1]);x.closePath();x.clip();
      x.drawImage(FROST,0,0);
      if(lit){x.fillStyle='rgba(215,240,255,.16)';x.fillRect(bx,by,bw,bh);const g=x.createLinearGradient(bx,by,bx+bw,by+bh);g.addColorStop(0,'rgba(255,255,255,.5)');g.addColorStop(.5,'rgba(160,220,255,.05)');g.addColorStop(1,'rgba(125,255,178,.25)');x.fillStyle=g;x.fillRect(bx,by,bw,bh);
        x.strokeStyle='rgba(255,255,255,.95)';x.lineWidth=3;x.stroke()}
      else{const g=x.createLinearGradient(bx,by,bx+bw,by+bh);g.addColorStop(0,'rgba(255,255,255,.22)');g.addColorStop(.5,'rgba(255,255,255,0)');g.addColorStop(1,'rgba(180,220,255,.14)');x.fillStyle=g;x.fillRect(bx,by,bw,bh);
        x.strokeStyle='rgba(230,248,255,.7)';x.lineWidth=2.2;x.stroke()}
      return c};
    const dx=cx-IPX,dy=cy-IPY,dl=Math.hypot(dx,dy)||1,rC=Math.hypot(cx-CX,cy-CY);
    const s0=2.16+Math.min(1,rC/620)*.34+R()*.1;
    out.push({img:mkS(false),lit:mkS(true),ox:bx-cx,oy:by-cy,cx,cy,rC,
      px:dx/dl,py:dy/dl,pop:(.5+R()*.8)*(12+Math.min(30,dl*.06)),rot:(R()-.5)*1.4,spin:(1+R()*2)*Math.PI*(R()<.5?-1:1),f0:(R()-.5)*2.6,swirl:1.4+R()*1.1,
      s0,dur:Math.min(.72+R()*.14,3.3-s0),lift:(R()-.3)*16});
  }
  const AW=2048;let ax=0,ay=0,rh=0;const order=out.slice().sort((a,b)=>b.img.height-a.img.height);
  for(const sh of order){const w=sh.img.width+1,h=sh.img.height+1;if(ax+w>AW){ax=0;ay+=rh;rh=0}sh.ax=ax;sh.ay=ay;ax+=w;rh=Math.max(rh,h)}
  const AH=ay+rh;ATLAS=mk(AW,AH*2);const ax2=ATLAS.getContext('2d');
  for(const sh of out){ax2.drawImage(sh.img,sh.ax,sh.ay);ax2.drawImage(sh.lit,sh.ax,sh.ay+AH);sh.w=sh.img.width;sh.h=sh.img.height;sh.ly=sh.ay+AH;sh.img=null;sh.lit=null}
  return out}

// ---- heartbeat (lub-dub x2) ----
const HAMP=[.8,.55,1,.75];
function heart(t){let h=0;for(let i=0;i<4;i++){const x=t-BEATS[i];if(x>0)h+=HAMP[i]*Math.exp(-x*9)*Math.min(1,x*40)}return h}
const VINC=[62,46,118,104];
function veinFront(t){let f=34*sstep(.42,.6,t);for(let i=0;i<4;i++)f+=VINC[i]*eOutC(cl01((t-BEATS[i])/.22));return f}

// ---- wing / bird kinematics (pure functions of t) ----
const BS=.62; // bird local -> screen scale
const BL=[150,168,190],OPEN=[30,16,4],CLOSED=[100,190,282],FM=[1.3,1.15,1.0];
function springU(tau){if(tau<=0)return 0;return 1-Math.exp(-3.4*tau)*(Math.cos(5.4*tau)+.63*Math.sin(5.4*tau))}
function flapDeg(t){
  let f=0;
  if(t<T_FLAP){const b=sstep(T_BIRD+.8,T_BIRD+1.1,t);f=b*3.5*Math.sin((t-T_BIRD-.8)*5.2)}
  else if(t<T_FLAP+.23){const b0=3.5*Math.sin((T_FLAP-T_BIRD-.8)*5.2);f=lerp(b0,18,eIO((t-T_FLAP)/.23))}
  else if(t<T_WAVE){f=lerp(18,-42,eInC((t-T_FLAP-.23)/(T_WAVE-T_FLAP-.23)))}
  else{const u=t-T_WAVE;f=-26-16*Math.exp(-4.2*u)*Math.cos(5.2*u)}
  return f}
function bodyY(t){const f=flapDeg(t);return CY-4+f*.28+(t>T_BIRD?Math.sin((t-T_BIRD)*2.4)*2:0)}
const PO={t:-1,J:new Float32Array(8),A:new Float32Array(3),L:new Float32Array(3),tot:0,by:0,fv:0};
function pose(t){
  if(PO.t===t)return PO;PO.t=t;const tau=t-T_BIRD,f=flapDeg(t);
  PO.fv=(f-flapDeg(t-.03))/.03;PO.by=bodyY(t);
  let x=40,y=40;PO.J[0]=x;PO.J[1]=y;let tot=0;
  for(let k=0;k<3;k++){const u=Math.min(1.16,springU(tau-.02-k*.075)),uc=Math.min(1.12,u);
    const a=(lerp(CLOSED[k],OPEN[k],uc)+f*FM[k])*D2R,l=BL[k]*(.05+.95*Math.min(1.08,u));
    PO.A[k]=a;PO.L[k]=l;x+=Math.cos(a)*l;y+=Math.sin(a)*l;PO.J[2+k*2]=x;PO.J[3+k*2]=y;tot+=l}
  PO.tot=tot;return PO}
const CQ=new Float32Array(3);
function chainAt(P,q){const J=P.J;let d=q*P.tot,k=0;
  while(k<2&&d>P.L[k]){d-=P.L[k];k++}const f=P.L[k]>0?cl01(d/P.L[k]):0;
  const i1=k,i2=k+1,i0=Math.max(0,k-1),i3=Math.min(3,k+2);
  let x0=J[i0*2],y0=J[i0*2+1],x3=J[i3*2],y3=J[i3*2+1];const x1=J[i1*2],y1=J[i1*2+1],x2=J[i2*2],y2=J[i2*2+1];
  if(i0===i1){x0=2*x1-x2;y0=2*y1-y2}if(i3===i2){x3=2*x2-x1;y3=2*y2-y1}
  const t=f,t2=t*t,t3=t2*t;
  CQ[0]=.5*((2*x1)+(-x0+x2)*t+(2*x0-5*x1+4*x2-x3)*t2+(-x0+3*x1-3*x2+x3)*t3);
  CQ[1]=.5*((2*y1)+(-y0+y2)*t+(2*y0-5*y1+4*y2-y3)*t2+(-y0+3*y1-3*y2+y3)*t3);
  const dx=.5*((-x0+x2)+2*(2*x0-5*x1+4*x2-x3)*t+3*(-x0+3*x1-3*x2+x3)*t2),dy=.5*((-y0+y2)+2*(2*y0-5*y1+4*y2-y3)*t+3*(-y0+3*y1-3*y2+y3)*t2);
  CQ[2]=(dx*dx+dy*dy)>1e-6?Math.atan2(dy,dx):P.A[k];
  while(CQ[2]-P.A[k]>Math.PI)CQ[2]-=TAU;while(CQ[2]-P.A[k]<-Math.PI)CQ[2]+=TAU;return CQ}
// feather rows (local units): primaries (finger-like, long), secondaries (scalloped rounded edge), greater coverts, marginal coverts
const ROWS=[
 {n:10,q0:.70,q1:1.0,tex:['P','P2'],W:36,al:.6,delay:.12,off:q=>lerp(72,-8,(q-.7)/.3),len:q=>{const u=(q-.7)/.3;return 205+80*Math.sin(u*Math.PI*.82)}},
 {n:14,q0:.14,q1:.70,tex:['S','S2'],W:54,al:.5,delay:.07,off:q=>lerp(102,80,(q-.14)/.56),len:q=>172+26*((q-.14)/.56)},
 {n:16,q0:.10,q1:.92,tex:['C','S2'],W:46,al:.42,delay:.03,off:q=>q<.7?lerp(100,82,(q-.1)/.6):lerp(82,30,(q-.7)/.22),len:q=>92+26*q},
 {n:12,q0:.04,q1:.82,tex:['C','C'],W:36,al:.5,delay:0,off:q=>lerp(118,72,q/.82),len:q=>54-14*q}];
const FD={rx:0,ry:0,a:0,L:0,q:0,g:0,vis:1};
function featherDef(P,t,row,i){const rw=ROWS[row],q=lerp(rw.q0,rw.q1,(i+.5)/rw.n);
  const tau=t-T_BIRD,g=eOutBack(cl01((tau-.12-q*.42-rw.delay)/.55),1.4);
  chainAt(P,q);FD.rx=CQ[0];FD.ry=CQ[1];
  FD.a=CQ[2]-(rw.off(q)+(1-Math.min(1,g))*30)*D2R+clamp(-P.fv*.0009,-.28,.28)*(row<2?1:.5);
  FD.L=rw.len(q)*g*(1+.03*Math.sin(t*3.1+i*1.7+row));
  FD.vis=1-cl01((t-T_DISS-(1-q)*.2)/.55);FD.q=q;FD.g=g;return FD}
function featherPt(F,s,out){out[0]=F.rx+Math.cos(F.a)*F.L*s;out[1]=F.ry+Math.sin(F.a)*F.L*s;return out}

// ---- particles (analytic: position is closed-form in time => FREEZE exact) ----
const NP=3900;
const P_ts=new Float32Array(NP),P_life=new Float32Array(NP),P_x=new Float32Array(NP),P_y=new Float32Array(NP),P_vx=new Float32Array(NP),P_vy=new Float32Array(NP),
  P_k=new Float32Array(NP),P_g=new Float32Array(NP),P_sz=new Float32Array(NP),P_c=new Uint8Array(NP),P_sw=new Float32Array(NP),P_ph=new Float32Array(NP),P_a=new Float32Array(NP);
let np=0;
function addP(ts,life,x,y,vx,vy,k,g,sz,c,sw,ph,a){if(np>=NP)return;const i=np++;P_ts[i]=ts;P_life[i]=life;P_x[i]=x;P_y[i]=y;P_vx[i]=vx;P_vy[i]=vy;P_k[i]=k;P_g[i]=g;P_sz[i]=sz;P_c[i]=c;P_sw[i]=sw;P_ph[i]=ph;P_a[i]=a}
const NI=480,I_ts=new Float32Array(NI),I_r=new Float32Array(NI),I_a=new Float32Array(NI),I_d=new Float32Array(NI),I_c=new Uint8Array(NI);
const NS_=240,S_x=new Float32Array(NS_),S_y=new Float32Array(NS_),S_v=new Float32Array(NS_),S_sz=new Float32Array(NS_),S_w=new Float32Array(NS_),S_ph=new Float32Array(NS_),S_a=new Float32Array(NS_);
const NST=170,ST_x=new Float32Array(NST),ST_y=new Float32Array(NST),ST_s=new Float32Array(NST),ST_p=new Float32Array(NST);
const NC=14,CM_a=new Float32Array(NC),CM_r=new Float32Array(NC),CM_sw=new Float32Array(NC),CM_t=new Float32Array(NC);
const NRAY=30,RY_a=new Float32Array(NRAY),RY_l=new Float32Array(NRAY),RY_w=new Float32Array(NRAY);
const TMP=new Float32Array(2),TMP2=new Float32Array(2);
function toScreen(lx,ly,side,by,out){out[0]=CX+side*lx*BS;out[1]=by-(ly)*BS;return out}
function buildParticles(){
  const R=rng(2026);
  for(let i=0;i<200;i++){const ts=T_FROST+.1+R()*1.1,a=R()*TAU,rr=frostR(ts,a);addP(ts,.35+R()*.4,CX+Math.cos(a)*rr*1.12,CY+Math.sin(a)*rr,(R()-.5)*10,(R()-.5)*10,2,0,6+R()*10,R()<.5?0:1,0,0,.9)}
  for(let i=0;i<90;i++){const a=R()*TAU,sp=60+R()*280;addP(T_CRACK+R()*.05,.5+R()*.5,IPX,IPY,Math.cos(a)*sp,Math.sin(a)*sp,3,40,4+R()*6,R()<.5?0:1,0,0,1)}
  for(let i=0;i<200;i++){const a=R()*TAU,r0=R()*420,sp=40+R()*140;addP(T_SHATTER+R()*.08,.6+R()*.6,IPX+Math.cos(a)*r0*1.12,IPY+Math.sin(a)*r0,Math.cos(a)*sp,Math.sin(a)*sp,2.5,0,4+R()*7,R()<.6?1:0,0,0,.8)}
  // wing motes
  for(let i=0;i<420;i++){const ts=T_BIRD+.35+R()*(T_DISS-T_BIRD-.35),side=R()<.5?-1:1,row=R()<.7?0:1,fi=Math.floor(R()*ROWS[row].n),s=.75+R()*.25;
    const P=pose(ts),F=featherDef(P,ts,row,fi);if(F.g<.3)continue;featherPt(F,s,TMP);toScreen(TMP[0],TMP[1],side,P.by,TMP2);
    addP(ts,.9+R()*1.1,TMP2[0],TMP2[1],(R()-.5)*40+side*20,(R()-.5)*30+10,1.2,30,4+R()*7,[0,1,3,2][Math.floor(R()*4)],8+R()*14,R()*TAU,.8)}
  // shockwave snow blast
  for(let i=0;i<760;i++){const a=R()*TAU,r0=20+R()*50,sp=380+Math.pow(R(),.6)*1300;addP(T_WAVE+R()*.06,1.1+R()*1.7,CX+Math.cos(a)*r0,bodyY(T_WAVE)+22+Math.sin(a)*r0*.8,Math.cos(a)*sp,Math.sin(a)*sp*.8,2.6,36,2.5+R()*6,R()<.45?0:R()<.6?1:R()<.5?3:2,10+R()*20,R()*TAU,.55)}
  // dissolve: feathers crumble into falling snow (spawned where/when each feather segment vanishes)
  for(let i=0;i<1100;i++){const side=R()<.5?-1:1,row=R()<.4?0:R()<.6?1:R()<.6?2:3,fi=Math.floor(R()*ROWS[row].n),s=R();
    const q=lerp(ROWS[row].q0,ROWS[row].q1,(fi+.5)/ROWS[row].n),ts=T_DISS+(1-q)*.2+(1-s)*.55;
    const P=pose(ts),F=featherDef(P,ts,row,fi);featherPt(F,s,TMP);toScreen(TMP[0],TMP[1],side,P.by,TMP2);const x1=TMP2[0],y1=TMP2[1];
    const P2=pose(ts-.03),F2=featherDef(P2,ts-.03,row,fi);featherPt(F2,s,TMP);toScreen(TMP[0],TMP[1],side,P2.by,TMP2);
    const vx=(x1-TMP2[0])/.03*.35,vy=(y1-TMP2[1])/.03*.35;
    addP(ts,1.5+R()*2.0,x1,y1,vx+(R()-.5)*50,vy+(R()-.5)*40-10,1.6,28+R()*20,2.5+R()*5,row>=2?0:row===1?(R()<.5?3:1):(R()<.5?1:2),12+R()*22,R()*TAU,.55)}
  // body dissolve
  for(let i=0;i<260;i++){const ts=T_DISS+.05+R()*.6,by=bodyY(ts);const a=R()*TAU,rr=Math.sqrt(R());const x=CX+Math.cos(a)*rr*54,y=by+20+Math.sin(a)*rr*80-(R()<.35?90:0);
    addP(ts,1.5+R()*1.6,x,y,(R()-.5)*50,(R()-.5)*30,1.6,30,3+R()*6,R()<.5?1:3,10+R()*20,R()*TAU,.8)}
  // landing ping sparks
  for(let i=0;i<12;i++){const a=i/12*TAU+R()*.3,sp=70+R()*70;addP(T_LAND+.02,.45+R()*.3,29,20,Math.cos(a)*sp,Math.sin(a)*sp,4,0,4+R()*3,i%2?3:0,0,0,1)}
  // title impact kick
  for(let i=0;i<110;i++){const x=200+R()*600,y=250+(R()-.5)*90;addP(T_TITLE+.08+R()*.06,.8+R()*.8,x,y,(x-CX)*.6*R(),(R()-.5)*90,3,20,3+R()*5,R()<.5?0:3,6,R()*TAU,.5)}
  for(let i=0;i<NI;i++){I_ts[i]=2.35+R()*.8;I_r[i]=480+R()*380;I_a[i]=R()*TAU;I_d[i]=.45+R()*.4;I_c[i]=R()<.4?1:R()<.5?3:2}
  for(let i=0;i<NS_;i++){S_x[i]=R()*W;S_y[i]=R()*(H+40);S_v[i]=18+R()*46;S_sz[i]=2+Math.pow(R(),2)*9;S_w[i]=.4+R()*1.2;S_ph[i]=R()*TAU;S_a[i]=.35+R()*.6}
  for(let i=0;i<NST;i++){ST_x[i]=R()*W;ST_y[i]=R()*H*.8;ST_s[i]=R()<.85?1:2;ST_p[i]=R()*TAU}
  for(let i=0;i<NC;i++){CM_a[i]=i/NC*TAU+R()*.3;CM_r[i]=230+R()*170;CM_sw[i]=(1.6+R()*1.4)*(i%2?1:-1);CM_t[i]=T_IGNITE+R()*.07}
  for(let i=0;i<NRAY;i++){RY_a[i]=i/NRAY*TAU+(R()-.5)*.14;RY_l[i]=320+R()*320;RY_w[i]=14+R()*20}
}
function frostR(t,a){const F=eIO(cl01((t-T_FROST)/1.2));const n=1+.16*Math.sin(a*3+1.3)+.1*Math.sin(a*7+t*.8)+.05*Math.sin(a*17+2)+.035*Math.sin(a*31);return 660*(1-F)*n}

// ---- scratch ----
const LX=new Float32Array(40),LY=new Float32Array(40),RX=new Float32Array(40),RY=new Float32Array(40),CXS=new Float32Array(40),CYS=new Float32Array(40);
function ribbonPath(cxs,cys,n,w0,taper){
  for(let i=0;i<n;i++){const s=i/(n-1);let dx,dy;
    if(i===0){dx=cxs[1]-cxs[0];dy=cys[1]-cys[0]}else if(i===n-1){dx=cxs[i]-cxs[i-1];dy=cys[i]-cys[i-1]}else{dx=cxs[i+1]-cxs[i-1];dy=cys[i+1]-cys[i-1]}
    const l=Math.hypot(dx,dy)||1,nx=-dy/l,ny=dx/l;const w=w0*taper(s);
    RX[i]=cxs[i]+nx*w;RY[i]=cys[i]+ny*w;LX[i]=cxs[i]-nx*w;LY[i]=cys[i]-ny*w}
  ctx.beginPath();ctx.moveTo(RX[0],RY[0]);for(let i=1;i<n;i++)ctx.lineTo(RX[i],RY[i]);for(let i=n-1;i>=0;i--)ctx.lineTo(LX[i],LY[i]);ctx.closePath()}
// draw a feather sprite: root (rx,ry), direction angle a (in current user space), length L, width w, visible fraction vis (tip crop = image sub-rect)
function featherSprite(img,rx,ry,a,L,w,vis){const dx=Math.cos(a),dy=Math.sin(a);
  ctx.transform(-dy*w/FW,dx*w/FW,-dx*L/FH,-dy*L/FH,rx,ry);
  if(vis>=1)ctx.drawImage(img,-FW/2,-FH);else{const h=FH*vis;ctx.drawImage(img,0,FH-h,FW,h,-FW/2,-h,FW,h)}}
function sparkle(x,y,s,a,rot){if(a<=.01)return;ctx.globalCompositeOperation='lighter';const c=Math.cos(rot),sn=Math.sin(rot);
  T(c,sn,-sn,c,x,y);ctx.globalAlpha=a;ctx.drawImage(GLO.white,-s,-s*.07,2*s,s*.14);ctx.drawImage(GLO.white,-s*.07,-s,s*.14,2*s);
  ctx.globalAlpha=a*.7;ctx.drawImage(GLO.mint,-s*.5,-s*.5,s,s);T0();ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over'}

// ---- logo ----
const HEXPTS=[];(function(){const r=1,cr=.22;const V=[];for(let k=0;k<6;k++){const a=-Math.PI/2+k*Math.PI/3;V.push([Math.cos(a)*r,Math.sin(a)*r])}
  for(let k=0;k<6;k++){const p=V[(k+5)%6],c=V[k],n=V[(k+1)%6];const a=[c[0]+(p[0]-c[0])*cr,c[1]+(p[1]-c[1])*cr],b=[c[0]+(n[0]-c[0])*cr,c[1]+(n[1]-c[1])*cr];
    for(let i=0;i<=6;i++){const s=i/6,u=1-s;HEXPTS.push([u*u*a[0]+2*u*s*c[0]+s*s*b[0],u*u*a[1]+2*u*s*c[1]+s*s*b[1]])}}
  HEXPTS.push(HEXPTS[0])})();
const HN=HEXPTS.length-1; // 42, top vertex = 3, bottom = 24
const APTS=[[-.15,-.52],[.15,-.52],[.5,.5],[.24,.5],[.165,.27],[-.165,.27],[-.24,.5],[-.5,.5]],AHOLE=[[0,-.2],[.095,.08],[-.095,.08]];
function hexPath(cx,cy,r){ctx.beginPath();for(let i=0;i<HN;i++){const p=HEXPTS[i];i?ctx.lineTo(cx+p[0]*r,cy+p[1]*r):ctx.moveTo(cx+p[0]*r,cy+p[1]*r)}ctx.closePath()}
function drawLogo(cx,cy,r,alpha,fill,flash,aS,rim){
  if(alpha<=0.003)return;
  ctx.globalCompositeOperation='lighter';
  ctx.globalAlpha=alpha*(.32+.4*flash);const hs=r*(4.6+flash*2.4);ctx.drawImage(GLO.green,cx-hs/2,cy-hs/2,hs,hs);
  ctx.globalAlpha=alpha*(.22+.45*flash);const hs2=r*2.7;ctx.drawImage(GLO.mint,cx-hs2/2,cy-hs2/2,hs2,hs2);
  ctx.globalCompositeOperation='source-over';
  if(fill>0){ctx.globalAlpha=alpha*fill;
    const g=ctx.createLinearGradient(cx,cy-r,cx,cy+r);g.addColorStop(0,'#6dfaa9');g.addColorStop(.55,'#3ddc84');g.addColorStop(1,'#1c9e57');
    ctx.fillStyle=g;hexPath(cx,cy,r);ctx.fill();ctx.strokeStyle='rgba(207,255,228,.9)';ctx.lineWidth=Math.max(1,r*.045);ctx.stroke();
    if(aS>0.01){ctx.fillStyle=COL.deep;ctx.beginPath();const ar=r*.92*aS,ay=cy+r*.06;
      for(let i=0;i<APTS.length;i++){const p=APTS[i];i?ctx.lineTo(cx+p[0]*ar,ay+p[1]*ar):ctx.moveTo(cx+p[0]*ar,ay+p[1]*ar)}ctx.closePath();
      for(let i=0;i<3;i++){const p=AHOLE[i];i?ctx.lineTo(cx+p[0]*ar,ay+p[1]*ar):ctx.moveTo(cx+p[0]*ar,ay+p[1]*ar)}ctx.closePath();ctx.fill('evenodd')}
    if(flash>0){ctx.globalCompositeOperation='lighter';ctx.globalAlpha=alpha*fill*flash*.55;ctx.fillStyle=COL.white;hexPath(cx,cy,r);ctx.fill();ctx.globalCompositeOperation='source-over'}}
  if(rim>0){ctx.globalCompositeOperation='lighter';hexPath(cx,cy,r*1.04);ctx.globalAlpha=alpha*rim*.5;ctx.strokeStyle=COL.mint;ctx.lineWidth=7;ctx.stroke();ctx.globalAlpha=alpha*rim;ctx.strokeStyle=COL.white;ctx.lineWidth=2;ctx.stroke();ctx.globalCompositeOperation='source-over'}
  ctx.globalAlpha=1}

// ---- text metrics (after fonts) ----
const F_OVER='600 15px Outfit',F_T1='800 76px Outfit',F_SUB='400 18px Outfit',F_BTN='800 18px Outfit',F_BTN2='600 17px Outfit';
const OVER='VERSION 2.0',L1='Bienvenue dans',L2='le nouveau launcher',SUB='Réécrit de zéro en Rust : plus rapide, plus léger, toujours entre amis.',BTN='Faire le tour des nouveautés';
let overW=[],P1=[],P2=[],L1W=0,L2W=0,L2G=null;
const Y_LOGO=112,Y_OVER=186,Y_L1=252,Y_L2=336,Y_SUB=398,Y_BTN=452;
function measure(){ctx.font=F_OVER;overW=[...OVER].map(ch=>ctx.measureText(ch).width);ctx.font=F_T1;
  const pre=s=>{const a=[0];for(let i=1;i<=s.length;i++)a.push(ctx.measureText(s.slice(0,i)).width);return a};P1=pre(L1);P2=pre(L2);L1W=P1[L1.length];L2W=P2[L2.length];
  L2G=ctx.createLinearGradient(CX-L2W/2,0,CX+L2W/2,0);L2G.addColorStop(0,'#7dffb2');L2G.addColorStop(.55,'#a8f5d6');L2G.addColorStop(1,'#cfe9ff')}

// ======================= RENDER =======================
function render(t){
  ctx.setTransform(1,0,0,1,0,0);ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over';
  SHX=0;SHY=0;
  const shk=(t0,amp,dec)=>{const u=t-t0;if(u>0&&u<1.2){const a=amp*Math.exp(-dec*u);SHX+=Math.sin(u*71)*a;SHY+=Math.cos(u*59)*a}};
  shk(T_CRACK,3.5,13);shk(T_SHATTER,4,10);shk(T_BIRD,5,8);shk(T_WAVE,8,6.5);shk(T_TITLE+.1,2.5,12);
  // camera: pull back during the wing lift, punch in on the downbeat
  CZ=1;
  if(t>T_FLAP&&t<T_WAVE)CZ=1-.04*eIO(cl01((t-T_FLAP)/.23));
  else if(t>=T_WAVE&&t<T_DIM+.3){const u=t-T_WAVE;CZ=u<.06?.96+.1*eOutC(u/.06):1+.06*Math.exp(-(u-.06)*4.5)}
  T0();ctx.fillStyle=COL.night;ctx.fillRect(-80,-80,W+160,H+160);
  const hb=heart(t);
  const Z=t<T_SHATTER?1+.03*eIO(cl01(t/T_SHATTER))+.006*hb:1.03;
  const LOX=CX,LOY=bodyY(T_WAVE)+22; // iris origin = logo at the climax
  const irisR=t>T_IRIS?840*eOutC(cl01((t-T_IRIS)/.78)):0;
  const fullNew=irisR>=700;

  // ---------- 1. old launcher + frost + veins + cracks ----------
  if(t<T_SHATTER){
    T(Z,0,0,Z,CX-CX*Z,CY-CY*Z);
    ctx.drawImage(OLD,0,0,W,H);
    // old logo glint (the old brand blinks once before the cold takes it)
    if(t<.7){T0();sparkle(104,160,30,Math.sin(Math.PI*cl01((t-.08)/.5))*.9,t*1.5);T(Z,0,0,Z,CX-CX*Z,CY-CY*Z)}
    if(t>T_FROST){
      // thin overall rime so the unfrozen centre already reads as cold glass (no dark hole)
      ctx.globalAlpha=.72*sstep(T_FROST,T_FROST+.9,t);ctx.drawImage(FROST,0,0);ctx.globalAlpha=1;
      ctx.save();ctx.beginPath();ctx.rect(0,0,W,H);const n=96;
      for(let i=0;i<=n;i++){const a=i/n*TAU,r=frostR(t,a);const x=CX+Math.cos(a)*r*1.12,y=CY+Math.sin(a)*r;i?ctx.lineTo(x,y):ctx.moveTo(x,y)}
      ctx.closePath();ctx.clip('evenodd');ctx.drawImage(FROST,0,0);ctx.restore();
      if(t<T_FROST+1.1){ctx.globalCompositeOperation='lighter';const fa=1-sstep(T_FROST+.7,T_FROST+1.05,t);
        ctx.beginPath();for(let i=0;i<=n;i++){const a=i/n*TAU,r=frostR(t,a);const x=CX+Math.cos(a)*r*1.12,y=CY+Math.sin(a)*r;i?ctx.lineTo(x,y):ctx.moveTo(x,y)}
        ctx.strokeStyle=COL.blue;ctx.globalAlpha=.2*fa;ctx.lineWidth=16;ctx.stroke();ctx.strokeStyle=COL.ice;ctx.globalAlpha=.7*fa;ctx.lineWidth=1.6;ctx.stroke();
        ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over'}
    }
    ctx.globalCompositeOperation='lighter';ctx.lineCap='round';ctx.lineJoin='round';
    // heartbeat light veins: grow along the future crack paths in eased jumps, sparks at the tips
    const vf=veinFront(t),vfade=1-sstep(T_CRACK,T_CRACK+.25,t);
    if(vf>0&&vfade>0){const br=(.45+.75*hb)*vfade;
      const passes=[[COL.green,7,.14],[COL.blue,2.6,.3],['#e9fff4',1.1,.85]];
      for(const [c,lw,al] of passes){ctx.beginPath();
        for(let i=0;i<edges.length;i++){const e=edges[i];if(!e.v||e.d0>vf)continue;ctx.moveTo(e.x0,e.y0);const f=cl01((vf-e.d0)/Math.max(1,e.len));ctx.lineTo(e.x0+(e.x1-e.x0)*f,e.y0+(e.y1-e.y0)*f)}
        ctx.strokeStyle=c;ctx.globalAlpha=Math.min(1,al*br);ctx.lineWidth=lw;ctx.stroke()}
      // tip sparks
      ctx.globalAlpha=Math.min(1,.9*br);for(let i=0;i<edges.length;i++){const e=edges[i];if(!e.v||e.kind!==0)continue;if(e.d0<=vf&&e.d0+e.len>vf){const f=(vf-e.d0)/e.len,x=e.x0+(e.x1-e.x0)*f,y=e.y0+(e.y1-e.y0)*f,s=16+hb*14;ctx.drawImage(SPR[3],x-s/2,y-s/2,s,s)}}
      // the heart at the impact point
      ctx.globalAlpha=Math.min(1,.25+.6*hb)*vfade;const hs=70+hb*90;ctx.drawImage(GLO.mint,IPX-hs/2,IPY-hs/2,hs,hs);ctx.globalAlpha=Math.min(1,.5*hb);ctx.drawImage(GLO.white,IPX-hs/4,IPY-hs/4,hs/2,hs/2)}
    // cracks: primary network races out from the impact along the veins, secondary cracks flash in just before the break
    if(t>T_CRACK){const cr=780*eOutC(cl01((t-T_CRACK)/.32)),sec=sstep(1.8,1.97,t);
      for(let pass=0;pass<2;pass++){ctx.beginPath();
        for(let i=0;i<edges.length;i++){const e=edges[i];if(e.kind===2)continue;const front=e.kind===1?cr*.9:cr;if(e.d0>front)continue;
          if(e.kind===1){if(front<e.d0+20)continue;ctx.moveTo(e.x0,e.y0);ctx.lineTo(e.x1,e.y1)}else{const f=cl01((front-e.d0)/Math.max(1,e.len));ctx.moveTo(e.x0,e.y0);ctx.lineTo(e.x0+(e.x1-e.x0)*f,e.y0+(e.y1-e.y0)*f)}}
        if(pass===0){ctx.strokeStyle=COL.blue;ctx.globalAlpha=.32;ctx.lineWidth=5}else{ctx.strokeStyle=COL.white;ctx.globalAlpha=.95;ctx.lineWidth=1.4}ctx.stroke()}
      if(sec>0){ctx.beginPath();for(let i=0;i<edges.length;i++){const e=edges[i];if(e.kind!==2)continue;ctx.moveTo(e.x0,e.y0);ctx.lineTo(e.x1,e.y1)}ctx.strokeStyle=COL.ice;ctx.globalAlpha=.55*sec;ctx.lineWidth=1;ctx.stroke()}
      const u=t-T_CRACK;ctx.globalAlpha=Math.exp(-u*6)*.9;const s=120+u*300;ctx.drawImage(GLO.ice,IPX-s/2,IPY-s/2,s,s)}
    ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over';
    T0();
  }

  // ---------- 2. night sky behind the shards (stars + aurora veils) ----------
  if(t>=T_SHATTER-.001&&!fullNew){
    T0();
    const g=ctx.createLinearGradient(0,0,0,H);g.addColorStop(0,'#04070c');g.addColorStop(.6,'#081420');g.addColorStop(1,'#0b1a26');ctx.fillStyle=g;ctx.fillRect(-80,-80,W+160,H+160);
    ctx.fillStyle=COL.ice;
    for(let i=0;i<NST;i++){ctx.globalAlpha=.25+.3*Math.sin(LT*2.3+ST_p[i])+.3;const s=ST_s[i];ctx.fillRect(ST_x[i],ST_y[i],s,s)}
    const au=.35*sstep(T_SHATTER,T_SHATTER+.3,t)+.3*sstep(T_SHATTER+.3,T_BIRD,t)+.35*sstep(T_BIRD,T_BIRD+.6,t);
    if(au>0){ctx.globalCompositeOperation='lighter';const NSL=64,dw=W/NSL,sw=1024/NSL;
      for(let c=0;c<3;c++){const tex=CURT[c],base=200+c*40,ph=c*2.1,amp=c===2?.55:1;
        for(let i=0;i<NSL;i++){const x=i*dw;const y=base+34*Math.sin(x*.0055+t*.42+ph)+14*Math.sin(x*.016-t*.8+ph*2);
          const h=200*(1+.22*Math.sin(x*.009+t*.6+ph*1.7));const a=au*amp*(.42+.38*Math.sin(x*.0042+t*.5+ph*1.3))*(.35+.65*Math.sin(Math.min(1,x/W)*Math.PI));
          if(a<=.02)continue;ctx.globalAlpha=a;ctx.drawImage(tex,((i*sw+c*300)|0)%1024,0,sw,256,x,y-h,dw+1,h)}}
      ctx.globalCompositeOperation='source-over'}
    // light leaking through the gaps between the shards (so they read as depth, never black)
    const bl=sstep(T_SHATTER-.01,T_SHATTER+.08,t)*(1-sstep(2.6,3.1,t));
    if(bl>0){ctx.globalCompositeOperation='lighter';ctx.globalAlpha=.55*bl;ctx.drawImage(GLO.blue,IPX-760,IPY-560,1520,1120);ctx.globalAlpha=.4*bl;ctx.drawImage(GLO.mint,CX-260,CY-260,520,520);ctx.globalCompositeOperation='source-over'}
    ctx.globalAlpha=1;
  }

  // ---------- 3. shards: pop, tumble (frost back faces), spiral-suck into the singularity ----------
  if(t>=T_SHATTER&&t<3.4){
    const hit=t-T_SHATTER,kp=eOutC(cl01(hit/.3));
    for(let pass=0;pass<2;pass++){
      if(pass===1)ctx.globalCompositeOperation='lighter';
      for(let i=0;i<shards.length;i++){const sh=shards[i];
        const k=cl01((t-sh.s0)/sh.dur);if(k>=1)continue;
        const ng=pass===0?1:2;
        for(let gi=0;gi<ng;gi++){
          const kk=Math.max(0,k-gi*.05);const e=eInC(kk);
          const bx=sh.cx+kp*sh.px*sh.pop,by=sh.cy+kp*sh.py*sh.pop+kp*sh.lift*(1-e);
          const rx=bx-CX,ry=by-CY,r=Math.hypot(rx,ry)*(1-e),a=Math.atan2(ry,rx)+e*sh.swirl;
          const px=CX+Math.cos(a)*r*Z,py=CY+Math.sin(a)*r*Z;
          const sc=Z*(1+kp*.05)*(1-e*.9);if(gi>0&&sc>.5)continue;
          const sp=kp*sh.f0*.5+e*sh.spin,cs=Math.cos(sp);const sx=sc*cs,sy=sc;const ro=sh.rot*(kp*.14+e*1.6);
          const co=Math.cos(ro),si=Math.sin(ro);
          T(co*sx,si*sx,-si*sy,co*sy,px,py);
          if(pass===0){ctx.globalAlpha=1-sstep(.84,1,k);ctx.drawImage(ATLAS,sh.ax,cs<0?sh.ly:sh.ay,sh.w,sh.h,sh.ox,sh.oy,sh.w,sh.h)}
          else{const lit=gi===0?(.28*e*e+.45*Math.pow(1-Math.abs(cs),3)*Math.min(1,hit*3)):.16*Math.min(1,k*3);
            const al=clamp(lit,0,1)*(1-sstep(.85,1,k));if(al>.1){ctx.globalAlpha=al;ctx.drawImage(ATLAS,sh.ax,sh.ly,sh.w,sh.h,sh.ox,sh.oy,sh.w,sh.h)}}}
      }}
    T0();const fl=Math.exp(-hit*8)*.3;if(fl>.01){ctx.globalCompositeOperation='lighter';ctx.globalAlpha=fl;ctx.fillStyle=COL.ice;ctx.fillRect(0,0,W,H)}
    ctx.globalCompositeOperation='source-over';ctx.globalAlpha=1;T0()}

  // ---------- 4. singularity core ----------
  if(t>2.15&&t<T_BIRD+1.2){T0();ctx.globalCompositeOperation='lighter';
    const ab=sstep(2.25,3.15,t),con=eInC(cl01((t-3.12)/(T_BIRD-3.12)));const boom=t>T_BIRD?Math.exp(-(t-T_BIRD)*3.4):0;
    let s=(50+230*ab)*(1-.82*con)*(t<T_BIRD?1:0)+boom*560;const a=Math.min(1,.5+ab*.6);
    if(t<T_BIRD){ctx.globalAlpha=a*.8;ctx.drawImage(GLO.mint,CX-s/2,CY-s/2,s,s);ctx.globalAlpha=a;const s2=s*.4;ctx.drawImage(GLO.white,CX-s2/2,CY-s2/2,s2,s2);
      ctx.lineWidth=2;ctx.strokeStyle=COL.ice;for(let j=0;j<5;j++){const rr=(30+j*26)*(1-.7*con)*(.4+ab);ctx.globalAlpha=.35*ab*(1-j/6);ctx.beginPath();const a0=t*(5-j*.6)+j*1.3;ctx.arc(CX,CY,rr,a0,a0+2.2);ctx.stroke()}
      if(con>0){ctx.fillStyle=COL.ice;for(let j=0;j<14;j++){const ra=j/14*TAU+t*.7,len=(260+120*Math.sin(j*2.7))*con,wd=.035;ctx.globalAlpha=.16*con;ctx.beginPath();ctx.moveTo(CX,CY);ctx.lineTo(CX+Math.cos(ra-wd)*len,CY+Math.sin(ra-wd)*len);ctx.lineTo(CX+Math.cos(ra+wd)*len,CY+Math.sin(ra+wd)*len);ctx.closePath();ctx.fill()}}
      const st=ab*.5+con*.9;ctx.globalAlpha=Math.min(1,st)*.9;ctx.drawImage(GLO.ice,CX-450*st,CY-9,900*st,18)}
    if(boom>0){ctx.globalAlpha=boom*.8;ctx.drawImage(GLO.mint,CX-s/2,CY-s/2,s,s);ctx.globalAlpha=boom;ctx.drawImage(GLO.white,CX-700*boom,CY-12*boom,1400*boom,24*boom);
      const rr=40+700*eOutC(cl01((t-T_BIRD)/.9));ctx.globalAlpha=boom*.7;ctx.strokeStyle=COL.ice;ctx.lineWidth=2;ctx.beginPath();ctx.arc(CX,CY,rr,0,TAU);ctx.stroke()}
    ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over'}

  // ---------- 5. inflow streaks ----------
  if(t>2.3&&t<T_BIRD+.1){T0();ctx.globalCompositeOperation='lighter';
    for(let b=0;b<3;b++){const cc=[1,2,3][b];ctx.beginPath();
      for(let i=0;i<NI;i++){if(I_c[i]!==cc)continue;const k=(t-I_ts[i])/I_d[i];if(k<=0||k>=1)continue;
        const e1=k*k,e0=Math.max(0,k-.12);const e0e=e0*e0;
        const r1=I_r[i]*(1-e1),a1=I_a[i]+e1*1.6,r0=I_r[i]*(1-e0e),a0=I_a[i]+e0e*1.6;
        ctx.moveTo(CX+Math.cos(a0)*r0*1.1,CY+Math.sin(a0)*r0);ctx.lineTo(CX+Math.cos(a1)*r1*1.1,CY+Math.sin(a1)*r1)}
      ctx.strokeStyle=COL[CK[cc]];ctx.lineWidth=1.6;ctx.globalAlpha=.7;ctx.stroke()}
    ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over'}

  // ---------- 6a. 'inside the wings': saturated aurora field + crown of great feathers around the blazing logo ----------
  const cu=t-T_WAVE;
  if(cu>-.1&&cu<.8&&!fullNew){T0();ctx.globalCompositeOperation='lighter';
    const fa=sstep(-.1,.03,cu)*(1-sstep(.25,.7,cu));
    if(fa>0){const g=ctx.createRadialGradient(LOX,LOY,0,LOX,LOY,720);g.addColorStop(0,'rgba(207,233,255,.85)');g.addColorStop(.12,'rgba(110,235,190,.7)');g.addColorStop(.42,'rgba(30,140,130,.5)');g.addColorStop(.75,'rgba(16,70,110,.35)');g.addColorStop(1,'rgba(8,30,60,.2)');
      ctx.globalAlpha=fa*.85;ctx.fillStyle=g;ctx.fillRect(0,0,W,H)}
    if(cu>0){const gr=eOutExpo(cl01(cu/.32)),cf=1-sstep(.2,.7,cu);
      for(let i=0;i<24;i++){const an=i/24*TAU+cu*.7+(i&1)*.13,L=(300+110*Math.sin(i*2.7))*gr,w=78*(.6+.4*gr),r0=26+60*gr;
        T0();ctx.globalAlpha=.4*cf*(i&1?.8:1);featherSprite(i%3?FT.S2:FT.P,LOX+Math.cos(an)*r0,LOY+Math.sin(an)*r0,an,L,w,1)}
      T0()}
    ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over'}

  // ---------- 6b. new launcher revealed through a soft-edged iris ----------
  if(irisR>1){
    const nz=1+.14*(1-eOutC(cl01((t-T_IRIS)/4.4)));
    T0();ctx.save();if(!fullNew){ctx.beginPath();ctx.arc(LOX,LOY,irisR,0,TAU);ctx.clip()}
    T(nz,0,0,nz,CX-CX*nz,CY-CY*nz);ctx.drawImage(NEW,0,0,W,H);T0();
    ctx.restore();
    if(!fullNew){const R0=Math.max(0,irisR-110);
      // feathered inner edge (radial-gradient ring mesh), then a soft ice halo straddling the edge
      let g=ctx.createRadialGradient(LOX,LOY,R0,LOX,LOY,irisR);g.addColorStop(0,'rgba(14,52,62,0)');g.addColorStop(1,'rgba(14,52,62,.55)');
      ctx.fillStyle=g;ctx.beginPath();ctx.arc(LOX,LOY,irisR,0,TAU);ctx.arc(LOX,LOY,R0,0,TAU,true);ctx.fill();
      ctx.globalCompositeOperation='lighter';const r1=Math.max(0,irisR-70),r2=irisR+70;g=ctx.createRadialGradient(LOX,LOY,r1,LOX,LOY,r2);
      g.addColorStop(0,'rgba(124,196,255,0)');g.addColorStop(.5,'rgba(170,225,255,.2)');g.addColorStop(.62,'rgba(125,255,178,.1)');g.addColorStop(1,'rgba(125,255,178,0)');
      ctx.fillStyle=g;ctx.beginPath();ctx.arc(LOX,LOY,r2,0,TAU);ctx.arc(LOX,LOY,r1,0,TAU,true);ctx.fill();ctx.globalCompositeOperation='source-over'}
    ctx.globalAlpha=1}

  // ---------- 7. the aurora harfang ----------
  if(t>T_BIRD-.02&&t<T_DISS+1.1){drawBird(t)}

  // ---------- 8. climax: chest flash, light rays, two-ring shockwave ----------
  if(cu>0&&cu<1.3){T0();ctx.globalCompositeOperation='lighter';
    // rays
    if(cu<.95){const rl=eOutC(cl01(cu/.22)),ra=Math.pow(1-cu/.95,2)*.34;
      for(let i=0;i<NRAY;i++){const an=RY_a[i]+cu*.25,L=RY_l[i]*rl;T0();ctx.globalAlpha=ra;featherRay(LOX,LOY,an,L,RY_w[i])}T0()}
    for(let ring=0;ring<2;ring++){const u=cu-ring*.12;if(u<=0)continue;const k=cl01(u/1.15);const r=1250*eOutQ(k)*(ring?0.8:1);const fa=(1-k)*(1-k)*(ring?.35:1)*Math.min(1,u/.07);
      ctx.beginPath();ctx.arc(LOX,LOY,Math.max(1,r-12),0,TAU);ctx.strokeStyle=COL.green;ctx.globalAlpha=.16*fa;ctx.lineWidth=22;ctx.stroke();
      ctx.beginPath();ctx.arc(LOX,LOY,Math.max(1,r-4),0,TAU);ctx.strokeStyle=COL.blue;ctx.globalAlpha=.34*fa;ctx.lineWidth=8;ctx.stroke();
      if(!ring){ctx.beginPath();ctx.arc(LOX,LOY,r,0,TAU);ctx.strokeStyle=COL.white;ctx.globalAlpha=.8*fa;ctx.lineWidth=2.4;ctx.stroke()}}
    // chest flash: capped at ~85%, two frames, quick decay
    const fl=cu<.06?.85:.85*Math.exp(-(cu-.06)*12);if(fl>.01){ctx.globalAlpha=fl*.8;ctx.drawImage(GLO.white,LOX-120,LOY-120,240,240);ctx.globalAlpha=fl*.6;ctx.drawImage(GLO.ice,LOX-520,LOY-14,1040,28)}
    ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over'}

  // ---------- 9. particles ----------
  T0();ctx.globalCompositeOperation='lighter';
  for(let i=0;i<np;i++){const u=t-P_ts[i];if(u<0)continue;const L=P_life[i];if(u>L)continue;
    const k=P_k[i],f=(1-Math.exp(-k*u))/k;let x=P_x[i]+P_vx[i]*f,y=P_y[i]+P_vy[i]*f+P_g[i]*(u-f)/k;
    const sw=P_sw[i];if(sw>0)x+=Math.sin(u*2.2+P_ph[i])*sw*Math.min(1,u);
    if(x<-20||x>W+20||y<-20||y>H+20)continue;
    const lk=u/L;const a=P_a[i]*Math.min(1,u*14)*(lk<.55?1:1-(lk-.55)/.45)*(.8+.2*Math.sin(u*9+P_ph[i]));if(a<=.01)continue;
    const s=P_sz[i]*(1-lk*.35);ctx.globalAlpha=a;ctx.drawImage(SPR[P_c[i]],x-s,y-s,s*2,s*2)}
  const sa=sstep(T_WAVE+.2,T_WAVE+1.6,t);
  if(sa>0)for(let i=0;i<NS_;i++){const tt=LT-T_WAVE;const y=((S_y[i]+S_v[i]*tt)%(H+40))-20;const x=((S_x[i]+Math.sin(tt*S_w[i]+S_ph[i])*22+tt*8)%W+W)%W;
    ctx.globalAlpha=sa*S_a[i]*.8;const s=S_sz[i];ctx.drawImage(SPR[i&1],x-s,y-s,s*2,s*2)}
  ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over';

  // ---------- 10. logo + title card ----------
  CZ=1;drawCard(t);
  SHX=0;SHY=0;T0();
  if(phase==='anim'&&t<T_DIM){const h=hoverId==='skip';ctx.font='600 13px Outfit';ctx.textAlign='right';ctx.textBaseline='middle';ctx.globalAlpha=h?1:.55;ctx.fillStyle='#ffffff';ctx.fillText("Passer l'animation ›",W-24,H-26);
    ctx.globalAlpha=1;HITS.push({id:'skip',x:W-170,y:H-42,w:150,h:32});ctx.textAlign='start'}
  if(phase==='tour')drawTour();
}
const TOUR=[[700,483,260,72,'Ton bouton principal',"Il s'adapte à ta situation : installer, mettre à jour ou jouer. Un seul clic suffit."],
  [221,4,92,36,'Nouvelles',"Les annonces et événements du serveur. Un point orange veut dire qu'il y a du nouveau."],
  [320,4,68,36,'Photos',"Les plus belles captures de la communauté défilent à l'accueil. Propose les tiennes!"],
  [392,4,46,36,'Moi',"Ton compte, la mémoire du jeu, les effets d'hiver et le programme bêta."]];
function wrapText(str,maxW){const out=[];let line='';for(const w of str.split(' ')){const tst=line?line+' '+w:w;if(ctx.measureText(tst).width>maxW&&line){out.push(line);line=w}else line=tst}if(line)out.push(line);return out}
function drawTour(){const [rx,ry,rw,rh,title,body]=TOUR[tourStep],hx=rx-6,hy=ry-6,hw=rw+12,hh=rh+12;
  ctx.globalAlpha=1;ctx.fillStyle='rgba(0,0,0,.68)';ctx.beginPath();ctx.rect(0,0,W,H);ctx.roundRect(hx,hy,hw,hh,14);ctx.fill('evenodd');
  const pu=Math.sin(LT*4.2)*.5+.5;ctx.strokeStyle=`rgba(61,220,132,${.5+.5*pu})`;ctx.lineWidth=2;ctx.beginPath();ctx.roundRect(hx-2-pu*3,hy-2-pu*3,hw+4+pu*6,hh+4+pu*6,16);ctx.stroke();
  const cw=330,chh=158,below=hy+hh+16+chh<H;const cx0=clamp(rx+rw/2-cw/2,16,W-cw-16),cy0=below?hy+hh+16:hy-16-chh;
  ctx.fillStyle='#14161b';ctx.strokeStyle='rgba(255,255,255,.08)';ctx.lineWidth=1;ctx.beginPath();ctx.roundRect(cx0,cy0,cw,chh,16);ctx.fill();ctx.stroke();
  ctx.textAlign='left';ctx.textBaseline='top';ctx.font='600 12px Outfit';ctx.fillStyle='#9fe8bf';ctx.fillText(`${tourStep+1} / ${TOUR.length}`,cx0+18,cy0+16);
  ctx.font='800 19px Outfit';ctx.fillStyle='#ffffff';ctx.fillText(title,cx0+18,cy0+34);
  ctx.font='400 13px Outfit';ctx.fillStyle='#cdd2dc';wrapText(body,cw-36).forEach((l,i)=>ctx.fillText(l,cx0+18,cy0+62+i*18));
  const last=tourStep===TOUR.length-1,nx=cx0+cw-18-104,ny=cy0+chh-46;
  ctx.fillStyle=hoverId==='next'?'#4ff095':'#3ddc84';ctx.beginPath();ctx.roundRect(nx,ny,104,32,10);ctx.fill();
  ctx.textAlign='center';ctx.textBaseline='middle';ctx.font='600 14px Outfit';ctx.fillStyle='#04210f';ctx.fillText(last?'Terminer':'Suivant',nx+52,ny+16);
  ctx.textAlign='left';ctx.fillStyle=hoverId==='pass'?'#ffffff':'#8e95a3';ctx.font='500 13px Outfit';ctx.fillText('Passer',cx0+18,ny+16);
  HITS.push({id:'next',x:nx,y:ny,w:104,h:32},{id:'pass',x:cx0+12,y:ny,w:60,h:32});ctx.textAlign='start';ctx.textBaseline='alphabetic'}
function featherRay(x,y,an,L,w){const dx=Math.cos(an),dy=Math.sin(an);ctx.transform(-dy*w/32,dx*w/32,-dx*L/512,-dy*L/512,x,y);ctx.drawImage(RAY,-16,-512)}

// ----- the bird (drawn in bird-local coords: x out from the body, y up; mirrored per side) -----
function TB(sd,by){T(BS*sd,0,0,-BS,CX,by)}
function drawBird(t){
  const P=pose(t),by=P.by;
  const vis=sstep(T_BIRD-.02,T_BIRD+.15,t)*(1-.72*sstep(T_WAVE+.04,T_WAVE+.28,t));
  const bodyFade=1-sstep(T_DISS,T_DISS+.6,t);
  const grow=eOutBack(cl01((t-T_BIRD)/.7),1.6);
  T0();ctx.globalCompositeOperation='lighter';
  ctx.globalAlpha=.3*vis*bodyFade;let s=760;ctx.drawImage(GLO.green,CX-s/2,by-s*.42,s,s*.7);
  // wings
  for(let si=0;si<2;si++){const sd=si?1:-1;
    // translucent veil (wing volume): leading edge -> secondary/primary tips
    const wv0=1-sstep(T_DISS,T_DISS+.5,t);
    if(wv0>0&&t>T_BIRD+.15){TB(sd,by);ctx.beginPath();const n=16;
      for(let k=0;k<n;k++){chainAt(P,k/(n-1));k?ctx.lineTo(CQ[0],CQ[1]):ctx.moveTo(CQ[0],CQ[1])}
      for(const row of [0,1]){const rw=ROWS[row];for(let i=rw.n-1;i>=0;i-=2){const F=featherDef(P,t,row,i);featherPt(F,.78*F.vis,TMP);ctx.lineTo(TMP[0],TMP[1])}}
      ctx.closePath();const g=ctx.createLinearGradient(0,0,560,160);g.addColorStop(0,COL.green);g.addColorStop(.6,COL.blue);g.addColorStop(1,COL.ice);ctx.fillStyle=g;
      ctx.globalAlpha=.1*vis*wv0;ctx.fill()}
    for(let row=0;row<4;row++){const rw=ROWS[row];
      for(let i=0;i<rw.n;i++){const F=featherDef(P,t,row,i);if(F.g<=.01||F.vis<=.01)continue;
        const a=rw.al*vis*Math.min(1,F.g*1.5);if(a<.01)continue;
        TB(sd,by);ctx.globalAlpha=a;featherSprite(FT[rw.tex[i&1]],F.rx,F.ry,F.a,F.L,rw.W*(.55+.45*Math.min(1,F.g)),F.vis)}}
    // leading edge (bone of light)
    const wv=1-sstep(T_DISS,T_DISS+.55,t);
    const bq=cl01((t-T_BIRD-.08)/.6)*wv;if(bq>0){TB(sd,by);const n=20;for(let k=0;k<n;k++){chainAt(P,k/(n-1)*bq);CXS[k]=CQ[0];CYS[k]=CQ[1]}
      const tp=s=>(1-s*.8);const boneA=vis*sstep(T_BIRD+.2,T_BIRD+.6,t);ctx.fillStyle=COL.ice;ctx.globalAlpha=.16*boneA;ribbonPath(CXS,CYS,n,14,tp);ctx.fill();ctx.fillStyle=COL.white;ctx.globalAlpha=.6*boneA;ribbonPath(CXS,CYS,n,3.6,tp);ctx.fill()}}
  T0();
  const ba=vis*bodyFade;
  if(ba>0.01){const gs=Math.max(.01,grow);
    // tail: short wide rounded fan
    for(let j=0;j<9;j++){const jj=j-4,an=Math.PI/2+jj*.17+Math.sin(t*1.7+j)*.02;T0();ctx.globalAlpha=.24*ba;featherSprite(j&1?FT.C:FT.S2,CX+jj*6*gs,by+46*gs,an,(112-Math.abs(jj)*5)*gs,44*gs,1)}
    T(gs,0,0,gs,CX-CX*gs,by-by*gs);
    // body: broad soft teardrop (dark base for silhouette, then light)
    const bodyPath=()=>{ctx.beginPath();ctx.moveTo(CX,by-78);ctx.bezierCurveTo(CX+70,by-78,CX+74,by+8,CX+58,by+58);ctx.quadraticCurveTo(CX+40,by+104,CX,by+106);
      ctx.quadraticCurveTo(CX-40,by+104,CX-58,by+58);ctx.bezierCurveTo(CX-74,by+8,CX-70,by-78,CX,by-78);ctx.closePath()};
    ctx.globalCompositeOperation='source-over';ctx.globalAlpha=.85*ba;ctx.fillStyle='#06201f';bodyPath();ctx.fill();
    ctx.globalCompositeOperation='lighter';
    let g=ctx.createLinearGradient(CX,by-74,CX,by+102);g.addColorStop(0,'rgba(235,248,255,.9)');g.addColorStop(.45,'rgba(190,230,255,.7)');g.addColorStop(1,'rgba(125,255,178,.55)');
    ctx.fillStyle=g;ctx.globalAlpha=.55*ba;bodyPath();ctx.fill();ctx.strokeStyle=COL.ice;ctx.lineWidth=5;ctx.globalAlpha=.14*ba;ctx.stroke();
    ctx.globalAlpha=.3*ba;ctx.drawImage(GLO.ice,CX-130,by-120,260,260);
    // snowy-owl barring (dark-teal chevrons)
    ctx.globalCompositeOperation='source-over';ctx.globalAlpha=.32*ba;ctx.fillStyle='#0b4a48';ctx.beginPath();
    const BAR=[[-36,40],[36,40],[-42,58],[42,58],[-30,74],[30,74],[-14,84],[14,84],[0,92],[-46,22],[46,22]];
    for(const [bx,byy] of BAR){const x=CX+bx,y=by+byy;ctx.moveTo(x-7,y-2);ctx.lineTo(x,y+2);ctx.lineTo(x+7,y-2);ctx.lineTo(x+7,y+1);ctx.lineTo(x,y+5);ctx.lineTo(x-7,y+1);ctx.closePath()}
    ctx.fill();
    // head: big, round, no tufts, merges into the shoulders
    const hy=by-70;
    ctx.globalAlpha=.65*ba;ctx.fillStyle='#06201f';ctx.beginPath();ctx.arc(CX,hy,46,0,TAU);ctx.fill();
    ctx.globalCompositeOperation='lighter';
    g=ctx.createLinearGradient(CX,hy-46,CX,hy+46);g.addColorStop(0,'rgba(240,250,255,.95)');g.addColorStop(1,'rgba(180,225,255,.7)');ctx.fillStyle=g;ctx.globalAlpha=.55*ba;ctx.beginPath();ctx.arc(CX,hy,46,0,TAU);ctx.fill();
    // facial disc
    ctx.fillStyle=COL.white;ctx.globalAlpha=.16*ba;ctx.beginPath();ctx.arc(CX-16,hy+5,23,0,TAU);ctx.arc(CX+16,hy+5,23,0,TAU);ctx.fill();
    ctx.globalAlpha=.25*ba;ctx.drawImage(GLO.white,CX-70,hy-70,140,140);
    // brow V
    ctx.strokeStyle=COL.ice;ctx.lineWidth=2.6;ctx.globalAlpha=.55*ba;ctx.beginPath();ctx.moveTo(CX-36,hy-10);ctx.quadraticCurveTo(CX-16,hy-12,CX,hy+2);ctx.quadraticCurveTo(CX+16,hy-12,CX+36,hy-10);ctx.stroke();
    // eyes: dark socket, mint iris, pupil, white glint (open at birth, one blink)
    const eo=sstep(T_BIRD+.35,T_BIRD+.6,t)*(1-Math.sin(Math.PI*cl01((t-4.05)/.14)));
    if(eo>.02)for(let e=-1;e<=1;e+=2){const ex=CX+e*16,ey=hy+4;
      ctx.globalCompositeOperation='source-over';ctx.globalAlpha=.85*ba;ctx.fillStyle='#03140f';ctx.beginPath();ctx.ellipse(ex,ey,11,11*eo,0,0,TAU);ctx.fill();
      ctx.globalCompositeOperation='lighter';ctx.globalAlpha=ba;ctx.fillStyle=COL.mint;ctx.beginPath();ctx.ellipse(ex,ey,8,8*eo,0,0,TAU);ctx.fill();
      ctx.globalCompositeOperation='source-over';ctx.globalAlpha=.9*ba;ctx.fillStyle='#04150c';ctx.beginPath();ctx.ellipse(ex,ey,3.6,3.6*eo,0,0,TAU);ctx.fill();
      ctx.globalCompositeOperation='lighter';ctx.globalAlpha=ba;ctx.drawImage(GLO.mint,ex-20,ey-20,40,40);ctx.fillStyle=COL.white;ctx.beginPath();ctx.arc(ex-2.5,ey-2.5*eo,1.8,0,TAU);ctx.fill()}
    // beak
    ctx.globalCompositeOperation='source-over';ctx.globalAlpha=.8*ba;ctx.fillStyle='#0a2a26';ctx.beginPath();ctx.moveTo(CX-5,hy+12);ctx.lineTo(CX+5,hy+12);ctx.lineTo(CX,hy+22);ctx.closePath();ctx.fill();
    ctx.globalCompositeOperation='lighter';ctx.strokeStyle=COL.ice;ctx.lineWidth=1;ctx.globalAlpha=.6*ba;ctx.stroke();
    T0()}
  ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over';
}

// ----- logo life + title card -----
function logoXY(t){ // returns [cx,cy,r]
  let cx=CX,cy=bodyY(Math.min(t,T_DIM))+22,r=40;
  const up=eIO(cl01((t-T_DIM)/.5));cy=lerp(cy,Y_LOGO,up);r=lerp(40,30,up);
  const fly=cl01((t-T_FLY)/.65);
  if(fly>0){const fe=eIO(fly),u=1-fe;cx=u*u*CX+2*u*fe*330+fe*fe*29;cy=u*u*Y_LOGO+2*u*fe*34+fe*fe*20;r=lerp(30,11,fe);
    const lu=t-T_LAND;if(lu>0)r*=1+.4*Math.sin(Math.PI*Math.min(1,lu/.22))*Math.exp(-lu*3)}
  return [cx,cy,r]}
function drawLine(s,pre,y,t0,stag,dur,t,fill,sweepX,ca,dy){
  const k=cl01((t-t0)/1.1),n=s.length,track=lerp(18,-.5,eOutExpo(k)),full=pre[n]+track*(n-1);const x0=CX-full/2;
  for(let i=0;i<n;i++){const ch=s[i];if(ch===' ')continue;const p=cl01((t-t0-i*stag)/dur);if(p<=0)continue;
    const x=x0+pre[i]+track*i,ry=(1-eOutBack(p,1.7))*34;ctx.globalAlpha=ca*eOutC(Math.min(1,p*1.7));ctx.fillStyle=fill;ctx.fillText(ch,x,y+dy+ry);
    if(sweepX!==null){const cw=pre[i+1]-pre[i],d=(x+cw/2-sweepX)/64,a=Math.exp(-d*d);if(a>.03){ctx.globalCompositeOperation='lighter';ctx.globalAlpha=ca*a*.75*Math.min(1,p);ctx.fillStyle='#e6fff2';ctx.fillText(ch,x,y+dy+ry);ctx.globalCompositeOperation='source-over'}}}}
function drawCard(t){
  T0();
  // ---- ignition: comets swirl in, two sparks trace the hexagon from the top both ways, fill, flash, 'A' springs ----
  const [lx,ly,lr0]=logoXY(t);
  if(t>T_IGNITE&&t<T_FILL+.12){ctx.globalCompositeOperation='lighter';ctx.lineCap='round';
    const tx=lx,ty=ly-lr0*1.04; // top vertex
    for(let pass=0;pass<2;pass++){ctx.beginPath();
      for(let i=0;i<NC;i++){const d=T_TRACE-CM_t[i];
        for(let j=0;j<9;j++){const p=cl01((t-CM_t[i]-j*.008)/d);const rho=lr0*1.04+(CM_r[i]-lr0)*(1-p*p),th=-Math.PI/2-CM_sw[i]*Math.pow(1-p,1.3)+CM_a[i]*(1-p)*(1-p)*0;
          const x=lx+Math.cos(th+CM_a[i]*(1-p))*rho,y=ly+Math.sin(th+CM_a[i]*(1-p))*rho*.85-(1-p)*0;
          if(t<CM_t[i]||(j===0&&p>=1&&t>T_TRACE+.03))break;j?ctx.lineTo(x,y):ctx.moveTo(x,y)}}
      ctx.strokeStyle=pass?COL.white:COL.mint;ctx.globalAlpha=pass?.8:.25;ctx.lineWidth=pass?1.3:5;ctx.stroke()}
    for(let i=0;i<NC;i++){const p=cl01((t-CM_t[i])/(T_TRACE-CM_t[i]));if(t<CM_t[i]||p>=1)continue;const rho=lr0*1.04+(CM_r[i]-lr0)*(1-p*p),th=-Math.PI/2-CM_sw[i]*Math.pow(1-p,1.3)+CM_a[i]*(1-p);
      ctx.globalAlpha=.9;ctx.drawImage(SPR[0],lx+Math.cos(th)*rho-7,ly+Math.sin(th)*rho*.85-7,14,14)}
    // gathering light at the top vertex, then the two tracing sparks
    const gat=sstep(T_IGNITE+.08,T_TRACE,t)*(1-sstep(T_TRACE,T_TRACE+.08,t));if(gat>0){ctx.globalAlpha=gat;ctx.drawImage(GLO.white,tx-30,ty-30,60,60)}
    if(t>T_TRACE){const p=eIO(cl01((t-T_TRACE)/(T_FILL-T_TRACE))),m=p*21;const fa=1-sstep(T_FILL,T_FILL+.12,t);
      for(let pass=0;pass<2;pass++){ctx.beginPath();for(const dir of [1,-1]){for(let j=0;j<=Math.ceil(m);j++){const f=Math.min(j,m),i0=Math.floor(f),fr=f-i0;
            const a=HEXPTS[((3+dir*i0)%HN+HN)%HN],b=HEXPTS[((3+dir*(i0+1))%HN+HN)%HN];const x=lx+(a[0]+(b[0]-a[0])*fr)*lr0*1.04,y=ly+(a[1]+(b[1]-a[1])*fr)*lr0*1.04;j?ctx.lineTo(x,y):ctx.moveTo(x,y)}}
        ctx.strokeStyle=pass?COL.white:COL.blue;ctx.globalAlpha=(pass?.95:.45)*fa;ctx.lineWidth=pass?2.2:8;ctx.stroke()}
      if(p<1)for(const dir of [1,-1]){const f=m,i0=Math.floor(f),fr=f-i0,a=HEXPTS[((3+dir*i0)%HN+HN)%HN],b=HEXPTS[((3+dir*(i0+1))%HN+HN)%HN];
        const x=lx+(a[0]+(b[0]-a[0])*fr)*lr0*1.04,y=ly+(a[1]+(b[1]-a[1])*fr)*lr0*1.04;ctx.globalAlpha=1;ctx.drawImage(SPR[0],x-14,y-14,28,28)}}
    ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over'}
  // chest light before the logo exists
  if(t>T_IGNITE-.3&&t<T_FILL+.05){ctx.globalCompositeOperation='lighter';const pre=sstep(T_IGNITE-.3,T_IGNITE+.2,t)*(1-sstep(T_FILL-.02,T_FILL+.05,t));ctx.globalAlpha=pre*.8;const s=70+70*pre;ctx.drawImage(GLO.mint,lx-s/2,ly-s/2,s,s);ctx.globalCompositeOperation='source-over';ctx.globalAlpha=1}

  // ---- welcome card (radial dark halo behind the text, launcher edges kept visible) ----
  if(t>=T_DIM){
    const dim=sstep(T_DIM,T_DIM+.45,t)*(1-sstep(T_OUT+.15,T_OUT+.75,t));
    if(dim>0){ctx.globalAlpha=.36*dim;ctx.fillStyle=COL.night;ctx.fillRect(-20,-20,W+40,H+40);
      ctx.globalAlpha=.94*dim;ctx.drawImage(DARK,CX-640,20,1280,560);ctx.globalCompositeOperation='lighter';ctx.globalAlpha=.1*dim;ctx.drawImage(GLO.green,CX-460,60,920,360);ctx.globalCompositeOperation='source-over';ctx.globalAlpha=1}
    const ex=i=>eIO(cl01((t-T_OUT-i*.045)/.35)); // crisp exit: slide up 24px + fade, staggered
    // wing lockup behind the logo (faint, breathing)
    const lk=eOutBack(cl01((t-T_DIM-.45)/.5),1.5)*(1-ex(0));
    if(lk>0.01){ctx.globalCompositeOperation='lighter';const br=.85+.15*Math.sin(LT*2.2),dyk=-24*ex(0);
      for(const sd of [-1,1])for(let j=0;j<7;j++){const an=(-8-j*10.5-2*Math.sin(LT*2.2))*D2R,L=(58+30*Math.sin(j/6*Math.PI*.9))*lk,dx=Math.cos(an),dy=Math.sin(an);
        T0();ctx.globalAlpha=.24*br*Math.min(1,lk);featherSprite(j&1?FT.P2:FT.P,CX+sd*24,Y_LOGO+8+dyk,Math.atan2(dy,sd*dx),L,20,1)}
      T0();ctx.globalCompositeOperation='source-over';ctx.globalAlpha=1}
    // overline + rules
    const ov=cl01((t-T_OVER)/.6),o1=ex(1),ca1=1-o1;
    if(ov>0&&ca1>0){const sp=lerp(16,6,eOutQuint(ov));let tw=0;for(const w of overW)tw+=w;tw+=sp*(overW.length-1);let x=CX-tw/2;const y=Y_OVER-24*o1;
      ctx.font=F_OVER;ctx.textBaseline='middle';ctx.textAlign='left';ctx.fillStyle=COL.mint;ctx.globalAlpha=ca1*sstep(0,.4,ov);
      for(let i=0;i<OVER.length;i++){ctx.fillText(OVER[i],x,y);x+=overW[i]+sp}
      const rl=56*eOutC(cl01((t-T_OVER-.15)/.55));if(rl>1){ctx.strokeStyle=COL.mint;ctx.lineWidth=1.2;ctx.globalAlpha=ca1*.6;ctx.beginPath();ctx.moveTo(CX-tw/2-14,y);ctx.lineTo(CX-tw/2-14-rl,y);ctx.moveTo(CX+tw/2+14,y);ctx.lineTo(CX+tw/2+14+rl,y);ctx.stroke()}}
    // title: two-line expo slam with ghost, per-letter rise + overshoot, closing letter spacing, letter-by-letter light sweep
    ctx.font=F_T1;ctx.textBaseline='middle';
    const swp=cl01((t-T_TITLE-.85)/.8),swX=(swp>0&&swp<1)?lerp(CX-L2W/2-140,CX+L2W/2+140,eIO(swp)):null;
    const lines=[[L1,P1,Y_L1,T_TITLE,'#f4fbff',2],[L2,P2,Y_L2,T_TITLE+.1,L2G,3]];
    for(const [s,pre,y,t0,fill,ei] of lines){const k=cl01((t-t0)/.6);if(k<=0)continue;const o=ex(ei),ca=1-o;if(ca<=0)continue;const dy=-24*o;
      const sc=1.1-.1*eOutExpo(k);
      ctx.textAlign='left';
      if(k<.3){const g=sc*1.07;T(g,0,0,g,CX-CX*g,y-y*g);drawLine(s,pre,y,t0,.022,.55,t,fill,null,ca*.2*(1-k/.3),dy)}
      T(sc,0,0,sc,CX-CX*sc,y-y*sc);drawLine(s,pre,y,t0,.022,.55,t,fill,swX===null?null:swX-(ei-2)*70,ca,dy)}
    T0();ctx.textAlign='center';
    const im=t-T_TITLE-.1;if(im>0&&im<.8){ctx.globalCompositeOperation='lighter';ctx.globalAlpha=Math.exp(-im*5)*.6*(1-ex(2));const wv=eOutC(cl01(im/.4));ctx.drawImage(GLO.ice,CX-560*wv,Y_L1+42-8,1120*wv,16);ctx.globalCompositeOperation='source-over'}
    // subtitle
    const ks=cl01((t-T_TITLE-.55)/.5),o4=ex(4);if(ks>0&&o4<1){ctx.font=F_SUB;ctx.globalAlpha=(1-o4)*.85*eOutC(ks);ctx.fillStyle='#eaf4ff';ctx.fillText(SUB,CX,Y_SUB-24*o4+10*(1-eOutC(ks)))}
    // two buttons: the card waits for the player's choice (it never closes by itself)
    const kb=cl01((t-T_TITLE-.72)/.6),o5=ex(5);if(kb>0&&o5<1){const ca=1-o5,bs=.6+.4*eOutBack(kb,2.2),by=Y_BTN-24*o5;
      const x0=CX-232,pw=300,gw=150,bh=54,pcx=x0+pw/2,gcx=x0+pw+14+gw/2;
      ctx.globalCompositeOperation='lighter';ctx.globalAlpha=ca*.45*eOutC(kb)*(.85+.15*Math.sin(LT*3));ctx.drawImage(GLO.green,pcx-200*bs,by-62*bs,400*bs,124*bs);ctx.globalCompositeOperation='source-over';
      T(bs,0,0,bs,CX-CX*bs,by-by*bs);const al=ca*cl01(kb*3);
      const hp=hoverId==='tour',hg=hoverId==='no';
      ctx.globalAlpha=al;ctx.beginPath();ctx.roundRect(pcx-pw/2,by-bh/2-(hp?2:0),pw,bh,14);const g=ctx.createLinearGradient(0,by-bh/2,0,by+bh/2);g.addColorStop(0,hp?'#74f7b0':'#5ef3a2');g.addColorStop(1,'#2cc070');ctx.fillStyle=g;ctx.fill();
      ctx.strokeStyle='rgba(220,255,236,.55)';ctx.lineWidth=1;ctx.stroke();
      const shn=cl01((t-T_TITLE-1.6)/.6);if(shn>0&&shn<1){ctx.save();ctx.clip();ctx.globalCompositeOperation='lighter';ctx.globalAlpha=.45*ca;const sx=lerp(pcx-pw/2-40,pcx+pw/2+40,eIO(shn));ctx.drawImage(GLO.white,sx-30,by-50,60,100);ctx.restore()}
      ctx.font=F_BTN;ctx.textAlign='center';ctx.fillStyle='#03170b';ctx.globalAlpha=al;ctx.fillText(BTN,pcx,by+1-(hp?2:0));
      ctx.beginPath();ctx.roundRect(gcx-gw/2,by-bh/2,gw,bh,14);ctx.fillStyle=hg?'rgba(255,255,255,.16)':'rgba(255,255,255,.07)';ctx.fill();ctx.strokeStyle='rgba(207,233,255,.28)';ctx.stroke();
      ctx.font=F_BTN2;ctx.fillStyle='#eaf4ff';ctx.fillText('Non merci',gcx,by+1);T0();
      if(kb>.5&&phase==='anim'){HITS.push({id:'tour',x:pcx-pw/2,y:by-bh/2,w:pw,h:bh},{id:'no',x:gcx-gw/2,y:by-bh/2,w:gw,h:bh})}}
  }
  // ---- the logo itself (always on top) ----
  if(t>=T_FILL-.01){
    const ig=t-T_FILL-.04;
    const fill=sstep(T_FILL,T_FILL+.08,t);
    const flash=Math.min(.75,(ig>0?Math.exp(-ig*6):0)+(t>T_WAVE?.35*Math.exp(-(t-T_WAVE)*6):0));
    let pop=1+(ig>0?.22*Math.exp(-ig*7)*Math.cos(ig*20):0)+(t>T_WAVE?.12*Math.exp(-(t-T_WAVE)*6)*Math.cos((t-T_WAVE)*18):0);
    const aS=ig>0?eOutBack(cl01(ig/.32),2.6):0;
    const rim=sstep(T_WAVE-.03,T_WAVE,t)*(1-sstep(T_WAVE+.1,T_WAVE+.7,t));
    const a=1-sstep(T_LAND+.35,T_LAND+.6,t);
    drawLogo(lx,ly,lr0*pop,a,fill,flash,aS,rim);
  }
  // ---- landing: two-ring ping, sparkle echo of the old logo's glint, title-bar glint ----
  const lu=t-T_LAND;
  if(lu>0&&lu<.8){ctx.globalCompositeOperation='lighter';
    for(let r=0;r<2;r++){const u=cl01((lu-r*.1)/.6);if(u<=0||u>=1)continue;ctx.globalAlpha=(1-u)*(r?.6:.95);ctx.strokeStyle=r?COL.blue:COL.mint;ctx.lineWidth=r?1.5:2.4;ctx.beginPath();ctx.arc(29,20,8+eOutC(u)*(r?44:56),0,TAU);ctx.stroke()}
    ctx.globalAlpha=Math.max(0,1-lu/.5)*.9;ctx.drawImage(GLO.mint,29-45,20-45,90,90);ctx.globalCompositeOperation='source-over';ctx.globalAlpha=1;
    sparkle(41,9,24,Math.sin(Math.PI*cl01((lu-.05)/.45))*.9,lu*1.5)}
  const gl=cl01((lu-.12)/.45);
  if(gl>0&&gl<1&&TXTGL){const bx=lerp(36,150,eIO(gl));ctx.save();ctx.beginPath();ctx.rect(bx-16,6,32,28);ctx.clip();ctx.globalCompositeOperation='lighter';ctx.globalAlpha=Math.sin(Math.PI*gl);ctx.drawImage(TXTGL,40,6);ctx.restore();ctx.globalAlpha=1}
  ctx.globalAlpha=1;ctx.textAlign='start';ctx.globalCompositeOperation='source-over';
}

// ======================= LOOP =======================
const steps=document.getElementById('steps'),hint=document.getElementById('hint');CHAPTERS.forEach((c,i)=>{const sp=document.createElement('span');sp.textContent=c[0];sp.onclick=()=>jump(i);steps.appendChild(sp)});
const chips=[...steps.children];let lastCh=-2;
let playT=0,LT=0,last=0,speed=1,ready=false,phase='wait',waitT=0,exitAt=0,choice=null,tourStep=0,hoverId=null,MX=-1,MY=-1,HITS=[];
const dms=new Float32Array(60);let di=0,dn=0;
window.FREEZE=window.FREEZE===undefined?null:window.FREEZE;window.__drawMs=0;window.__frames=0;window.__t=0;window.DURATION=T_END;
function restart(){phase='wait';waitT=0;playT=0;LT=0;choice=null;tourStep=0;window.FREEZE=null}
function choose(c){if(phase!=='anim')return;choice=c;phase='exit';exitAt=playT}
function jump(i){const c=CHAPTERS[i];window.FREEZE=null;choice=null;
  if(c[1]<0)restart();else if(c[1]===99){phase='tour';tourStep=0}else if(c[1]>=T_OUT){phase='anim';choice='tour';phase='exit';exitAt=playT}else{phase='anim';playT=c[1]}}
function chapterIndex(t){if(phase==='wait')return 0;if(phase==='tour')return CHAPTERS.length-1;if(phase==='done')return CHAPTERS.length;
  let c=1;for(let i=1;i<CHAPTERS.length-1;i++)if(t>=CHAPTERS[i][1])c=i;return c}
function setChapter(t){const c=chapterIndex(t);if(c===lastCh)return;lastCh=c;chips.forEach((el,i)=>{el.classList.toggle('on',i===c);el.classList.toggle('done',i<c)})}
function setHint(t){let h='';
  if(phase==='wait')h=`Le launcher a fini de charger et reste verrouillé : l’animation démarre dans ${Math.max(1,Math.ceil(T_WAIT-waitT))} s…`;
  else if(phase==='anim')h=t<T_DIM?'Clique sur « Passer l’animation » (en bas à droite) pour aller directement à la carte.':'La carte reste affichée : choisis « Faire le tour des nouveautés » ou « Non merci ».';
  else if(phase==='tour')h='Visite guidée : « Suivant » ou « Passer » (Entrée / Échap au clavier).';
  else if(phase==='done')h='Terminé : le joueur est sur l’accueil. « Rejouer » pour recommencer.';
  if(hint.textContent!==h)hint.textContent=h}
function stagePt(e){const r=cv.getBoundingClientRect();return[(e.clientX-r.left)*W/r.width,(e.clientY-r.top)*H/r.height]}
function hitAt(x,y){for(let i=HITS.length-1;i>=0;i--){const h=HITS[i];if(x>=h.x&&x<=h.x+h.w&&y>=h.y&&y<=h.y+h.h)return h.id}return null}
cv.addEventListener('mousemove',e=>{[MX,MY]=stagePt(e)});cv.addEventListener('mouseleave',()=>{MX=MY=-1});
cv.addEventListener('click',e=>{const [x,y]=stagePt(e),id=hitAt(x,y);if(!id)return;
  if(id==='tour'||id==='no')choose(id);else if(id==='skip')playT=T_DIM;
  else if(id==='next'){if(tourStep<TOUR.length-1)tourStep++;else phase='done'}else if(id==='pass')phase='done'});
document.addEventListener('keydown',e=>{if(phase!=='tour')return;if(e.key==='Enter'){if(tourStep<TOUR.length-1)tourStep++;else phase='done'}else if(e.key==='Escape')phase='done'});
function frame(now){requestAnimationFrame(frame);window.__frames++;
  const dt=last?Math.min(.1,(now-last)/1000):0;last=now;
  if(!ready)return;
  const d=dt*speed;LT+=d;let t;
  if(phase==='wait'){waitT+=d;t=0;if(waitT>=T_WAIT){phase='anim';playT=0}}
  else if(phase==='anim'){playT+=d;t=Math.min(playT,T_HOLD)}
  else if(phase==='exit'){playT+=d;t=T_OUT+(playT-exitAt);if(t>=T_END+.4){t=T_END+.4;phase=choice==='tour'?'tour':'done';tourStep=0}}
  else t=T_END+.4; // after the landing ping and glint
  if(typeof window.FREEZE==='number')t=window.FREEZE;window.__t=t;
  HITS=[];
  const a=performance.now();render(t);
  hoverId=MX>=0?hitAt(MX,MY):null; // used on the next frame (hit boxes are rebuilt every frame)
  cv.style.cursor=phase==='wait'?'progress':hoverId?'pointer':'default';
  const dd=performance.now()-a;dms[di]=dd;di=(di+1)%60;dn=Math.min(60,dn+1);let sm=0;for(let i=0;i<dn;i++)sm+=dms[i];window.__drawMs=sm/dn;
  setChapter(t);setHint(t)}
document.getElementById('replay').onclick=restart;
const slowB=document.getElementById('slow');slowB.onclick=()=>{speed=speed===1?.35:1;slowB.setAttribute('aria-pressed',speed!==1)};
window.__replay=restart;
(async function init(){
  const fontsP=Promise.all([document.fonts.load(F_T1),document.fonts.load(F_OVER),document.fonts.load(F_SUB)]).catch(()=>{});
  const imgs=await Promise.all([loadImg(OLD_SRC),loadImg(NEW_SRC)]);OLD=imgs[0];NEW=imgs[1];
  FROST=makeFrost(OLD);shards=makeShards();buildParticles();
  // mint-tinted copy of the new title-bar wordmark (for the landing glint; an image tint in egui)
  TXTGL=mk(110,28);{const x=TXTGL.getContext('2d');x.drawImage(NEW,40,6,110,28,0,0,110,28);x.globalCompositeOperation='multiply';x.fillStyle='#7dffb2';x.fillRect(0,0,110,28)}
  await Promise.race([fontsP.then(()=>document.fonts.ready),new Promise(r=>setTimeout(r,2500))]);
  measure();ready=true;playT=0;last=0;window.__ready=true;
})();
requestAnimationFrame(frame);
})();
