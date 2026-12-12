// Settings exploration only. No network access, credentials or disk persistence.
let page='models', editing=null, scope='', term='', visibility='', connection=null, detailDraft, contextMode, lastPage
const types=['OpenAI 订阅','DeepSeek API','兼容 API','本地服务']
const options=(pairs,active)=>pairs.map(([k,v])=>`<option value="${esc(k)}" ${active===k?'selected':''}>${esc(v)}</option>`).join('')
const routeOptions=()=>options([['','全部渠道'],...routes().map(c=>[c.id,c.name])],scope)
function openCenter(detail){
  scope='';term='';visibility='';page=design===1?'channels':'models'
  if(design===2)visibility='fav'
  if(design===0)scope=current.c
  if(design===4)scope=''
  settings.showModal()
  if(detail)editModel(current);else paintCenter()
}
function paintCenter(){
  const isList=page==='models'||page==='channels'
  const titles={models:'模型',channels:'渠道',model:'模型设置',connection:connection?.id?'编辑渠道':'添加渠道',confirm:'移除渠道'}
  settings.innerHTML=`<div class="settingsTop row"><b>设置</b><span class="grow"></span><small>本机　·　模拟数据</small>${btn('exit',icon('x',18),'','aria-label="关闭设置"')}</div>
    <div class="settingsBody"><aside><span>常规</span><span>外观</span>${btn('models',icon('cube')+'模型中心','active')}<span>主机与连接</span><span>快捷键</span></aside>
    <section class="center"><div class="row heading">${isList?'<h3>模型中心</h3>':btn('return',icon('back')+' 返回','link')+`<b>${titles[page]}</b>`}<span class="grow"></span>${isList?btn('new','＋ 添加渠道','outline'):''}</div>
    ${isList?`<div class="row centerTabs">${btn('models','模型　'+catalog().length,picked(page==='models'))}${btn('channels','渠道　'+routes().length,picked(page==='channels'))}<span class="grow"></span><small class="ell" title="新会话默认">默认 · ${esc(preferred.name)}</small></div>
      <div class="row finder"><input type="search" id="filterText" value="${esc(term)}" placeholder="搜索模型或渠道…" aria-label="搜索模型或渠道">${page==='models'?`<select id="channelFilter" aria-label="渠道">${routeOptions()}</select><select id="visibility" aria-label="状态">${options([['','全部状态'],['fav','收藏'],['show','已启用'],['hide','已隐藏'],['off','已停用'],['custom','已调整']],visibility)}</select>`:''}</div><div id="inventory"></div>`:page==='model'?modelEditor():connectionEditor()}
    </section></div>`
  settings.append(toast)
  if(isList){inventory();if(design===4)$('#filterText').focus()}
  if(page==='model')contextPreview()
}
function inventory(){
  if(page==='channels'){
    $('#inventory').innerHTML=routes().filter(c=>`${c.name} ${c.type} ${c.account||''}`.toLowerCase().includes(term.toLowerCase())).map(c=>{
      const n=models.filter(m=>m.c===c.id).length
      return `<div class="line account"><i class="dot ${c.offline?'bad':'ok'}"></i><div class="grow ell"><b>${esc(c.name)}</b><small>${esc(c.account||c.type)} · ${c.offline?'认证已失效':'已连接'}${c.synced?' · 刚刚刷新':''}</small></div>
      ${btn('scope:'+c.id,n+' 个模型','link')}${c.offline?btn('auth:'+c.id,'重新认证','outline'):btn('refresh:'+c.id,icon('reset'),'','title="刷新模型目录" aria-label="刷新模型目录"')}${btn('edit:'+c.id,'管理','outline')}</div>`
    }).join('')||'<p class="empty">未找到渠道</p>'
    return
  }
  const rows=catalog().filter(m=>(!scope||scope===m.c)&&matches(m,term)&&(!visibility|| (visibility==='fav'?m.fav:visibility==='custom'?Object.keys(m.defaults).length:m.mode===visibility)))
  $('#inventory').innerHTML=rows.map(m=>{
    const v=value(m,{})
    const note=channel(m).offline?'待认证':m.mode==='hide'?'已隐藏':m.mode==='off'?'已停用':m===preferred?'默认':''
    return `<div class="line item">${btn('pin:'+m.id,icon('star'),m.fav?'lit':'muted',`aria-label="收藏 ${esc(m.name)}" aria-pressed="${m.fav}"`)}${btn('model:'+m.id,`<span class="ell grow"><b>${esc(m.name)}</b><small>${esc(channel(m).name)}</small></span><span class="accent">${note}</span><small class="summary">${fmt(v.context)} ${v.effort?' · '+v.effort:''}${v.fast?' · Fast':''}</small>${icon('right',15)}`,'grow')}</div>`
  }).join('')||'<p class="empty">没有符合条件的模型</p>'
}
function editModel(m){
  editing=m;lastPage='models';page='model';detailDraft={...m.defaults,mode:m.mode};contextMode=!!detailDraft.context;paintCenter()
}
function modelEditor(){
  const m=editing,d=detailDraft
  return `<div class="scroller"><div class="row identity"><div class="grow"><h3>${esc(m.name)}</h3><small>${esc(channel(m).name)}　·　${esc(channel(m).type)}</small></div>${m===preferred?'<span class="accent">新会话默认</span>':btn('default','设为默认','outline',channel(m).offline?'disabled':'')}</div>
  <div class="line"><span class="grow">使用状态</span><select id="mode" aria-label="使用状态">${options([['show','启用并显示'],['hide','隐藏 · 已有会话可用'],['off','停用']],d.mode)}</select></div>
  <div class="line"><div class="grow"><b>上下文长度</b><small>渠道推荐 ${fmt(m.recommended)}　·　已知最大 ${fmt(m.maximum)}</small></div><div class="segments">${btn('auto','自动',picked(!contextMode))}${btn('custom','自定义',picked(contextMode))}</div></div>
  ${contextMode?`<label class="row">自定义 <input class="grow" id="tokens" inputmode="numeric" value="${esc(d.context??m.recommended??'')}" placeholder="如 512K 或 1M"> tokens</label>`:''}
  <div id="budget"></div>
  ${m.levels.length?`<label class="line"><span class="grow">默认思考强度<small>${m.levels.join(' · ')}</small></span><select id="defEffort">${options([['','自动 · '+m.def],...m.levels.map(s=>[s,s])],d.effort||'')}</select></label>`:''}
  ${m.priority?`<div class="line">${icon('bolt')}<span class="grow">默认开启 Fast 模式<small>优先处理 · 可能影响用量</small></span>${toggle('defFast',d.fast??false,'默认 Fast')}</div>`:''}
  </div><div class="row controls">${btn('restore',icon('reset',14)+' 恢复自动参数','link')}<span class="grow"></span>${btn('return','取消')}${btn('saveModel','保存','primary','id="saveModel"')}</div>`
}
function parsedTokens(raw){
  const parts=/^(\d+(?:\.\d+)?)([km]?)$/i.exec(String(raw).trim())
  if(!parts)return 0
  return +parts[1]*({'':1,k:1000,m:1e6}[parts[2].toLowerCase()])
}
function contextPreview(){
  const m=editing, n=contextMode?parsedTokens($('#tokens').value):m.recommended
  const error=contextMode&&(!Number.isSafeInteger(n)||n<1)?'请输入正整数 tokens，支持 K / M。':contextMode&&m.maximum&&n>m.maximum?'已超过该渠道确认的上限。':''
  $('#saveModel').disabled=!!error
  $('#budget').innerHTML=`当前生效 <b>${fmt(value(m).context)}</b>　${error?`<span class="error">${error}</span>`:`保存后 <b>${fmt(n)}</b>${n?`　·　软预算约 ${fmt(Math.floor(n*.8))}`:''}${contextMode&&!m.maximum?'<small>上限未知，请确认服务支持；过大可能触发请求失败。1M = 1,000,000。</small>':''}`}`
}
function connectionEditor(){
  const c=connection, oauth=c.type===types[0], custom=types.indexOf(c.type)>=2
  if(page==='confirm')return `<p>移除 ${esc(c.name)} 及其 ${models.filter(m=>m.c===c.id).length} 个模型？已有对话记录不会删除。</p><div class="row">${btn('cancelRemove','取消')}${btn('remove','确认移除','outline error')}</div>`
  return `<div class="scroller form"><label>渠道类型<select id="kind" ${c.id?'disabled':''}>${options(types.map(t=>[t,t]),c.type)}</select></label>
    <label>渠道名称<input id="alias" maxlength="50" value="${esc(c.name)}" placeholder="例如：工作账号"></label>
    ${custom?`<label>Base URL<input type="url" id="url" value="${esc(c.url||'')}" placeholder="https://example.org/v1"></label>`:''}
    ${oauth?`<div class="line"><span class="grow">${esc(c.account||'OpenAI 订阅')}<small>${c.account?'已连接':'通过浏览器授权'}</small></span>${btn('login',c.account?'重新认证':'登录 OpenAI','outline')}</div>`:`<label>API Key${c.type===types[3]?'（可选）':''}<input id="key" type="password" autocomplete="off" placeholder="仅演示，请勿输入真实密钥"></label>${btn('fakeKey','使用示例密钥','link')}`}
    <p class="muted">仅模拟连接与发现，不发送请求，不保存密钥。</p></div>
    <div class="row controls">${c.id?btn('confirm','移除渠道','error'):''}<span class="grow"></span>${btn('return','取消')}${btn('saveChannel','验证并发现模型','primary')}</div>`
}
function centerAction(a,id){
  const m=editing,c=channels.find(x=>x.id===id)
  switch(a){
    case 'exit':settings.close();return
    case 'return':page=lastPage;break
    case 'models':case 'channels':page=a;scope='';term='';visibility='';break
    case 'scope':page='models';scope=id;term='';visibility='';break
    case 'pin':find(id).fav=!find(id).fav;inventory();return
    case 'model':editModel(find(id));return
    case 'auto':case 'custom':contextMode=a==='custom';break
    case 'restore':detailDraft={mode:detailDraft.mode};contextMode=false;break
    case 'defFast':detailDraft.fast=!detailDraft.fast;break
    case 'default':
      if(m.mode!=='show')return notify('请先启用并显示模型')
      preferred=m;notify('已设为新会话默认');break
    case 'saveModel':{
      if((m===current||m.id===running?.id)&&detailDraft.mode==='off')return notify('使用中，请先切换模型并结束当前任务')
      if(m===preferred&&detailDraft.mode!=='show')return notify('请先更换新会话默认模型')
      const {mode,context,...defaults}=detailDraft
      if(contextMode)defaults.context=parsedTokens($('#tokens').value)
      m.defaults=defaults;m.mode=mode;bar();notify('已保存 · 会话单独调整的参数不变');page='models';break
    }
    case 'new':case 'edit':case 'auth':lastPage=page;page='connection';connection=c?{...c}:{type:types[0],name:''};break
    case 'refresh':c.synced=true;inventory();notify('模拟刷新完成 · 保留自定义参数');return
    case 'login':connection.name=$('#alias').value;connection.account='demo@example.org';notify('模拟授权成功');break
    case 'fakeKey':$('#key').value='sample-only';return
    case 'confirm':page='confirm';break
    case 'cancelRemove':page='connection';break
    case 'remove':
      if([current,preferred,find(running?.id)].some(x=>x?.c===connection.id))return notify('请先切换使用中的模型和默认模型')
      channels=channels.filter(x=>x.id!==connection.id);page='channels';bar();break
    case 'saveChannel':{
      const ch=connection
      ch.name=$('#alias').value.trim()||ch.type
      if(channels.some(x=>x.id!==ch.id&&x.name===ch.name))return notify('请使用不同的渠道名称')
      if($('#url')){
        ch.url=$('#url').value.trim()
        if(!/^https?:\/\//i.test(ch.url)||!URL.canParse(ch.url))return notify('请填写 HTTP(S) Base URL')
      }
      if(ch.type===types[0]&&!ch.account)return notify('请先模拟登录')
      if($('#key')&&!$('#key').value&&ch.type!==types[3]&&(!ch.id||ch.offline))return notify('请选择示例密钥')
      ch.offline=false;ch.synced=true
      if(ch.id)Object.assign(channels.find(x=>x.id===ch.id),ch)
      else{
        ch.id='demo'+models.length;channels.push(ch)
        if(ch.type===types[0])add(ch.id,'GPT-6.3-Astra',five,'Medium',300000,null,true)
        else if(ch.type===types[1])add(ch.id,'DeepSeek-V4-Pro','Off High Max','High',128000)
        else add(ch.id,'Qwen3 · 8B','','',32000)
      }
      scope=ch.id;page='models';term='';visibility='';bar();notify('模拟连接成功 · 已更新目录');break
    }
  }
  paintCenter()
}
settings.addEventListener('input',e=>{
  const t=e.target, v=t.value
  if(t.id==='filterText')term=v
  if(t.id==='channelFilter')scope=v
  if(t.id==='visibility')visibility=v
  if(t.id==='tokens'){detailDraft.context=v;contextPreview()}
  if(t.id==='mode')detailDraft.mode=v
  if(t.id==='defEffort'){if(v)detailDraft.effort=v;else delete detailDraft.effort}
  if(t.id==='kind'){connection={type:v,name:$('#alias').value};paintCenter()}
  if($('#inventory'))inventory()
})
settings.addEventListener('cancel',e=>{
  if(['model','connection','confirm'].includes(page)){e.preventDefault();centerAction(page==='confirm'?'cancelRemove':'return')}
})
settings.addEventListener('close',()=>$('#trigger button')?.focus())
// Keep status messages visible in the native dialog top layer.
const toast=$('#notice')
settings.addEventListener('close',()=>document.body.append(toast))
