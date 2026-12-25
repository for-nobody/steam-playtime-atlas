'use strict';
const {chromium}=require('playwright');
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const {pathToFileURL}=require('node:url');
(async()=>{
    const dir=process.argv[2],name=path.join(dir,'dashboard.html');
    const source=fs.readFileSync(name,'utf8').replace(/(<script id="snapshot" type="application\/json">)([^<]+)/,(_,prefix,s)=>{
        const data=JSON.parse(s),rows=data.sessions;
        rows[0].counted=false;
        rows[0].versions.at(-1).excluded=true;
        rows[1].counted=false;
        rows[1].versions.at(-1).start.source=3;
        rows[1].state='Estimated';
        const zero=rows[2];
        zero.span[1]=zero.span[0];zero.periods=[];
        return prefix+JSON.stringify(data).replaceAll('<','\\u003c');
    });
    const fixture=path.join(dir,'state.html');
    fs.writeFileSync(fixture,source);
    const browser=await chromium.launch({channel:'msedge',args:['--disable-background-networking','--disable-sync']});
    try{
        const p=await browser.newPage({offline:true,reducedMotion:'reduce',locale:'zh-CN'});
        p.setDefaultTimeout(4000);
        async function inspect(file){
            await p.goto(pathToFileURL(file).href);
            const tiles=await p.locator('.tile[data-day]').evaluateAll(t=>t.map(x=>[x.dataset.day,x.dataset.micros,x.className]));
            assert.equal(tiles.length,365);
            await p.locator('nav button').nth(2).click();
            const result=[];
            for(const filter of ['all','live','pending','excluded','uncounted','counted']){
                await p.locator('select:has(option[value=uncounted])').selectOption(filter);
                result.push(await p.locator('[data-row]').evaluateAll(t=>t.map(x=>x.dataset.row)));
            }
            return {tiles,result};
        }
        const a=await inspect(fixture);
        assert.equal(a.result[3].length,1);
        const changed=path.join(dir,'renamed.html');
        fs.writeFileSync(changed,source.replaceAll('已排除','EX').replaceAll('暂计','LIVE').replaceAll('无覆盖依据','ABSENT').replaceAll('估算','EST').replaceAll('0 秒','ZERO'));
        const b=await inspect(changed);
        assert.deepEqual(b,a);
        console.log('M10 language-independent tiles=365 filters=6',a.result.map(x=>x.length));
    }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
