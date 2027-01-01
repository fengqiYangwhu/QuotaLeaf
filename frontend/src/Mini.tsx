// Browser-only preview of the Direct2D Mini window in src/mini.rs.
import {useEffect,useState} from 'react'
import {Pin,Settings2} from 'lucide-react'
import {useUI} from './controller'
import {alias,cachedAt,miniDuration,refreshText,next,forSurface,label,slots,value} from './model'
import {Clock3} from 'lucide-react'
import {Icon,Leaf,Rings} from './ui'
import './mini.css'

function stamp(ms:number){
  const t=new Date(ms),pad=(n:number)=>String(n).padStart(2,'0')
  return pad(t.getMonth()+1)+'/'+pad(t.getDate())+' '+[t.getHours(),t.getMinutes(),t.getSeconds()].map(pad).join(':')
}
export function Mini(){
  const {s,rows,now,target,pinned,docked,enter,leave,navigate,pin,busy,sync,switchTo,offline}=useUI()
  const [focused,focus]=useState('')
  const [page,turn]=useState(0)
  useEffect(()=>turn(0),[target])
  const sorted=[...new Set([target,s.current,...rows.map(a=>a.id)])]
    .flatMap(id=>rows.filter(a=>a.id===id)).map(a=>forSurface(a,'mini'))
  const count=Math.max(1,Math.ceil(sorted.length/3)),index=Math.min(page,count-1)
  const visible=sorted.slice(3*index,3*index+3)
  const current=visible.find(a=>a.id===focused)
  const due=Math.min(...(current?[current]:rows).filter(a=>a.source).map(a=>next(s,a)))
  const status=offline?'网络离线 · 可点刷新重试':busy.includes('switch')?'正在模拟切换…':
    current&&busy.includes(current.id)?'正在刷新此账号…':!current&&busy.length?'正在刷新…':
    isFinite(due)?refreshText(due-now,!!current):'尚无刷新计划'
  return <section className={'window panel compactPanel'+(docked?' docked':'')} aria-label="Mini 面板"
    onPointerEnter={()=>enter?.(target)} onPointerLeave={leave}
    onWheel={e=>turn((index+(e.deltaY<0?count-1:1))%count)}>
    <header className="panelHead"><Leaf size={22}/><h1>QuotaLeaf</h1><small>Mini</small>
      <div className="actions">
        <Icon label={pinned?'取消固定':'固定面板'} aria-pressed={pinned} onClick={()=>pin(!pinned)}><Pin/></Icon>
        <Icon label="打开设置" onClick={()=>navigate('常规')}><Settings2/></Icon>
      </div>
    </header>
    {!sorted.length&&<button onClick={()=>navigate('账号管理')}>添加账号</button>}
    {visible.map(a=><div className="compactWrap" key={a.id} onPointerEnter={()=>focus(a.id)} onPointerLeave={()=>focus('')}
      onFocus={()=>focus(a.id)} onBlur={()=>focus('')}><button className="compactRow" onClick={()=>sync([a.id])}
      disabled={busy.includes(a.id)} aria-label={'刷新'+alias(s,a)}>
      <Rings size={34} a={a}/>
      <span><b>{alias(s,a)}</b><small>{a.pool&&!s.privacy?'AG · '+a.pool:a.service}{a.id===s.current?' · 当前':''}</small></span>
      {slots.map(i=>{
        const n=value(s,a,i,now),cached=cachedAt(a,i),end=a.ends[i]
        const reset=cached&&s.cache?'缓存 '+stamp(cached).slice(0,-3):
          end&&end<=now?'待刷新':n===null?'暂无数据':end?s.timeStyle==='clock'?stamp(end):miniDuration(end-now):'重置未知'
        return <span key={i}><small>{label(a,i)}</small>
          <strong className={cached?'cached':n!==null&&n<10?'low':''}>{n===null?'—':n+'%'}</strong>
          <small>{reset}</small></span>
      })}
    </button>
      {a.service==='Codex'&&s.current&&a.id!==s.current&&a.canSwitch!==false&&
        <button className="miniSwap" disabled={busy.includes('switch')||busy.includes(a.id)||offline} onClick={()=>switchTo(a)}>切换</button>}
    </div>)}
    <footer><span><Clock3 size={14}/>{status}</span>
      {count>1&&<button onClick={()=>turn((index+1)%count)}>{index+1} / {count} ›</button>}
      <button disabled={!!busy.length} onClick={()=>sync()}>{busy.length?'刷新中':'刷新'}</button>
    </footer>
  </section>
}
