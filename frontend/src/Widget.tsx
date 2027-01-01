import {Check, ChevronUp, Wifi, WifiOff, Volume2, BatteryFull, EyeOff} from 'lucide-react'
import {useState,useEffect,useRef} from 'react'
import {useUI} from './controller'
import type {usePreview} from './preview'
import {alias,forSurface,label,slots,styles,value,type Account,type Style} from './model'
import {Leaf,Rings,Identity,Segment,Switch} from './ui'

function Token({a,style}:{a:Account,style:Style}){
  const {s,now}=useUI()
  a=forSurface(a,'widget')
  const data=slots.map(i=>value(s,a,i,now,true)),first=data[0]
  const short=(n:number|null)=>n===null?'—':n+'%'
  const digits=<b className={first!==null&&first<10?'low':''}>{short(first)}</b>
  return <span className={'token t'+styles.indexOf(style)+(a.id===s.current?' current':'')}>
    {styles.indexOf(style)<3&&<Rings size={24} live a={a}/>}
    {style===styles[1]&&digits}
    {style===styles[2]&&<b>{alias(s,a)}</b>}
    {style===styles[3]&&<span>{slots.map(i=>{
      const n=data[i],unit=label(a,i).replace('5 小时','5h').replace('7 天','7d')
      return <b key={i} className={n!==null&&n<10?'low':''}>{unit} {short(n)}</b>
    })}</span>}
    {style===styles[4]&&digits}
    {style===styles[5]&&digits}
  </span>
}
function AppIcon(){
  const {s,rows,now}=useUI()
  const a=rows.find(a=>a.id===s.current),i=s.icon==='5 小时'?0:1
  return s.widget||s.privacy||!a||s.icon==='静态'||value(s,a,i,now,true)===null?
    <Leaf size={22}/>:<Rings a={a} size={21} single={i} live/>
}
export function Tray({ui}:{ui:ReturnType<typeof usePreview>}){
  const {s,rows,now,offline,enter,navigate,leave,pinned,pin,open,dock,page,docked,visible}=ui
  const date=new Date(now)
  const dwell=useRef(0)
  const cancel=()=>clearTimeout(dwell.current)
  useEffect(()=>cancel,[page,s.clickOnly,pinned,ui.dialog])
  function item(id=''){
    return {onPointerEnter:()=>{
      cancel()
      if(!s.clickOnly&&!pinned&&!page&&!ui.dialog)dwell.current=window.setTimeout(()=>enter(id,true),s.dwell)
    },onPointerLeave:()=>{cancel();leave()},onClick:()=>{
      cancel()
      if(page)navigate(null)
      const close=(pinned||(s.clickOnly&&visible&&docked))&&!page&&(!id||id===ui.target)
      enter(id,true);dock(true);pin(!s.clickOnly&&!close);open(!close)
    },onContextMenu:(e:React.MouseEvent)=>{cancel();e.preventDefault();navigate('任务栏')}}
  }
  return <section className="tray" aria-label="模拟任务栏">
    {s.widget&&!s.privacy&&<div className="tokens" style={{marginRight:'min('+s.offset+'px, 22vw)'}}
      onWheel={e=>{e.currentTarget.scrollLeft+=e.deltaY}}>
      {rows.filter(a=>s.selected.includes(a.id)).map(a=><button key={a.id} {...item(a.id)}
        title={alias(s,a)+(s.clickOnly?' · 单击打开，右键设置':' · 单击固定，右键设置')}><Token a={a} style={s.style}/></button>)}
    </div>}
    <button className="more" onClick={()=>navigate(page?null:'任务栏')} title={page?'返回面板':'任务栏设置'}><ChevronUp size={15}/></button>
    <button className="appIcon" {...item()} aria-label="QuotaLeaf 托盘图标"><AppIcon/></button>
    <div className="system" aria-hidden>{offline?<WifiOff/>:<Wifi/>}<Volume2/><BatteryFull/></div>
    <div className="clock">{date.toLocaleTimeString('zh-CN',{hour:'2-digit',minute:'2-digit',hour12:false})}<br/>{date.toLocaleDateString('zh-CN')}</div>
  </section>
}
function Offset(){
  const {s,patch,native}=useUI()
  const [draft,setDraft]=useState<string|null>(null)
  const maximum=native?8000:240
  const amount=Math.round(Math.min(maximum,Math.max(0,Number(draft??s.offset))))
  function commit(){
    if(draft!==null&&draft!==''&&amount!==s.offset)patch({offset:amount})
    setDraft(null)
  }
  return <div className="group"><div className="field shift">
    <strong>向左偏移</strong>
    <input type="range" aria-label="向左偏移" min={0} max={Math.max(s.offset,240)} step={1} value={amount}
      onChange={e=>native?setDraft(e.target.value):patch({offset:+e.target.value})}
      onPointerUp={commit} onBlur={commit} onKeyUp={commit} onPointerCancel={()=>setDraft(null)}/>
    <label>
      <input type="number" min={0} max={maximum} step={1} aria-label="偏移像素" value={draft??s.offset}
        onChange={e=>setDraft(e.target.value)} onBlur={commit}
        onKeyDown={e=>{if(e.key==='Enter')e.currentTarget.blur()}}/>
      <small>px</small>
    </label>
  </div></div>
}
function Pools(){
  const {s,rows,setPool}=useUI()
  if(s.privacy)return null
  return <>{rows.filter(a=>a.service==='Antigravity').map(a=>{
    const names=[...new Set([a.pool,...(a.models??[]).map(p=>p.pool)].filter((v):v is string=>!!v))]
    if(!names.length)return null
    return <div key={a.id}>
      <h3>Antigravity · {alias(s,a)} 的模型池</h3>
      <div className="group poolPick">{(['mini','widget'] as const).map(surface=>{
        const name=surface==='mini'?'Mini 面板':'任务栏小组件'
        const current=(surface==='mini'?a.miniPool:a.widgetPool)||''
        return <div key={surface} className="field">{name}
          <select aria-label={alias(s,a)+' '+name+'模型池'} value={current} onChange={e=>setPool(a.id,surface,e.target.value)}>
            <option value="">自动 · 首个可用</option>
            {current&&!names.includes(current)&&<option value={current}>{current} · 暂不可用</option>}
            {names.map(n=><option key={n}>{n}</option>)}
          </select>
        </div>
      })}</div>
    </div>
  })}</>
}
export function WidgetSettings(){
  const {s,patch,rows,note}=useUI()
  const sample=rows.find(a=>s.selected.includes(a.id))??rows[0]
  return <>
    <div className="group"><div className="field"><strong>显示方式</strong>
      <Segment label="显示方式" options={['应用图标','小组件'] as const} selected={s.widget?'小组件':'应用图标'} choose={v=>patch({widget:v==='小组件'})}/>
    </div></div>
    {s.privacy&&<p className="notice"><EyeOff size={15}/>隐私模式已隐藏任务栏额度</p>}
    <Pools/>
    {!s.widget?<><h3>当前 Codex</h3><div className="group"><div className="field"><AppIcon/>
      <Segment label="图标额度" options={['5 小时','7 天','静态'] as const} selected={s.icon} choose={icon=>patch({icon})}/>
    </div></div><p>应用图标仅显示当前账号。选择小组件可同时显示多个账号。</p></>:!sample?<p>请先在账号管理中添加账号。</p>:<>
    <h3>小组件样式</h3>
    <div className="styles">{styles.map(style=><button key={style} aria-pressed={style===s.style}
      onClick={()=>patch({style})}><Token a={sample} style={style}/><small>{style}</small>{style===s.style&&<Check size={14}/>}</button>)}</div>
    <h3>显示的账号</h3>
    {!s.selected.length&&<p>请选择需要显示的账号。</p>}
    <div className="group">{rows.map(a=>{
      const on=s.selected.includes(a.id)
      return <div key={a.id} className="field">
        <Rings size={30} a={forSurface(a,'widget')}/><Identity a={a}/>
        <Switch label={'显示'+alias(s,a)} on={on} toggle={()=>{
          if(on&&rows.filter(row=>s.selected.includes(row.id)).length===1)return note('请至少保留一个账号')
          patch({selected:on?s.selected.filter(id=>id!==a.id):[...s.selected,a.id]})
        }}/>
      </div>
    })}</div>
    <h3>位置</h3>
    <div className="group"><div className="field"><div>自动避让图标<small>优先使用任务栏空白区域，空间不足时缩减显示数量</small></div>
      <Switch label="自动避让图标" on={s.avoidIcons} toggle={()=>patch({avoidIcons:!s.avoidIcons})}/>
    </div></div>
    <Offset/>
    </>}
  </>
}
