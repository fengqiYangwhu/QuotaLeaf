export const providers = {
  Codex: ['5 小时','7 天','GPT-5.4'],
  Antigravity: ['5 小时','7 天','Gemini 3 Pro'],
  'Claude Code': ['5 小时','7 天','Claude Sonnet'],
  'Gemini CLI': ['Pro','Flash','Gemini'],
  Copilot: ['高级','聊天','Copilot'],
  Cursor: ['套餐','自动','Cursor']
} as const
export type Service = keyof typeof providers
export const services = Object.keys(providers) as Service[]
export const styles = ['极简双环','圆环 + 百分比','圆环 + 别名','双行数据','紧凑胶囊','纯数字'] as const
export type Style = typeof styles[number]
export type Slot = 0|1
export const slots = [0,1] as const
export const minute = 60000
export type Pool = {
  pool:string, labels:[string,string], cached:[number,number], left:[number,number], ends:[number,number]
}
export type Account = {
  miniPool?:string, widgetPool?:string,
  status?:string, alias?:string, pool?:string, labels?:Pool['labels'], cached?:Pool['cached'],
  canSwitch?:boolean, canRenew?:boolean, canDelete?:boolean, next?:number, expires?:number, models?:Pool[]
  id:string, name:string, service:Service, method:string, left:[number,number], ends:[number,number],
  removed:boolean, interval:number, success:number, attempt:number, failures:number, source:boolean
}
export type State = {
  dwell:200|400|600|800, timeStyle:'auto'|'clock'|'countdown', economy:boolean, avoidIcons:boolean,
  accounts:Account[], current:string, focus:boolean, mini:boolean, clickOnly:boolean, theme:'系统'|'浅色'|'深色',
  widget:boolean, style:Style, icon:'5 小时'|'7 天'|'静态', selected:string[], offset:number,
  interval:number, privacy:boolean, smart:boolean, startup:boolean, low:boolean, recovery:boolean, updates:boolean, cache:boolean
}
export function account(service:Service,id:string,name:string,now:number,method='客户端登录',left:[number,number]=[76,62],times=[163,3840]):Account{
  return {service,id,name,method,left,ends:[now+times[0]*minute,now+times[1]*minute],removed:false,
    interval:0,success:now,attempt:now,failures:0,source:service!=='Cursor'}
}
export function initial(now=Date.now()):State{
  return {accounts:[
    account('Codex','a','工作',now,'本机登录',[82,55],[144,4740]),
    account('Codex','b','备用',now,'auth.json',[8,88],[48,6960]),
    {...account('Antigravity','c','个人',now,'客户端登录',[95,30],[216,1800]),pool:'Gemini',models:[
      {pool:'Argon',left:[65,70],ends:[now+280*minute,now+2500*minute],cached:[0,0],labels:['5 小时','7 天']}
    ]}
  ],current:'a',focus:true,mini:false,clickOnly:false,theme:'系统',widget:true,style:'圆环 + 百分比',selected:['a','b'],offset:0,
    dwell:400,timeStyle:'countdown',economy:false,avoidIcons:true,
    icon:'5 小时',interval:5,smart:true,privacy:false,startup:false,low:true,recovery:true,updates:false,cache:true}
}
export function forSurface(a:Account,surface:'mini'|'widget'){
  const wanted=surface==='mini'?a.miniPool:a.widgetPool
  if(!wanted||a.service!=='Antigravity'||a.pool===wanted)return a
  const pool=a.models?.find(p=>p.pool===wanted)
  return pool?{...a,...pool}:a
}
export function localStamp(ms:number,seconds=false){
  const t=new Date(ms),pad=(n:number)=>String(n).padStart(2,'0')
  const time=[t.getHours(),t.getMinutes()]
  if(seconds)time.push(t.getSeconds())
  return pad(t.getMonth()+1)+'/'+pad(t.getDate())+' '+time.map(pad).join(':')
}
export const active = (s:State)=>s.accounts.filter(a=>!a.removed)
export function alias(s:State,a:Account){
  return s.privacy?'账号 '+(s.accounts.filter(x=>x.service===a.service).findIndex(x=>x.id===a.id)+1):a.name
}
export function duration(ms:number){
  if(ms>0&&ms<minute)return '不到1分钟'
  const m=Math.max(1,Math.ceil(ms/minute)),h=Math.floor(m/60),d=Math.floor(h/24)
  return d?d+'天'+(h%24?h%24+'小时':''):h?h+'小时'+(m%60?m%60+'分':''):m+'分钟'
}
export function miniDuration(ms:number){
  const sec=Math.ceil(ms/1000),m=Math.ceil(sec/60),h=Math.floor(m/60)
  if(sec<=0)return '待刷新'
  if(sec<60)return sec+' 秒'
  if(m>=1440)return Math.floor(h/24)+'天'+h%24+'时'+m%60+'分'
  return h?h+'小时'+m%60+'分':m+' 分钟'
}
export function refreshText(ms:number,focused=false){
  if(ms<=0)return focused?'此账号即将刷新':'即将自动刷新'
  const sec=Math.ceil(ms/1000),pad=(n:number)=>String(n).padStart(2,'0')
  return (focused?'此账号刷新  ':'下次自动刷新  ')+(sec>=3600?Math.floor(sec/3600)+':':'')+pad(Math.floor(sec/60)%60)+':'+pad(sec%60)
}
export function age(ms:number){
  return ms>=1440*minute?Math.floor(ms/(1440*minute))+' 天前':ms>=60*minute?Math.floor(ms/(60*minute))+' 小时前':ms<minute?'刚刚':Math.floor(ms/minute)+' 分钟前'
}
export function next(s:State,a:Account){
  if(a.next!==undefined)return a.next
  if(a.interval||!s.smart) return a.attempt+(a.interval||s.interval)*minute
  if(a.failures) return a.attempt+Math.min(60,s.interval*2**a.failures)*minute
  return Math.min(...a.ends,a.attempt+(a.left.some(p=>p>0&&p<15)?1:s.interval)*minute)
}
export function refresh(s:State,ids:string[],offline:boolean,now=Date.now()):State{
  return {...s,accounts:s.accounts.map(a=>{
    if(!ids.includes(a.id)||a.removed) return a
    if(offline) return {...a,attempt:now,failures:a.failures+1}
    const b={...a,attempt:now,success:now,failures:0,left:[...a.left],ends:[...a.ends]} as Account
    for(const i of slots){
      if(a.ends[i]<=now){
        b.ends[i]=now+(i?10080:300)*minute
        b.left[i]=99
      }else b.left[i]=Math.max(0,a.left[i]-1)
    }
    return b
  })}
}
export function cachedAt(a:Account,i:Slot){
  return a.cached?.[i]??(a.failures?Math.max(1,a.success):0)
}
export function label(a:Account,i:Slot){
  return a.labels?.[i]||providers[a.service]?.[i]||'—'
}
export function value(s:State,a:Account,i:Slot,now:number,liveOnly=false){
  const n=a.left[i],cached=cachedAt(a,i)>0
  if(!a.source||!Number.isFinite(n)||n<0||n>100)return null
  if(cached?(!s.cache||liveOnly):(a.ends[i]>0&&now>=a.ends[i]))return null
  return n<10?Math.floor(n):Math.round(n)
}
export function adjust(s:State,id:string,patch:Partial<Account>):State{
  const accounts=s.accounts.map(a=>a.id===id?{...a,...patch}:a)
  const visible=accounts.filter(a=>!a.removed)
  const selected=s.selected.filter(k=>visible.some(a=>a.id===k))
  if(!selected.length&&visible.length) selected.push(visible[0].id)
  return {...s,accounts,selected}
}
export function move(s:State,id:string,dir:number){
  const list=active(s),other=list[list.findIndex(a=>a.id===id)+dir]
  const accounts=s.accounts.map(a=>a.id===id&&other?other:other&&a===other?list.find(b=>b.id===id)!:a)
  return {...s,accounts}
}
