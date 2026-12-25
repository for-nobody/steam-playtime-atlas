// Credentials are delivered only on stdin. Never emit URLs or browser payloads.
'use strict';
const fs = require('node:fs');
const assert = require('node:assert/strict');
const {pathToFileURL} = require('node:url');
const {spawnSync} = require('node:child_process');
const {chromium} = require('playwright');
const catalog = require('../../src/messages.json');
const options = {locale:'zh-CN',reducedMotion:'reduce',serviceWorkers:'block',viewport:{width:1152,height:840}};

// One observation per phase, outside the edit/commit timers. Use the isolated
// browser's own process identifier, not a search for the user's Edge sessions.
async function sample(browser,p,phase,pid) {
    if (process.env.ATLAS_TEST_M11_SAMPLE!=='1') return;
    const session = await browser.newBrowserCDPSession();
    const {processInfo} = await session.send('SystemInfo.getProcessInfo');
    await session.detach();
    const edge = processInfo.find(proc=>proc.type==='browser');
    assert(Number.isSafeInteger(edge?.id) && edge.id>0);
    const tab = await p.context().newCDPSession(p);
    const {usedSize} = await tab.send('Runtime.getHeapUsage');
    await tab.detach();
    const result = spawnSync('powershell.exe',['-NoProfile','-NonInteractive','-Command',[
        "$ErrorActionPreference='Stop'",
        '$hostProcess=Get-Process -Id $env:M11_HOST_PID',
        '$edgeProcess=Get-Process -Id $env:M11_EDGE_PID',
        'if ($hostProcess.ProcessName -ne "PlaytimeAtlas" -or $edgeProcess.ProcessName -ne "msedge") { throw "process identity" }',
        'foreach ($proc in @($hostProcess,$edgeProcess)) {'+
        '  "private_bytes=$($proc.PrivateMemorySize64) working_bytes=$($proc.WorkingSet64) handles=$($proc.HandleCount) threads=$($proc.Threads.Count) cpu_ms=$([long]$proc.TotalProcessorTime.TotalMilliseconds)"'+
        '}'
    ].join('; ')],{encoding:'utf8',windowsHide:true,timeout:12000,
        env:{...process.env,M11_HOST_PID:String(pid),M11_EDGE_PID:String(edge.id)}});
    assert.equal(result.status,0);
    const rows = result.stdout.trim().split(/\r?\n/);
    assert.equal(rows.length,2);
    for (const [i,row] of rows.entries()) {
        assert.match(row,/^private_bytes=\d+ working_bytes=\d+ handles=\d+ threads=\d+ cpu_ms=\d+$/);
        console.error('P7 '+phase+' '+(i ? 'edge_main' : 'product')+' '+row+(i ? ' js_bytes='+usedSize : ''));
    }
}

function payload(file,version) {
    const html = fs.readFileSync(file,'utf8');
    assert(!/X-Atlas-CSRF|Authorization|\/exchange|\/preview|127\.0\.0\.1|Bearer /.test(html));
    const data = JSON.parse(html.match(/id="snapshot"[^>]*>(.*?)<\/script>/s)[1]);
    if (version!==undefined) assert.equal(Number(data.version),version);
    return data;
}

function snapshot(file,minutes,revisions,version) {
    const data = payload(file,version);
    assert.equal(data.sessions.length,1);
    const [row] = data.sessions;
    assert.equal(row.counted,true);
    assert.equal(row.versions.length,revisions+1);
    assert.equal(BigInt(row.span[1])-BigInt(row.span[0]),BigInt(minutes)*60000000n);
}

// Recompute from the standalone payload, independently of the report UI.
// The imported row retains its three revisions throughout both later launches.
function batchSnapshot(file,step,version) {
    const {sessions,batches} = payload(file,version);
    const confirmed = step===1;
    assert.equal(sessions.length,3);
    assert.equal(new Set(sessions.map(s=>s.game)).size,3);
    assert.deepEqual(batches.map(b=>[b.action,b.reverses,b.members.length]),
        [[1,null,1],[1,null,2],[3,1,2]].slice(0,step+1));
    const original = batches[0].members[0][0];
    const ids = sessions.map((_,i)=>i).filter(i=>i!==original);
    assert.equal(sessions[original].versions.length,4);
    assert(sessions[original].counted);
    for (let n=1;n<=step;n++) {
        assert.deepEqual(batches[n].members.map(([id,r])=>[id,r]).sort(),ids.map(id=>[id,n]));
    }
    for (const i of ids) {
        const s = sessions[i];
        assert.equal(s.versions.length,step+1);
        assert.equal(s.counted,confirmed);
        assert.equal(s.eligibility,confirmed ? 'formal' : 'ready');
        for (const key of ['start','end']) {
            assert.deepEqual(s.versions.map(v=>v[key].source),[3,4,3].slice(0,step+1));
        }
    }
    const ranges = sessions.map(s=>s.span.map(BigInt)).sort(([a],[b])=>a<b ? -1 : 1);
    assert.deepEqual(ranges.map(([a,b])=>b-a),[90n,20n,30n].map(m=>m*60000000n));
    assert.equal(ranges[1][1]-ranges[2][0],10n*60000000n);
    let total = 0n, end = 0n;
    for (const [a,b] of ranges.slice(0,confirmed ? 3 : 1)) {
        if (b>end) {
            total += b-(a>end ? a : end);
            end = b;
        }
    }
    assert.equal(total,(confirmed ? 130n : 90n)*60000000n);
}

async function records(p,end) {
    await p.locator('nav .nav-item').nth(2).click();
    const row = p.locator('.session-toggle');
    await row.waitFor();
    assert.equal(await row.count(),1);
    const text = await row.innerText();
    assert(text.includes('14:00') && text.includes(end));
    await row.click();
    await p.locator('.expanded').waitFor();
}

async function readonly(browser,{mode,copy,file,versions}) {
    const batch = mode==='batch-offline';
    for (const [i,path] of [copy,file].entries()) {
        if (batch) batchSnapshot(path,i+1,versions[i]);
        else snapshot(path,i ? 90 : 120,i ? 3 : 2,versions[i]);
        const p = await browser.newPage({...options,offline:true});
        p.setDefaultTimeout(10000);
        let other = 0;
        p.on('pageerror',()=>other++);
        p.on('request',r=>{if (!r.url().startsWith('file:') || r.resourceType()!=='document') other++;});
        await p.goto(pathToFileURL(path).href);
        await p.locator('html:not(.restoring) .offline-label').first().waitFor();
        if (batch) {
            await p.locator('nav .nav-item').nth(2).click();
            assert.equal(await p.locator('.session-toggle').count(),3);
            await p.locator('.session-toggle').first().click();
            await p.locator('.expanded').waitFor();
            await p.locator('.batch-list>summary').click();
            assert.equal(await p.locator('.batch-list>details').count(),i+2);
        } else await records(p,i ? '15:30' : '16:00');
        assert.equal(await p.locator('.edit-bar,.edit-time,.save-edit,.start-review,.accept-estimate,'+
            '.toggle-batch,.review-controls,.pick-session,.batch-undo,.save-review').count(),0);
        await p.locator('nav .nav-item').nth(3).click();
        assert.equal(await p.locator('.startup-choice').count(),0);
        await p.close();
        assert.equal(other,0);
    }
    console.error((batch ? 'M11J1 offline copies=2 confirmed_min=130' : 'M11 offline copies=2 edited_min=120')+
        ' restored_min=90 script_errors=0 other_requests=0');
}

async function batchFlow(p,mode,file,origin,count) {
    const undo = mode==='revert';
    const entry = p.locator('.toggle-batch');
    await p.locator('nav .nav-item').nth(2).click();
    assert.equal(await p.locator('.session-toggle').count(),3);
    assert.equal(await p.locator('.review-controls,.pick-session,.confirm-selected').count(),0);
    assert.equal(await entry.count(),undo ? 0 : 1);
    batchSnapshot(file,undo ? 1 : 0);
    let action;
    if (!undo) {
        await entry.click();
        const all = p.locator('.review-controls .select-all');
        const picks = p.locator('.pick-session');
        action = p.locator('.confirm-selected');
        assert.equal(await picks.count(),2);
        assert(await action.isDisabled());
        await picks.first().check();
        assert.equal(await all.evaluate(node=>node.indeterminate),true);
        assert.equal(await p.locator('.expanded').count(),0);
        await all.click();
        assert(await all.isChecked());
        assert.equal(await p.locator('.pick-session:checked').count(),2);
    } else {
        await p.locator('.batch-list>summary').click();
        const group = p.locator('.batch-list>details').filter({has:p.locator('.batch-undo')});
        assert.equal(await group.count(),1);
        await group.locator('summary').click();
        action = group.locator('.batch-undo');
    }
    assert.equal(count('/begin')+count('/review')+count('/commit'),0);
    const response = name=>p.waitForResponse(r=>r.url()===origin+'/'+name);
    const preview = response('review');
    const start = Date.now();
    await action.click();
    const {before,after} = await (await preview).json();
    const dialog = p.locator('dialog.review');
    const save = dialog.locator('.save-review:enabled');
    await save.waitFor();
    const previewMs = Date.now()-start;
    assert.equal(BigInt(before.global),(undo ? 130n : 90n)*60000000n);
    assert.equal(BigInt(after.global),(undo ? 90n : 130n)*60000000n);
    assert.equal(count('/selection'),Number(!undo));
    assert.equal(count('/begin'),1);
    assert.equal(count('/review'),1);
    assert.equal(count('/commit'),0);
    if (!undo) {
        const card = p.locator('dialog.review.batch-confirm');
        assert.match(await card.locator('.batch-summary').innerText(),/2.*40/);
        assert.equal(await card.locator('.batch-crossing').count(),0);
        await card.locator('.batch-details>summary').click();
        assert.equal(await card.locator('.review-line:visible').count(),2);
    }
    const commit = response('commit');
    const submitted = Date.now();
    await save.click();
    const result = await (await commit).json();
    assert(result.status==='saved' && result.published);
    await dialog.waitFor({state:'detached'});
    await p.locator('.review-result').waitFor();
    assert.equal(await p.locator('.review-controls,.pick-session,.confirm-selected').count(),0);
    assert.equal(await p.locator('.session-toggle').count(),3);
    assert.equal(await entry.count(),Number(undo));
    assert.equal(count('/commit'),1);
    batchSnapshot(file,undo ? 2 : 1);
    console.error('M11J1 '+mode+' selected=2 commits=1 preview_ms='+previewMs+' save_ms='+(Date.now()-submitted));
}

async function live(browser,{mode,url,file,pid}) {
    const first = mode==='save';
    const p = await browser.newPage(options);
    p.setDefaultTimeout(10000);
    const {origin} = new URL(url);
    const paths = [];
    let errors = 0;
    p.on('pageerror',()=>errors++);
    p.on('request',r=>{
        const address = new URL(r.url());
        if (address.origin!==origin) errors++;
        if (r.method()==='POST') paths.push(address.pathname);
    });
    p.on('response',r=>{if (r.status()>=400) errors++;});
    const count = name=>paths.filter(x=>x===name).length;
    const start = Date.now();
    await p.goto(url);
    const doc = await p.locator('html').elementHandle();
    if (first) {
        await p.locator('.edit-bar[data-mode=guide]').waitFor();
        await p.locator('.start-review:enabled').click();
        await p.locator('.import-result').waitFor();
    }
    await p.locator('.edit-bar[data-mode=browse]').waitFor();
    assert.equal(await p.locator('nav .nav-item').first().getAttribute('aria-current'),'page');
    assert(p.url()===origin+'/');
    assert.equal(count('/guide'),Number(first));
    const readyMs = Date.now()-start;
    const timing = (mode==='batch'||mode==='revert') ? await batchFlow(p,mode,file,origin,count) :
        await editFlow(browser,p,pid,first,file,origin,count);
    assert(await doc.evaluate(node=>node===document.documentElement));
    assert.equal(p.context().pages().length,1);
    assert.equal(count('/exchange'),1);
    assert.equal(count('/commit'),first ? 2 : 1);
    assert.equal(errors,0);
    const closed = Date.now();
    await p.close();
    process.stdout.write(String(closed)+'\n');
    console.error('M11 foreground product mode='+mode+' same_document=1 commits='+count('/commit')+
        ' normal_close=1 navigation_ms='+readyMs+(timing||''));
}

async function editFlow(browser,p,pid,first,file,origin,count) {
    snapshot(file,first ? 90 : 120,first ? 1 : 2);
    if (first) await sample(browser,p,'browse',pid);
    await records(p,first ? '15:30' : '16:00');
    assert.equal(await p.locator('.toggle-batch,.pick-session,.review-controls').count(),0);
    const opened = Date.now();
    let formMs;
    if (first) {
        await p.locator('.session-actions .edit-time').click();
        await p.locator('dialog input[type=time]').last().waitFor();
        formMs = Date.now()-opened;
        await sample(browser,p,'edit',pid);
        await p.locator('dialog input[type=time]').last().fill('16:00');
    } else {
        const language = ['zh-CN','zh-TW','en-US','ja-JP'].indexOf(await p.locator('html').getAttribute('lang'));
        assert(language>=0);
        await p.locator('.expanded summary').filter({hasText:catalog['records.more'][language]}).click();
        await p.getByRole('button',{name:catalog['ui.UndoLastChange'][language],exact:true}).click();
    }
    const save = p.locator('dialog .save-edit:enabled');
    await save.waitFor();
    assert.equal(count('/commit'),Number(first));
    const commit = p.waitForResponse(r=>r.url()===origin+'/commit');
    const submitted = Date.now();
    await save.click();
    const result = await (await commit).json();
    assert(result.status==='saved' && result.published);
    await p.locator('dialog').waitFor({state:'detached'});
    await p.locator('.session-toggle').filter({hasText:first ? '16:00' : '15:30'}).waitFor();
    snapshot(file,first ? 120 : 90,first ? 2 : 3);
    const publishedMs = Date.now()-submitted;
    if (!first) {
        await p.locator('nav .nav-item').nth(3).click();
        const startup = p.locator('.startup-choice:enabled');
        assert.equal(await startup.inputValue(),'0');
        for (const n of ['2','0']) {
            await startup.selectOption(n);
            await p.waitForFunction(value=>document.querySelector('.startup-choice:enabled')?.value===value,n);
            assert.equal(await p.locator('.startup input').isChecked(),false);
        }
    }
    return (first ? ' form_ms='+formMs : '')+' save_ms='+publishedMs;
}

(async()=>{
    const cfg = JSON.parse(fs.readFileSync(0,'utf8'));
    const b = await chromium.launch({channel:'msedge',headless:true,
        args:['--disable-background-networking','--disable-sync','--disable-component-update']});
    try {
        if (['offline','batch-offline'].includes(cfg.mode)) await readonly(b,cfg);
        else await live(b,cfg);
    } finally { await b.close(); }
})().catch(e=>{
    const line = e.stack?.match(/m11-smoke\.cjs:(\d+):/)?.[1] || '?';
    console.error('M11 smoke failed at line '+line+' ('+e.name+')');
    process.exitCode=1;
});
