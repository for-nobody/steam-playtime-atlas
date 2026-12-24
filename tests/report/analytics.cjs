// Synthetic differential checks. No application code reads this directory.
'use strict';
const {strict: assert} = require('node:assert');
const {query, archive, minute: M, hour: H, day: D, date, dayAt, short} = require('../../src/report/analytics.js');
const fixtures = require('../../docs/design/M7/fixtures/V01-sessions.json');
const {scopes} = require('../../docs/design/M7/fixtures/V01-expected.json');
const games = ['A','B','C'].map(name => ({name,excluded:false}));
const micros = value => BigInt(Date.parse(value)) * 1000n;
const session = (game, a, b, offset=0) => ({
    game, counted:true, state:'Formal', span:[String(a),String(b)],
    periods:[[String(a),String(b),offset]], versions:[{start:{utc:String(a),offset}}]
});
const dataset = (sessions, cutoff=0n) => ({
    version:'1', cutoff:String(cutoff), offset:0, games,sessions
});
const v01 = dataset(fixtures.sessions.flatMap(s=>{
    const v=s.versions?.at(-1);
    return v?.state==='formal' ? [session(s.game.charCodeAt(0)-65,micros(v.start),micros(v.end),600)] : [];
}), micros(fixtures.cutoff_local));
v01.offset=600;
const run = (rows, keys=[0,1,2], from=null, to=null) =>
    query(dataset(rows), {keys,from,to});
const dayNumber = text => Number(micros(text)/D);
let compared=0;
for (const scope of Object.values(scopes)) {
    for (const s of Object.values(scope)) {
        const keys = Array.from(s.games,c=>c.charCodeAt(0)-65);
        const test = {keys,from:dayNumber(s.first_date),to:dayNumber(s.last_date)};
        const q=query(v01,test);
        assert.equal(q.ids.size, s.formal_count);
        for (const i of keys) assert.equal(q.byGame[i],BigInt(s.by_game_minutes[games[i].name])*M);
        assert.equal(q.total,BigInt(s.union_minutes)*M);
        assert.equal(q.duplicate,BigInt(s.duplicate_minutes)*M);
        assert.equal(q.days.size,s.active_days);
        assert.equal(q.streak,s.ending_streak);
        assert.equal(q.longest,s.longest_streak);
        assert.deepEqual(q.hits,s.hits_2h);
        assert.equal(q.preference,s.preference);
        compared++;
    }
    assert.equal(query(v01,{keys:[]}).total,0n);
}
assert.equal(compared,84);
const summary=archive({...v01,sessions:fixtures.sessions.map(s=>{
    const v=s.versions?.at(-1)??s.open;
    const start=micros(v.start);
    const base=v.end?session(s.game.charCodeAt(0)-65,start,micros(v.end),600):
        {game:s.game.charCodeAt(0)-65,counted:false,versions:[{start:{utc:String(start)}}]};
    base.versions[0].start.source=1;
    return base;
})});
assert.deepEqual([summary.first,summary.latest,summary.ids.size,summary.candidates.size,summary.days.size,summary.total],[0,328,327,329,266,53025n*M]);
assert.throws(()=>query(v01,{version:'0'}));
const abc=[session(0,18n*H,23n*H),session(1,19n*H,21n*H),session(2,22n*H,24n*H)];
assert.deepEqual([run(abc).sum,run(abc).duplicate,run(abc).total,run(abc,[0,1]).total,run(abc,[1,2]).total,run(abc,[1,2]).overlap],
    [9n*H,3n*H,6n*H,5n*H,4n*H,0n]);
abc[1].counted=false;
assert.equal(run(abc).total,6n*H);
const triple=[session(0,10n*H,12n*H),session(0,11n*H,13n*H),session(1,11n*H,12n*H),session(2,11n*H,12n*H)];
const t=run(triple);
assert.deepEqual([t.byGame[0],t.sum,t.total,t.duplicate,t.overlap,t.ids.size],[3n*H,5n*H,3n*H,2n*H,H,4]);
for (const [a,b,first,second] of [[1290,1710,150,270],[600,2160,840,720],[1380,1440,60,0]]){
    const q=run([session(0,BigInt(a)*M,BigInt(b)*M)]);
    assert.equal(q.ids.size,1);assert.equal(q.days.get(0),BigInt(first)*M);
    assert.equal(q.days.get(1),second?BigInt(second)*M:undefined);
}
const S=1000000n;
const tiny=[session(0,0n,0n),session(0,S,4n*S),session(0,6n*S,8n*S),{game:0,counted:false,state:'MissingEnd',span:null,versions:[{}]}];
assert.equal(run(tiny).total,5n*S);
assert.equal(run(tiny).ids.size,3);
assert.equal(tiny.filter(s=>!short(s,5)).length,1);
assert.equal(dayAt(12n*H,600),0);
assert.equal(date(12n*H,600).slice(11,16),'22:00');
for (const delta of [60,-60]) {
    const end=D-BigInt(delta)*M;
    const dst=session(0,0n,end);
    dst.periods=[['0',String(2n*H),0],[String(2n*H),String(end),delta]];
    assert.deepEqual([...run([dst]).days.values()],[end]);
    const x=session(0,H*3n/2n,H*5n/2n);
    x.periods=[[x.span[0],String(2n*H),0],[String(2n*H),x.span[1],delta]];
    assert.equal(run([x]).days.get(0),H);
}
const conflict=[session(0,0n,H,600),session(1,0n,H,-600),{...session(0,H,2n*H),periods:[]}];
assert.deepEqual([run(conflict).unknown,run(conflict).conflict,run(conflict,[0]).days.get(0)],[H,H,H]);
const hits=(...spans)=>run(spans.map(([a,b])=>session(0,BigInt(a)*S,BigInt(b)*S))).hits.slice(0,2);
assert.deepEqual([hits([0,1799]),hits([0,1800]),hits([0,900],[1000,1900]),hits([0,1200],[0,1200]),hits([5400,9000])],
    [[0,0],[1,0],[1,0],[0,0],[1,1]]);
function preference(days,first,second,limited=false){
    // Monday week anchors. Put the first three winning votes in different weeks.
    let order=[0,7,14,...Array.from({length:days},(_,i)=>i).filter(i=>![0,7,14].includes(i))];
    if (days===10 && first===0) order=Array.from({length:days},(_,i)=>i);
    return run(order.slice(0,days).flatMap((d,i)=>{
        const a=BigInt(4+d)*D;
        const v=[session(0,a+8n*H,a+8n*H+S)];
        if (i<first&&(!limited||d<14)) v.push(session(0,a,a+H));
        if (i<second) v.push(session(0,a+2n*H,a+3n*H));
        return v;
    })).preference;
}
assert.deepEqual([preference(9,4,2),preference(10,0,0),preference(10,6,0,true)],['sparse','sparse','dispersed']);
assert.deepEqual([[12,4,2],[12,4,3],[12,3,1],[12,4,4],[21,7,5],[21,7,4]].map(x=>preference(...x)),
    [0,'dispersed','dispersed','dispersed','dispersed',0]);
for(const start of ['2031-12-31','2032-02-28']){
    const base=micros(start);
    const rows=[0n,1n,2n,4n].map(k=>session(0,base+k*D,base+k*D+H));
    const q=query(dataset(rows,base+5n*D));
    assert.deepEqual([q.days.size,q.streak,q.longest,q.average],[4,0,3,H]);
}
assert.equal(run([]).average,null);
// Integer tick oracle, deliberately unrelated to the sweep implementation.
let seed=7;
function random(n){seed=(Math.imul(1664525,seed)+1013904223)>>>0;return seed%n}
for(let iteration=0;iteration<200;iteration++){
    const rows=Array.from({length:random(18)},()=>{
        const a=BigInt(random(36));return session(random(3),a,a+BigInt(random(8)));
    });
    const ticks=Array.from({length:44},()=>new Set());
    for(const s of rows) for(let i=+s.span[0];i<+s.span[1];i++)ticks[i].add(s.game);
    const split=rows.flatMap(s=>{
        const [a,b]=s.span.map(BigInt),m=(a+b)/2n;
        return [session(s.game,a,m),session(s.game,m,b)];
    });
    for(const input of [rows,[...rows].reverse(),rows.concat(rows),split]){
        const q=run(input);
        assert.equal(q.total,BigInt(ticks.filter(v=>v.size).length));
        assert.equal(q.sum,BigInt(ticks.reduce((n,v)=>n+v.size,0)));
        assert.equal(q.overlap,BigInt(ticks.filter(v=>v.size>1).length));
    }
}
console.log('V01 84 + empty 12, boundary groups 10, tick comparisons 800 passed');
