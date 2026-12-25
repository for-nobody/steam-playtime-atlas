// Offline numeric reference only. No UI, files written or real Steam data.
'use strict';
const assert = require('node:assert/strict');
const {query, archive, minute, day} = require('../src/report/analytics.js');
const fixture = require('../docs/design/M7/fixtures/V01-sessions.json');
const welcome = require('../docs/design/M11/welcome.json');
const q2 = require('../docs/design/M10/cases.json');
const games = names => names.map(name=>({name,excluded:false}));
const utc = t => BigInt(Date.parse(t))*1000n;
const point = us => ({utc:String(us),offset:600,local:null,source:1});
const row = (game,a,b) => ({
  game, counted:b!==null, state:b===null?'MissingEnd':'Formal',
  span:b===null?null:[String(a),String(b)],
  periods:b===null||b===a?[]:[[String(a),String(b),600]],
  versions:[{start:point(a),end:b===null?null:point(b),excluded:false}]
});
const db=(names,sessions,cutoff)=>({version:'1',games:games(names),sessions,cutoff:String(cutoff),offset:600});
const minutes=n=>{assert.equal(n%minute,0n);return Number(n/minute)};
const base=utc(welcome.firstDay+'T09:00:00+10:00');
const items=welcome.minutesByDay.flatMap((list,i)=>{
  let at=base+BigInt(i)*day;
  return list.flatMap((m,g)=>{
    assert(Number.isInteger(m)&&m>=0);
    const start=at;at+=BigInt(m)*minute;
    return m?[row(g,start,at)]:[];
  });
});
const w=query(db(welcome.games,items,base+7n*day));
const actual={games:w.byGame.length,sessions:w.ids.size,days:w.days.size,
  totalMinutes:minutes(w.total),gameMinutes:w.byGame.map(minutes)};
assert.deepEqual(actual,welcome.expected);
assert.deepEqual(actual,{games:4,sessions:18,days:6,totalMinutes:1400,gameMinutes:[760,340,185,115]});
assert.equal(w.duplicate,0n);
console.log('W18: 4 games, 18 sessions, 6 days, 1400 min');
const sessions=fixture.sessions.map(s=>{
  const current=s.open||s.versions.at(-1);
  const r=row(s.game.charCodeAt(0)-65,utc(current.start),current.end?utc(current.end):null);
  if(s.open){
    r.state='Provisional';r.open=r.versions.pop();
    r.span=[r.open.start.utc,String(utc(current.confirmed_until))];
    r.periods=[[...r.span,600]];
  }
  return r;
});
const v=db(Object.values(fixture.games),sessions,utc(fixture.cutoff_local));
const whole=archive(v),b=archive(v,[1]);
assert.deepEqual([whole.candidates.size,whole.ids.size,minutes(whole.total),whole.days.size],[329,327,53025,266]);
assert.deepEqual([b.candidates.size,b.ids.size,minutes(b.total),b.days.size,b.streak,b.longest],[100,99,16410,99,2,3]);
const d=s=>Date.parse(s+'T00:00:00Z')/86400000;
const week=query(v,{from:d('2032-03-22'),to:d('2032-03-28')});
assert.deepEqual([week.candidates.size,minutes(week.total),minutes(week.sum),minutes(week.duplicate)],[17,1740,2010,270]);
const n=d('2032-03-26');
const one=query(v,{keys:[1],from:n,to:n});
assert.deepEqual([one.candidates.size,one.ids.size],[1,0]);
const allDay=query(v,{from:n,to:n});
const aDay=query(v,{keys:[0],from:n,to:n});
assert.deepEqual([allDay.candidates.size,minutes(allDay.total),aDay.candidates.size,minutes(aDay.total)],[3,210,1,90]);
const index=fixture.sessions.findIndex(s=>s.id==='S321');
assert(one.candidates.has(index));
const revised=row(1,utc(fixture.sessions[index].versions[0].start),utc('2032-03-26T23:00:00+10:00'));
const after=archive({...v,sessions:sessions.map((s,i)=>i===index?revised:s)});
assert.deepEqual([minutes(after.byGame[1]-whole.byGame[1]),minutes(after.total-whole.total)],[465,255]);
console.log('V01: 329/327, B 100/99, week 1740 min, B-day 1/0, S321 +465/+255 min');
const origin=utc(q2.originUtc);
const qRows=['F','A','B','Z'].map(key=>{
 const [g,a,b]=q2.sessions[key];return row(g,origin+BigInt(a)*1000000n,origin+BigInt(b)*1000000n);
});
const confirmed=query(db(q2.games,qRows,origin+day));
assert.deepEqual([confirmed.ids.size,minutes(confirmed.total),confirmed.parts.length,...Array.from(confirmed.days.values(),minutes)],[4,120,5,60,60]);

const cross=[row(0,origin,origin+90n*minute),row(1,origin+45n*minute,origin+120n*minute)];
const midnight=query(db(q2.games,cross,origin+day));
assert.deepEqual([minutes(midnight.total),minutes(midnight.duplicate),midnight.parts.length,...Array.from(midnight.days.values(),minutes)],[120,45,4,60,60]);
console.log('Q2 (fully dated): 4 counted, 120 min, 5 parts. Two-game midnight: 4 parts. Numeric checks only.');
