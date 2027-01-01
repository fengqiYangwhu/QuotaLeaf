import {useLayoutEffect,useRef,useState} from 'react'
import {ArrowLeft,ArrowUpRight,CheckCircle2,ChevronRight,CodeXml,FileJson,Orbit,Sparkles,Sun,Bot,Box,X,RefreshCw} from 'lucide-react'
import {useUI} from './controller'
import {alias,duration,next,services,type Service,type Account} from './model'
import {Icon,Rings,Spinner,Interval,Identity} from './ui'

function Health({a}:{a:Account}){
  const {s,edit,busy,now,sync,show,native}=useUI()
  const waiting=busy.includes(a.id)
  const status=waiting?'查询中':a.status||(a.failures?'网络离线':a.source?'正常':'未配置额度来源')
  const fmt=(t:number)=>new Date(t).toLocaleString('zh-CN',{hour12:false})
  const due=next(s,a)
  return <>
    <div className="owner"><Rings a={a} size={44}/><Identity a={a}/><span className={'badge'+(a.failures?' issue':'')}>{status}</span></div>
    <div className="group">
      <div className="field">授权方式<span>{a.method||'—'}</span></div>
      {!!a.expires&&<div className="field">授权到期参考<span>{fmt(a.expires)}</span></div>}
      <div className="field">上次成功<span>{a.success&&(native||a.source)?fmt(a.success):'—'}</span></div>
      <div className="field">连续失败<span>{a.failures} 次</span></div>
      <div className="field">刷新间隔<Interval follow minutes={a.interval} change={interval=>edit(a.id,{interval})}/></div>
      <div className="field">下次刷新<span>{waiting?'查询中':!due||(!native&&!a.source)?'—':due<=now?'即将刷新':duration(due-now)+'后'}</span></div>
    </div>
    <p>单独设置间隔后，此账号将停用自适应刷新。</p>
    <div className="buttons">
      {a.canRenew!==false&&<button className="subtle" disabled={busy.includes('auth')} onClick={()=>show({kind:'renew',id:a.id})}>重新授权</button>}
      <button className="primary" disabled={waiting} onClick={()=>sync([a.id])}>
        <RefreshCw size={14} className={waiting?'spin':''}/>立即刷新
      </button>
    </div>
  </>
}

const signIn:Record<Service,string>={
  Codex:'在浏览器完成官方登录。也可以选择你独立使用的 auth.json 文件。',
  Antigravity:'按客户端提示完成授权。部分版本可能共用本机登录。',
  'Claude Code':'使用 Claude 订阅账号登录，并允许客户端读取用量。',
  'Gemini CLI':'打开 Gemini CLI 后按提示登录或输入 /auth。操作会更改当前 CLI 账号。',
  Copilot:'在浏览器授权 GitHub CLI。操作会更改本机 gh 登录，额度需要 Copilot 权限。',
  Cursor:'通过 Cursor Agent 登录。显示额度还需要配置高级来源。'
}
function Auth({a}:{a?:Account}){
  const {add,busy,renew,native,install}=useUI()
  const [service,pick]=useState<Service|undefined>(a?.service)
  const loading=busy.includes('auth')
  if(!service)return <>
    <p>{native?'选择服务，在官方页面或客户端完成登录。已登录的账号会自动加入。':'选择要添加的服务。预览全程使用模拟数据，无需输入真实账号信息。'}</p>
    <div className="group">{services.map((name,i)=>{
      const Glyph=[CodeXml,Orbit,Sun,Sparkles,Bot,Box][i]
      return <button key={name} className="field provider" onClick={()=>pick(name)}>
        <span className={'glyph g'+i}><Glyph size={18}/></span>{name}
        {native?.installed[i]===false&&<small>需安装</small>}<ChevronRight size={16}/>
      </button>
    })}</div>
  </>
  const i=services.indexOf(service),missing=native?.installed[i]===false
  return <>
    <h3>{service}</h3>
    <p>{!native?'预览仅模拟登录结果，不会读取本机文件。':missing?'暂未检测到客户端。安装完成后，请返回账号管理重新检测。':
      a&&service==='Codex'?'请在官方页面登录同一账号，完成独立授权。':signIn[service]}</p>
    <div className="authButtons">
      {missing?<button className="primary" onClick={()=>install?.(i)}><ArrowUpRight size={16}/>打开安装指引</button>:
        <button className="primary" disabled={loading} onClick={()=>a?renew(a):add(service,'客户端登录')}>
          {loading?<Spinner/>:<ArrowUpRight size={16}/>}{native?'':'模拟'}{a?'重新授权':'登录 '+service}
        </button>}
      {!a&&service==='Codex'&&<button className="subtle" disabled={loading} onClick={()=>add(service,'auth.json')}>
        <FileJson size={16}/>{native?'':'模拟'}导入 auth.json</button>}
      {!a&&<button disabled={loading} onClick={()=>pick(undefined)}><ArrowLeft size={15}/>选择其他服务</button>}
    </div>
  </>
}

export function Dialogs(){
  const {dialog:d,s,edit,show,reset,note,message,failed,native,remove,check}=useUI()
  const ref=useRef<HTMLDialogElement>(null)
  const a=d&&'id' in d?s.accounts.find(x=>x.id===d.id):undefined
  const [name,rename]=useState(a?.alias??a?.name??'')
  const [erase,setErase]=useState(false)
  const limit=native?64:16
  useLayoutEffect(()=>{
    const el=ref.current!
    el.showModal()
    el.querySelector<HTMLInputElement>('input[type=text]')?.select()
    return ()=>el.close()
  },[])
  if(!d)return null
  const close=()=>show(null)
  const title={alias:'修改别名',add:'添加账号',reset:'重置演示',remove:'移除账号',health:'账号健康',renew:'重新授权',update:'安装更新'}[d.kind]
  return <dialog ref={ref} aria-labelledby="dialogTitle" onCancel={e=>{e.preventDefault();close()}}
    onClick={e=>{if(e.target===ref.current)close()}}>
    <div className="sheet">
      <div className="sheetHead"><h2 id="dialogTitle">{title}</h2><Icon label="关闭" onClick={close}><X size={16}/></Icon></div>
      {d.kind==='add'&&<Auth/>}
      {d.kind==='update'&&<><p>{native?.updateText}</p><p>安装完成后，退出并重新打开 QuotaLeaf 即可使用新版本。</p>
        <div className="buttons"><button onClick={close}>取消</button><button className="primary" onClick={()=>check(true)}>安装更新</button></div></>}
      {d.kind==='reset'&&<><p>恢复默认的三个示例账号和所有演示偏好。此操作只影响本页。</p>
        <div className="buttons"><button onClick={close}>取消</button><button className="danger" onClick={reset}>重置</button></div></>}
      {a&&d.kind==='renew'&&<Auth a={a}/>}
      {a&&d.kind==='health'&&<Health a={a}/>}
      {a&&d.kind==='remove'&&<><p>停止监控「{alias(s,a)}」？之后可以从「已移除」中恢复。</p>
        {a.canDelete&&<><label className="erase"><input type="checkbox" checked={erase} onChange={e=>setErase(e.target.checked)}/>同时删除组件内的独立登录文件</label>
          {erase&&<p className="issue">删除登录文件后需要重新授权。</p>}</>}
        <div className="buttons"><button onClick={close}>取消</button><button className="danger" onClick={()=>remove(a,erase)}>{erase?'移除并删除文件':'移除'}</button></div></>}
      {a&&d.kind==='alias'&&<form onSubmit={e=>{
        e.preventDefault()
        if((!native&&!name.trim())||s.privacy)return
        edit(a.id,{name:name.trim()})
        if(!native){close();note('已保存别名')}
      }}>
        <div className="owner"><Rings a={a} size={38}/><Identity a={a}/></div>
        {s.privacy?<p>请先关闭隐私模式再修改别名。</p>:<label className="textInput">
          <input type="text" autoComplete="off" aria-label="账号别名" maxLength={limit} value={name} onChange={e=>rename(e.target.value)} placeholder={native?'输入别名，留空恢复默认':'输入别名'}/>
          <small>{name.length}/{limit}</small>
        </label>}
        <div className="buttons"><button type="button" onClick={close}>取消</button>
          <button className="primary" disabled={(!native&&!name.trim())||s.privacy}><CheckCircle2 size={15}/>保存</button>
        </div>
      </form>}
      {message&&<div className={'feedback'+(failed?' issue':'')} role="status">{message}</div>}
    </div>
  </dialog>
}
