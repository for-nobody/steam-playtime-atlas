'use strict';
const {chromium}=require('playwright');
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const {pathToFileURL}=require('node:url');
const catalog=require('../../src/messages.json');
async function sessionBrowser(browser,dir,source){
    const file=path.join(dir,'record-states.html');
    const variant=source.replace(/(<script id="snapshot" type="application\/json">)([^<]+)/,(_,tag,json)=>{
        const d=JSON.parse(json);
        const clean=d.sessions[326];
        d.games=Array.from({length:240},(_,n)=>({name:'XXGame '+n,excluded:false}));
        const pair=(game,a,b)=>{
            const s=structuredClone(clean),v=s.versions[0];
            const point=local=>({...v.start,local:local+':00.000000',offset:600,utc:String(BigInt(Date.parse(local+':00+10:00'))*1000n)});
            v.start=point(a);v.end=point(b);s.game=game;
            s.span=[v.start.utc,v.end.utc];s.periods=[[...s.span,600]];
            return s;
        };
        // One cross-midnight interval, overlap, one unallocated session
        // and a confirmation followed by calendar, exclusion and undo.
        const a=pair(0,'2032-03-26T23:00','2032-03-27T00:30');
        const b=pair(1,'2032-03-26T23:45','2032-03-27T01:00');
        const gap=pair(2,'2032-03-22T19:00','2032-03-22T20:00');
        gap.periods=[];
        const review=pair(3,'2032-03-01T12:00','2032-03-01T12:10');
        const v=structuredClone(review.versions[0]);review.versions[0].start.source=3;
        for(const [i,action] of [1,1,4,2].entries())
            review.versions.push({...v,action,modified:d.cutoff,excluded:i===2,reason:i===3?' ':null});
        d.batches=[1,2].map(action=>({action,modified:d.cutoff,reverses:null,members:[[3,action,1]]}));
        d.sessions=[a,b,gap,review];
        return tag+JSON.stringify(d).replaceAll('<','\\u003c');
    });
    fs.writeFileSync(file,variant);
    const p=await browser.newPage({offline:true,locale:'zh-CN',hasTouch:true,viewport:{width:360,height:800},reducedMotion:'reduce'});
    p.setDefaultTimeout(5000);
    const rows=p.locator('.session-toggle'),summary=p.locator('.record-scope');
    const ids=()=>rows.evaluateAll(nodes=>nodes.map(e=>Number(e.dataset.row)));
    const button=name=>p.getByRole('button',{name,exact:true});
    const filter=(label,value)=>p.getByLabel(label,{exact:true}).selectOption(value);
    await p.goto(pathToFileURL(file).href);
    await button('场次记录').tap();
    assert.equal(await p.locator('.archive-item:visible').count(),0);
    assert((await rows.first().boundingBox()).y<700);
    assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
    await p.locator('.record-hint button').tap();
    await p.locator('.game-picker').tap();
    await p.getByLabel('搜索游戏').fill('XXGame 239');
    assert.equal(await p.locator('.archive-item:visible').count(),2);
    assert.deepEqual(await ids(),[1,0,2,3]);
    await p.locator('.game-picker').tap();
    await rows.first().tap();
    assert.equal(await rows.first().getAttribute('aria-expanded'),'true');
    await button('概览').tap();await button('场次记录').tap();
    assert.equal(await p.locator('.record-hint').count(),0);
    await filter('日期','7');
    assert.match(await summary.innerText(),/2 小时[\s\S]*2032-03-22 – 2032-03-28/);
    assert.deepEqual(await ids(),[1,0]);
    await filter('日期','30');assert.deepEqual(await ids(),[1,0,3]);
    await filter('日期','day');
    await p.getByLabel('按日定位',{exact:true}).fill('2032-03-27');
    assert.deepEqual(await ids(),[1,0]);
    assert.match(await summary.innerText(),/1 小时/);
    assert.match(await rows.last().innerText(),/1 小时 30 分[\s\S]*范围内 30 分/);
    await button('清除筛选').tap();
    await filter('列表状态','undated');assert.deepEqual(await ids(),[2]);
    assert.match(await summary.innerText(),/1 小时/);
    await filter('列表状态','revised');assert.deepEqual(await ids(),[]);
    await button('清除筛选').tap();
    await rows.last().press('Enter');
    await p.getByText('高级 · 时间与依据',{exact:true}).click();
    await p.getByText('查看历史修改',{exact:true}).click();
    assert.equal(await p.locator('.revision').count(),5);
    assert.match(await p.locator('.expanded').innerText(),/用户确认估算[\s\S]*补充或更正分日[\s\S]*调整排除[\s\S]*撤销/);
    assert.equal(await p.locator('.reason,.edit-strong,form').count(),0);
    await p.getByText('更多筛选',{exact:true}).click();
    await filter('时间来源','3');assert.deepEqual(await ids(),[]);
    await p.getByLabel('仅显示可直接确认').check();
    await button('清除筛选').tap();
    assert.deepEqual(await ids(),[1,0,2,3]);
    assert.equal(await p.getByLabel('仅显示可直接确认').isChecked(),false);
    await p.reload();await button('场次记录').tap();
    await p.locator('html.restoring').waitFor({state:'detached'});
    assert.equal(await p.locator('.record-hint').count(),0);
    await p.close();
    console.log('M11 records 240 games, D2 day slices, 5 versions, source, clear, touch and one-time tip');
}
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
            await p.locator('nav').getByRole('button',{name:catalog['ui.Sessions'][0]}).click();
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
        await p.setViewportSize({width:360,height:800});
        await p.goto(pathToFileURL(fixture).href);
        let language=0;
        const nav=key=>p.locator('nav').getByRole('button',{name:catalog[key][language],exact:true}).click();
        for(const [i,tag] of ['zh-CN','zh-TW','en-US','ja-JP'].entries()){
            assert.equal(await p.locator('select.language').count(),0);
            await nav('ui.Settings');
            assert.equal(await p.locator('select.language').count(),1);
            const picker=p.getByRole('combobox',{name:catalog['settings.language'][language],exact:true});
            assert.deepEqual(await picker.locator('option').allTextContents(),[catalog['settings.system'][language],...catalog['language.name']]);
            await picker.focus();
            await picker.selectOption(String(i+1));
            language=i;
            assert.equal(await p.locator('html').getAttribute('lang'),tag);
            assert.equal(await p.locator('select.language:focus').count(),1);
            assert.equal(await p.locator('footer .report-mode').innerText(),catalog['mode.offline'][i]);
            assert((await p.locator('header .privacy').innerText()).includes(catalog['ui.PrivateReportUnencrypted'][i]));
            assert.doesNotMatch(await p.locator('body').innerText(),/--dashboard|\bv\d+|This message is unavailable\./);
            assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
            await nav('ui.Overview');
            assert.deepEqual(await p.locator('.tile[data-day]').evaluateAll(t=>t.map(x=>[x.dataset.day,x.dataset.micros,x.className])),a.tiles);
            await nav('ui.Sessions');
            const status=p.getByRole('combobox',{name:catalog['ui.SessionStatus'][i]});
            await status.selectOption('excluded');
            assert.deepEqual(await p.locator('[data-row]').evaluateAll(t=>t.map(x=>x.dataset.row)),a.result[3]);
            assert((await p.locator('.session-toggle').innerText()).includes(catalog['ui.Excluded'][i]));
            await nav('ui.Overview');
        }
        console.log('M11 single picker, keyboard focus, localized modes and state, 4 locales x 360 CSS px');
        await sessionBrowser(browser,dir,source);
    }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
