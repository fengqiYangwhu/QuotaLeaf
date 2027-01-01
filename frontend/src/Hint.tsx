import {useEffect,useState,type KeyboardEvent,type FocusEvent,type PointerEvent} from 'react'
import {createPortal} from 'react-dom'

type HintData={text:string,x:number,y:number,below:boolean}
export function useHint(text:string){
  const [hint,setHint]=useState<HintData|null>(null)
  useEffect(()=>{
    if(!hint)return
    const dismiss=()=>setHint(null)
    window.addEventListener('scroll',dismiss,true)
    window.addEventListener('resize',dismiss)
    return ()=>{
      window.removeEventListener('scroll',dismiss,true)
      window.removeEventListener('resize',dismiss)
    }
  },[hint])
  const hide=()=>setHint(null)
  function reveal(button:HTMLButtonElement){
    if(button.disabled)return
    const r=button.getBoundingClientRect(),below=r.top<84
    const margin=Math.min(window.innerWidth/2,136)
    setHint({text,x:Math.min(window.innerWidth-margin,Math.max(margin,r.left+r.width/2)),y:below?r.bottom+6:r.top-6,below})
  }
  return {
    handlers:{
      onPointerEnter(e:PointerEvent<HTMLButtonElement>){
        if(e.pointerType!=='touch')reveal(e.currentTarget)
      },
      onFocus(e:FocusEvent<HTMLButtonElement>){
        if(e.currentTarget.matches(':focus-visible'))reveal(e.currentTarget)
      },
      onKeyDown(e:KeyboardEvent<HTMLButtonElement>){
        if(hint&&e.key==='Escape'){e.stopPropagation();hide()}
      },
      onPointerLeave:hide,onPointerDown:hide,onBlur:hide
    },
    tooltip:hint&&hint.text===text&&createPortal(<div aria-hidden className="hint" style={{
      left:hint.x,top:hint.y,transform:hint.below?'translateX(-50%)':'translate(-50%,-100%)'
    }}>{text}</div>,document.body)
  }
}
