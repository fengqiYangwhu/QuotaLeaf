import {createRoot} from 'react-dom/client'
import {useEffect,useState} from 'react'
import {Moon,Sun,Wifi,WifiOff,RotateCcw,PanelsTopLeft,PanelTop,Settings,UsersRound} from 'lucide-react'
import {usePreview} from './preview'
import {Controller,pages} from './controller'
import {Panel} from './Panel'
import {Mini} from './Mini'
import {Settings as Preferences} from './Settings'
import {Tray} from './Widget'
import {Dialogs} from './Dialogs'
import {Icon,Toast} from './ui'
import './style.css'
import './settings.css'
import './responsive.css'

function Landscape(){
  const gradients=[
    ['#90b8ec','#b5d4f1','#f6e0d8','#ffd0a4'],
    ['#fff5de','#ecdbea','#abbce8','#8696d3'],
    ['#f6f3fd','#9bbbf2','#5c8fd8','#455fb3'],
    ['#a7d9fd','#7cb8ef','#5d8cd9','#364796'],
    ['#effefc','#8cdadf','#4ca9d3','#3b65c2'],
    ['#a6f4e7','#61c1bc','#268eab','#3051a7'],
    ['#4795b6','#3c89b6','#27559a','#1a3472']
  ]
  const paths=[
    'M0 0H1600V1000H0Z',
    'M-10 700C580 340 900 970 1610 85V1010H-10Z',
    'M-10 240C395 248 578 1013 1610 330V1010H-10Z',
    'M-10 312C312 317 555 984 1610 425V1010H-10Z',
    'M-10 920C490 980 1200 220 1610 342V1010H-10Z',
    'M-10 950C620 946 1145 395 1610 395V1010H-10Z',
    'M-10 498C489 548 480 1140 1610 670V1010H-10Z'
  ]
  return <svg aria-hidden="true" className="wall" viewBox="0 0 1600 1000" preserveAspectRatio="none">
    <defs>
      {gradients.map((colors,i)=><linearGradient key={i} id={'s'+i} x1={i===0?'0':i%2?'1':'.2'} x2={i===0?'1':i%2?'.3':'.65'} y1="0" y2={i===0?'.38':'1'}>
        {colors.map((c,j)=><stop key={c} stopColor={c} offset={[0,.29,.66,1][j]}/>)}
      </linearGradient>)}
      <radialGradient id="glow"><stop stopColor="#ffebcb"/><stop offset="1" stopColor="#fee2dc" stopOpacity="0"/></radialGradient>
      <filter id="mist" x="-30%" y="-40%" width="160%" height="180%"><feGaussianBlur stdDeviation="32"/></filter>
      <filter id="grain"><feTurbulence baseFrequency=".73" numOctaves="3" stitchTiles="stitch"/></filter>
    </defs>
    {paths.map((d,i)=><g key={i}>
      {i>0&&<path d={d} fill="#244b9f" opacity=".28" filter="url(#mist)"/>}
      <path d={d} fill={'url(#s'+i+')'}/>
      {i===0&&<ellipse cx="1400" cy="258" rx="523" ry="352" fill="url(#glow)"/>}
    </g>)}
    <path d="M0 548C310 586 560 1110 1600 800V1000H0Z" fill="#163b80" opacity=".38" filter="url(#mist)"/>
    <rect width="100%" height="100%" opacity=".052" filter="url(#grain)"/>
  </svg>
}

function App(){
  const ui=usePreview()
  const {s,page,patch,dialog,visible,navigate,show,note,message,offline,setOffline,sync,open,pin}=ui
  const [night,setNight]=useState(()=>matchMedia('(prefers-color-scheme: dark)').matches)
  useEffect(()=>{
    const q=matchMedia('(prefers-color-scheme: dark)')
    const update=()=>setNight(q.matches)
    q.addEventListener('change',update)
    return ()=>q.removeEventListener('change',update)
  },[])
  const dark=s.theme==='系统'?night:s.theme==='深色'
  useEffect(()=>{
    function keyboard(e:KeyboardEvent){
      if(dialog||e.key!=='Escape')return
      if(page)navigate(null)
      else {pin(false);open(false)}
    }
    window.addEventListener('keydown',keyboard)
    return ()=>window.removeEventListener('keydown',keyboard)
  })
  return <Controller.Provider value={ui}>
    <main className={dark?'dark':''}>
      <Landscape/>
      <div className="previewBar">
        <nav aria-label="切换预览">
          {([null,pages[1],pages[2],pages[0]] as const).map((p,i)=>{
            const Glyph=[PanelTop,UsersRound,PanelsTopLeft,Settings][i]
            return <button key={i} aria-current={page===p||page==='高级'&&i===3?'page':undefined} onClick={()=>navigate(p)}>
              <Glyph size={15}/>{['额度面板','账号管理','任务栏','设置'][i]}</button>
          })}
        </nav>
        <div className="tools">
          <Icon label={dark?'切换浅色':'切换深色'} onClick={()=>patch({theme:dark?'浅色':'深色'})}>{dark?<Sun/>:<Moon/>}</Icon>
          <Icon label={offline?'恢复网络':'模拟断网'} aria-pressed={offline} onClick={()=>{
            setOffline(!offline);note(offline?'已恢复模拟网络':'已模拟断网');sync()
          }}>{offline?<WifiOff/>:<Wifi/>}</Icon>
          <Icon label="重置演示数据" onClick={()=>show({kind:'reset'})}><RotateCcw/></Icon>
        </div>
      </div>
      <div className="stage">
        {page?<Preferences/>:visible?(s.mini?<Mini/>:<Panel/>):<button className="restore" onClick={()=>navigate(null)}>{s.clickOnly?'单击':'悬停'}下方托盘图标，或点此展开</button>}
      </div>
      {message&&!dialog&&<Toast text={message} success={/已模拟切换|已刷新/.test(message)}/>}
      <div className="dock">
        <span className="demo"><i/>交互预览<span> · 模拟数据</span></span>
        <Tray ui={ui}/>
      </div>
      {dialog&&<Dialogs key={dialog.kind}/>}
    </main>
  </Controller.Provider>
}
createRoot(document.getElementById('root')!).render(<App/>)
