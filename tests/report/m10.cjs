'use strict';
const {chromium}=require('playwright'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url'),fs=require('node:fs');
const lines=require('node:readline').createInterface({input:process.stdin})[Symbol.asyncIterator]();
const next=async()=> (await lines.next()).value;
async function ask(s){process.stdout.write(s+'\n');return next();}
const mode=process.argv[2];
let origin;
async function api(path,body={},auth,code=200){
    const headers={Origin:origin,'Content-Type':'application/json'};
    if(auth){headers.Authorization='Bearer '+auth.token;headers['X-Atlas-CSRF']=auth.csrf;}
    // An oversized request is rejected from its header. Sending the full body can
    // cause a TCP reset before the client receives the server's 413.
    if(code===413){
        const http=require('node:http');
        await new Promise((resolve,reject)=>{
            const req=http.request(origin+'/'+path,{method:'POST',headers:{...headers,'Content-Length':Buffer.byteLength(JSON.stringify(body))}},
                res=>{res.resume();if(res.statusCode===413)resolve();else reject(Error('body limit'));});
            req.on('error',reject);req.flushHeaders();
        });
        return;
    }
    const r=await fetch(origin+'/'+path,{method:'POST',headers,body:JSON.stringify(body)}).catch(e=>{throw Error(path+' '+e.cause?.code);});
    assert.equal(r.status,code,path+' expected '+code+' got '+r.status);
    const data=await r.json();
    if(r.status!==200)assert(!JSON.stringify(data).includes('XXGame'));
    return data;
}
const exchange=url=>api('exchange',{launch:new URL(url).hash.slice(1)});
const pair=p=>({preview:p.preview,request:p.request});
async function chunks(tab,items,step=192){
    for(let seq=0;seq<items.length;seq+=step){
        const {received}=await api('selection',{seq,total:items.length,items:items.slice(seq,seq+step)},tab);
        assert.equal(received,Math.min(seq+step,items.length));
    }
}
async function scale(url){
    const a=await exchange(url),b=await exchange(await ask('open'));
    let data=await api('snapshot',{},a);
    await api('snapshot',{},b);
    const first=[data.sessions[0].handle,'0',1];
    await api('selection',{seq:0,total:1,items:[first]},b,403);
    await api('selection',{seq:0,total:2,items:[first,first]},a,400);
    await api('selection',{seq:0,total:1,items:[first],sum:1},a,400);
    await api('selection',{seq:0,total:11000,items:[first]},a,400);
    await api('selection',{seq:0,total:2048,items:Array(2048).fill(first)},a,413);
    await api('review',{action:'confirm'},a,400);
    for(const step of [1,2]){
        const items=data.sessions.filter((_,i)=>i%step===0).map(x=>[x.handle,x.parent,1]);
        await chunks(a,items);
        const p=await api('review',{action:'confirm'},a);
        assert.equal(p.after.global,String(122880000000/step));
        assert.equal(p.after.games[0],'61440000000');
        await api('commit',pair(p),b,403);
        const save=await api('commit',pair(p),a);
        assert.equal(save.status,'saved');
        assert.equal((await api('result',pair(p),a)).object,save.object);
        await api('commit',pair(p),a);
        const u=await api('review',{action:'undo',group:Number(save.object)-1},a);
        assert.equal(u.after.global,'0');
        await api('commit',pair(u),a);
        data=await api('snapshot',{},a);
        assert(data.sessions.every((x,i)=>Number(x.parent)===(step===1||i%2?2:4)));
    }
    for(const n of [191,192,193]){
        const items=data.sessions.slice(0,n).map(x=>[x.handle,x.parent,1]);
        await chunks(a,items);
        const p=await api('review',{action:'confirm'},a);
        assert.equal(p.after.global,String(60000000*n));
        const save=await api('commit',pair(p),a);
        const u=await api('review',{action:'undo',group:Number(save.object)-1},a);
        assert.equal(u.after.global,'0');
        await api('commit',pair(u),a);
        const next=await api('snapshot',{},a);
        assert(next.sessions.every((s,i)=>Number(s.parent)===Number(data.sessions[i].parent)+(i<n?2:0)));
        data=next;
    }
    await api('close',{},a);await api('close',{},b);
}
async function concurrent(p){
    const click=s=>p.locator(s).first().click();
    const preview=async()=>{
        await click('.confirm-selected');
        await p.locator('.save-review:enabled').waitFor();
        return p.locator('.batch-summary').innerText();
    };
    const save=async()=>{
        await click('.save-review');await p.locator('.review').waitFor({state:'detached'});
    };
    const undo=async()=>{await p.locator('.review-result button').nth(2).click();await save();};
    await p.locator('select:has(option[value=custom])').selectOption('custom');
    for(const field of await p.locator('.record-filters input[type=date]').all())await field.fill('2032-06-10');
    await click('.select-all');
    assert.match(await p.locator('.selection-count').innerText(),/2 场/);
    assert.match(await preview(),/1 小时/);
    assert.match(await p.locator('.batch-crossing').innerText(),/2 场/);
    await click('.review-cancel');
    await p.locator('.record-filters input[type=date]').last().fill('2032-06-11');
    // Delay a genuine two-member response until the player has closed the
    // card and is checking Z alone. A late response must never enable Z.
    await click('.pick-session[data-row="1"]');await click('.pick-session[data-row="2"]');
    const pending=Promise.withResolvers(),release=Promise.withResolvers();
    await p.route('**/review',async route=>{
        const response=await route.fetch();
        pending.resolve();
        await release.promise;
        await route.fulfill({response});
    },{times:1});
    await click('.confirm-selected');await pending.promise;
    assert(await p.locator('.save-review').isDisabled());
    await click('.review-cancel');await click('.select-all');await click('.select-all');
    await click('.pick-session[data-row="3"]');
    const late=p.waitForResponse(r=>r.url()===origin+'/review');
    await click('.confirm-selected');release.resolve();await late;
    await p.locator('.save-review:enabled').waitFor();
    assert.match(await p.locator('.batch-summary').innerText(),/累计游玩时长不变/);
    await click('.review-cancel');
    assert.match(await preview(),/累计游玩时长不变/);
    assert.equal(await p.locator('.batch-crossing').count(),0);
    await save();assert.equal(await ask('revisions'),'1');
    await undo();assert.equal(await ask('revisions'),'2');
    await click('.toggle-batch');await click('.select-all');
    // A transient preview failure must leave all three selected and never enable a write.
    await p.route('**/review',route=>route.abort(),{times:1});
    await click('.confirm-selected');await p.locator('.retry-review').waitFor();
    assert.equal(await p.locator('.batch-summary').textContent(),'');
    assert(await p.locator('.save-review').isDisabled());
    await click('.retry-review');await p.locator('.save-review:enabled').waitFor();
    assert.match(await p.locator('.batch-summary').innerText(),/1 小时/);
    assert.equal(await p.locator('.batch-crossing').count(),0);
    await ask('concurrent');await click('.save-review');await p.locator('.retry-review').waitFor();
    assert(await p.locator('.save-review').isDisabled());
    assert.equal(await ask('revisions'),'2');
    await click('.retry-review');await p.locator('.review').waitFor({state:'detached'});
    assert.match(await p.locator('.selection-count').innerText(),/3 场/);
    assert.match(await preview(),/45 分/);
    let commits=0;
    p.on('request',r=>{if(r.url()===origin+'/commit')commits++;});
    await p.locator('.save-review').evaluate(b=>{b.click();b.click();});
    await p.locator('.review').waitFor({state:'detached'});
    assert.equal(commits,1);
    assert.equal(await ask('revisions'),'5');
    assert.equal(await p.locator('.toggle-batch').count(),0);
    await undo();assert.equal(await ask('revisions'),'8');
    await click('.toggle-batch');await click('.select-all');
    await ask('new');
    await p.getByRole('button',{name:require('../../src/messages.json')['ui.RefreshRecords'][0],exact:true}).click();
    await p.locator('.pick-session').nth(3).waitFor();
    assert.equal(await p.locator('.pick-session:checked').count(),3);
    assert(await p.locator('.select-all').evaluate(e=>e.indeterminate));
    await click('.exit-batch');
    assert.equal(await p.locator('.toggle-batch').count(),1);
    console.error('M11J1 Q2 crossing=2 zero=0 Q3 stale=0 net=2700 revisions=8');
}
async function matrix(p,file){
    const click=s=>p.locator(s).first().click();
    const records=async()=>{
        await p.locator('nav button').nth(2).click();
        await p.locator('select:has(option[value=estimated])').selectOption('estimated');
        assert.equal(await p.locator('.review-controls,.pick-session').count(),0);
        await click('.toggle-batch');
    };
    await records();
    if(mode==='calendar'){
        const overview=async()=>p.locator('nav button').first().click();
        const save=async()=>{
            await click('.save-review');
            await p.locator('dialog').waitFor({state:'detached'});
            await p.locator('.review-result').waitFor();
        };
        const undo=async()=>{await p.locator('.review-result button').nth(2).click();await save();};
        const checkBars=async page=>{
            await page.locator('.hero').waitFor();
            assert.match(await page.locator('.hero .value').innerText(),/2 小时/);
            assert.equal(await page.locator('.timeline .piece').count(),4);
            assert.deepEqual(await page.locator('.rank-item strong').allTextContents(),['1 小时 30 分','1 小时 15 分']);
            for(const day of ['2032-06-10','2032-06-11']){
                assert.equal(await page.locator('[data-day="'+day+'"]').getAttribute('data-micros'),'3600000000');
            }
            assert.equal(await page.locator('.allocation').count(),0);
        };
        const exportData=()=>JSON.parse(fs.readFileSync(file,'utf8').match(/id="snapshot"[^>]*>(.*?)<\/script>/s)[1]);
        const offline=async()=>{
            await ask('rebuild');
            const page=await p.context().browser().newPage({locale:'zh-CN',offline:true,timezoneId:'America/New_York'});
            await page.goto(pathToFileURL(file).href);
            assert.equal(await page.locator('.fill-calendar').count(),0);
            return page;
        };
        await click('.select-all');await click('.confirm-selected');await click('.batch-details>summary');
        assert.equal(await p.locator('.review-basis').inputValue(),'2');
        assert.match(await p.locator('.review-basis option:checked').innerText(),/E\. Australia Standard Time/);
        await save();
        assert.match(await p.locator('.review-result').innerText(),/未分日 0 秒/);
        await click('.review-days');
        assert.equal(await p.locator('.day-tracks .lane:not(.union) .piece').count(),2);
        await overview();await checkBars(p);
        await click('.rank-item');
        assert.equal(await p.locator('.times .piece').count(),2);
        await undo();

        // Simulate the previous preview's total-only records and open a new editor.
        await records();await click('.select-all');await click('.confirm-selected');await click('.batch-details>summary');
        await p.locator('.review-basis').selectOption('0');
        await p.locator('.save-review:enabled').waitFor();
        assert.match(await p.locator('.calendar-choice').innerText(),/仅计入总时长/);
        await save();
        const old=exportData().sessions.map(s=>s.versions.at(-1));
        // Single-session date allocation uses a single scrolling surface and a
        // reachable action bar, including when the viewport is shorter than the form.
        await p.locator('select:has(option[value=estimated])').selectOption('all');
        await click('.session-toggle');await click('.expanded details:has(.calendar-basis)>summary');
        await click('.calendar-basis');await p.locator('.review .save-review:enabled').waitFor();
        for(const width of [860,360]){
            await p.setViewportSize({width,height:540});
            const panel=p.locator('dialog.review');
            const fits=await panel.evaluate(d=>{
                const inside=e=>e.left>0&&e.right<innerWidth&&e.top>=0&&e.bottom<=innerHeight;
                const body=d.querySelector('.review-body'),box=d.getBoundingClientRect();
                const heading=d.querySelector('h2').getBoundingClientRect();
                const actions=d.querySelector('.edit-actions').getBoundingClientRect();
                body.scrollTop=body.scrollHeight;
                const ok=inside(box)&&heading.left>=box.left+10&&heading.top>=box.top+10&&
                    body.scrollWidth<=body.clientWidth+1&&body.getBoundingClientRect().bottom<=actions.top+1&&
                    [...d.querySelectorAll('.edit-actions button')].every(b=>inside(b.getBoundingClientRect()));
                body.scrollTop=0;
                return ok;
            });
            assert(fits);
        }
        await click('.review-cancel');await p.setViewportSize({width:1280,height:720});
        assert.equal(await ask('revisions'),'6');
        const prior=await offline();
        await prior.locator('.calendar-coverage summary').click();
        assert.match(await prior.locator('.allocation').innerText(),/2 小时[\s\S]+PlaytimeAtlas\.exe/);
        assert.equal(await prior.locator('.timeline .piece').count(),0);
        assert.match(await prior.locator('.hero').innerText(),/累计游玩时长[\s\S]+2 小时/);
        await prior.close();
        // Keep a valid launch while leaving the old page. With no pending
        // launch the last pagehide correctly stops this temporary listener.
        const reopened=await ask('open');
        await p.goto('about:blank'); // force a new document, not a fragment navigation
        await p.goto(reopened);
        await p.locator('.hero').waitFor();
        await click('.calendar-coverage summary');
        await click('.fill-calendar');
        await p.locator('.review-line input').first().uncheck();
        await p.locator('.save-review').waitFor();
        assert.match(await p.locator('.save-review').innerText(),/1 场/);
        await p.locator('.review-line input').first().check();
        assert.equal(await p.locator('.save-review').isVisible(),false);
        await save();
        await checkBars(p);
        await undo();
        assert.equal(await p.locator('.timeline .piece').count(),0);
        await click('.calendar-coverage summary');
        await click('.fill-calendar');await save();
        assert.match(await p.locator('.review-result').innerText(),/全局去重 0 秒/);
        const after=await offline();await checkBars(after);await after.close();
        exportData().sessions.forEach((s,i)=>{
            assert.equal(s.periods.length,1);
            for(const k of ['start','end','last'])assert.deepEqual(s.versions.at(-1)[k],old[i][k]);
        });
        console.error('calendar: 7200s, 2 days, 4 bars, total-only, supplement, undo, rebuild');
        return;
    }
    if(mode==='s3'){
        const n=async count=>assert.match(await p.locator('.selection-count').innerText(),new RegExp(' '+count+'\\b'));
        assert.equal(await p.locator('.pick-session').count(),8);
        for(const row of await p.locator('.pick-session').all())await row.check();
        await n(8);
        await click('.load-records');await p.locator('.pick-session').last().check();await n(9);
        await p.locator('select:has(option[value=old])').selectOption('old');await n(9);
        await p.locator('nav .nav-item').nth(3).click();
        await p.locator('select.language').selectOption('3');
        await p.locator('.heading .icon').click();await n(0);
        await click('.select-all');await n(13);
        await click('.record-filters summary');
        await p.locator('select:has(option[value="5"]):has(option[value="300"])').selectOption('5');
        await n(0);await click('.select-all');await n(11);
        await p.locator('select:has(option[value=custom])').selectOption('custom');
        await p.locator('input[type=date]').first().fill('2032-06-11');
        await n(0);await click('.select-all');await n(7);
        await click('.clear-filters');await n(0);
        await click('.select-all');await n(13);
        await click('.confirm-selected');
        assert.match(await p.locator('.review h2').innerText(),/13/);
        await p.locator('.save-review:enabled').waitFor();
        await click('.review-cancel');
        await p.locator('.archive-item').nth(1).click();
        await p.locator('select:has(option[value=estimated])').selectOption('estimated');
        await click('.select-all');await n(7);
        return;
    }
    if(mode==='j1')return concurrent(p);
    await click('.exit-batch');
    await click('.session-toggle');
    await click('.accept-estimate');
    await p.locator('.save-review').waitFor();
    await click('.review-cancel');
    await p.locator('.session-toggle[data-row="1"]').click();
    await click('.accept-estimate');await p.locator('.save-review').waitFor();
    assert.match(await p.locator('.review .edit-preview').innerText(),/30 分/);
    await ask('lock');
    await click('.save-review');
    await p.locator('.review-result').waitFor();
    assert.match(await p.locator('.review-result').innerText(),/离线报告/);
    await ask('unlock');
    await p.locator('.review-result button').last().click();
    await p.locator('.review-result .warn').filter({hasText:'离线报告'}).waitFor({state:'detached'});
    await p.locator('.review-result button').nth(2).click();await click('.save-review');
    await p.locator('dialog').waitFor({state:'detached'});
    await click('.toggle-batch');await click('.select-all');await click('.confirm-selected');
    await click('.batch-details>summary');
    await p.locator('.review-basis').selectOption('1');
    await p.locator('.save-review:enabled').waitFor();
    await ask('stale');await click('.save-review');
    await p.waitForFunction(()=>document.querySelector('.review .edit-error')?.textContent.length);
    await click('.retry-review');await p.locator('dialog').waitFor({state:'detached'});
    await click('.confirm-selected');await click('.batch-details>summary');
    await p.locator('.review-basis').selectOption('1');await p.locator('.save-review:enabled').waitFor();
    await click('.save-review');await p.locator('dialog').waitFor({state:'detached'});
    // Q2 has three new confirmation revisions. Neither these nor their
    // batch reversals may be presented as a player's manual time edit.
    const status=p.locator('select:has(option[value=revised])');
    await status.selectOption('all');
    assert.equal(await p.locator('.session-toggle').count(),4);
    assert.doesNotMatch((await p.locator('.session-toggle').allInnerTexts()).join(' '),/已修正|已计入|V\d/);
    await status.selectOption('revised');
    assert.equal(await p.locator('.session-toggle').count(),0);
    await p.locator('.review-result button').nth(2).click();await click('.save-review');
    await p.locator('dialog').waitFor({state:'detached'});
    assert.equal(await status.inputValue(),'revised');
    assert.equal(await p.locator('.session-toggle').count(),0);
}
async function authority(url){
    const full=await exchange(url);
    await api('snapshot',{},full);
    const launch=await ask('guide'),guide=await exchange(launch);
    await api('exchange',{launch:new URL(launch).hash.slice(1)},undefined,401);
    await ask('new');
    const s=await api('snapshot',{},guide);
    assert(s.restricted);
    const sel=r=>({seq:0,total:1,items:[[r.handle,r.parent,1]]});
    assert.equal(s.sessions.filter(r=>r.allowed).length,4);
    await api('selection',sel(s.sessions[4]),guide,403);
    const alias={action:'alias',target:s.games[0].handle,parent:s.games[0].parent,alias:'XXGame A'};
    await api('preview',alias,guide,403);
    await api('language',{locale:4},guide,403);
    await api('wallpaper',{action:'load'},guide,403);
    for(const body of [{action:'read'},{action:'startup',choice:2},{action:'dismiss'},{action:'login',enabled:true},{action:'folder'}])
        await api('preferences',body,guide,403);
    await api('review',{action:'undo',group:0},guide,403);
    await api('guide',{state:3},guide,409);
    await api('selection',sel(s.sessions[1]),guide);
    await api('review',{action:'calendar'},guide,403);
    await api('selection',sel(s.sessions[1]),guide);
    const p=await api('review',{action:'confirm'},guide);
    await api('commit',pair(p),full,403);
    const browse=await api('guide',{state:2},guide);
    assert.equal(browse.mode,'browse');
    assert(browse.token!==guide.token&&browse.csrf!==guide.csrf);
    await api('commit',pair(p),browse,403);
    await api('commit',pair(p),guide,401);
    await api('close',{},browse);
    assert(!(await api('snapshot',{},full)).restricted);
    await api('wallpaper',{action:'append',offset:3,data:'0000'},full,400);
    await api('wallpaper',{action:'append',offset:0,data:'xx'},full,400);
    await api('wallpaper',{action:'append',offset:0,data:'000000010000000100000000'},full);
    await api('wallpaper',{action:'save',blur:12,opacity:72,digest:'bad'},full,400);
    await api('wallpaper',{action:'settings',blur:99,opacity:72,clear:true},full,400);
    await api('wallpaper',{action:'settings',blur:9,opacity:72,clear:true,
        appearance:{theme:3,accent:5,shield:0,glow:10,motion:true,parallax:true}},full,400);
    await api('preferences',{action:'startup',choice:3},full,400);
    await api('preferences',{action:'folder',path:'sample'},full,400);
    await api('preferences',{action:'dismiss',scope:'all'},full,400);
    assert.equal((await api('preferences',{action:'read'},full)).startup,0);
    await api('wallpaper',{action:'load',path:'example'},full,400);
    assert.equal((await api('wallpaper',{action:'load'},full)).data,null);
    const limited=await exchange(await ask('guide'));
    await ask('expire');
    try{await api('snapshot',{},limited,401);}catch(e){assert.match(e.message,/^snapshot (ECONNREFUSED|ECONNRESET|UND_ERR_SOCKET)$/);}
}
async function languages(cfg){
    const marker=require('./marker.cjs'),messages=require('../../src/messages.json');
    const b=await chromium.launch({channel:'msedge',args:['--disable-background-networking','--disable-sync']});
    const offsets=[];
    try{
        for(const local of [false,true]){
            const p=await b.newPage({locale:'en-US',offline:!local,reducedMotion:'reduce'});
            p.setDefaultTimeout(7000);
            const nav=i=>p.locator('nav .nav-item').nth(i).click(),click=s=>p.locator(s).first().click();
            const lang=async n=>{
                await nav(3);
                assert.equal(await p.locator('select.language').count(),1);
                await p.locator('select.language').selectOption(String(n));
            };
            await p.goto(local?cfg.url:pathToFileURL(cfg.file).href);
            await p.locator('nav .nav-item').first().waitFor();
            const cdp=await p.context().newCDPSession(p);
            if(!local){
                const old=await p.addStyleTag({content:'nav .nav-item[aria-current=page]::after{top:auto!important;margin:0!important;bottom:0!important}'});
                await assert.rejects(marker(p,cdp),/off center/);
                await old.evaluate(e=>e.remove());
            }
            for(let i=0;i<4;i++){
                const start=Date.now();await lang(i+1);
                await p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
                console.error('S11 mode='+Number(local)+' language='+(i+1)+' switch_ms='+(Date.now()-start));
                const tag=['zh-CN','zh-TW','en-US','ja-JP'][i];
                assert.equal(await p.locator('html').getAttribute('lang'),tag);
                for(const [j,width] of [360,999,1000,1440].entries()){
                    const zoom=[1,1.25,1.5,2][(i+j)%4];
                    await cdp.send('Emulation.setDeviceMetricsOverride',{width,height:830,deviceScaleFactor:zoom,mobile:false});
                    await nav(j);
                    assert.equal(await p.locator('select.language').count(),j===3?1:0);
                    offsets.push(await marker(p,cdp));
                    assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1),'overflow '+tag+' '+width);
                    const text=await p.locator('body').innerText();
                    assert(!/undefined|This message is unavailable|\b(?:ui|wizard|scope|batch)\.[a-z]/.test(text));
                    if(i===2)assert.doesNotMatch(text.replaceAll(/简体中文|繁體中文|日本語/g,''),/[\p{Script=Han}]/u);
                }
                assert.equal(await p.locator('.hero').count(),0);
                assert.equal(await p.locator('h1').innerText(),messages['settings.title'][i]);
                if(!await p.locator('.trial').isVisible())await p.locator('.image-options summary').click();
                await p.locator('.trial').check();
                const png=await p.evaluate(()=>document.querySelector('.swatch canvas').toDataURL().split(',')[1]);
                await p.locator('input[type=file]').setInputFiles({name:'color.png',mimeType:'image/png',buffer:Buffer.from(png,'base64')});
                await p.waitForFunction(()=>document.querySelector('.wall-status').dataset.state==='ui.ImageAppliedToThisPageOnly');
                assert.equal(await p.locator('.brand button,header .menu').count(),0);
                assert.equal(await p.locator('nav .nav-item span:visible').count(),4);
                await p.locator('header .help-open').press('Enter');await p.keyboard.press('Escape');
                await p.locator('header .help-open:focus').waitFor();offsets.push(await marker(p,cdp));
                await nav(0);
                if(local){
                    await click('.overview-estimates');await click('.toggle-batch');await click('.select-all');
                    await click('.confirm-selected');await click('.batch-details>summary');
                    const reason='XXGame B {count} <&> 日本語';
                    await p.locator('dialog textarea').fill(reason);
                    await p.locator('.save-review:enabled').waitFor();
                    await p.locator('dialog .language').selectOption(String((i+1)%4+1));
                    assert.equal(await p.locator('dialog textarea').inputValue(),reason);
                    const hr=messages['ui.h'][(i+1)%4];
                    assert((await p.locator('dialog .edit-preview').innerText()).includes('1'+hr+' → 2'+hr+' (+1'+hr+')'));
                    await p.locator('dialog .language').selectOption(String(i+1));
                    const save=async()=>{
                        await click('.save-review');await p.locator('dialog').waitFor({state:'detached'});
                        await p.locator('.review-result').waitFor();
                    };
                    const undo=async()=>{
                        await p.locator('.review-result button').nth(2).click();
                        await save();
                    };
                    let commits=0,queries=0,lostRefresh=false;
                    if(i===0){
                        let dropped=false;
                        await p.route('**/commit',async route=>{
                            if(dropped)return route.continue();
                            dropped=true;await route.fetch();await route.abort();
                        });
                        await click('.save-review');
                        await p.getByRole('button',{name:messages['review.check'][i],exact:true}).waitFor();
                        await p.locator('dialog .language').selectOption('2');
                        await p.locator('dialog .language').selectOption('1');
                    }else if(i===1){
                        const track=r=>{
                            if(r.url()===origin+'/commit')commits++;
                            if(r.url()===origin+'/result')queries++;
                        };
                        p.on('request',track);
                        const loseRefresh=route=>{
                            if(!commits||route.request().postData()!=='{}')return route.continue();
                            lostRefresh=true;
                            return route.abort();
                        };
                        await p.route('**/snapshot',loseRefresh);
                        await click('.save-review');
                        await p.getByRole('button',{name:messages['review.check'][i],exact:true}).waitFor();
                        await p.unroute('**/snapshot',loseRefresh);
                        assert((await p.locator('dialog .edit-error').innerText()).includes(messages['review.saved'][i]));
                        await save();
                        p.off('request',track);
                        assert.deepEqual([lostRefresh,commits,queries],[true,1,0]);
                    }
                    if(i!==1)await save();
                    assert((await p.locator('.review-result').innerText()).includes('+1'+messages['ui.h'][i]));
                    await undo();
                    await click('.session-toggle');await click('.accept-estimate');
                    await save();await undo();await nav(0);
                }
            }
            await p.emulateMedia({reducedMotion:'no-preference'});
            await nav(2);await nav(3);offsets.push(await marker(p,cdp));
            if(local){
                await lang(3);await nav(2);
                if(await p.locator('.game-picker').isVisible())await click('.game-picker');
                await p.locator('.archive-item').nth(1).click();
                await click('.game-actions summary');
                await p.getByRole('button',{name:messages['ui.EditAlias'][2],exact:true}).click();
                const alias='XXGame A & <i>日本語</i>';
                await p.locator('dialog textarea').fill(alias);
                await p.locator('dialog .save-edit:enabled').waitFor();
                await p.locator('dialog .edit-preview').waitFor();
                await p.locator('dialog .language').selectOption('4');
                assert.equal(await p.locator('dialog textarea').inputValue(),alias);
                await click('.edit-detail summary');
                assert((await p.locator('dialog .edit-preview').innerText()).includes(alias));
                await p.keyboard.press('Escape');
                await p.waitForFunction(()=>!document.querySelector('dialog'));
                await ask('expire');await p.evaluate(()=>document.dispatchEvent(new Event('visibilitychange')));
                await p.locator('header').waitFor({state:'detached'});
                assert(!(await p.locator('body').innerText()).includes('XXGame'));
            }
            await p.close();
        }
        console.error('S11+S17 languages=4 modes=2 checks='+offsets.length+' max_px='+Math.max(...offsets));
    }finally{await b.close();}
}
async function run(){
    const cfg=JSON.parse(await next());
    origin=new URL(cfg.url).origin;
    if(mode==='authority')await authority(cfg.url);
    else if(mode==='languages')await languages(cfg);
    else if(mode==='wall')await require('./wall.cjs')(cfg,ask);
    else if(mode==='preferences')await require('./preferences.cjs')(cfg,ask);
    else if(mode==='s4')await scale(cfg.url);
    else{
        const b=await chromium.launch({channel:'msedge',args:['--disable-background-networking','--disable-sync','--disable-component-update']});
        try{
            const p=await b.newPage({reducedMotion:'reduce',locale:'zh-CN'});
            p.setDefaultTimeout(5500);
            p.on('dialog',d=>d.accept());
            p.on('pageerror',e=>console.error(e.message.split('\n')[0].slice(0,120)));
            await p.goto(pathToFileURL(cfg.file).href);
            await p.locator('nav button').nth(2).click();
            await p.locator('select:has(option[value=estimated])').selectOption('estimated');
            assert.equal(await p.locator('.accept-estimate,.pick-session').count(),0);
            await p.goto(cfg.url);
            await matrix(p,cfg.file);
            await ask('expire');
            await p.evaluate(()=>document.dispatchEvent(new Event('visibilitychange')));
            await p.locator('header').waitFor({state:'detached'});
            assert(!(await p.locator('body').innerText()).includes('XXGame'));
        }finally{await b.close();}
    }
    process.stdout.write('done\n');
}
run().catch(e=>{console.error(e.stack?.replace(/https?:\S+/g,'[local]').slice(0,550));process.exitCode=1;}).finally(()=>process.stdin.destroy());
