const design=0, picked=on=>on?'active':''
const settings=$('#settings'), pop=$('#pop'), trigger=$('#trigger')
let pane=''

function bar(){
  const v=value(current)
  const title=[current.name,channel(current).name,v.effort].filter(Boolean).join(' · ')
  trigger.innerHTML=btn('root',`<span class="ell">${esc(current.name)}</span>${v.effort?`<span class="effort-dot" aria-hidden="true"></span><small>${esc(v.effort)}</small>`:''}${icon('up',13)}`,'',`aria-haspopup="dialog" aria-controls="pop" aria-expanded="${!!pane}" title="${esc(title)}"`)
  setTone(trigger,current.levels,current.levels.indexOf(v.effort))
  statusBar(v)
}
function position(){
  if(!pane)return
  const r=trigger.getBoundingClientRect(), view=window.visualViewport
  const w=view?.width||innerWidth,h=view?.height||innerHeight,x=view?.offsetLeft||0,y=view?.offsetTop||0
  const above=r.top-y-16,below=y+h-r.bottom-16,flip=above<200&&below>above
  const width=Math.min(284,w-24), room=Math.max(1,flip?below:above)
  Object.assign(pop.style,{width:width+'px',left:Math.max(x+12,Math.min(r.right-width,x+w-width-12))+'px',
    top:flip?r.bottom+8+'px':'auto',bottom:flip?'auto':innerHeight-r.top+8+'px',maxHeight:Math.min(520,room)+'px'})
  pop.style.setProperty('--room',room+'px')
}
function renderList(){
  const q=$('#query').value, list=$('#results')
  const rows=available().filter(m=>matches(m,q)).sort((a,b)=>Number(b.fav)-Number(a.fav))
  let last=''
  list.innerHTML=rows.map(m=>{
    const provider=esc(channel(m).name),group=m.fav?'收藏':provider
    const header=last===group?'':`<div class="group">${group}</div>`
    last=group
    return header+btn('pick:'+m.id,`<span class="mark">${m===current?icon('check',13):''}</span><span class="ell">${esc(m.name)}${m.fav?`<small>${provider}</small>`:''}</span>`,'option',`aria-pressed="${m===current}" title="${provider}"`)
  }).join('')||'<p class="empty" role="status">没有匹配的模型</p>'
  const selected=list.querySelector('[aria-pressed=true]')
  list.scrollTop=selected&&!q?selected.getBoundingClientRect().top-list.getBoundingClientRect().top+list.scrollTop-(list.clientHeight-selected.offsetHeight)/2:0
}
function openPane(next,focus=true){
  const back=pane==='list'
  pane=next;bar();pop.hidden=false;pop.className=pane;position()
  if(pane==='list'){
    pop.innerHTML='<b>选择模型</b><input type="search" id="query" aria-label="搜索模型或渠道" placeholder="搜索模型或渠道…" autocomplete="off"><div id="results"></div>'
    renderList();$('#query').focus({preventScroll:true});return
  }
  const v=value(current),levels=current.levels
  const fast=current.priority?`<div class="row fast-row">Fast 模式${toggle('fast',v.fast,'Fast 模式')}</div>`:''
  const label=`<span class="ell">${esc(current.name)}</span>`+
    (v.effort?`<small id="level">${esc(v.effort)}</small>`:'')+icon('right',13)
  pop.innerHTML=fast+btn('list',label,'combined','aria-haspopup="dialog"')
  setTone(pop,levels,levels.indexOf(v.effort))
  if(levels.length>1){
    const ticks=levels.map((_,i)=>`<i class="pmc-tick" style="left:calc((100% - var(--w))*${i/(levels.length-1)} + var(--w)/2)"></i>`).join('')
    pop.insertAdjacentHTML('beforeend',`<div class="pmc-rail"><div class="pmc-track" aria-hidden="true">${ticks}<div class="pmc-ink"></div><span class="pmc-knob"></span></div><input class="pmc-range" type="range" min="0" max="${levels.length-1}" step="1" aria-label="思考强度"></div>`)
    const input=$('.pmc-range')
    const restore=()=>{input.value=levels.indexOf(value(current).effort);preview(+input.value)}
    restore()
    input.oninput=()=>preview(+input.value)
    input.onchange=()=>{current.session.effort=levels[+input.value];bar();position()}
    input.onpointercancel=restore
  }
  if(focus)(!back&&$('.pmc-range')||$('.combined')).focus({preventScroll:true})
}
function preview(index){
  const rail=$('.pmc-rail'),label=current.levels[index]
  const {count,style}=setTone(pop,current.levels,index)
  $('#level').textContent=label
  $('.pmc-range').setAttribute('aria-valuetext',label)
  rail.dataset.lit=count>0
  rail.style.setProperty('--position',style.position)
  rail.style.setProperty('--cross',style.cross)
  $('.pmc-ink').innerHTML=dust.slice(0,count).map(p=>`<i class="pmc-grain" style="${Object.entries(p).map(([k,v])=>k+':'+v).join(';')}"></i>`).join('')
}
function closePane(restore=false){
  pane='';pop.hidden=true;pop.replaceChildren();bar()
  if(restore)trigger.firstElementChild.focus({preventScroll:true})
}
document.addEventListener('click',e=>{
  const el=e.target.closest('[data-do]');if(!el)return
  const [action,id]=el.dataset.do.split(':')
  if(settings.contains(el))return centerAction(action,id)
  switch(action){
    case 'root':return pane?closePane(true):openPane('root')
    case 'list':return openPane('list')
    case 'pick':current=find(id);return openPane('root')
    case 'fast':{
      const on=!value(current).fast;current.session.fast=on
      el.classList.toggle('on',on);el.setAttribute('aria-checked',on);return
    }
    case 'center':closePane();return openCenter(false)
    case 'theme':document.body.classList.toggle('dark');break
    case 'busy':running=running?null:{...value(current),name:current.name,id:current.id};break
    case 'scale':
      if(large&&[current,preferred].some(m=>channel(m).stress))return notify('请先把当前和默认模型切回常规渠道')
      scaleCatalog();return openPane('list')
  }
  bar();position()
})
for(const event of ['pointerdown','focusin'])document.addEventListener(event,e=>{
  if(pane&&!e.target.closest('#pop,#trigger,header,#send'))closePane()
})
pop.addEventListener('input',e=>{if(e.target.id==='query')renderList()})
document.addEventListener('keydown',e=>{
  if(settings.open||e.isComposing)return
  if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='m'){e.preventDefault();return openPane('list')}
  if(!pane)return
  if(e.key==='Escape'){e.preventDefault();return pane==='list'?openPane('root'):closePane(true)}
  if(pane!=='list')return
  const items=[...pop.querySelectorAll('.option')]
  if(!items.length)return
  if(e.key==='Enter'&&e.target.id==='query'){e.preventDefault();return items[0].click()}
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){
    e.preventDefault();const i=items.indexOf(document.activeElement),down=e.key==='ArrowDown'
    items[i<0?(down?0:items.length-1):(i+(down?1:-1)+items.length)%items.length].focus()
  }
})
new ResizeObserver(position).observe(trigger)
window.addEventListener('resize',position)
window.visualViewport?.addEventListener('resize',position)
window.visualViewport?.addEventListener('scroll',position)

// Material and grain parameters from the supplied DSH composer.
const dust = Array.from({ length: 22 }, (_, i) => {
  const frac = x => x - Math.floor(x)
  return { '--y': `${8 + ((i * 9 + 4) % 22) * 3.8}%`, '--phase': frac(.19 + i * .618034), '--rate': .87 + frac(i * .414214) * .28,
    '--size': `${1.3 + frac(.34 + i * .73205) * 1.6}px`, '--alpha': .60 + frac(.47 + i * .23607) * .4, '--lift': `${i % 5 - 2}px` }
})
// A named level keeps its hue across models. Provider-specific labels follow the same cool-to-warm scale.
const tones={off:210,none:210,minimal:177,low:154,medium:215,high:264,xhigh:326,max:12,ultra:37}
function setTone(target,levels,index){
  const id=levels[index]?.toLowerCase(),position=Math.max(0,index)/Math.max(1,levels.length-1)
  const hue=tones[id]??(154+218*position)%360
  const off=id==='off'||id==='none'
  target.style.setProperty('--hue',hue)
  target.style.setProperty('--saturation',off?'10%':'66%')
  target.style.setProperty('--ink-lightness',hue>=130&&hue<190?'31%':hue>=210&&hue<=290?'47%':'41%')
  const power=off||position===0?0:position===1?3:position>=.7?2:position>=.45?1:0
  return {count:[0,9,15,22][power],style:{position,cross:['5s','4.4s','3.4s','2.55s'][power]}}
}
openPane('root',false)
