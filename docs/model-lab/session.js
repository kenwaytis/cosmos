const designs = [
  ['星轨','点击模型名进入目录，拖动轨道或按 ← → 调节。'],
  ['分控','模型、强度、Fast 各自独立。点底栏闪电可直接切换。'],
  ['展开栏','在输入框内切换最近模型、点选档位，不遮住对话。'],
  ['双栏','左侧选择候选，右侧预览并调整，确认后一起应用。'],
  ['命令板','直接输入模型名、High 或 Fast，按 ↑ ↓ 和 Enter 执行。']
]
let design=0,pane='',query='',filter='',candidate=current,draft={},cursor=0
const pop=$('#pop'), dock=$('#dock'), settings=$('#settings')
const panel=()=>design===2?dock:pop
const source = m => Object.keys(m.session).length?'本会话已调整':'跟随模型默认'
const bolt = on => `<span class="${on?'lit':''}">${icon('bolt')}</span>`
const picked = b => b?'active':''
const hasControls = m => m.priority || m.levels.length>1
function bar(){
  const v=value(current), name=`<span class="ell">${esc(current.name)}</span>`, level=v.effort?`<span class="muted">· ${v.effort}</span>`:''
  $('#tabs').innerHTML=designs.map(([s],i)=>btn('design:'+i,`<small>0${i+1}</small>${s}`,picked(i===design))).join('')
  $('#tip').textContent=designs[design][1]
  const attrs=`aria-expanded="${!!pane}" title="${esc(channel(current).name+' / '+current.name)}"`
  $('#trigger').innerHTML=design===1 ?
    btn('list',icon('cube')+name+icon('up',13),picked(pane==='list'),attrs)+
    (v.effort? btn('root',icon('wave')+v.effort,picked(pane==='root')):'')+
    (current.priority?btn('fast',bolt(v.fast),picked(v.fast),`aria-label="Fast 模式" title="Fast 模式" aria-pressed="${v.fast}"`):'') :
    btn('root',icon(['cube','','tune','cube','command'][design])+name+level+(v.fast?bolt(true):'')+icon('up',13),picked(pane),attrs)
  statusBar(v)
}
function modelLink(m){return btn('list',icon('cube',19)+`<span class="grow ell"><b>${esc(m.name)}</b><small>${esc(channel(m).name)}</small></span>`+icon('right'),'model-link')}
function fastRow(m,v){return m.priority?`<div class="line">${bolt(v.fast)}<span class="grow">Fast 模式</span>${toggle('fast',v.fast,'Fast 模式')}</div>`:''}
function foot(m){return `<div class="line foot"><small>${source(m)}</small>${Object.keys(m.session).length?btn('reset','恢复默认','link'):''}<span class="grow"></span>${btn('detail',icon('tune')+' 模型设置','link')}</div>`}
function segments(m,v){return `<div class="segments">${m.levels.map((s,i)=>btn('level:'+i,s,picked(v.effort===s),`aria-pressed="${v.effort===s}"`)).join('')}</div>`}
function orbit(m,v){
  const stops=m.levels, i=stops.indexOf(v.effort)
  return modelLink(m)+ (stops.length>1?`<div class="orbit"><div class="row"><span>思考强度</span><b id="level">${v.effort}</b></div>
    <div class="rail" style="--pos:${100*i/(stops.length-1)}%"><div class="track"><div class="fill"></div>${stops.map((s,k)=>`<i style="left:${100*k/(stops.length-1)}%"></i>`).join('')}<strong>✦</strong></div>
    <input type="range" min="0" max="${stops.length-1}" value="${i}" aria-label="思考强度" aria-valuetext="${v.effort}"></div>
    <div class="row ends"><small>${stops[0]}</small><small>${stops.at(-1)}</small></div></div>`:'')+fastRow(m,v)+foot(m)
}
function independent(m,v){
  return `<div class="line"><b>思考强度</b><span class="grow"></span><small>本会话</small></div><div class="pad">`+m.levels.map((s,i)=>btn('level:'+i,`<span class="bars">${m.levels.map((_,j)=>`<i style="height:${4+12*(j+1)/m.levels.length}px;opacity:${j<=i?1:.2}"></i>`).join('')}</span>${s}<span class="grow"></span>${s===value(m,{}).effort?'<small>默认</small>':''}${v.effort===s?icon('check'):''}`,'option '+picked(v.effort===s))).join('')+'</div>'+foot(m)
}
function inline(m,v){return `<div class="row quick">${recent.filter(n=>available().includes(n)).slice(0,3).map(n=>btn('pick:'+n.id,esc(n.name),'ell '+picked(n===m),`title="${esc(channel(n).name)}"`)).join('')}${btn('list',icon('search')+' 全部','link')}</div><div class="row strip">${segments(m,v)}<span class="grow"></span>${m.priority?`Fast ${toggle('fast',v.fast,'Fast 模式')}`:''}</div>`+foot(m)}
function inspector(){
  const m=candidate,v=value(m,draft)
  return `<div class="inspector"><small>${esc(channel(m).name)}</small><h3>${esc(m.name)}</h3><small>上下文　${fmt(v.context)}</small>
    ${m.levels.length?'<p>思考强度</p>'+segments(m,v):''}${fastRow(m,v)}<div class="grow"></div>
    <div class="row">${btn('reset','恢复默认','link')}${btn('apply',running?'下一轮使用':'应用选择','primary')}</div></div>`
}
function searchPanel(){
  const command=design===4, dual=design===3, back=design===0||design===2
  return `<div class="search row">${back?btn('back',icon('back'),'','aria-label="返回参数"'):icon('search',18)}<input autofocus type="search" id="query" autocomplete="off" aria-label="搜索模型" placeholder="${command?'切换模型、调整强度或输入 Fast…':'搜索模型或渠道…'}" value="${esc(query)}">${btn('close',icon('x'),'','aria-label="关闭"')}</div>
  ${!command?`<div class="filters row">${btn('filter:','全部',picked(!filter))}${btn('filter:fav',icon('star',13)+' 收藏',picked(filter==='fav'))}<select aria-label="筛选渠道" id="route"><option value="">所有渠道</option>${routes().map(c=>`<option value="${c.id}" ${filter===c.id?'selected':''}>${esc(c.name)}</option>`).join('')}</select></div>`:''}
  <div class="split"><div id="results"></div>${dual?`<div id="preview">${inspector()}</div>`:''}</div>
  <div class="foot row"><small>↑ ↓ 导航　↵ ${dual?'应用':'选择'}　Esc ${back?'返回':'关闭'}</small><span class="grow"></span>${btn('center',icon('cube',14)+' 模型中心','link')}</div>`
}
function results(initial=false){
  const list=$('#results'); if(!list)return
  const v=value(current), isCmd=design===4, selected=design===3?candidate:current
  let html='',last='',rows=available().filter(m=>matches(m,query)&&(!filter || (filter==='fav'?m.fav:m.c===filter)))
  if(isCmd){
    const commands=current.levels.map((s,i)=>['level:'+i,'思考强度 · '+s,v.effort===s])
    if(current.priority)commands.unshift(['fast',(v.fast?'关闭':'开启')+' Fast 模式',v.fast])
    commands.push(['reset','恢复模型默认值',false],['detail','配置当前模型',false])
    const options=commands.filter(([,text])=>text.toLowerCase().includes(query.trim().toLowerCase()))
    if(options.length) html+=`<div class="group">${esc(current.name)} · 本会话</div>`+options.map(([a,s,on])=>btn(a,icon(a==='fast'?'bolt':'tune')+s+'<span class="grow"></span>'+(on?icon('check'):''),'option action')).join('')
  }
  for(const m of rows){
    const group=channel(m).name
    if(last!==group)html+=`<div class="group">${esc(group)}</div>`
    last=group
    html+=`<div class="row result">${btn('pick:'+m.id,`<span class="mark">${m===current?icon('check'):''}</span><span class="ell grow">${esc(m.name)}</span>${m.priority?icon('bolt',13):''}<small>${fmt(value(m).context)}</small>`,'option action '+picked(m===selected))}${btn('fav:'+m.id,icon('star',15),'favorite '+(m.fav?'lit':''),`aria-label="收藏 ${esc(m.name)}" aria-pressed="${m.fav}"`)}</div>`
  }
  list.innerHTML=html||'<p class="empty">没有匹配的可用模型</p>'
  const items=[...list.querySelectorAll('.action')]
  cursor=initial&&!isCmd?Math.max(0,items.findIndex(el=>el.classList.contains('active'))):0
  highlight(items,initial)
}
function highlight(items,scroll=true){
  items.forEach((el,i)=>el.classList.toggle('highlight',i===cursor))
  if(scroll)items[cursor]?.scrollIntoView({block:'nearest'})
}
function position(){
  if(pop.hidden)return
  const rect=($('#trigger .active')||$('#trigger')).getBoundingClientRect(), view=window.visualViewport
  const w=view?.width||innerWidth,h=view?.height||innerHeight,x=view?.offsetLeft||0,y=view?.offsetTop||0
  const centered=design>=3 || rect.top-y<250
  const width=Math.min(w-24,design===3?650:design===4?490:pane==='list'?362:design===1?266:320)
  Object.assign(pop.style,{width:width+'px',left:x+(centered?(w-width)/2:Math.max(12,Math.min(rect.left-x,w-width-12)))+'px',maxHeight:(centered?h-32:rect.top-y-24)+'px',top:centered?y+h/2+'px':'auto',bottom:centered?'auto':innerHeight-rect.top+8+'px',transform:centered?'translateY(-50%)':'none'})
}
function render(focus=false){
  bar(); dock.innerHTML='';pop.innerHTML='';pop.hidden=!pane||design===2
  if(!pane)return
  const m=current,v=value(m), target=panel()
  target.className=`style${design} ${pane}`
  target.innerHTML=pane==='list'?searchPanel():[orbit,independent,inline][design](m,v)
  position()
  if(pane==='list'){results(true);position()}
  if(focus)(target.querySelector('#query, input[type=range], .segments .active, .option.active')||target.querySelector('button'))?.focus({preventScroll:true})
}
function openPane(p){
  query='';filter='';candidate=current;draft={...current.session}
  pane=(design>=3 || (!hasControls(current)&&design===0))?'list':p
  render(true)
}
function closePane(restore=true){pane='';render();if(restore)$('#trigger button')?.focus({preventScroll:true})}
function selectModel(m){
  current=m;recent=[m,...recent.filter(n=>n!==m)]
  if(design===0||design===2)openPane('root');else closePane()
}
function sessionAction(action,id,el){
  if(action==='design'){design=+id;openPane(design===1&&!current.levels.length?'list':'root');return}
  if(action==='theme'){document.body.classList.toggle('dark');return}
  if(action==='busy'){
    running=running?null:{...value(current),name:current.name,id:current.id};bar();position();return
  }
  if(action==='scale'){
    if(large && [current,preferred].some(m=>channel(m).stress))return notify('请先把当前和默认模型切回常规渠道')
    scaleCatalog();notify(`${routes().length} 个渠道 · ${catalog().length} 个模型`);openPane('list');return
  }
  if(action==='center'||action==='detail'){closePane(false);openCenter(action==='detail');return}
  if(action==='close')return closePane()
  if(action==='back')return design===0&&!hasControls(current)?closePane():openPane('root')
  if(action==='root'||action==='list'){
    if(el.closest('#trigger') && pane && (pane===action||design!==1))return closePane()
    return openPane(action)
  }
  if(action==='filter'){filter=id;render(true);return}
  if(action==='fav'){const m=find(id);m.fav=!m.fav;const pos=$('#results').scrollTop;results();$('#results').scrollTop=pos;$('#query').focus();return}
  if(action==='pick'){
    if(design!==3)return selectModel(find(id))
    candidate=find(id);draft={...candidate.session};$('#preview').innerHTML=inspector();results(true);return
  }
  if(action==='apply'){candidate.session=draft;return selectModel(candidate)}
  const dual=design===3 && pane, m=dual?candidate:current, changes=dual?draft:m.session
  if(action==='level')changes.effort=m.levels[+id]
  if(action==='fast'&&m.priority)changes.fast=!value(m,changes).fast
  if(action==='reset'){delete changes.effort;delete changes.fast}
  if(design===4 || design===1&&action==='level')return closePane()
  if(dual){$('#preview').innerHTML=inspector();return}
  render();if(action==='level')panel().querySelector('.segments .active')?.focus({preventScroll:true})
}
document.addEventListener('click',e=>{
  const el=e.target.closest('[data-do]');if(!el)return
  const [a,id]=el.dataset.do.split(':')
  if(settings.contains(el))centerAction(a,id);else sessionAction(a,id,el)
})
document.addEventListener('pointerdown',e=>{
  if(pane && !e.target.closest('#pop,#dock,#trigger,header,#centerBtn,#send'))closePane(false)
})
document.addEventListener('input',e=>{
  const t=e.target
  if(t.id==='query'){query=t.value;results();$('#results').scrollTop=0}
  if(t.id==='route'){filter=t.value;render(true)}
  if(t.type==='range'){
    const s=current.levels[+t.value];$('.rail').style.setProperty('--pos',100*t.value/t.max+'%');$('#level').textContent=s;t.setAttribute('aria-valuetext',s)
  }
})
document.addEventListener('change',e=>{
  if(e.target.type==='range'){current.session.effort=current.levels[+e.target.value];bar();$('.foot').outerHTML=foot(current)}
})
document.addEventListener('keydown',e=>{
  if(settings.open || e.isComposing)return
  const k=e.key
  if((e.ctrlKey||e.metaKey)&&k.toLowerCase()==='m'){e.preventDefault();return openPane('list')}
  if(!pane)return
  if(k==='Escape'){e.preventDefault();return pane==='list'&&(design===2||design===0&&hasControls(current))?openPane('root'):closePane()}
  if(pane==='list' && e.target.id==='query'){
    const items=[...document.querySelectorAll('#results .action')];if(!items.length)return
    if(k==='ArrowDown'||k==='ArrowUp'){
      e.preventDefault();cursor=(cursor+(k==='ArrowDown'?1:-1)+items.length)%items.length;highlight(items)
      if(design===3){items[cursor].click();$('#query').focus()}
    }
    if(k==='Enter'){e.preventDefault();if(design===3){if(candidate.id!==items[cursor].dataset.do.split(':')[1])items[cursor].click();sessionAction('apply')}else items[cursor].click()}
  }
  if(pane==='root'&&e.target.matches('.option,.segments button')&&k.startsWith('Arrow')){
    const items=[...panel().querySelectorAll('.option,.segments button')];e.preventDefault();items[(items.indexOf(e.target)+(k==='ArrowUp'||k==='ArrowLeft'?-1:1)+items.length)%items.length].focus()
  }
})
window.addEventListener('resize',position);window.visualViewport?.addEventListener('resize',position)
openPane('root')
