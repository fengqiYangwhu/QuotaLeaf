import {createContext,useContext} from 'react'
import type {State,Account,Service} from './model'

export const pages=['常规','账号管理','任务栏','高级'] as const
export type Page=typeof pages[number]
export type DialogState={kind:'alias'|'health'|'remove'|'renew',id:string}|{kind:'add'|'reset'|'update'}
export type View=Page|'panel'|'添加账号'
export type Snapshot=State & {
  offline?:boolean,
  type:'state', revision:number, view:View, pinned:boolean, target:string, dark:boolean,
  version:string, model:string, busy:string[], installed:boolean[], demo:boolean,
  updateText:string, updateAvailable:boolean, updateInstalled:boolean, notice:string, noticeError?:boolean, job:string
}
export type Control={
  s:State, native?:Snapshot, page:Page|null, dialog:DialogState|null, rows:Account[],
  busy:string[],offline:boolean, message:string, failed?:boolean, now:number,
  target:string, pinned:boolean, docked?:boolean, switchingId?:string,
  navigate:(page:Page|null)=>void,show:(dialog:DialogState|null)=>void,
  sync:(ids?:string[])=>void, pin:(value:boolean)=>void,
  patch:(change:Partial<State>)=>void, edit:(id:string,change:Partial<Account>)=>void,
  setPool:(id:string,surface:'mini'|'widget',pool:string)=>void,
  note:(text:string)=>void, switchTo:(account:Account)=>void,
  add:(service:Service,method:string)=>void, renew:(a:Account)=>void,
  remove:(a:Account,erase:boolean)=>void, restore:(a:Account)=>void, move:(id:string,dir:number)=>void,
  scan:()=>void, check:(install?:boolean)=>void, install?:(index:number)=>void, reset?:()=>void,
  enter?:(id:string)=>void, leave?:()=>void, drag?:()=>void, close?:()=>void
}
export const Controller=createContext<Control>(null!)
export const useUI=()=>useContext(Controller)
