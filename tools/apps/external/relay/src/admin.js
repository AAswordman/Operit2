'use strict'
// Resolve static page controls.
const el = id => document.getElementById(id)
const outcomes = {direct:'双方选择直连',legacyRelay:'单轮转中继，原因未上报',offerUnavailable:'发起端候选收集失败',answerUnavailable:'应答端候选收集失败',invalidAnswer:'应答描述无效',openFailed:'发起端通道失败',openTimeout:'发起端建连超时',receiverFailed:'应答端通道失败',receiverTimeout:'应答端就绪超时'}
const modes = {direct:'已选择直连',listen:'接收端注册',dial:'等待接听',dialIce:'等待 ICE 接听',relay:'WebSocket 转发',ice:'ICE 协商',accept:'接听',acceptIce:'ICE 接听',discover:'发现查询',invalid:'无效请求'}
const kinds = {path:'直连选路',open:'接入请求',connected:'连接建立',close:'连接结束',discover:'发现查询',rejected:'请求拒绝',pause:'暂停接入',resume:'恢复接入'}
let token = '', busy = false, data, tab = 'home'
const expanded = new Set()

// Escape every remote string before inserting formatted markup.
function esc(value) {
  return String(value).replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]))
}
// Format byte quantities consistently across charts and event details.
function bytes(n) {
  const i = n < 1 ? 0 : Math.min(4,Math.floor(Math.log2(n)/10))
  return Number((n/1024**i).toFixed(i ? 2 : 0)) + ' ' + ['B','KiB','MiB','GiB','TiB'][i]
}
// Render the operator's local clock.
function time(t) {
  return new Date(t).toLocaleTimeString('zh-CN',{hour12:false})
}
// Include the date when browsing events from previous days.
function stamp(t) {
  return new Date(t).toLocaleDateString('zh-CN')+' '+time(t)
}
// Describe durations relative to the server clock.
function age(ms) {
  const sec = Math.max(0,Math.floor(ms/1000))
  return sec < 60 ? sec+' 秒' : sec < 3600 ? Math.floor(sec/60)+' 分钟' : Math.floor(sec/3600)+' 小时 '+Math.floor(sec/60)%60+' 分'
}
// Present both caller-relative directions without implying network billing.
function traffic(pair) {
  return '发往接收端 '+bytes(pair[0])+'　返回主叫 '+bytes(pair[1])
}
// Render a compact, readable empty state.
function empty(message) {
  return '<div class="empty">'+message+'</div>'
}
// Plot per-interval rates from the server's cumulative counters.
function chart() {
  const samples = data.samples
  const series = samples.slice(1).map((p,i) => {
    const prev = samples[i]
    const dt = (p.at-prev.at)/1000
    return {at:p.at,rate:p.bytes.map((n,j)=>dt>0 ? (n-prev.bytes[j])/dt : 0),sockets:p.sockets}
  })
  const max = Math.max(1,...series.flatMap(p=>p.rate))
  const colors = ['#2063d8','#058876']
  const last = series.at(-1)
  el('legend').innerHTML = ['发往接收端','返回主叫'].map((label,j)=>
    '<span class="'+['blue','teal'][j]+'"><i class="dot"></i>'+label+'　<b>'+(last ? bytes(last.rate[j])+'/s' : '采样中')+'</b></span>').join('')
  let svg = '<svg role="img" aria-label="双向转发速率" viewBox="0 0 600 140" preserveAspectRatio="none">'
  for (const y of [18,56,94,132]) svg+='<path d="M0 '+y+'H600" stroke="#e3e9f1" stroke-dasharray="4 3"/>'
  for (const j of [0,1]) {
    const points = series.map((p,i)=>(599-(series.length-1-i)*10)+','+(132-112*p.rate[j]/max))
    if (points.length===1) points.unshift('589,132')
    if (points.length) svg+='<polyline fill="none" vector-effect="non-scaling-stroke" stroke-width="2.5" stroke="'+colors[j]+'" points="'+points.join(' ')+'"/>'
  }
  series.forEach((p,i)=>{
    const x = 600-(series.length-1-i)*10
    svg+='<rect x="'+(x-6)+'" width="10" height="140" fill="transparent"><title>'+time(p.at)+' · '+traffic(p.rate)+' / 秒 · '+p.sockets+' 连接</title></rect>'
  })
  el('trend').innerHTML=svg+'</svg>'+(last ? '<small>'+bytes(max)+'/s</small>' : '<small>正在采集首个区间…</small>')
  const until = samples.length ? samples.at(-1).at : data.at
  el('start').textContent=time(until-600000)
  el('end').textContent=time(until)
}
// Separate listening leases, active pipes and pending requests.
function donut() {
  const {first=0,reverse=0,relay=0,...reasons}=data.paths || {}
  const finished=first+reverse+relay
  const summary='ICE 选路 · '+finished+' 次'+(finished?' · 直连 '+Math.round((first+reverse)*100/finished)+'%':'')
  const detail='<p>首轮直连 '+first+' · 反向直连 '+reverse+' · 转中继 '+relay+'</p>'+
    Object.entries(reasons).map(([code,n])=>'<p>'+esc(outcomes[code] ?? code)+' · '+n+' 次</p>').join('')+
    '<small>自服务启动，按双方选路确认统计。失败按轮次计，直连后流量不可见。</small>'
  el('paths').innerHTML=disclosure('paths','entry',summary,detail)
  const counts = [0,0,0,0]
  for (const {session:s} of data.sessions) counts[s.mode==='listen'?0:s.mode==='relay'?1:s.mode==='ice'?2:3]++
  const total = data.sessions.length
  let svg='<svg viewBox="-60 -60 120 120" role="img" aria-label="会话分布"><circle r="49" fill="none" stroke="#edf1f7" stroke-width="11"/>'
  let offset=0
  const labels=['接收端','WS 转发','ICE 协商','待接听']
  const rows=counts.map((count,i)=>{
    const color=['#2063d8','#058876','#8962d1','#df901e'][i]
    if(count){
      const part=count/total*100
      svg+='<circle r="49" fill="none" pathLength="100" stroke-width="11" stroke="'+color+'" stroke-dasharray="'+part+' 100" stroke-dashoffset="'+(-offset)+'"/>'
      offset+=part
    }
    return '<div><svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><circle cx="5" cy="5" r="4" fill="'+color+'"/></svg>'+labels[i]+'<strong>'+count+'</strong></div>'
  })
  svg+='<text y="1">'+total+'</text><text y="17" class="caption">会话</text></svg>'
  el('modes').innerHTML='<div class="ring">'+svg+'<div class="mode">'+rows.join('')+'</div></div>'
}
// Combine recent completed traffic and live counters by discovery hash.
function directory() {
  const groups=new Map()
  for(const [id,[at,pair]] of Object.entries(data.completed)) groups.set(id,{id,at,pair:[...pair],live:[]})
  for(const item of data.sessions){
    const id=item.session.group
    if(!groups.has(id)) groups.set(id,{id,at:item.session.since,pair:[0,0],live:[]})
    const g=groups.get(id)
    g.live.push(item)
    g.pair[0]+=item.bytes[0]
    g.pair[1]+=item.bytes[1]
  }
  return [...groups.values()].sort((a,b)=>b.live.length-a.live.length || b.at-a.at)
}
// Show connection metadata and both transport endpoints.
function sessionInfo(s, pair, at) {
  const rows=['#'+s.id+' · '+modes[s.mode], '开始 '+stamp(s.since)+' · 时长 '+age(at-s.since)]
  for (const [i,code] of (s.attempts || []).entries()) rows.push((i?'反向':'首轮')+' · '+esc(outcomes[code] ?? code))
  if(s.source) rows.push((s.mode==='listen'?'来源 ':'主叫 ')+esc(s.source))
  if(s.peer) rows.push('接听 '+esc(s.peer))
  if(s.device) rows.push('接收设备 '+esc(s.device))
  if(s.node) rows.push('节点 '+esc(s.node))
  if(pair && s.mode!=='listen') rows.push(traffic(pair))
  return rows.map(row=>'<p>'+row+'</p>').join('')
}
// Match only the fields shown to operators.
function matches(values,query) {
  return values.some(value=>String(value ?? '').toLowerCase().includes(query))
}
// Filter by connection identity, remote address, or typed failure.
function eventMatch(e,q) {
  const s=e.session
  return matches([s?.group,e.group,s?.source,e.source,s?.peer,s?.device,s?.node,e.reason,e.action,e.outcome,outcomes[e.outcome],kinds[e.kind],s?.id],q)
}
// Use native disclosures so keyboard and touch access the same details.
function disclosure(key,cls,summary,body) {
  return '<details class="'+cls+'" data-key="'+key+'"'+(expanded.has(key)?' open':'')+'><summary>'+summary+'</summary><div class="body">'+body+'</div></details>'
}
// Render a sanitized event, including the close reason and final byte counts.
function eventRow(e) {
  const s=e.session
  const group=s?.group ?? e.group
  const label=group ? group.slice(0,12) : '—'
  const main='<small>'+stamp(e.at)+'</small><span class="badge '+(e.reason?'bad':'')+'">'+kinds[e.kind]+'</span><code>'+esc(label)+'</code><span>'+esc(outcomes[e.outcome] ?? e.reason ?? s?.device ?? s?.source ?? e.source ?? '管理操作')+'</span>'
  let body=group ? '<code>'+esc(group)+'</code>' : ''
  if(s) body+=sessionInfo(s,e.bytes,e.at)
  if(e.source) body+='<p>来源 '+esc(e.source)+'</p>'
  if(e.action) body+='<p>请求 '+esc(modes[e.action])+'</p>'
  if(e.reason) body+='<p>原因 '+esc(e.reason)+'</p>'
  if(e.kind==='discover') body+='<p>匹配设备 '+e.count+' 台</p>'
  if(e.kind==='pause'||e.kind==='resume') body+='<p>'+kinds[e.kind]+' · '+stamp(e.at)+'</p>'
  return disclosure('e'+e.seq,'entry',main,body)
}
// Group rows keep device addresses and individual events collapsed by default.
function groupRow(g) {
  const receivers=g.live.filter(x=>x.session.mode==='listen')
  const names=receivers.map(x=>x.session.device).filter(Boolean)
  const label=names.length ? esc(names[0]) : g.live.length ? '接入中' : '已离线'
  const head='<code>'+g.id.slice(0,12)+'</code><span>'+label+'</span><small>'+receivers.length+' 接收端 · '+g.live.length+' 会话</small><b>'+bytes(g.pair[0]+g.pair[1])+'</b>'
  let body='<code>'+g.id+'</code><p>'+traffic(g.pair)+'</p>'
  if(!g.live.length) body+='<p>最近结束于 '+stamp(g.at)+'</p>'
  for(const item of g.live) body+='<div class="session">'+sessionInfo(item.session,item.bytes,data.at)+'</div>'
  const events=data.events.filter(e=>(e.session?.group ?? e.group)===g.id)
  body+='<h2>最近事件</h2>'+events.slice(0,5).map(eventRow).join('')+'<button data-group="'+g.id+'">筛选该组日志 →</button>'
  return disclosure('g'+g.id,'group',head,body)
}
// Preserve the expanded state and keyboard focus through polling.
function render() {
  if(!data) return
  const active=document.activeElement.closest('details')?.dataset.key
  const summary=data.summary
  el('state').className=summary.paused?'amber':'green'
  el('state').textContent=summary.paused?'接入已暂停':'开放接入'
  el('toggle').textContent=summary.paused?'恢复接入':'暂停接入'
  el('updated').textContent=time(data.at)+' 更新'
  el('origin').textContent=location.host+' · v'+data.version+' · 每 10 秒更新'
  if(tab==='home'){
    for(const field of ['receivers','groups','sockets']) el(field).textContent=summary[field]
    el('groupLimit').textContent='容量 '+summary.groupLimit+' 组'
    el('socketLimit').textContent='容量 '+summary.socketLimit+' 条'
    el('pending').textContent=summary.pending+' 个等待接听'
    el('total').textContent=bytes(data.bytes[0]+data.bytes[1])
    el('uptime').textContent='已运行 '+age(data.at-data.started)
    chart()
    donut()
    const live=directory().filter(g=>g.live.length)
    el('top').innerHTML=live.length ? live.slice(0,4).map(groupRow).join('') : empty('当前没有接入的发现组')
  }
  if(tab==='groups'){
    const q=el('search').value.trim().toLowerCase()
    const rows=directory().filter(g=>(g.live.length||el('view').value==='all')&&
      (g.id.includes(q)||g.live.some(({session:s})=>matches([s.source,s.peer,s.device,s.node],q))))
    el('matched').textContent=rows.length+' 组'
    el('list').innerHTML=rows.length?rows.map(groupRow).join(''):empty('没有符合条件的发现组')
  }
  if(tab==='logs'){
    const q=el('query').value.trim().toLowerCase()
    const type=el('kind').value
    const rows=data.events.filter(e=>(!type || (type==='control'?['pause','resume'].includes(e.kind):type==='rejected'?!!e.reason:e.kind===type))&&eventMatch(e,q))
    el('count').textContent=rows.length+' 条 · 累计拒绝 '+data.denied+' 次'
    el('events').innerHTML=rows.length?rows.map(eventRow).join(''):empty('没有符合条件的事件')
  }
  if(active) document.querySelector('main > :not([hidden]) details[data-key="'+active+'"] > summary')?.focus({preventScroll:true})
}
// Navigate within the dashboard without storing credentials in URLs or storage.
function navigate(next) {
  tab=next
  for(const button of document.querySelectorAll('[data-tab]')) button.setAttribute('aria-pressed',button.dataset.tab===tab)
  el('title').textContent={home:'中继总览',groups:'发现组',logs:'事件日志'}[tab]
  el('home').hidden=tab!=='home'
  el('directory').hidden=tab!=='groups'
  el('journal').hidden=tab!=='logs'
  for(const id of ['top','list','events']) el(id).replaceChildren()
  render()
  window.scrollTo(0,0)
}
document.addEventListener('toggle',event=>{
  const d=event.target
  if(!d.dataset.key || !d.isConnected) return
  if(d.open) expanded.add(d.dataset.key)
  else expanded.delete(d.dataset.key)
},true)
document.addEventListener('click',event=>{
  const button=event.target.closest('button')
  if(!button) return
  const {group,tab:next,goto}=button.dataset
  if(group){el('query').value=group;el('kind').value='';navigate('logs')}
  if(goto){el('search').value='';el('view').value='live';navigate(goto)}
  if(next) navigate(next)
})
for(const id of ['search','view','query','kind']) el(id).oninput=render

// Fetch private telemetry only with the in-memory admin credential.
async function request(path,method) {
  const response=await fetch('/admin/'+path,{method,headers:{Authorization:'Bearer '+token},redirect:'error',cache:'no-store',signal:AbortSignal.timeout(8000)})
  if(response.status===401){
    token=el('key').value=''
    data=undefined
    el('dashboard').hidden=true
    el('login').hidden=false
    el('key').focus()
    throw new Error('管理密钥无效，请重新输入。')
  }
  if(!response.ok) throw new Error('HTTP '+response.status)
  return response.json()
}
// Serialize admission changes and reads, retaining the last timestamp on failures.
async function sync(change=false) {
  if(busy) return
  busy=el('submit').disabled=el('refresh').disabled=el('toggle').disabled=true
  try {
    if(change) await request('paused/'+!data.summary.paused,'PUT')
    data=await request('details','GET')
    const valid=new Set([...data.events.map(e=>'e'+e.seq),...directory().map(g=>'g'+g.id)])
    for(const key of expanded) if(!valid.has(key)) expanded.delete(key)
    el('key').value=''
    el('login').hidden=el('error').hidden=true
    el('dashboard').hidden=false
    render()
  } catch(error) {
    el('state').className='gray'
    el('state').textContent='状态未更新'
    el('error').textContent='请求失败 · '+error.message
    el('error').hidden=false
  } finally {busy=el('submit').disabled=el('refresh').disabled=el('toggle').disabled=false}
}
document.querySelector('form').onsubmit=event=>{event.preventDefault();token=el('key').value;sync()}
el('refresh').onclick=()=>sync()
el('toggle').onclick=()=>{if(confirm('确认'+el('toggle').textContent+'？')) sync(true)}
el('logout').onclick=()=>location.reload()
if(!window.isSecureContext){
  el('submit').disabled=el('key').disabled=true
  el('error').textContent='请通过 HTTPS 或本机 localhost 访问中继管理。'
  el('error').hidden=false
}
setInterval(()=>{if(token&&!document.hidden) sync()},10000)
