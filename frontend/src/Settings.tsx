import {ArrowLeft,ArrowUp,ArrowDown, SlidersHorizontal, UsersRound, PanelsTopLeft, Settings2, Plus, Pencil, Trash2, ScanLine, RefreshCw, RotateCcw, Activity, X} from 'lucide-react'
import {useUI,pages} from './controller'
import {type State} from './model'
import {Icon,Leaf,Segment,Switch,Interval,Identity,Current,Rings,Spinner} from './ui'
import {WidgetSettings} from './Widget'

function Option({field,label,hint}:{field:{[K in keyof State]:State[K] extends boolean?K:never}[keyof State],label:string,hint?:string}){
  const {s,patch}=useUI()
  return <div className="field"><div>{label}{hint&&<small>{hint}</small>}</div>
    <Switch label={label} on={s[field]} toggle={()=>patch({[field]:!s[field]})}/>
  </div>
}
function General(){
  const {s,patch}=useUI()
  return <>
    <h3>托盘与任务栏</h3>
    <div className="group behavior">
      <div className="field">
        <div>显示方式<small>{s.clickOnly?'点击外部收起，图钉可固定':'停留后打开，单击固定'}</small></div>
        <Segment label="显示方式" options={['悬停显示','点击显示'] as const}
          selected={s.clickOnly?'点击显示':'悬停显示'} choose={v=>patch({clickOnly:v==='点击显示'})}/>
      </div>
      {!s.clickOnly&&<div className="field">悬停延迟
        <select aria-label="悬停延迟" value={s.dwell} onChange={e=>patch({dwell:+e.target.value as State['dwell']})}>
          {[200,400,600,800].map(n=><option key={n} value={n}>{n} 毫秒</option>)}
        </select>
      </div>}
      <div className="field">
        <div>面板样式<small>{s.mini?'原生双环，悬停备用账号可切换':'查看全部模型池、切号和管理账号'}</small></div>
        <Segment label="面板样式" options={['Mini','完整面板'] as const}
          selected={s.mini?'Mini':'完整面板'} choose={v=>patch({mini:v==='Mini'})}/>
      </div>
      <div className="field">
        <div>额度重置时间<small>Mini 底部单独显示下次自动刷新倒计时</small></div>
        <Segment label="额度重置时间" options={['倒计时','具体时刻'] as const}
          selected={s.timeStyle==='clock'?'具体时刻':'倒计时'}
          choose={v=>patch({timeStyle:v==='具体时刻'?'clock':'countdown'})}/>
      </div>
    </div>
    {!s.mini&&<>
    <h3>完整面板布局</h3>
    <div className="layouts">
      {[false,true].map(focus=><button aria-pressed={s.focus===focus} key={String(focus)} onClick={()=>patch({focus})}>
        <div className={'mini '+(focus?'priority':'')}>{[1,2,3].map(i=><span key={i}><i/><b/><em/><em/></span>)}</div>
        {focus?'当前账号优先':'轻盈列表'}
      </button>)}
    </div>
    </>}
    <h3>通用</h3>
    <div className="group">
      <div className="field">外观<Segment label="外观" options={['系统','浅色','深色'] as const} selected={s.theme} choose={theme=>patch({theme})}/></div>
      <div className="field">刷新间隔<Interval minutes={s.interval} change={interval=>patch({interval})}/></div>
      <Option field="startup" label="开机自动启动"/>
    </div>
    <h3>通知</h3>
    <div className="group"><Option field="low" label="剩余额度低于 10% 时提醒"/><Option field="recovery" label="额度重置后提醒"/></div>
  </>
}
function Accounts(){
  const {s,restore,rows,show,busy,scan,move,native}=useUI()
  const removed=s.accounts.filter(a=>a.removed)
  return <>
    <div className="accountToolbar">
      <button className="subtle" disabled={busy.includes('scan')} onClick={scan}>
        {busy.includes('scan')?<Spinner/>:<ScanLine size={15}/>}重新检测
      </button>
      <button className="primary" onClick={()=>show({kind:'add'})}><Plus size={15}/>添加账号</button>
    </div>
    {native?.job&&<p className="notice" role="status"><Spinner/>{native.job}</p>}
    <h3>监控中 · {rows.length}</h3>
    {!rows.length&&<p>选择「添加账号」登录，或重新检测已登录的客户端。</p>}
    <div className="group">
      {rows.map((a,i)=><div className="field manage" key={a.id}>
        <button className="who" onClick={()=>show({kind:'health',id:a.id})} title="查看凭据健康">
          <Rings a={a} size={34}/><Identity a={a}/>
        </button>
        <Current a={a}/>
        <div className="actions">
          <Icon label="账号健康" onClick={()=>show({kind:'health',id:a.id})}><Activity/></Icon>
          <Icon label="修改别名" disabled={s.privacy} onClick={()=>show({kind:'alias',id:a.id})}><Pencil/></Icon>
          <Icon label="上移" disabled={!i} onClick={()=>move(a.id,-1)}><ArrowUp/></Icon>
          <Icon label="下移" disabled={i===rows.length-1} onClick={()=>move(a.id,1)}><ArrowDown/></Icon>
          <Icon label="移除账号" onClick={()=>show({kind:'remove',id:a.id})}><Trash2/></Icon>
        </div>
      </div>)}
    </div>
    <p>{s.privacy?'关闭隐私模式后可修改别名。':'点击账号查看凭据健康、设置独立刷新间隔或重新授权。'}</p>
    {!!removed.length&&<><h3>已移除</h3><div className="group">{removed.map(a=>
      <div key={a.id} className="field"><Identity a={a}/><button className="subtle" onClick={()=>restore(a)}><RotateCcw size={14}/>恢复</button></div>
    )}</div></>}
  </>
}
function Advanced(){
  const {native,busy,check,show}=useUI()
  return <>
    <h3>数据与隐私</h3>
    <div className="group">
      <Option field="privacy" label="隐私模式" hint="隐藏别名、模型和任务栏额度，暂停提醒"/>
      <Option field="smart" label="自适应刷新" hint="低于 15% 时加快查询，连续失败时降低频率"/>
      <Option field="cache" label="断网时保留上次读数" hint="历史数据会标注缓存时间"/>
      <Option field="economy" label="极致省资源模式" hint="关闭面板或设置时立即释放 WebView2，再次打开需重新加载"/>
    </div>
    <h3>软件更新</h3>
    <div className="group"><Option field="updates" label={native?"自动检查并安装 GitHub 更新":"自动检查 GitHub 更新"} hint="启动时和每隔 24 小时检查稳定版本"/>
      <div className="field">QuotaLeaf {native?.version??'0.15.0'}
        <button className="subtle" disabled={busy.includes('check')||native?.updateInstalled} onClick={()=>native?.updateAvailable?show({kind:'update'}):check()}>
          <RefreshCw size={14} className={busy.includes('check')?'spin':''}/>{native?.updateInstalled?'重启后生效':native?.updateAvailable?'安装更新':'检查更新'}</button>
      </div>
    </div>
    <p role="status">{native?native.updateText:'交互预览仅在本地保存演示偏好，不会更改系统、启动登录或下载更新。'}</p>
  </>
}
export function Settings(){
  const {page,navigate,close,drag,native}=useUI()
  function startDrag(e:React.MouseEvent){
    if(drag&&e.button===0&&!(e.target as Element).closest('button')){e.preventDefault();drag()}
  }
  return <section className="settings window" aria-label="设置">
    <aside>
      <div className="brand" onMouseDown={startDrag}><Leaf/><h1>QuotaLeaf</h1></div>
      <nav>{pages.map((p,i)=>{
        const Glyph=[SlidersHorizontal,UsersRound,PanelsTopLeft,Settings2][i]
        return <button key={p} aria-current={page===p?'page':undefined} onClick={()=>navigate(p)}><Glyph size={17}/>{p}</button>
      })}</nav>
      <button className="back" onClick={()=>navigate(null)}><ArrowLeft size={16}/>返回面板</button>
    </aside>
    <section className={page==='任务栏'?'content widgets':'content'} key={page}>
      <div className="pageTitle" onMouseDown={startDrag}><h2>{page}</h2>
        {native?.demo&&<span className="badge">演示模式</span>}
        {close&&<Icon label="关闭设置" onClick={close}><X/></Icon>}
      </div>
      {page==='常规'?<General/>:page==='账号管理'?<Accounts/>:page==='任务栏'?<WidgetSettings/>:<Advanced/>}
    </section>
  </section>
}
