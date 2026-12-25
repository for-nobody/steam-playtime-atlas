'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs');
const {pathToFileURL}=require('node:url');
const {chromium}=require('playwright');
const text=require('../../src/messages.json');
const {kind,url,file,explicit}=JSON.parse(fs.readFileSync(0,'utf8'));
const origin=new URL(url).origin;
const tags=['zh-CN','zh-TW','en-US','ja-JP'];
const card='dialog.review.batch-confirm';
const absent='.toggle-batch,.review-controls,.pick-session,.selection-count,.confirm-selected,.select-all';
const removed=[
    '批量管理','批次管理','Manage in bulk','一括管理',
    '选择已加载场次','選取已載入場次','Select loaded sessions','読み込んだ記録を選択',
    '选择全部筛选结果','選取所有篩選結果','Select all filtered results','絞り込み結果をすべて選択',
    '本游戏全部','本遊戲全部','This entire game','このゲームのすべて',
    '全部游戏的所有估算','所有遊戲的估算場次','All estimates across all games','すべてのゲームの推定セッション',
    '清除选择','清除選取','Clear selection','選択を解除',
    '预览影响','預覽影響','Preview changes','変更内容を確認'
];
const snapshot=()=>JSON.parse(fs.readFileSync(file,'utf8').match(/id="snapshot"[^>]*>(.*?)<\/script>/s)[1]);
const errors=[];
let phase=kind;
async function page(b,address,mode){
    const offline=mode==='offline';
    const p=await b.newPage({locale:'zh-CN',offline,hasTouch:true,reducedMotion:'reduce',
        viewport:{width:1240,height:850}});
    p.setDefaultTimeout(kind==='large'?60000:9000);
    const hits=[],chunks=[];
    const count=path=>hits.filter(x=>x===path).length;
    p.on('pageerror',()=>errors.push('pageerror'));
    p.on('request',r=>{
        const u=new URL(r.url());
        if(offline?u.protocol!=='file:'||r.resourceType()!=='document':u.origin!==origin)
            errors.push('unexpected request');
        if(r.method()!=='POST')return;
        hits.push(u.pathname);
        if(u.pathname==='/selection'){
            const {seq,total,items}=r.postDataJSON();
            chunks.push([seq,total,items.length]);
        }
    });
    await p.goto(address);
    await p.locator(offline?'.offline-label':'.edit-bar[data-mode='+mode+']').waitFor();
    const close=async()=>{
        if(!offline){
            await p.locator('.end-session').click();
            await p.locator('header').waitFor({state:'detached'});
            assert.equal(count('/close'),1);
        }else assert.deepEqual(hits,[]);
        await p.close();
    };
    return {p,count,chunks,close};
}
const nav=(p,n)=>p.locator('nav .nav-item').nth(n).click();
const number=(n,i)=>text[n===1?'count.sessions.one':'count.sessions.other'][i].replace('{count}',n.toLocaleString(tags[i]));
const label=(key,n,i=0)=>text[key][i].replace('{n}',number(n,i));
const by=(p,key)=>p.getByLabel(text[key][0],{exact:true});
async function noOldControls(p){
    assert.equal(await p.locator('.pick-page,.pick-game,.pick-all,.pick-filter,.review-preview').count(),0);
    const labels=await p.locator('button,summary,[role=button]').evaluateAll(nodes=>
        nodes.map(n=>(n.getAttribute('aria-label')||n.textContent).trim()));
    assert(!labels.some(name=>removed.includes(name)));
}
async function ordinary(p,i=0){
    await p.locator('.toggle-batch').waitFor();
    assert.equal(await p.locator('.toggle-batch').innerText(),text['batch.enter'][i]);
    assert.equal(await p.locator('.record-list input[type=checkbox],.review-controls,.selection-count,.archive-nav input[type=checkbox]').count(),0);
    await noOldControls(p);
}
async function selection(p,n,total,i=0){
    const all=p.getByRole('checkbox',{name:label('batch.all',total,i),exact:true});
    assert.deepEqual(await all.evaluate(e=>[e.type,e.checked,e.indeterminate]),['checkbox',n===total,n>0&&n<total]);
    assert.equal(await p.locator('.selection-count').innerText(),label('batch.selected',n,i));
    assert.equal(await p.locator('.confirm-selected').isDisabled(),n===0);
    assert.equal(await p.locator('.review-controls button').count(),2);
    assert.equal(await p.locator('.confirm-selected').innerText(),text['batch.next'][i]);
    assert.equal(await p.locator('.exit-batch').innerText(),text['ui.Cancel'][i]);
    assert.equal(await p.locator('.toggle-batch,.archive-nav input[type=checkbox],.session-toggle[aria-expanded=true]').count(),0);
}
async function enter(p,total){
    await ordinary(p);
    await p.locator('.toggle-batch').click();
    await selection(p,0,total);
    await noOldControls(p);
}
async function preview({p,count},seconds,n,{key=false,gate=false,i=0}={}){
    const before=count('/review');
    const response=p.waitForResponse(r=>r.url()===origin+'/review');
    // Hold the real preview until the disabled state has been observed.
    if(gate)await p.route('**/review',async r=>{
        if(!await p.locator(card+' .save-review').isDisabled())errors.push('premature save');
        await r.continue();
    },{times:1});
    const next=p.locator('.confirm-selected');
    if(key)await next.press('Enter');else await next.click();
    const res=await response;
    assert.equal(res.status(),200);
    const data=await res.json();
    assert.equal(BigInt(data.after.global)-BigInt(data.before.global),BigInt(seconds)*1000000n);
    await p.locator(card+' .save-review:enabled').waitFor();
    assert.equal(count('/review'),before+1);
    assert.equal(await p.locator(card+' .save-review').innerText(),text['batch.accept'][i]);
    assert((await p.locator(card).innerText()).includes(label('batch.question',n,i)));
    assert.equal(await p.locator(card+' .batch-crossing').count(),0);
    assert.equal(await p.locator(card+' input[type=checkbox],'+card+' textarea:visible').count(),0);
    await noOldControls(p);
}
async function cancel(p,escape=false){
    const cancelled=p.waitForResponse(r=>r.url()===origin+'/cancel');
    if(escape)await p.keyboard.press('Escape');
    else await p.locator(card+' .review-cancel').click();
    assert.equal((await cancelled).status(),200);
    await p.locator(card).waitFor({state:'detached'});
    await p.locator('.confirm-selected:focus').waitFor();
}
async function save({p,count},total){
    const before=count('/commit');
    await p.locator(card+' .save-review').click();
    await p.locator(card).waitFor({state:'detached'});
    await p.locator('.review-result').waitFor();
    assert.equal(count('/commit'),before+1);
    const data=snapshot();
    assert.deepEqual(data.batches.map(g=>g.members.length),total);
    assert.equal(data.sessions.filter(s=>s.versions.length===2&&s.counted).length,total.reduce((a,b)=>a+b));
}
async function twoDays(p){
    await by(p,'ui.Date').selectOption('custom');
    await by(p,'ui.StartDate').fill('2026-12-17');
    await by(p,'ui.EndDate').fill('2026-12-18');
}
async function switchScope(p,action,accept){
    const prompt=p.waitForEvent('dialog');
    p.once('dialog',d=>accept?d.accept():d.dismiss());
    await action();
    assert.equal((await prompt).type(),'confirm');
}
async function mixed(ctx){
    const {p,count}=ctx;
    const data=snapshot();
    assert.equal(data.sessions.length,7);
    assert.equal(data.sessions.filter(s=>s.open).length,1);
    assert.equal(data.sessions.filter(s=>s.eligibility==='ready').length,1);
    assert.equal(data.sessions.filter(s=>s.counted).length,1);
    const index=data.sessions.findIndex(s=>s.eligibility==='ready');
    await ordinary(p);
    await by(p,'ui.SessionStatus').selectOption('counted');
    assert.equal(await p.locator(absent).count(),0);
    await by(p,'ui.SessionStatus').selectOption('all');
    const row=p.locator('.session-toggle[data-row="'+index+'"]');
    await row.click();
    await p.locator('.accept-estimate').waitFor();
    await row.click();
    await enter(p,1);
    assert.equal(await p.locator('.session-toggle').count(),7);
    assert.equal(await p.locator('.pick-session').count(),1);
    await p.locator('.session').filter({has:row}).getByRole('checkbox').check();
    await selection(p,1,1);
    assert.equal(count('/begin'),0);
    await preview(ctx,75,1);
    await save(ctx,[1]);
    assert.equal(await p.locator(absent).count(),0);
}

async function daily(ctx){
    const {p,count}=ctx;
    const all=p.locator('.select-all'),rows=p.locator('.pick-session');
    const chosen=()=>p.locator('.pick-session:checked').evaluateAll(nodes=>nodes.map(n=>n.getAttribute('aria-label')).sort());
    await enter(p,18);
    assert.equal(await rows.count(),10);
    await rows.first().check();
    await rows.nth(3).check();
    await selection(p,2,18);
    await all.click();
    await selection(p,18,18);
    assert.equal((await chosen()).length,10);
    await all.click();
    await selection(p,0,18);
    assert.equal((await chosen()).length,0);
    await rows.nth(2).check();
    await p.locator('.exit-batch').click();
    await enter(p,18);
    assert.equal(count('/begin'),0);
    phase='daily order and paging';
    await rows.nth(1).check();
    await rows.nth(5).check();
    const original=await chosen();
    assert.equal(new Set(original).size,2);
    await p.locator('.game-search').fill('XXGame A');
    assert.equal(await p.locator('.archive-item').count(),2);
    await selection(p,2,18);
    await p.locator('.game-search').clear();
    await p.locator('.load-records').click();
    assert.deepEqual(await chosen(),original);
    await by(p,'ui.Sort').selectOption('old');
    await selection(p,2,18);
    await p.locator('.load-records').click();
    assert.deepEqual(await chosen(),original);
    assert.equal(await rows.count(),18);
    await all.click();
    await selection(p,18,18);
    assert.equal(new Set(await chosen()).size,18);
    phase='daily preview and cancel';
    await preview(ctx,1400*60,18,{gate:true});
    assert.match(await p.locator('.batch-summary').innerText(),/4 款.*23 小时 20 分/);
    const details=p.locator(card+' .batch-details');
    assert.equal(await details.evaluate(d=>d.open),false);
    await details.locator(':scope > summary').click();
    const members=await details.locator('.review-line').allInnerTexts();
    assert.equal(new Set(members).size,18);
    assert.deepEqual(['A','B','C','D'].map(game=>members.filter(m=>m.includes('XXGame '+game)).length),[6,5,4,3]);
    assert.match(members.join(' '),/2026-12-14/);
    assert.match(members.join(' '),/2026-12-20/);
    assert.match(await details.locator('.edit-preview').innerText(),/23 小时 20 分/);
    await cancel(p);
    await selection(p,18,18);
    await preview(ctx,1400*60,18);
    await cancel(p,true);
    await selection(p,18,18);
    await p.keyboard.press('Escape');
    await p.locator('.toggle-batch:focus').waitFor();
    await enter(p,18);
    phase='daily date and game';
    await twoDays(p);
    await selection(p,0,6);
    await all.check();
    await preview(ctx,465*60,6);
    await cancel(p);
    const game=()=>p.getByRole('button',{name:'XXGame A',exact:true}).click();
    await switchScope(p,game,false);
    await selection(p,6,6);
    await switchScope(p,game,true);
    await selection(p,0,2);
    assert.equal((await chosen()).length,0);
    await all.check();
    await preview(ctx,225*60,2);
    await cancel(p);
    await switchScope(p,()=>by(p,'ui.SessionStatus').selectOption('counted'),true);
    assert.equal(await p.locator(absent).count(),0);
    assert.equal(count('/commit'),0);
    assert.deepEqual(snapshot().batches,[]);
    assert(snapshot().sessions.every(s=>!s.counted&&s.versions.length===1));
}
async function short(ctx){
    const {p}=ctx;
    await twoDays(p);
    await enter(p,6);
    await p.locator('.select-all').check();
    await preview(ctx,465,6);
    await cancel(p);
    await p.locator('.record-filters summary').click();
    const change=()=>by(p,'ui.HideShortSessions').selectOption('60');
    await switchScope(p,change,false);
    await selection(p,6,6);
    assert.equal(await by(p,'ui.HideShortSessions').inputValue(),'0');
    await switchScope(p,change,true);
    await selection(p,0,4);
    assert.equal(await p.locator('.session-toggle').count(),10);
    assert.equal(await p.locator('.pick-session').count(),1);
    await p.locator('.select-all').check();
    await selection(p,4,4);
    await preview(ctx,390,4);
    assert.match(await p.locator('.batch-summary').innerText(),/6 分.*30 秒/);
    await save(ctx,[4]);
    assert.equal(await p.locator(absent).count(),0);
    await by(p,'ui.HideShortSessions').selectOption('0');
    await enter(p,2);
}
async function large(ctx){
    const {p,chunks,count}=ctx;
    await enter(p,10001);
    await p.locator('.select-all').check();
    await selection(p,10001,10001);
    assert.match(await p.locator('.batch-limit').innerText(),/10,000.*1 场/);
    await preview(ctx,10000*60,10000);
    assert.match(await p.locator(card+' .batch-limit').innerText(),/10,000.*1 场/);
    assert.deepEqual(chunks,Array.from({length:53},(_,i)=>[192*i,10000,i===52?16:192]));
    assert.equal(count('/commit'),0);
    await save(ctx,[10000]);
    await selection(p,1,1);
    assert.equal(count('/review'),1);
    assert.equal(count('/commit'),1);
    await preview(ctx,60,1);
    assert.equal(chunks.length,54);
    assert.deepEqual(chunks.at(-1),[0,1,1]);
    await save(ctx,[10000,1]);
    assert.equal(await p.locator(absent).count(),0);
    assert(snapshot().sessions.every(s=>s.counted&&s.versions.length===2));
}

async function fits(p){
    assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1&&
        [...document.querySelectorAll('dialog[open],.review-controls')].every(n=>n.scrollWidth<=n.clientWidth+1)));
}
async function locales(b,ctx){
    const {p}=ctx;
    await p.locator('.start-review:enabled').waitFor();
    await p.setViewportSize({width:360,height:740});
    for(let i=0;i<4;i++){
        phase='guide '+tags[i];
        await p.locator('select.language').selectOption(String(i+1));
        assert.equal(await p.locator('html').getAttribute('lang'),tags[i]);
        assert.equal(await p.locator('nav,.toggle-batch,.review-controls,.confirm-selected').count(),0);
        await noOldControls(p);
        await fits(p);
    }
    assert.equal(ctx.count('/review'),1);
    await p.locator('.later-review').click();
    await p.locator('.edit-bar[data-mode=browse]').waitFor();
    const edit=await page(b,explicit,'explicit');
    const copy=await page(b,pathToFileURL(file).href,'offline');
    for(const [mode,view] of [['browse',ctx],['explicit',edit],['offline',copy]]){
        const {p,count}=view;
        // Reflow a 720 x 1280 surface to 360 x 640 CSS pixels at 200%.
        const cdp=await p.context().newCDPSession(p);
        await cdp.send('Emulation.setDeviceMetricsOverride',{width:360,height:640,deviceScaleFactor:2,mobile:false});
        assert.deepEqual(await p.evaluate(()=>[innerWidth,devicePixelRatio]),[360,2]);
        for(let i=0;i<4;i++){
            phase=mode+' '+tags[i];
            await nav(p,3);
            await p.locator('select.language').selectOption(String(i+1));
            assert.equal(await p.locator('html').getAttribute('lang'),tags[i]);
            await nav(p,2);
            await fits(p);
            await noOldControls(p);
            if(mode==='offline'){
                assert.equal(await p.locator(absent+',.edit-bar,.edit-strong').count(),0);
                await p.locator('.session-toggle').first().tap();
                await p.getByText(text['ui.HowToEdit'][i],{exact:true}).first().waitFor();
                assert.equal(await p.locator('.accept-estimate').count(),0);
                continue;
            }
            const touch=mode==='explicit';
            await ordinary(p,i);
            const activate=(s,key)=>touch?p.locator(s).tap():p.locator(s).press(key);
            await activate('.toggle-batch','Enter');
            await selection(p,0,18,i);
            const row=p.getByRole('checkbox',{name:/XXGame [A-D].*2026-12-20.*\d\d:\d\d/}).first();
            if(touch)await row.tap();else{
                await p.locator('.select-all:focus').waitFor();
                await row.press('Space');
                assert(await row.evaluate(n=>n===document.activeElement));
            }
            await selection(p,1,18,i);
            await activate('.select-all','Space');
            await selection(p,18,18,i);
            await noOldControls(p);
            await fits(p);
            await preview(view,1400*60,18,{key:!touch,i});
            const details=p.locator(card+' .batch-details > summary');
            assert.equal(await details.innerText(),text['ui.ViewDetails'][i]);
            await fits(p);
            if(touch)await details.tap();else await details.press('Enter');
            await p.locator(card+' .review-line').first().waitFor();
            await fits(p);
            assert.doesNotMatch(await p.locator('body').innerText(),/This message is unavailable|undefined|\b(?:batch|scope)\.[a-z]/);
            await cancel(p,!touch);
            await selection(p,18,18,i);
            await activate('.exit-batch','Enter');
            await ordinary(p,i);
        }
        assert.equal(count('/commit'),0);
        if(mode!=='browse')await view.close();
    }
}
(async()=>{
    const b=await chromium.launch({channel:'msedge',args:['--disable-background-networking','--disable-sync','--disable-component-update']});
    try{
        const ctx=await page(b,url,kind==='locales'?'guide':'browse');
        if(kind==='locales')await locales(b,ctx);
        else{
            await nav(ctx.p,2);
            await ({mixed,daily,short,large})[kind](ctx);
        }
        await ctx.close();
        assert.deepEqual(errors,[]);
        console.log('M11 batch '+kind+' ok');
    }finally{await b.close();}
})().catch(e=>{
    const line=e.stack?.match(/m11-batch\.cjs:(\d+):/)?.[1];
    console.error('M11 batch failed',phase,e.name,line);
    process.exitCode=1;
});
