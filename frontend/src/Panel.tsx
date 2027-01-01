import {ArrowDown, Clock3, Eye, EyeOff, LayoutPanelTop, List, Pencil, Pin, Plus, RefreshCw, Settings2, WifiOff} from 'lucide-react'
import {useEffect,useLayoutEffect,useRef} from 'react'
import {alias,age,duration,localStamp,providers,slots,value,label,cachedAt,type Account,type Slot} from './model'
import {useHint} from './Hint'
import {useUI} from './controller'
import {Rings,Leaf,Icon,Current,Spinner} from './ui'

function Legend({a,i}:{a:Account,i:Slot}){
  return <span className="legend"><i className={'dot hue'+i}/>{label(a,i)}</span>
}
function Amount({a,i,legend=false}:{a:Account,i:Slot,legend?:boolean}){
  const {s,native,now,busy,sync}=useUI()
  const v=value(s,a,i,now),cached=cachedAt(a,i),stale=cached>0,low=v!==null&&v<10&&!stale
  const expires=a.ends[i],expired=expires>0&&expires<=now
  const when=new Date(expires).toLocaleString('zh-CN',{month:'numeric',day:'numeric',hour:'2-digit',minute:'2-digit',hour12:false})
  let time=expires?s.timeStyle==='clock'?localStamp(expires):duration(expires-now):'重置未知'
  if(stale&&v!==null)time='缓存 '+age(now-cached).replaceAll(' ','')
  else if(v===null)time=expired?'待刷新':busy.includes(a.id)?'查询中':!native&&a.failures?'离线':
    !a.source?'未配置':a.left[i]===-1?'无数据':'待刷新'
  const hint=stale?'缓存于 '+new Date(cached).toLocaleString('zh-CN'):v!==null&&expires?when+' 重置':expired?'等待刷新':!expires&&v!==null?'重置时间未知':a.status||time
  const {handlers,tooltip}=useHint(hint+' · 点击刷新')
  return <button {...handlers} className={'amount'+(low?' low':stale?' stale':'')} disabled={busy.includes(a.id)}
    aria-label={alias(s,a)+' '+label(a,i)+' 剩余 '+(v===null?'未知':v+'%')+'，'+time+'，'+hint+'，点击刷新'} onClick={()=>sync([a.id])}>
    {legend&&<Legend a={a} i={i}/>}
    <span className="digit">{low&&<ArrowDown strokeWidth={2.25} size={14}/>}{v??'—'}{v!==null&&<em>%</em>}</span>
    <small>{time}</small>{tooltip}
  </button>
}
function Item({a,hero=false,mixed,extra=false}:{a:Account,hero?:boolean,mixed:boolean,extra?:boolean}){
  const {s,busy,sync,show,target}=useUI()
  const row=useRef<HTMLDivElement>(null)
  useLayoutEffect(()=>{if(target===a.id&&!extra)row.current?.scrollIntoView({block:'nearest'})},[target,a.id,extra])
  const name=alias(s,a),loading=busy.includes(a.id)
  const editHint=useHint(name+' · 编辑别名')
  const subtitle=s.privacy||!a.pool?a.service:a.service+' · '+a.pool
  const health=()=>show({kind:'health',id:a.id})
  return <div ref={row} aria-busy={loading} className={'account'+(hero?' hero':'')+(target===a.id?' highlighted':'')}>
    <button className="ringButton" aria-label={'刷新'+name} title={'刷新'+name} onClick={()=>sync([a.id])} disabled={loading}>
      <Rings a={a} size={hero?102:44} hero={hero}/>
      <span>{loading?<Spinner/>:hero?<Leaf size={31}/>:<RefreshCw size={13}/>}</span>
    </button>
    <div className="info">
      <div className="line">
        <button {...editHint.handlers} className="alias" disabled={s.privacy}
          onClick={()=>show({kind:'alias',id:a.id})}>{name}{!s.privacy&&editHint.tooltip}</button>
        {hero&&<button className="service" title="查看账号健康" onClick={health}>{subtitle}</button>}
        {!extra&&<Current a={a}/>}
        {hero&&!s.privacy&&<Icon label="编辑当前账号别名" onClick={()=>show({kind:'alias',id:a.id})}><Pencil size={14}/></Icon>}
      </div>
      {!hero&&<button className="service" aria-label={'查看'+name+'账号健康'} title={subtitle+' · 查看账号健康'} onClick={health}>{subtitle}</button>}
      {!!a.failures&&a.status&&<button className="issue" title={a.status} onClick={health}>{a.status}</button>}
    </div>
    {slots.map(i=><Amount key={i} a={a} i={i} legend={hero||mixed}/>)}
  </div>
}
export function Panel(){
  const {s,native,patch,rows,now,note,pin,pinned,navigate,show,busy,sync,offline,docked,enter,leave,target,dialog,switchingId}=useUI()
  const current=rows.find(x=>x.id===s.current)
  const hero=s.focus?current:undefined
  const rest=rows.flatMap(a=>[a,...(a.models??[]).map(pool=>({...a,...pool}))].map((item,n)=>({item,n}))).filter(({item})=>item!==hero)
  const mixed=rest.some(({item})=>slots.some(i=>label(item,i)!==label(rest[0].item,i)))
  const pending=rows.filter(a=>busy.includes(a.id))
  const loading=pending.length>0||busy.includes('scan')
  const switching=busy.includes('switch')
  const to=rows.find(a=>a.id===switchingId)
  const latest=Math.max(...rows.map(a=>a.success))
  const model=native?native.model:current&&providers[current.service][2]
  const progress=pending.length===1?'正在刷新 '+alias(s,pending[0]):pending.length?'正在刷新 '+pending.length+' 个账号':'正在检测账号'
  const summary=switching&&to?'正在切换至 '+alias(s,to):native?.job||(loading?progress:offline?native?'离线 · 可点刷新重试':'模拟离线':latest>0?age(now-latest)+'更新':rows.length?'暂无读数':'等待添加')
  const privacyAction=s.privacy?'关闭隐私模式':'开启隐私模式'
  const privacyHint=useHint((!s.privacy&&model?model+' · ':'')+privacyAction+' (Ctrl+Shift+H)')
  const canRefresh=(rows.length>0||!!native&&offline)&&!loading&&!switching&&!busy.includes('auth')
  useEffect(()=>{
    if(dialog)return
    function key(e:KeyboardEvent){
      if(e.isComposing||e.altKey||e.metaKey||e.repeat||(e.target as HTMLElement)?.closest?.('input,textarea,select,[contenteditable]'))return
      if(e.ctrlKey&&e.shiftKey&&e.code==='KeyH'){
        e.preventDefault()
        patch({privacy:!s.privacy})
      } else if(!e.ctrlKey&&!e.shiftKey&&e.key==='F5'){
        e.preventDefault()
        if(canRefresh)sync()
      }
    }
    window.addEventListener('keydown',key)
    return ()=>window.removeEventListener('keydown',key)
  },[dialog,canRefresh,s.privacy,patch,sync])
  return <section className={'panel window'+(docked?' docked':'')} aria-label="额度面板" onPointerEnter={()=>enter?.(target)} onPointerLeave={leave}>
    <header className="panelHead">
      <Leaf size={25}/><h1>QuotaLeaf</h1>
      <button {...privacyHint.handlers} className="privacy" aria-label={privacyAction}
        aria-keyshortcuts="Control+Shift+H" aria-pressed={s.privacy} onClick={()=>patch({privacy:!s.privacy})}>
        {s.privacy?<EyeOff size={15}/>:<Eye size={15}/>}
        <small>{s.privacy?'隐私模式':model||'显示中'}</small>{privacyHint.tooltip}
      </button>
      <div className="actions">
        <Icon label={s.focus?'切到轻盈列表':'切到当前账号优先'} onClick={()=>patch({focus:!s.focus})}>
          {s.focus?<List/>:<LayoutPanelTop/>}
        </Icon>
        <Icon label={pinned?'取消固定':'固定面板'} aria-pressed={pinned} onClick={()=>{pin(!pinned);note(pinned?'已取消固定':'面板已固定')}}>
          <Pin fill={pinned?'currentColor':'none'}/>
        </Icon>
        <Icon label="打开设置" onClick={()=>navigate('常规')}><Settings2/></Icon>
      </div>
    </header>
    {hero&&<Item a={hero} hero mixed={mixed}/>}
    {!!rest.length&&<div className="columns"><span>{hero?'其他账号':'全部账号'}</span>
      {!mixed&&slots.map(i=><Legend a={rest[0].item} i={i} key={i}/>)}
    </div>}
    <div className="list">{rest.map(({item,n})=><Item a={item} key={item.id+'-'+n} mixed={mixed} extra={n>0}/>)}</div>
    {!rows.length&&<div className="empty"><Leaf size={40}/><strong>{loading?'正在查找本机登录…':native&&offline?'暂时离线，暂无缓存读数':'还没有监控账号'}</strong>
      {native&&offline?<button className="primary" disabled={!canRefresh} onClick={()=>sync()}>重试连接</button>:<button className="primary" onClick={()=>show({kind:'add'})}>添加第一个账号</button>}</div>}
    <footer>
      <span role="status" title={summary}>{native?.job||switching?<Spinner/>:offline?<WifiOff/>:<Clock3/>}<b>{summary}</b></span>
      <button disabled={!canRefresh} title="刷新全部 (F5)" aria-keyshortcuts="F5" onClick={()=>sync()}><RefreshCw className={loading?'spin':''}/>{loading?'刷新中':'刷新全部'}</button>
      <i/><button onClick={()=>show({kind:'add'})}><Plus/>添加账号</button>
    </footer>
  </section>
}
