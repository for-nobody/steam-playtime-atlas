'use strict';
const assert=require('node:assert/strict'), net=require('node:net'), http=require('node:http');
const {pathToFileURL}=require('node:url'),{setTimeout:delay}=require('node:timers/promises');
const lines=require('node:readline').createInterface({input:process.stdin})[Symbol.asyncIterator]();
const line=async()=> (await lines.next()).value;
async function ask(task){process.stdout.write(task+'\n');return line();}
let at='start';const mark=phase=>ask('phase '+(at=phase));
const mode=process.argv[2];
let origin,host,port,file;
function raw(path,body={},tab,edit=x=>x){
    const data=Buffer.isBuffer(body)?body:Buffer.from(typeof body==='string'?body:JSON.stringify(body));
    const headers=['POST '+path+' HTTP/1.1','Host: '+host,'Origin: '+origin,
        'Content-Type: application/json','Content-Length: '+data.length];
    if(tab)headers.push('Authorization: Bearer '+tab.token,'X-Atlas-CSRF: '+tab.csrf);
    const buffer=Buffer.concat([Buffer.from(edit(headers.join('\r\n'))+'\r\n\r\n'),data]);
    return new Promise((resolve,reject)=>{
        const s=net.connect({host:'127.0.0.1',port},()=>s.write(buffer));let text='';
        s.setEncoding('utf8');s.setTimeout(18000,()=>s.destroy(Error()));
        s.on('error',reject);s.on('data',c=>text+=c);s.on('end',()=>{
            const i=text.indexOf('\r\n\r\n');
            resolve({code:Number(text.split(' ')[1]),header:text.slice(0,i),data:text.slice(i+4)});
        });
    });
}
async function call(path,body,tab,code=200,edit){
    const r=await raw('/'+path,body,tab,edit);
    assert.equal(r.code,code);
    assert.match(r.header,/Cache-Control: no-store/);
    assert.doesNotMatch(r.header,/Access-Control-Allow-Origin/i);
    if(code!==200)assert.doesNotMatch(r.data,/XXGame/);
    return JSON.parse(r.data);
}
const exchange=(url,code)=>call('exchange',{launch:new URL(url).hash.slice(1)},null,code);
const view=tab=>call('snapshot',{},tab);
const close=tab=>call('close',{},tab);
const input=s=>({action:'time',target:s.sessions[0].handle,parent:'0',end:{time:[2032,1,2,23,0,0],offset:600}});
const pair=p=>({preview:p.preview,request:p.request});
async function stopped(){
    for(let n=0;n<80;n++){
        await delay(20);
        const absent=await new Promise(r=>{
            const s=net.connect({host:'127.0.0.1',port},()=>{s.destroy();r(false);});
            s.on('error',e=>r(e.code==='ECONNREFUSED'));
        });
        if(absent)return;
    }
    throw Error();
}
async function grants(url){
    await mark('shell');
    const r=await raw('/','',null,()=>['GET / HTTP/1.1','Host: '+host].join('\r\n'));
    assert.equal(r.code,200);assert.doesNotMatch(r.data,/XXGame|sessionId/);
    assert.match(r.header,/frame-ancestors 'none'/);
    await mark('race');
    const race=await Promise.all([1,2].map(()=>raw('/exchange',{launch:new URL(url).hash.slice(1)})));
    assert.deepEqual(race.map(r=>r.code).sort(),[200,401]);
    const a=JSON.parse(race.find(r=>r.code===200).data);
    await exchange(url,401);
    const expired=await ask('open');
    await ask('advance 60000');await exchange(expired,401);
    const b=await exchange(await ask('open'));
    await mark('mismatch');
    const s=await view(a);
    assert.match(s.data.games[0].name,/XXGame/);
    await call('snapshot',{},null,401);
    for(const route of ['preview','commit','result','close','rebuild'])await call(route,{},null,401);
    await call('snapshot',{}, {...a,token:b.token},403);
    await call('snapshot',{}, {...a,token:'unknown'},401);
    const draft=input(s);
    await view(b);await call('preview',draft,b,403);
    const old=pair(await call('preview',draft,a)), ids=pair(await call('preview',draft,a));
    await call('commit',old,a,403);
    for(const route of ['result','commit'])await call(route,ids,b,403);
    await mark('submit');
    const outcome=await call('commit',ids,a);
    assert.equal(outcome.status,'saved');
    assert.equal((await call('commit',ids,a)).version,outcome.version);
    await ask('advance 121000');
    assert.equal((await call('result',ids,a)).version,outcome.version);
    assert.equal((await view(b)).data.sessions[0].versions.length,2);
    await close(a);await call('snapshot',{},a,401);
    await close(b);
}
async function browser(test){
    const b=await require('playwright').chromium.launch({channel:'msedge',headless:true,args:[
        '--disable-background-networking','--disable-component-update','--disable-sync',
        '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1','--no-first-run','--no-default-browser-check']});
    try{await test(b);}finally{await b.close();}
}
async function boundaryBrowser(b){
    const other=http.createServer((_,r)=>{r.setHeader('Content-Type','text/html');r.end('<title>XXGame</title>');});
    await new Promise(r=>other.listen(0,'127.0.0.1',r));
    try{
        const base='http://127.0.0.1:'+other.address().port;
        const ctx=await b.newContext({locale:'zh-CN',serviceWorkers:'block'});
        await ctx.route('**/*',r=>[base,origin,'null'].includes(new URL(r.request().url()).origin)?r.continue():r.abort());
        const page=await ctx.newPage();
        page.setDefaultTimeout(3000);
        for(const source of [pathToFileURL(file).href,base]){
            await mark(source===base?'other':'file');
            await page.goto(source);
            const blocked=await page.evaluate(async url=>{
                try{await fetch(url+'/snapshot',{method:'POST',body:'{}'});return false;}catch{return true;}
            },origin);
            assert(blocked);
        }
        await page.evaluate(url=>{let f=document.createElement('iframe');f.src=url;document.body.append(f);},origin);
        await page.waitForTimeout(250);
        assert(!page.frames().some(f=>f.url()===origin+'/'));
        await ctx.close();
    }finally{other.close();}
}
async function boundary(url){
    const tab=await exchange(url);const s=await view(tab);
    assert.match(s.data.games[0].name,/XXGame/);
    await mark('headers');
    for(const [k,v,code] of [
        ['Host',null,403],['Host','127.0.0.1:1',403],['Origin',null,403],['Origin','null',403],
        ['Origin','http://127.0.0.1:1',403],['X-Atlas-CSRF',null,403],['X-Atlas-CSRF','unknown',403],
        ['Authorization',null,401],['Content-Type','text/plain',415],['Content-Length','32769',413]]){
        await mark('header-'+k.replaceAll('-','')+code);await call('snapshot',{},tab,code,h=>h.split('\r\n').flatMap(l=>l.startsWith(k+':')?(v?[k+': '+v]:[]):[l]).join('\r\n'));
    }
    for(const k of ['Host','Origin','Authorization','X-Atlas-CSRF','Content-Length','Content-Type']){
        await call('snapshot',{},tab,400,h=>h+'\r\n'+h.split('\r\n').find(l=>l.startsWith(k+':')));
    }
    await mark('methods');await call('snapshot',{},tab,405,h=>h.replace('POST','PUT'));
    await call('snapshot',{},tab,400,h=>h+'\r\nTransfer-Encoding: chunked');
    await mark('headerboundary');
    await call('snapshot',{},tab,200,h=>h+'\r\nX: '+'a'.repeat(16384-4-5-h.length));
    await mark('oversize');await call('snapshot',{},tab,413,h=>h+'\r\nX: '+'a'.repeat(16384)).catch(e=>{
        if(e.code!=='ECONNRESET')throw e; // Windows may reset on unread excess bytes.
    });
    await mark('body');
    for(const path of ['snapshot?x=1','unknown','style.css'])await call(path,{},tab,400);
    await call('snapshot',{renew:true,check:true},tab,400);
    for(const body of ['{"renew":true,"renew":false}','null','[]','{"bad":true}',Buffer.from([123,255,125])])
        await call('snapshot',body,tab,400);
    await call('snapshot','{}'+' '.repeat(32766),tab);
    await call('preview',{...input(s),alias:'XXGame'},tab,400);
    await call('commit',{...pair(await call('preview',input(s),tab)),reason:'XXGame'},tab,400);
    for(const route of ['close','rebuild'])await call(route,{},tab,403,h=>h.replace(origin,'null'));
    if(!process.env.ATLAS_TEST_M8_COMBINED){await mark('edge');await browser(boundaryBrowser);}
    await view(tab);await close(tab);
}
async function limits(url){
    const a=await exchange(url);
    const advance=n=>ask('advance '+n);
    if(mode==='idle'){
        await advance(599000);await view(a);await advance(1000);return;
    }
    if(mode==='maximum'){
        for(let i=0;i<7;i++){await advance(500000);await call('snapshot',{renew:true},a);}
        await advance(100000);return;
    }
    if(mode==='all'){
        const pending=net.connect({host:'127.0.0.1',port});
        pending.on('error',()=>{});pending.resume();
        await new Promise(resolve=>pending.once('connect',resolve));
        pending.write('GET / HTTP/1.1\r\n');
        await ask('open');await ask('stop');
        await delay(200);assert(pending.destroyed);return;
    }
    const tab=await exchange(await ask('open'));
    const extras=await Promise.all([await ask('open'),await ask('open')].map(x=>exchange(x)));
    await ask('limit');
    for(const e of extras)await close(e);
    await mark('expiry');
    const draft=input(await view(a));
    const ids=pair(await call('preview',draft,a));
    await advance(120000);await call('commit',ids,a,409);
    const current=pair(await call('preview',draft,a));
    await mark('queued');
    await ask('hold');const failed=call('commit',current,a,401);
    assert.equal(await line(),'held');
    await close(a);await ask('release');await failed;
    await mark('slow');
    const slow=()=>new Promise(resolve=>{
        const s=net.connect({host:'127.0.0.1',port},()=>{s.write('GET / HTTP/1.1\r\n');resolve(s);});
        s.on('error',()=>{});s.resume();
    });
    const sockets=await Promise.all(Array.from({length:8},slow));
    await delay(140);
    let refused=false;
    try{refused=(await raw('/snapshot',{},tab)).code!==200;}catch{refused=true;}
    assert(refused);
    sockets.slice(1).forEach(s=>s.destroy());await delay(100);
    await view(tab);
    await delay(5050);assert(sockets[0].destroyed);
    await close(tab);
}
async function flows(b,url,copy){
    const ctx=await b.newContext({locale:'zh-CN',serviceWorkers:'block',reducedMotion:'reduce',viewport:{width:760,height:840}});
    const failures=[],allowed=['/','/editor.js','/style.css','/exchange','/snapshot','/preview','/commit','/result','/rebuild','/close','/wallpaper','/preferences','/activity','/cancel'];
    let drop=false,rebuilds=0,lookups=0,lag=false,release,paused;
    await ctx.route('**/*',async route=>{
        const u=new URL(route.request().url());
        if(u.origin!==origin||u.search||!allowed.includes(u.pathname)){
            failures.push('unexpected'+route.request().resourceType());return route.abort();
        }
        if(lag&&u.pathname==='/preview'){
            lag=false;
            const response=await route.fetch({maxRedirects:0});
            await new Promise(resolve=>{release=resolve;paused();});
            return route.fulfill({response});
        }
        if(u.pathname==='/rebuild')rebuilds++;
        if(u.pathname==='/result')lookups++;
        if(drop&&u.pathname==='/commit'){
            drop=false;await route.fetch({maxRedirects:0});return route.abort();
        }
        return route.continue();
    });
    const btn=(p,name)=>p.getByRole('button',{name,exact:true});
    const click=(p,name)=>btn(p,name).click();
    const field=(p,name)=>p.getByLabel(name,{exact:true});
    const fill=async(p,name,value)=>{
        await mark('field'+['结束日期','结束时间','结束偏移','修改原因','截止日期','开始日期','开始时间','游戏别名'].indexOf(name));
        if(name==='修改原因'&&!await field(p,name).isVisible())await p.locator('.edit-advanced summary').click();
        return field(name==='截止日期'?p:p.locator('dialog'),name==='截止日期'?'结束日期':name).fill(name.endsWith('时间')?value.replace(/^(\d\d:\d\d):00$/,'$1'):value);
    };
    const visible=(p,text)=>p.getByText(text,{exact:true}).first().waitFor();
    const row=p=>p.locator('.session-toggle').filter({hasText:'15:15'});
    const page=async link=>{
        const p=await ctx.newPage();p.setDefaultTimeout(3500);
        p.on('pageerror',e=>failures.push('error'+(String(e.stack).match(/editor\.js:(\d+)/)?.[1]??0)));
        await p.goto(link);await p.locator('.edit-bar[data-mode=explicit]').waitFor();
        assert.equal(p.url(),origin+'/');
        assert.equal(await p.locator('.expiry').isVisible(),false);
        assert.equal(await p.locator('.renew-session').isVisible(),false);
        assert.doesNotMatch(await p.locator('footer').innerText(),/--dashboard| · v\d|未加密/);
        await click(p,'场次记录');return p;
    };
    const review=async p=>{
        await p.locator('dialog .save-edit:enabled').waitFor();
        await p.locator('dialog .edit-preview').waitFor();
    };
    const confirm=async(p,locked=false)=>{
        await click(p,'确认保存');
        await p.locator('dialog').waitFor({state:'detached'});
        await p.locator('.edit-note').filter({hasText:locked?'离线报告尚未更新':/已保存/}).waitFor();
        await p.locator('.edit-bar').evaluate(e=>e.scrollIntoView());
    };
    const apply=async(p,name)=>{
        if(/游戏|别名/.test(name))await p.locator('.game-actions summary').click();
        else if(/撤销|排除场次|恢复场次/.test(name))await p.getByText('更多操作',{exact:true}).click();
        await click(p,name);await review(p);await confirm(p);
    };
    const reason='XXGame <script>throw 0</script> "修正"\n第二行';
    const alias='XXGame <img src=x> "别名"\n文本';
    await mark('load');
    const p=await page(url);
    await mark('pending');
    await field(p,'列表状态').selectOption('pending');
    await row(p).click();
    const checkCorners=async page=>{
        const corners=await page.locator('.session .inline-editor').evaluate(panel=>{
            panel.scrollIntoView({block:'end'});
            const bar=panel.querySelector(':scope > .edit-actions');
            const frame=panel.getBoundingClientRect();
            const at=x=>document.elementFromPoint(x,frame.bottom-2);
            return {
                aligned:Math.abs(frame.bottom-bar.getBoundingClientRect().bottom)<2,
                clipped:[frame.left+2,frame.right-2].every(x=>!panel.contains(at(x))),
                inside:[frame.left+20,frame.right-20].every(x=>bar.contains(at(x)))
            };
        });
        assert.deepEqual(corners,{aligned:true,clipped:true,inside:true});
    };
    const first=async()=>{
        await btn(p,'补填结束时间').press('Enter');
        assert.equal(await p.locator('.session .inline-editor .edit-point:visible').count(),1);
        await checkCorners(p);
        assert.equal(await field(p,'结束日期').inputValue(),'2032-03-26');
        assert(await btn(p,'确认保存').isDisabled());
        await fill(p,'结束时间','23:00:00');
        await fill(p,'修改原因',reason);
        await review(p);
        await p.locator('.edit-detail summary').click();
        const text=await p.locator('.edit-preview').innerText();
        for(const n of ['未知 → 7 小时 45 分','+7 小时 45 分','+4 小时 15 分','-1 场','45 分'])assert(text.includes(n));
    };
    await mark('cancel');await first();
    await fill(p,'修改原因','XXGame');assert(await btn(p,'确认保存').isDisabled());
    const waiting=new Promise(resolve=>{paused=resolve;});
    lag=true;
    await waiting;
    const reasonBox=field(p,'修改原因');
    await reasonBox.focus();
    await reasonBox.dispatchEvent('compositionstart');
    await p.keyboard.insertText('中文');
    await reasonBox.dispatchEvent('compositionend');
    assert(await btn(p,'确认保存').isDisabled());assert.equal(await p.locator('.edit-preview').count(),0);
    await review(p);const newest=await p.locator('.edit-preview').innerText();
    const older=p.waitForResponse(r=>r.url()===origin+'/preview');
    release();await older;
    assert.equal(await p.locator('.edit-preview').innerText(),newest);
    assert(await btn(p,'确认保存').isEnabled());
    await p.keyboard.press('Escape');await p.locator('dialog').waitFor({state:'detached'});await ask('cancelled');
    await mark('save');await first();
    await confirm(p);await ask('v1');
    await click(p,'定位此场次');
    await mark('lost');await click(p,'修改时间');await checkCorners(p);await fill(p,'结束时间','23:30:00');
    await review(p);drop=true;
    await click(p,'确认保存');await click(p,'查询保存结果');
    await p.locator('dialog').waitFor({state:'detached'});await ask('v2');
    await mark('undo');await apply(p,'撤销上次修改');await ask('undo');
    await p.getByText('高级 · 时间与依据',{exact:true}).click();
    await p.getByText('查看历史修改',{exact:true}).click();
    const history=await p.locator('.revision').allTextContents();
    assert.equal(history.length,4);assert(history[1].includes(reason));
    assert(history[3].includes('修改前')&&history[3].includes('修改后')&&history[3].includes('UTC'));
    await mark('two');
    const q=await page(await ask('open'));
    await click(q,'XXGame B');
    await field(q,'日期').selectOption('custom');
    await fill(q,'截止日期','2032-03-26');
    await row(q).click();
    await click(p,'修改时间');await fill(p,'结束时间','23:00:01');await review(p);
    assert((await p.locator('.edit-preview').innerText()).includes('+1 秒'));
    await click(q,'修改时间');await fill(q,'结束时间','23:05:00');await review(q);
    await mark('race');await confirm(p);await ask('race');
    await click(q,'确认保存');await btn(q,'重新读取').waitFor();
    assert.match(await field(q,'结束时间').inputValue(),/^23:05(:00)?$/);await ask('stale');
    await click(q,'重新读取');await btn(q,'重新读取').waitFor({state:'hidden'});
    assert(await btn(q,'确认保存').isDisabled());
    await mark('move');
    for(const label of ['开始','结束'])await fill(q,label+'日期','2032-03-27');
    await fill(q,'开始时间','01:00:00');await fill(q,'结束时间','02:00:00');
    await review(q);await confirm(q);
    assert.equal(await q.locator('.expanded').count(),0);
    await click(q,'定位此场次');assert((await q.locator('.expanded').innerText()).includes('2032-03-27'));
    await mark('policy');
    await q.locator('.game-actions summary').click();
    await click(q,'修改别名');await fill(q,'游戏别名',alias);await review(q);await confirm(q);
    assert((await q.locator('.record-scope').textContent()).includes(alias));
    assert.equal(await q.locator('img[src=x]').count(),0);
    for(const name of ['清除别名','排除游戏','恢复游戏','排除场次','恢复场次'])await apply(q,name);
    await mark('suggest');
    for(const [event,name] of [['suggest1','拒绝建议'],['suggest2','接受建议']]){
        await ask(event);await click(q,'刷新记录');await apply(q,name);
    }
    await mark('lock');await ask('lock');
    await q.setViewportSize({width:360,height:760});
    await click(q,'修改时间');await checkCorners(q);await fill(q,'结束时间','02:30:00');await review(q);
    assert(await q.locator('dialog').evaluate(e=>e.scrollWidth<=e.clientWidth+1));
    await confirm(q,true);
    await ask('unlock');await click(q,'仅重建离线报告');
    await q.locator('.edit-note').filter({hasText:'尚未更新'}).waitFor({state:'detached'});
    assert.equal(rebuilds,1);assert.equal(lookups,1);
    await mark('offline');
    const local=await b.newContext({locale:'zh-CN',offline:true,serviceWorkers:'block'});
    const offline=await local.newPage();
    offline.on('request',r=>{if(!r.url().startsWith('file:')||r.resourceType()!=='document')failures.push('offline');});
    offline.on('pageerror',()=>failures.push('offline-script'));
    for(const path of [copy,file]){
        await offline.goto(pathToFileURL(path).href);
        const text=await offline.locator('#snapshot').textContent();
        assert.equal(text.includes('第二行'),path===file);
        const html=require('node:fs').readFileSync(path,'utf8');
        assert(!/X-Atlas-CSRF|Authorization|\/exchange|\/preview|127\.0\.0\.1|Bearer /.test(html));
        await click(offline,'场次记录');
        assert.equal(await offline.locator('.edit-bar').count(),0);
    }
    await local.close();
    await mark('privacy');
    assert.deepEqual(await ctx.cookies(),[]);
    for(const tab of [p,q]){
        assert(await tab.evaluate(async()=>!localStorage.length&&!sessionStorage.length&&
            !(await indexedDB.databases()).length&&!(await caches.keys()).length&&!location.hash));
    }
    await click(q,'活动日历');await click(q,'概览');await click(q,'设置');

    await mark('expire');
    const ended='本次浏览已结束。请重新打开 PlaytimeAtlas.exe。';
    await p.reload();await visible(p,ended);
    assert(!(await p.locator('body').innerText()).includes('XXGame'));
    const expired=await page(await ask('open'));
    await expired.locator('.session-toggle[data-row="327"]').click();await click(expired,'修改时间');
    await fill(expired,'修改原因','XXGame unsaved');
    await ask('advance 550000');
    await expired.evaluate(()=>document.dispatchEvent(new Event('visibilitychange')));
    await expired.locator('dialog .expiry').filter({hasText:'即将结束本次浏览'}).waitFor();
    assert.equal(await expired.locator('dialog .renew-session').isEnabled(),true);
    assert.equal(await expired.getByLabel('修改原因').inputValue(),'XXGame unsaved');
    await click(q,'刷新记录');
    await q.locator('.expiry').filter({hasText:'即将结束本次浏览'}).waitFor();
    await click(q,'继续使用');
    await q.locator('.expiry').waitFor({state:'hidden'});
    assert.equal(await q.locator('.renew-session').isVisible(),false);
    await ask('advance 50000');
    await expired.evaluate(()=>document.dispatchEvent(new Event('visibilitychange')));
    await visible(expired,ended);
    assert.equal(await expired.locator('form,dialog,textarea,input,button').count(),0);
    assert.doesNotMatch(await expired.locator('body').innerText(),/XXGame/);
    // Once the server has closed the last grant, a concurrent visibility
    // probe can lose its connection before the close acknowledgement arrives.
    await mark('close-probe');
    await q.evaluate(()=>{
        const send=window.fetch.bind(window);
        window.fetch=async(path,...args)=>{
            const response=await send(path,...args);
            if(path==='/snapshot'&&!window.dropProbe){
                await new Promise((_,reject)=>{window.dropProbe=()=>reject(new TypeError('probe interrupted'));});
            }else if(path==='/close'){
                window.closeStatus=response.status;
                await new Promise(resolve=>{window.deliverClose=resolve;});
            }
            return response;
        };
    });
    await q.waitForFunction(()=>{
        if(window.dropProbe)return true;
        document.dispatchEvent(new Event('visibilitychange'));
        return false;
    });
    await mark('close-sent');
    await click(q,'结束本次浏览');
    await q.waitForFunction(()=>!!window.deliverClose);
    assert.equal(await q.evaluate(()=>{window.dropProbe();return window.closeStatus;}),200);
    await q.locator('header').waitFor({state:'detached'});
    assert.equal(await q.locator('form,dialog,textarea,input,button').count(),0);
    assert.doesNotMatch(await q.locator('body').innerText(),/XXGame/);
    await q.evaluate(()=>window.deliverClose());
    await visible(q,'本次浏览已结束，可以关闭此页。');
    await ctx.close();
    if(failures.length)await mark(failures.join('-'));
    assert.equal(failures.length,0);
}
(async()=>{
    const config=JSON.parse(await line());file=config.file.replace(/^\\\\\?\\/, '');assert(require('node:fs').existsSync(file));
    const url=new URL(config.url);({host,origin,port}=url);port=Number(port);
    if(mode==='c1')await grants(config.url);
    else if(mode==='c2')await boundary(config.url);
    else if(mode==='ui')await browser(async b=>{await boundaryBrowser(b);await flows(b,config.url,config.copy);});
    else await limits(config.url);
    const start=Date.now();await stopped();const elapsed=Date.now()-start;assert(elapsed<2000);await mark('release-'+elapsed);
    process.stdout.write('done\n');
    process.exitCode=0;
})().catch(async e=>{
    const numbers=Array.from(String(e.stack).matchAll(/editor\.cjs:(\d+):/g),m=>m[1]);
    await mark(at+'-err-'+(e.code==='ECONNRESET'?'reset':(/Malformed value/.test(e.message)?'malformed':String(e.message).match(/ERR_[A-Z_]+/)?.[0].replaceAll('_','')||'error'))+'-'+numbers.join('-')+'-'+(Number.isInteger(e.actual)?e.actual:0));
    process.exitCode=1;process.stdin.destroy();
});
