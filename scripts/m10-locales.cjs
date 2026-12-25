'use strict';
const fs=require('node:fs'),assert=require('node:assert/strict'),vm=require('node:vm');
const raw=fs.readFileSync('src/messages.json','utf8');
function validate(source){
    const dict=JSON.parse(source);
    const keys=[...source.matchAll(/("(?:\\.|[^"\\])*")\s*:/gu)].map(m=>JSON.parse(m[1]));
    assert.deepEqual(keys,Object.keys(dict),'duplicate or invalid key');
    assert(!/[<>]|[\u2028\u2029]/.test(source));
    for(const [key,row] of Object.entries(dict)){
        assert(Array.isArray(row)&&row.length===4,key);
        const fields=row.map(s=>{
            assert(typeof s==='string'&&s.trim(),key);
            assert(!/[{}]/.test(s.replace(/\{\w+\}/g,'')),key);
            return (s.match(/\{\w+\}/g)||[]).sort().join();
        });
        assert.equal(new Set(fields).size,1,key);
        if(/\.(one|other)$/.test(key)){
            assert(fields[0].includes('{count}'),key);
            for(const suffix of ['one','other'])assert(Object.hasOwn(dict,key.replace(/\.\w+$/,'.'+suffix)),key);
        }
    }
    return dict;
}
const dict=validate(raw);
for(const mutate of [s=>s.replace('{','{"settings.title":[],'),
    s=>s.replace(/"设置"/,'""'),s=>s.replace('{duration}','{other}'),
    s=>s.replace('batch.confirm.one','changed'),s=>s.replace(',"','"').replace(/, "Settings"/,'')])
    assert.throws(()=>validate(mutate(raw)));
const api=vm.runInNewContext(fs.readFileSync('src/report/i18n.js','utf8')+'\nI18n',
    {Messages:dict,navigator:{languages:[]},document:{documentElement:{}}});
for(let i=0;i<4;i++){
    assert.equal(api.resolve(i+1,['de','en-GB']),i);
    api.use(i);
    for(const n of [0,1,2])assert(api.plural('batch.confirm',n).includes(String(n)));
    assert(api.t('wizard.net',{duration:'{count} 👾 </script>'}).includes('{count} 👾 </script>'));
    assert.throws(()=>api.plural('batch.confirm','1'));
    assert.match(api.t('invalid'),/unavailable/);
}
for(const [tags,i] of [[['zh'],0],[['zh-SG'],0],[['ZH_hans_HK'],0],[['zh-hant-cn'],1],
    [['zh-mo'],1],[['de','zh-HK-u-nu-latn'],1],[['en-AU'],2],[['bad--lang','ja'],3],[[],2]])
    assert.equal(api.resolve(0,tags),i);
console.log('M10 catalog='+Object.keys(dict).length+' locales=4 negatives=5 plural=0/1/2');
