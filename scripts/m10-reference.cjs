// M10 synthetic acceptance vectors. No network, dependencies, private inputs or writes.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const d = require('../docs/design/M10/cases.json');
const stats = require('../src/report/analytics.js');
const origin = Date.parse(d.originUtc);
const iso = ms => new Date(ms).toISOString().slice(0, 10);
const micros = s => String(BigInt(origin + 1000*s) * 1000n);
const seconds = us => {
    assert.equal(us % 1000000n, 0n);
    return Number(us / 1000000n);
};
assert.ok(Number.isSafeInteger(origin));
for (const [g,a,b,periods] of Object.values(d.sessions)) {
    assert.ok(d.games[g] && [a,b].every(Number.isSafeInteger) && 0<=a && a<=b && b<=86400);
    let prev=a;
    for (const [l,r,m] of periods) {
        assert.ok([l,r,m].every(Number.isSafeInteger) && prev<=l && l<r && r<=b && Math.abs(m)<1440);
        prev=r;
    }
}
// Brute-force per second. Only these integral test vectors are quantized.
function reference(rows) {
    const games = d.games.map(()=>0), days={};
    let total=0, unknown=0, conflict=0;
    const last=Math.max(0,...rows.map(row=>row[2]));
    for(let s=0; s<last; ++s) {
        const live=new Set(), dates=new Set();
        for (const [g,a,b,periods] of rows) {
            if(s<a || s>=b)continue;
            live.add(g);
            for (const [l,r,m] of periods) {
                if(l<=s && s<r)dates.add(iso(origin+1000*s+60000*m));
            }
        }
        if(!live.size)continue;
        ++total;
        for(const g of live)++games[g];
        if(!dates.size)++unknown;
        else if(dates.size>1)++conflict;
        else {
            const [date]=dates;
            days[date]=(days[date]||0)+1;
        }
    }
    return [rows.length,games,total,games.reduce((a,b)=>a+b,0)-total,days,unknown,conflict];
}
// Only the final formal projection is exercised here. The product must also
// create it by confirming and undoing actual archived encrypted fixtures.
function dashboard(rows) {
    const sessions=rows.map(([game,a,b,periods])=>({
        game, state:'Formal',counted:true,span:[micros(a),micros(b)],
        periods:periods.map(([l,r,m])=>[micros(l),micros(r),m]),
        versions:[{start:{utc:micros(a),offset:periods[0]?.[2]??null,source:4}}]
    }));
    const out=stats.query({games:d.games.map(name=>({name})),sessions,cutoff:micros(86400),offset:0});
    const days=Object.fromEntries([...out.days].map(([day,v])=>[iso(day*86400000),seconds(v)]));
    assert.equal(out.assigned+out.unknown+out.conflict,out.total);
    return [out.ids.size,out.byGame.map(seconds),seconds(out.total),seconds(out.duplicate),
        days,seconds(out.unknown),seconds(out.conflict)];
}
const expected={};
for (const {id,rows,expected:value} of d.cases) {
    assert.ok(!Object.hasOwn(expected,id) && new Set(rows).size===rows.length);
    const selected=rows.map(k=>{assert.ok(Object.hasOwn(d.sessions,k));return d.sessions[k];});
    assert.deepEqual(reference(selected),value,id+' independent reference');
    assert.deepEqual(dashboard(selected),value,id+' analytics.js');
    expected[id]=value;
}
assert.equal(d.cases.length,13);
const args=process.argv.slice(2);
if(args.length) {
    assert.ok(args.length===2 && args[0]==='--actual','Use no arguments or --actual <synthetic-results.json>');
    const actual=JSON.parse(fs.readFileSync(args[1],'utf8').replace(/^\uFEFF/,''));
    assert.deepEqual(actual,expected,'Synthetic product projection differs or is incomplete');
}
console.log('M10 vectors='+d.cases.length+' reference=ok analytics=ok product_projection='+
    (args.length?'matched':'not_supplied')+' (not end-to-end acceptance)');
