import {useEffect,useRef,useState} from 'react'
import {active,initial,refresh,alias,next,adjust,account,move, type State,type Account,type Service} from './model'

import type {Page,DialogState} from './controller'
const key='QuotaLeaf.demo.react.1'
function load():State{
  try{return {...initial(),...JSON.parse(localStorage.getItem(key)||'null')}}catch{return initial()}
}
function usePreview(){
  const [s,set]=useState<State>(load)
  const [now,time]=useState(Date.now)
  const [page,go]=useState<Page|null>(null)
  const [dialog,setDialog]=useState<DialogState|null>(null)
  const [offline,setOffline]=useState(false)
  const [pinned,pin]=useState(false)
  const [docked,dock]=useState(false)
  const [visible,open]=useState(true)
  const [target,highlight]=useState('')
  const [busy,wait]=useState<string[]>([])
  const [message,say]=useState('')
  const [switchingId,setSwitchingId]=useState('')
  const last=useRef(s)
  last.current=s
  const down=useRef(offline)
  down.current=offline
  const jobs=useRef(new Set<string>())
  const timers=useRef(new Set<number>())
  const toast=useRef(0)
  const closing=useRef(0)
  function show(nextDialog:DialogState|null){
    clearTimeout(closing.current)
    say('')
    setDialog(nextDialog)
  }
  function note(text:string){
    clearTimeout(toast.current)
    say(text)
    toast.current=window.setTimeout(()=>say(''),2400)
  }
  useEffect(()=>{
    try{localStorage.setItem(key,JSON.stringify(s))}catch{note('浏览器已禁用存储，本次更改仅在当前窗口有效')}
  },[s])
  function patch(p:Partial<State>){
    if(p.privacy)say('')
    set(prev=>({...prev,...p}))
  }
  function edit(id:string,p:Partial<Account>){set(prev=>adjust(prev,id,p))}
  function navigate(to:Page|null){
    clearTimeout(closing.current)
    show(null);dock(false);pin(false);highlight('');open(true);go(to)
  }
  function enter(id='',fromTray=false){
    clearTimeout(closing.current)
    if(page||dialog)return
    if(fromTray)dock(true)
    open(true);highlight(id)
  }
  function leave(){
    if(page||pinned||dialog||!docked||s.clickOnly)return
    clearTimeout(closing.current)
    closing.current=window.setTimeout(()=>{open(false);highlight('')},520)
  }
  useEffect(()=>{
    if(!s.clickOnly||page||dialog||pinned||!visible||!docked)return
    function outside(e:PointerEvent){
      if(!(e.target as Element).closest('.panel,.tray')){open(false);highlight('')}
    }
    window.addEventListener('pointerdown',outside)
    return ()=>window.removeEventListener('pointerdown',outside)
  },[s.clickOnly,page,dialog,pinned,visible,docked])
  function task(keys:string[],done:()=>void){
    if(keys.some(k=>jobs.current.has(k)))return
    keys.forEach(k=>jobs.current.add(k))
    wait([...jobs.current])
    const token=window.setTimeout(()=>{
      timers.current.delete(token)
      keys.forEach(k=>jobs.current.delete(k))
      wait([...jobs.current])
      done()
    },650)
    timers.current.add(token)
  }
  function sync(ids=active(s).map(a=>a.id),auto=false){
    const keys=ids.filter(id=>!jobs.current.has(id))
    if(!keys.length)return
    task(keys,()=>{
      const t=Date.now(),state=last.current
      const result=refresh(state,keys,down.current,t)
      set(result);time(t)
      const changed=active(result).filter(a=>keys.includes(a.id)&&a.source)
      const alerts=changed.flatMap(a=>{
        const old=state.accounts.find(x=>x.id===a.id)!
        if(state.privacy||down.current)return []
        if(state.low&&a.left.some((v,i)=>v<10&&old.left[i]>=10))return [alias(state,a)+' · 剩余额度低于 10%']
        if(state.recovery&&a.left.some((v,i)=>v>0&&old.ends[i]<=t))return [alias(state,a)+' · 额度已恢复']
        return []
      })
      if(alerts.length)note(alerts.join('，'))
      else if(!auto)note(down.current?(state.cache?'网络离线，已保留上次读数':'网络离线，暂时无法刷新'):
        changed.length?'已刷新 '+changed.length+' 个账号':'暂无可用额度来源')
    })
  }
  const miniVisible=visible&&s.mini&&!page
  useEffect(()=>{
    let timer=0
    const tick=()=>{
      const t=Date.now()
      time(t)
      if(!down.current)sync(active(last.current).filter(a=>a.source&&next(last.current,a)<=t).map(a=>a.id),true)
    }
    const resume=()=>{
      clearInterval(timer)
      if(document.hidden)return
      tick()
      timer=window.setInterval(tick,miniVisible?1000:15000)
    }
    document.addEventListener('visibilitychange',resume)
    resume()
    return ()=>{clearInterval(timer);document.removeEventListener('visibilitychange',resume)}
  },[miniVisible])
  useEffect(()=>()=>{timers.current.forEach(clearTimeout);clearTimeout(toast.current);clearTimeout(closing.current)},[])
  function switchTo(a:Account){
    if(jobs.current.has('switch'))return
    setSwitchingId(a.id)
    say('')
    task(['switch'],()=>{
      setSwitchingId('')
      if(!active(last.current).some(b=>b.id===a.id))return
      patch({current:a.id})
      note('已模拟切换至 '+alias(last.current,a))
    })
  }
  function add(service:Service,method:string){
    task(['auth'],()=>{
      if(down.current){note('网络离线，请先恢复连接');return}
      const id=crypto.randomUUID()
      const name='账号 '+(last.current.accounts.filter(a=>a.service===service).length+1)
      const t=Date.now()
      time(t)
      const a=account(service,id,name,t,method)
      set(prev=>({...prev,accounts:[...prev.accounts,a],selected:prev.selected.length?prev.selected:[id],
        current:service==='Codex'&&!prev.accounts.some(b=>b.id===prev.current)?id:prev.current}))
      show(last.current.privacy?null:{kind:'alias',id});note('已添加模拟账号')
    })
  }
  function reset(){
    timers.current.forEach(clearTimeout);timers.current.clear();jobs.current.clear()
    wait([]);set(initial());time(Date.now());setOffline(false);pin(false);navigate(null);note('已重置演示数据')
  }
  function renew(a:Account){
    task(['auth'],()=>{
      if(offline){note('网络离线，请先恢复连接');return}
      const t=Date.now()
      time(t)
      edit(a.id,{attempt:t,success:t,failures:0})
      show({kind:'health',id:a.id});note('已模拟重新授权')
    })
  }
  return {s,set,patch,edit,now,time,page,navigate,dialog,show,offline,setOffline,pinned,pin,visible,open,docked,dock,target,enter,leave,
    setPool:(id:string,surface:'mini'|'widget',pool:string)=>edit(id,surface==='mini'?{miniPool:pool}:{widgetPool:pool}),
    renew, remove:(a:Account)=>{edit(a.id,{removed:true});show(null);note('已停止监控，可在账号管理中恢复')},
    restore:(a:Account)=>{edit(a.id,{removed:false});note('已恢复 '+alias(s,a))},
    move:(id:string,dir:number)=>set(move(s,id,dir)),
    scan:()=>task(['scan'],()=>note('模拟检测完成，没有发现新的登录')),
    check:()=>task(['check'],()=>note(offline?'当前离线，无法检查更新':'模拟检查完成，已是最新版本')),
    busy,message,note,task,sync,switchingId,switchTo,add,reset,rows:active(s)}
}
export {usePreview}
