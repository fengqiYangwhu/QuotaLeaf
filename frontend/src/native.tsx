import {createRoot} from 'react-dom/client'
import {flushSync} from 'react-dom'
import {useLayoutEffect,useState} from 'react'
import {Controller,type Control,type DialogState,type Snapshot} from './controller'
import {active,services} from './model'
import {Panel} from './Panel'
import {Settings} from './Settings'
import {Dialogs} from './Dialogs'
import {Toast} from './ui'
import './style.css'
import './settings.css'
import './responsive.css'
import './native.css'

type Notice={type:'notice',text:string,ok:boolean,success?:boolean}
type Bridge={
  postMessage:(command:Record<string,unknown>)=>void
  addEventListener:(event:'message',handler:(evt:MessageEvent<Snapshot|Notice>)=>void)=>void
}
const bridge=(window as Window & {chrome?:{webview?:Bridge}}).chrome?.webview
const post=(cmd:string,data:Record<string,unknown>={})=>bridge?.postMessage({cmd,...data})

// Report intrinsic content size, independent of the last native client height.
// Measuring just the scroller's clientHeight would prevent a collapsed list growing back.
function useWindowSize(revision:number,panel:boolean,dialog:DialogState|null,contentKey:string){
  useLayoutEffect(()=>{
    post('modal',{modal:!!dialog,revision})
  },[revision,!!dialog])
  useLayoutEffect(()=>{
    if(!panel){
      post('size',{height:620,revision})
      return
    }
    const root=document.querySelector('.panel')!
    const observed=[...root.children,...root.querySelectorAll('.list>.account')]
    const sheet=document.querySelector('.sheet')
    const height=(el:Element)=>{
      const css=getComputedStyle(el)
      return el.getBoundingClientRect().height+parseFloat(css.marginTop)+parseFloat(css.marginBottom)
    }
    let last=0
    const measure=()=>{
      let heightNeeded=0
      for(const el of root.children){
        if(el.classList.contains('list')){
          if(el.childElementCount)heightNeeded+=Array.from(el.children).reduce((sum,row)=>sum+height(row),0)+parseFloat(getComputedStyle(el).paddingBottom)
        }else heightNeeded+=height(el)
      }
      if(sheet)heightNeeded=Math.max(heightNeeded,height(sheet)+34)
      const h=Math.min(700,Math.ceil(heightNeeded))
      if(last!==h){last=h;post('size',{height:h,revision})}
    }
    const observer=new ResizeObserver(measure)
    for(const el of observed)observer.observe(el)
    if(sheet)observer.observe(sheet)
    measure()
    return ()=>observer.disconnect()
  },[revision,panel,dialog?.kind,contentKey])
}

function Native({s,notice}:{s:Snapshot,notice:Notice|null}){
  const [dialog,setDialog]=useState<DialogState|null>(()=>s.view==='添加账号'?{kind:'add'}:null)
  const [toast,setToast]=useState<Notice|null>(null)
  const [switchingId,setSwitchingId]=useState('')
  const [,tick]=useState(0)
  const page=s.view==='panel'?null:s.view==='添加账号'?'账号管理':s.view
  const rows=active(s)
  function show(d:DialogState|null){setDialog(d);setToast(null)}
  useLayoutEffect(()=>{
    let timer=0
    function resume(){
      window.clearInterval(timer)
      if(!document.hidden){
        tick(n=>n+1)
        timer=window.setInterval(()=>tick(n=>n+1),15000)
      }
    }
    if(!page||dialog?.kind==='health'){
      document.addEventListener('visibilitychange',resume)
      resume()
    }
    return ()=>{
      window.clearInterval(timer)
      document.removeEventListener('visibilitychange',resume)
    }
  },[page,dialog?.kind])
  useLayoutEffect(()=>{
    if(s.notice)setToast({type:'notice',text:s.notice,ok:!s.noticeError,success:/已切换|已模拟切换|已更新|已刷新/.test(s.notice)})
  },[s.notice,s.noticeError])
  useLayoutEffect(()=>{
    if(notice)setToast(notice)
  },[notice])
  useLayoutEffect(()=>{
    if(s.privacy)setToast(null)
  },[s.privacy])
  useLayoutEffect(()=>{
    if(!s.busy.includes('switch'))setSwitchingId('')
  },[s.busy])
  useLayoutEffect(()=>{
    if(!toast)return
    const timer=setTimeout(()=>setToast(null),toast.ok?2800:5000)
    return ()=>clearTimeout(timer)
  },[toast])
  useLayoutEffect(()=>{
    if(dialog&&'id' in dialog&&(!rows.some(row=>row.id===dialog.id)||(dialog.kind==='alias'&&s.privacy)))show(null)
  },[s,dialog])
  useLayoutEffect(()=>{
    const onKey=(e:KeyboardEvent)=>{
      if(e.key==='Escape'&&!dialog&&!e.isComposing)post('close')
      if(e.key===','&&e.ctrlKey&&!dialog){e.preventDefault();post('view',{view:'常规'})}
    }
    window.addEventListener('keydown',onKey)
    return ()=>window.removeEventListener('keydown',onKey)
  },[dialog])
  const contentKey=page?'':(s.focus?s.current:'')+'|'+rows.map(a=>a.id+':'+(a.models?.length||0)).join('/')
  useWindowSize(s.revision,!page,dialog,contentKey)
  const control:Control={
    s,native:s,page,dialog,rows,offline:!!s.offline,busy:s.busy,now:Date.now(),pinned:s.pinned,target:s.target,
    setPool:(id,surface,value)=>post('pool',{id,surface,value}),
    message:toast?.text??'',failed:toast?.ok===false,
    note:text=>setToast({type:'notice',ok:true,text}),
    close:()=>post('close'),pin:pinned=>post('pin',{pinned}),drag:()=>post('drag'),
    navigate:p=>post('view',{view:p??'panel'}),
    show:d=>{if(!page&&d?.kind==='add')post('view',{view:'添加账号'});else show(d)},
    sync:ids=>post('refresh',ids?.length?{id:ids[0]}:{}),
    patch:p=>{for(const [key,value] of Object.entries(p))post('pref',{key,value})},
    edit:(id,p)=>{
      if(p.name!==undefined){post('alias',{id,value:p.name});show(null)}
      if(p.interval!==undefined)post('interval',{id,value:p.interval})
    },
    remove:(a,erase)=>{post('remove',{id:a.id,erase});show(null)},
    restore:a=>post('restore',{id:a.id}), move:(id,dir)=>post('move',{id,dir}),
    switchingId,switchTo:a=>{setSwitchingId(a.id);setToast(null);post('switch',{id:a.id})},
    add:(service,method)=>{
      if(method==='auth.json')post('import')
      else post('login',{index:services.indexOf(service)})
      show(null)
    },
    renew:a=>{post('renew',{id:a.id});show(null)},
    install:index=>post('install',{index}),
    scan:()=>post('scan'),check:(install=false)=>{post('check',{install});show(null)}
  }
  return <Controller.Provider value={control}>
    <main className={'native'+(s.dark?' dark':'')}>
      {page?<Settings/>:<Panel/>}
      {toast&&!dialog&&<Toast text={toast.text} error={!toast.ok} success={toast.success}/>}
      {dialog&&<Dialogs key={dialog.kind}/>}
    </main>
  </Controller.Provider>
}

const root=createRoot(document.getElementById('root')!)
let snapshot:Snapshot|undefined
let notice:Notice|null=null
if(bridge){
  bridge.addEventListener('message',({data})=>{
    if(data?.type==='state'){
      if(snapshot?.revision!==data.revision||snapshot?.privacy!==data.privacy)notice=null
      snapshot=data
    }else if(data?.type==='notice')notice=data
    const state=snapshot
    if(state)flushSync(()=>root.render(<Native key={state.revision} s={state} notice={notice}/>))
  })
  post('ready')
}else root.render(<p>请从 QuotaLeaf 的托盘图标打开此窗口。</p>)
