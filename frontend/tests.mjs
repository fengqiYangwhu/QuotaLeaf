import test from 'node:test'
import assert from 'node:assert/strict'
import {account,adjust,alias,duration,forSurface,initial,localStamp,minute,move,next,refresh,value,miniDuration,refreshText} from './src/model.ts'

test('Mini shows quota windows and next account poll as separate countdowns',()=>{
  assert.equal(initial().timeStyle,'countdown')
  assert.equal(miniDuration(144*minute),'2小时24分')
  assert.equal(miniDuration(30*1000),'30 秒')
  assert.equal(miniDuration(4770*minute),'3天7时30分')
  assert.equal(refreshText(299001),'下次自动刷新  05:00')
  assert.equal(refreshText(299000,true),'此账号刷新  04:59')
  assert.equal(refreshText(0),'即将自动刷新')
})

test('pool choices are per surface and unavailable pools fall back',()=>{
  const a={...initial().accounts[2],miniPool:'Argon',widgetPool:'Gemini'}
  assert.equal(forSurface(a,'mini').left[0],65)
  assert.equal(forSurface(a,'widget').left[0],95)
  assert.equal(forSurface({...a,models:[]},'mini').left[0],95)
  assert.equal(localStamp(new Date(2027,0,3,8,5,12).getTime(),true),'01/03 08:05:12')
})

test('remaining time distinguishes a partial minute from a full minute',()=>{
  assert.equal(duration(1000),'不到1分钟')
  assert.equal(duration(minute),'1分钟')
  assert.equal(duration(144*minute),'2小时24分')
})

test('an isolated refresh only changes its target',()=>{
  const s=initial(0), r=refresh(s,['a'],false,minute)
  assert.deepEqual(r.accounts[0].left,[81,54])
  assert.deepEqual(s.accounts[0].left,[82,55])
  assert.equal(r.accounts[1],s.accounts[1])
})
test('expired windows need a successful read',()=>{
  const s=initial(0), t=145*minute
  assert.equal(value(s,s.accounts[0],0,t),null)
  const offline=refresh(s,['a'],true,t)
  const a=offline.accounts[0]
  assert.equal(value(offline,a,0,t),82)
  assert.equal(value(offline,a,0,t,true),null)
  assert.equal(value({...offline,cache:false},a,0,t),null)
  const r=refresh(offline,['a'],false,t)
  assert.equal(value(r,r.accounts[0],0,t),99)
  assert.equal(r.accounts[0].failures,0)
})
test('adaptive refresh honors overrides and retry backoff',()=>{
  const s=initial(0),b=s.accounts[1]
  assert.equal(next(s,b),minute)
  assert.equal(next({...s,smart:false},b),5*minute)
  assert.equal(next(s,{...b,interval:30}),30*minute)
  assert.equal(next(s,{...b,failures:10}),60*minute)
})
test('monitoring selection survives removal, restore and reordering',()=>{
  let s=adjust(initial(), 'b',{removed:true})
  s=move(s,'a',1)
  assert.deepEqual(s.accounts.map(a=>a.id),['c','b','a'])
  s=adjust(s,'a',{removed:true})
  assert.deepEqual(s.selected,['c'])
  s=adjust(s,'c',{removed:true})
  assert.deepEqual(s.selected,[])
  assert.deepEqual(adjust(s,'a',{removed:false}).selected,['a'])
})
test('privacy hides names and unavailable data stays unknown',()=>{
  const s=initial(0)
  assert.equal(alias({...s,privacy:true},s.accounts[1]),'账号 2')
  assert.equal(value(s,account('Cursor','d','demo',0),0,1),null)
})

test('native snapshots preserve per-window cache, missing reads and zero values',()=>{
  const s=initial(1)
  const a={...s.accounts[0],left:[7.9,0],ends:[4,0],failures:1,cached:[1,0],next:1600}
  assert.equal(value(s,a,0,100),7)
  assert.equal(value(s,a,0,100,true),null)
  assert.equal(value(s,a,1,100,true),0)
  assert.equal(value(s,{...a,left:[7,-1]},1,100),null)
  assert.equal(value(s,{...a,left:[7,101]},1,100),null)
  assert.equal(next(s,a),1600)
})
