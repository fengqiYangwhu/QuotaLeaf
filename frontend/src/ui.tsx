import {useId,type ReactNode,type ButtonHTMLAttributes} from 'react'
import {ArrowRightLeft, Check, CircleAlert, CircleCheck, Info, LoaderCircle} from 'lucide-react'
import {useUI} from './controller'
import {alias,cachedAt,value,slots,type Account,type Slot} from './model'

export function Leaf({size=24}){
  const id=useId()
  return <svg aria-hidden="true" width={size} height={size} viewBox="0 0 32 32">
    <defs><linearGradient id={id} x1=".2" y1="0" x2=".85" y2="1">
      <stop stopColor="#66e6ad"/><stop offset=".55" stopColor="#13ba84"/><stop offset="1" stopColor="#078266"/>
    </linearGradient></defs>
    <path fill={'url(#'+id+')'} d="M4.7 25C-3 7.4 17 6.9 28.3 1.3c2.1 18.3-6.6 31.6-21.2 26.1C11.2 20.3 19.6 17 24.3 8.5 17.3 16.1 10.7 16.2 4.7 25Z"/>
    <path d="M7.1 27.4c10.6-.5 17.8-7.3 21.2-26.1-3.7 14.8-15 17-21.2 26.1Z" fill="#006b58" opacity=".24"/>
  </svg>
}
export function Rings({a,size=46,single,hero=false,live=false}:{a:Account,size?:number,single?:Slot,hero?:boolean,live?:boolean}){
  const {s,now}=useUI(),id=useId()
  const tiny=size<=30
  return <svg className="rings" aria-hidden="true" width={size} height={size} viewBox="0 0 100 100">
    <defs>{[['#49e0b2','#00a47a'],['#77caff','#3878fa'],['#ff9564','#ed4c44']].map(([start,end],i)=>
      <linearGradient id={id+i} key={i} x1="0" y1="0" x2=".5" y2="1">
        <stop stopColor={start}/><stop offset="1" stopColor={end}/>
      </linearGradient>)}</defs>
    {slots.filter(i=>single===undefined||single===i).map(i=>{
      const pct=value(s,a,i,now,live)
      const width=single!==undefined?14:tiny?12:hero?8:9.8
      const r=49-width/2-(single===undefined&&i?(tiny?18:hero?12:15):0)
      return <g key={i} transform="rotate(-90 50 50)" fill="none" strokeWidth={width}>
        <circle cx="50" cy="50" r={r} stroke="var(--track)" strokeDasharray={pct===null?'6 6':undefined}/>
        {!!pct&&<circle className="meter" cx="50" cy="50" r={r} strokeLinecap="round"
          pathLength="100" stroke={cachedAt(a,i)>0?'var(--secondary)':'url(#'+id+(pct<10?2:i)+')'}
          strokeDasharray={pct+' 100'}/>}
      </g>
    })}
    {tiny&&s.current===a.id&&<circle cx="50" cy="50" r="7" fill="currentColor"/>}
  </svg>
}
export function Icon({label,children,...rest}:{label:string,children:ReactNode}&ButtonHTMLAttributes<HTMLButtonElement>){
  return <button className="icon" aria-label={label} title={label} type="button" {...rest}>{children}</button>
}
export function Segment<T extends string>({options,selected,choose,label}:{options:readonly T[],selected:T,choose:(v:T)=>void,label:string}){
  return <div className="segment" role="group" aria-label={label}>{options.map(o=>
    <button key={o} type="button" aria-pressed={o===selected} onClick={()=>choose(o)}>{o}</button>)}</div>
}
export function Switch({label,on,toggle}:{label:string,on:boolean,toggle:()=>void}){
  return <button type="button" className="toggle" role="switch" aria-checked={on} aria-label={label} onClick={toggle}><span/></button>
}
export function Interval({minutes,change,follow=false}:{minutes:number,change:(v:number)=>void,follow?:boolean}){
  return <select value={minutes} onChange={e=>change(+e.target.value)} aria-label="刷新间隔">
    {follow&&<option value={0}>跟随全局</option>}
    {[1,5,15,30,60].map(i=><option key={i} value={i}>{i} 分钟</option>)}
  </select>
}
export function Spinner(){return <LoaderCircle className="spin" size={15}/>}
export function Toast({text,error=false,success=false}:{text:string,error?:boolean,success?:boolean}){
  const Glyph=error?CircleAlert:success?CircleCheck:Info
  return <div className={'toast'+(error?' error':success?' success':'')} role={error?'alert':'status'}>
    <Glyph size={16} aria-hidden/><span>{text}</span>
  </div>
}
export function Current({a}:{a:Account}){
  const {s,busy,switchTo,switchingId}=useUI()
  const working=busy.includes('switch')&&switchingId===a.id
  return a.service!=='Codex'?null:a.id===s.current?
    <span className="badge"><Check size={12} strokeWidth={2.5}/>当前</span>:
    a.canSwitch===false?null:<button className="swap" disabled={busy.includes('switch')||busy.includes('auth')}
      title={'切换至 '+alias(s,a)} aria-busy={working} onClick={()=>switchTo(a)}>
      {working?<><Spinner/>切换中</>:<><ArrowRightLeft size={12}/>切换</>}
    </button>
}
export function Identity({a}:{a:Account}){
  const {s}=useUI()
  const text=alias(s,a)
  return <span className="identity"><strong title={text}>{text}</strong><small>{a.service}</small></span>
}
