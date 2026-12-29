// Makes the pages that are put on volund.seventh-well.com: dist/index.html in English and dist/ja/index.html in Japanese.
// Only Node, no packages: node build.js
const fs=require('fs'),path=require('path'),vm=require('vm'),here=__dirname,out=path.join(here,'dist'),SITE='https://volund.seventh-well.com';
const read=f=>fs.readFileSync(path.join(here,f),'utf8'),page=read('page/index.html');
const {JA,TERM,DOES,NOT,COMMANDS}=vm.runInNewContext(read('page/words.js')+';({JA,TERM,DOES,NOT,COMMANDS})');
const text=s=>s.replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/"/g,'&quot;');
const LANGS=[
  {lang:'en',at:'/',other:'/ja/',olang:'ja',oname:'日本語',docs:'docs/',title:'VOLUND: a framework in Rust for making audio plugins',description:'VOLUND is a framework in Rust for making audio plugins. Two files become CLAP, VST3 and AU, with a window, and tested.',card:'og-en.png',locale:'en_US'},
  {lang:'ja',at:'/ja/',other:'/',olang:'en',oname:'English',docs:'docs/ja/',title:'VOLUND（ヴォルンド）：Rust で書いた、オーディオプラグインのフレームワーク',description:'VOLUND（ヴォルンド）は、オーディオプラグインを作るための、Rust のフレームワークです。ファイル 2 つから、窓の付いた CLAP・VST3・AU ができて、検査まで終わります。',card:'og-ja.png',locale:'ja_JP'}];
// what only a screen reader or a picture that did not load says
const ALT={
  'Drive':'ドライブ','Levels':'音量','Menu':'メニュー','Song':'曲','Synth':'シンセ',
  'First Blade. Tab moves between the controls, the arrow keys turn them':'First Blade。Tab で移り、矢印キーで回せます',
  'volund.toml and src go through volund forge into CLAP, VST3 and AU, then through volund temper':'volund.toml と src から volund forge で CLAP・VST3・AU ができ、volund temper で検査する',
  'Sound goes from the DAW through the format and VOLUND to your code and back':'音は DAW から形式と VOLUND を通ってあなたのコードに届き、同じ道を戻る',
  'Three paths: something happens, nothing happens, and resting in silence':'3 つの道：何かが起きたとき、何も起きないとき、無音で休むとき'};
function make(l,k){
  const head=`<link rel="canonical" href="${SITE}${l.at}">
${LANGS.map(o=>`<link rel="alternate" hreflang="${o.lang}" href="${SITE}${o.at}">`).join('\n')}
<link rel="alternate" hreflang="x-default" href="${SITE}/">
<link rel="icon" href="/favicon.ico" sizes="48x48">
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="manifest" href="/site.webmanifest">
<meta name="theme-color" content="#000000">
<meta property="og:type" content="website">
<meta property="og:site_name" content="VOLUND">
<meta property="og:title" content="${text(l.title)}">
<meta property="og:description" content="${text(l.description)}">
<meta property="og:url" content="${SITE}${l.at}">
<meta property="og:locale" content="${l.locale}">
<meta property="og:image" content="${SITE}/${l.card}">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="VOLUND">
<meta name="twitter:card" content="summary_large_image">`;
  const rows=a=>a.map(r=>`<li>${r[k]}</li>`).join(''),used=new Set();
  let s=page.replace(/(<(\w+)\b[^>]*\bdata-t="(\w+)"[^>]*>)([\s\S]*?)(<\/\2>)/g,(_,open,tag,t,words,shut)=>{
    used.add(t);const said=t=='term'?TERM[k]:t=='does'?rows(DOES):t=='not'?rows(NOT):k?JA[t]:words;
    if(!said)throw Error(`no ${l.lang} words for "${t}"`);return open+said+shut});
  if((page.match(/data-t="/g)||[]).length!=[...page.matchAll(/(<(\w+)\b[^>]*\bdata-t="(\w+)"[^>]*>)([\s\S]*?)(<\/\2>)/g)].length)throw Error('a data-t was missed');
  if(k)s=s.replace(/(aria-label|alt)="([^"]*)"/g,(all,name,words)=>words=='VOLUND'||name=='alt'&&!words?all:ALT[words]?`${name}="${ALT[words]}"`:(()=>{throw Error(`no Japanese for ${all}`)})());
  const fill={...l,head,commands:text(COMMANDS[k]).replace(/&quot;/g,'"'),title:text(l.title),description:text(l.description)};
  s=s.replace(/\{\{(\w+)\}\}/g,(_,n)=>{if(fill[n]===undefined)throw Error(`{{${n}}} has no value`);return fill[n]});
  return s}
fs.rmSync(out,{recursive:true,force:true});fs.mkdirSync(path.join(out,'ja'),{recursive:true});
fs.cpSync(path.join(here,'page'),out,{recursive:true});fs.cpSync(path.join(here,'files'),out,{recursive:true});
LANGS.forEach((l,k)=>fs.writeFileSync(path.join(out,l.at,'index.html'),make(l,k)));
fs.writeFileSync(path.join(out,'robots.txt'),`User-agent: *\nAllow: /\n\nSitemap: ${SITE}/sitemap.xml\n`);
fs.writeFileSync(path.join(out,'sitemap.xml'),`<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${LANGS.map(l=>`<url><loc>${SITE}${l.at}</loc>${LANGS.map(o=>`<xhtml:link rel="alternate" hreflang="${o.lang}" href="${SITE}${o.at}"/>`).join('')}</url>`).join('\n')}
</urlset>
`);
console.log('dist/',fs.readdirSync(out).join(' '));
