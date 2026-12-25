'use strict';
const assert=require('node:assert/strict'),{chromium}=require('playwright');
const catalog=require('../../src/messages.json');
const fs=require('node:fs');
(async()=>{
    const {url,kind,lang,file}=JSON.parse(fs.readFileSync(0,'utf8'));
    const b=await chromium.launch({channel:'msedge',args:['--disable-background-networking','--disable-sync','--disable-component-update']});
    try{
        const p=await b.newPage({locale:'en-US',viewport:{width:1000,height:850},reducedMotion:'reduce'});
        const find=s=>p.locator(s).first(),click=sel=>find(sel).click();
        p.setDefaultTimeout(7500);
        const hits=[];
        p.on('request',r=>{if(r.method()==='POST')hits.push(new URL(r.url()).pathname);});
        const start=Date.now();await p.goto(url);
        await find('.start-review').waitFor();
        const origin=new URL(url).origin;
        if(kind==='full')console.error('S13 guide language='+lang+' ready_ms='+(Date.now()-start));
        assert.equal(p.url(),origin+'/');
        await p.evaluate(()=>window.identity=17);
        await find('select.language').selectOption(String(lang));
        assert.equal(await p.locator('html').getAttribute('lang'),['zh-CN','zh-TW','en-US','ja-JP'][lang-1]);
        if(kind==='full'){
            assert((await find('.guide-card').innerText()).includes(catalog['wizard.found.other'][lang-1].replace('{count}',3)));
            assert.match(await find('.guide-net').innerText(),/1/);
            assert.match(await find('.guide-card').innerText(),/2[\s\S]*4/);
        }
        if(kind==='later')await click('.later-review');
        else if(kind==='off')await click('.edit-bar .link');
        else if(kind==='close'){await p.close();return;}
        else{
            await click('.start-review');
            if(kind==='partial')await click('.pick-session');
            else await click('.pick-filter');
            const n=kind==='partial'?1:kind==='resume'?2:3;
            assert.match(await find('.selection-count').innerText(),new RegExp(' '+n+'$'));
            await click('.review-preview');
            // A zero-length row has no calendar bar. Positive spans offer their recorded offset.
            if(kind!=='partial')assert.equal(await find('.review-basis').inputValue(),'1');
            await click('.preview-review');await find('.save-review').waitFor();
            if(kind==='full')assert.match(await find('.edit-preview').innerText(),/3600[\s\S]*7200/);
            assert(!hits.includes('/commit'));
            await click('.save-review');await find('.review-result').waitFor();
            if(kind==='full')assert.match(await find('.review-result').innerText(),/3600|1\s*(h|小时|小時|時間)/);
            assert.equal(hits.filter(s=>s==='/commit').length,1);
            await click('.finish-guide');
        }
        await find('.edit-bar').waitFor({state:'detached'});
        assert.equal(await p.evaluate(()=>window.identity),17);
        assert.equal(await p.locator('.hero').count(),1);
        assert.equal(p.context().pages().length,1);
        assert.equal(hits.filter(s=>s==='/exchange').length,1);
        assert.equal(hits.filter(s=>s==='/guide').length,1);
        if(['full','resume'].includes(kind)){
            assert.match(await find('.guide-total').innerText(),/2/);
            assert.equal(await p.locator('.timeline .piece').count(),4);
            assert.equal(await p.locator('.rank-item').count(),2);
            assert.equal(await p.locator('.fill-calendar').count(),0);
            assert.match(await find('.timeline .piece').getAttribute('aria-label'),/2024-06-10/);
            assert.equal(await find('[data-day="2024-06-11"]').getAttribute('data-micros'),'3600000000');
            await find('.week-selector').selectOption({index:0});
            await click('.recent-week');
            assert.equal(await p.locator('.timeline .piece').count(),4);
            const data=JSON.parse(fs.readFileSync(file,'utf8').match(/id="snapshot"[^>]*>(.*?)<\/script>/s)[1]);
            assert.equal(data.sessions.filter(s=>s.counted).length,4);
            assert.equal(data.sessions.reduce((a,s)=>a+s.versions.length-1,0),3);
        }
    }finally{await b.close();}
})().catch(e=>{console.error(e.stack?.replace(/https?:\S+/g,'[local]').slice(0,430));process.exitCode=1;});
