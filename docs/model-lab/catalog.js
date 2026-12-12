// Offline fixtures. IDs represent channel instances on one simulated host, never display names.
const $ = s => document.querySelector(s)
const esc = s => String(s).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;')
const paths = {
  cube:'M12 2 2 7.5V17l10 5 10-5V7.5L12 2Zm0 20V12M2 7.5 12 12l10-4.5M7 5l10 5',
  bolt:'M14 2 4 14h7l-1 8 10-12h-7l1-8Z', up:'m6 15 6-6 6 6', right:'m9 6 6 6-6 6', back:'m11 5-7 7 7 7M4 12h16',
  check:'m4 12 5 5L20 6', x:'M6 6l12 12M6 18 18 6', moon:'M20.8 14A9 9 0 0 1 10 3.2 9 9 0 1 0 20.8 14Z',
  star:'m12 2 3 6.5 7 1-5 5 1 7-6-3.5-6 3.5 1-7-5-5 7-1Z', search:'M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0Zm-2 5 6 6',
  tune:'M3 7h4m4 0h10M3 17h10m4 0h4M7 4h4v6H7zM13 14h4v6h-4z', reset:'M3 11a9 9 0 1 1 2 7M3 4v7h7',
  arrow:'M12 20V4m-7 7 7-7 7 7', stop:'M5 5h14v14H5z', wave:'M3 14v-4m5 8V6m5 15V3m5 13V8m4 5v-2',
  command:'M8 8H5a3 3 0 1 1 3-3v14a3 3 0 1 1-3-3h14a3 3 0 1 1-3 3V5a3 3 0 1 1 3 3Z'
}
const icon = (name,size=16) => `<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="${paths[name]}"/></svg>`
const btn = (action,text,cls='',attrs='') => `<button data-do="${action}" class="${cls}" ${attrs}>${text}</button>`
const toggle = (action,on,label) => btn(action,'',`switch ${on?'on':''}`,`role="switch" aria-label="${label}" aria-checked="${on}"`)
const fmt = n => n>=1e6 && n%1e6===0 ? n/1e6+'M' : n>=1000 && n%1000===0 ? n/1000+'K' : n?.toLocaleString('en-US') || '未知'
let channels = [
  {id:'oa',name:'OpenAI · 个人',type:'OpenAI 订阅',account:'lin@example.org'},
  {id:'ds',name:'DeepSeek',type:'DeepSeek API'},
  {id:'work',name:'OpenAI · 工作',type:'OpenAI 订阅',account:'team@example.org'},
  {id:'local',name:'本地服务',type:'本地服务',url:'http://127.0.0.1:11434/v1'},
  {id:'api',name:'研发网关',type:'兼容 API',url:'https://gateway.example.org/v1',offline:true}
]
const models = []
function add(c,name,levels='',def='',recommended=null,maximum=null,priority=false,fav=false){
  const id = c+'-'+models.length
  models.push({id,c,name,levels:levels?levels.split(' '):[],def,recommended,maximum,priority,fav,mode:'show',defaults:{},session:{}})
}
// Hypothetical discovery responses, NOT model specifications. No asserted maximum for the first route.
const five = 'Low Medium High XHigh Max'
add('oa','GPT-6.3-Astra',five,'High',320000,null,true,true)
add('oa','GPT-6.2-Sol',five,'Medium',500000,800000,true)
add('oa','GPT-6.2-Astra',five,'Low',272000,null,false)
add('oa','GPT-6.1-Terra',five,'Medium',500000)
add('ds','DeepSeek-V4.1-Flash','Off High Max','High',128000,null,false,true)
add('ds','DeepSeek-V4-Pro','Off Low High Max','Max',192000)
add('work','GPT-6.3-Astra',five,'Low',400000,800000,true)
add('work','GPT-6-Sol',five,'High',200000)
add('local','Qwen3 · 8B','', '',32768,32768,false,true)
add('local','Orchid · 14B','快速 均衡 深入','均衡',64000)
add('api','Qwen3 · 32B')
let large=false, seeded=false
function scaleCatalog(){
  if(!seeded){
    for(let i=1;i<=12;i++){
      const id='test'+i
      channels.push({id,name:`实验节点 ${String(i).padStart(2,'0')}`,type:'兼容 API',stress:true,url:'https://example.org/v1'})
      for(let j=1;j<=10;j++) add(id,`Atlas ${i} · ${j}B`,j%2?'Off Low Medium High Max Ultra':'','Low',64000)
    }
    seeded=true
  }
  large=!large
}
const routes = () => channels.filter(c=>large || !c.stress)
const channel = m => channels.find(c=>c.id===m.c)
const catalog = () => routes().flatMap(c=>models.filter(m=>m.c===c.id))
const available = () => catalog().filter(m=>m.mode==='show' && !channel(m).offline)
const find = id => models.find(m=>m.id===id)
const matches = (m,q) => q.toLowerCase().trim().split(/\s+/).every(t=>`${m.name} ${channel(m).name} ${channel(m).type}`.toLowerCase().includes(t))
const value = (m,override=m.session) => ({
  effort:m.levels.length ? override.effort ?? m.defaults.effort ?? m.def : '',
  fast:m.priority && (override.fast ?? m.defaults.fast ?? false),
  context:m.defaults.context || m.recommended
})
let current=models[0],preferred=current, recent=[models[0],models[4],models[8]], running=null
let timeout
function notify(text){
  $('#notice').textContent=text
  clearTimeout(timeout); timeout=setTimeout(()=>$('#notice').textContent='',2100)
}

function statusBar(v){
  $('#theme').innerHTML=icon('moon')
  $('#busy').className=picked(running); $('#busy').textContent=running?'结束运行':'模拟运行'
  $('#scale').className=picked(large)
  $('#centerBtn').innerHTML=icon('cube')+'模型中心'
  $('#box').classList.toggle('busy',!!running)
  $('#running').innerHTML=running?`<span class="dot"></span> 正在运行 · ${esc(running.name)} ${running.effort} ${running.fast?'· Fast':''}　<span class="accent">更改将在下一轮生效</span>`:''
  $('#send').innerHTML=running?icon('stop')+'结束模拟':icon('arrow')+'发送'
  const used=48000, total=(running||v).context, ratio=total?Math.round(used/total*100):null
  $('#usage').innerHTML=`<i class="dot"></i>${running?'运行中':'空闲'}　·　上下文 ${total?`<i class="meter" style="--pct:${Math.min(100,ratio)}%"></i> ${fmt(used)} / ${fmt(total)}　${ratio}%`:'未知'} <span class="grow"></span><span class="extra">${total&&used>=total*.8?'下一轮可能触发压缩':esc(channel(current).name)}</span>`
}
