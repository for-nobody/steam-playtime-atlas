'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const Messages=require('../../src/messages.json');
const source=name=>fs.readFileSync(path.join(__dirname,'../../src/report',name),'utf8');
const api=vm.runInNewContext(source('i18n.js')+'\nI18n',{Messages,navigator:{languages:[]},document:{documentElement:{}}});
const units=[
    [' 小时',' 分',' 秒',' 秒',' 场',' 场'],
    [' 小時',' 分',' 秒',' 秒',' 場',' 場'],
    [' h',' min',' second',' seconds',' session',' sessions'],
    [' 時間',' 分',' 秒',' 秒',' 件',' 件']
];
for(const [i,[h,m,second,seconds,one,many]] of units.entries()){
    api.use(i);
    const {duration,sessions}=api;
    assert.equal(duration(null),Messages['ui.Unknown'][i]);
    assert.equal(duration('0',{sign:true}),'0'+seconds);
    assert.equal(duration(1000000n),'1'+second);
    assert.equal(duration('59000000'),'59'+seconds);
    assert.equal(duration('59999999'),'59.999999'+seconds);
    assert.equal(duration('3601000000'),'1'+h);
    assert.equal(duration('3601000000',{exact:true}),'1'+h+' 1'+second);
    assert.equal(duration(3601000000n,{sign:true}),'+1'+h+' 1'+second);
    assert.equal(duration(-3601000000n,{sign:true}),'−1'+h+' 1'+second);
    assert.equal(duration(-1n),'−0.000001'+seconds);
    assert.equal(duration(0n-15300000000n),'−4'+h+' 15'+m);
    assert.equal(duration('9007200000000001',{exact:true}),'2,502,000'+h+' 0.000001'+seconds);
    assert.deepEqual([0,1,2].map(sessions),['0'+many,'1'+one,'2'+many]);
    for(const group of ['sessions','counted','records','games','active','days','weeks']){
        for(const n of [0,1,2]){
            const actual=api.plural('count.'+group,n);
            assert(actual.includes(String(n)));
            assert(!actual.includes('{'));
        }
    }
    assert.throws(()=>sessions(-1));
    assert.throws(()=>sessions('1'));
}
for(const file of ['app.js','i18n.js','review.js','server/editor.js']){
    const code=source(file);
    for(const [,key] of code.matchAll(/\b(?:t|tr)\('([^']+)'\s*[,)]/g)){
        assert(Object.hasOwn(Messages,key),file+' '+key);
    }
    assert.doesNotMatch(code,/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]/u);
}
console.log('M11 shared durations, precision, signed differences, 4 locales, 7 counts x 0/1/2, catalog keys');
