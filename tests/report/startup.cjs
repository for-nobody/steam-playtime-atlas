'use strict';
const assert=require('node:assert/strict'),{chromium}=require('playwright');
const catalog=require('../../src/messages.json');
const fs=require('node:fs');
(async()=>{
    const began=Date.now();
    const {url,kind,lang,file,dispatch,host}=JSON.parse(fs.readFileSync(0,'utf8'));
    const b=await chromium.launch({channel:'msedge',args:['--disable-background-networking','--disable-sync','--disable-component-update']});
    const browserMs=Date.now()-began;
    try{
        const p=await b.newPage({locale:'en-US',offline:kind==='fallback',viewport:{width:1000,height:850},reducedMotion:'reduce'});
        const find=s=>p.locator(s).first(),click=sel=>find(sel).click();
        p.setDefaultTimeout(7500);
        const hits=[],failures=[];
        const origin=new URL(url).origin;
        p.on('pageerror',()=>failures.push('pageerror'));
        p.on('request',r=>{
            const u=new URL(r.url());
            if(kind==='fallback'?u.protocol!=='file:'||r.resourceType()!=='document':u.origin!==origin)
                failures.push(r.resourceType());
            if(r.method()==='POST')hits.push(u.pathname);
        });
        const count=path=>hits.filter(x=>x===path).length;
        const end=async()=>{
            assert.deepEqual(failures,[]);
            assert.equal(p.context().pages().length,1);
            assert.equal(count('/exchange'),1);
            assert.equal(await find('.expiry').isVisible(),false);
            assert.equal(await find('.renew-session').isVisible(),false);
            if(kind==='browse'&&lang===4){
                // The host also verifies exit and port release after pagehide.
                await p.close();
                return;
            }
            await click('.end-session');
            await p.locator('header').waitFor({state:'detached'});
            assert.equal(count('/close'),1);
            assert.doesNotMatch(await p.locator('body').innerText(),/XXGame/);
        };
        const snapshot=()=>JSON.parse(fs.readFileSync(file,'utf8').match(/id="snapshot"[^>]*>(.*?)<\/script>/s)[1]);
        const records=async n=>{
            await p.locator('nav .nav-item').nth(2).click();
            assert.equal(await find('select:has(option[value="estimated"])').inputValue(),'all');
            assert.equal(await p.locator('.session-toggle').count(),n);
        };
        const start=Date.now();await p.goto(url);
        if(kind==='fallback'){
            await find('.readonly-fallback').waitFor();
            assert.match(await find('.readonly-fallback').innerText(),/PlaytimeAtlas\.exe/);
            assert.equal(await find('.offline-label').innerText(),catalog['mode.offline'][0]);
            await records(4);
            await click('.session-toggle');
            assert.equal(await p.locator('.edit-bar,.edit-strong,dialog').count(),0);
            assert.deepEqual([hits,failures],[[],[]]);
            return;
        }
        if(['empty','missing','v01','p3','browse'].includes(kind)){
            await find('.edit-bar[data-mode=browse]').waitFor();
            assert.equal(p.url(),origin+'/');
            assert.equal(await p.locator('nav .nav-item').first().getAttribute('aria-current'),'page');
            assert.equal(await p.locator('.finish-guide,.later-review,.offline-label').count(),0);
            assert.equal(snapshot().sessions.length,kind==='empty'?0:['v01','p3'].includes(kind)?329:4);
            assert.doesNotMatch(await find('footer').innerText(),/--dashboard| · v\d/);
            if(kind==='missing')assert.equal(snapshot().coverage,'Unavailable');
            if(kind==='empty')assert.equal(await p.locator('.start-review').count(),0);
            if(kind==='browse')await records(4);
            if(kind==='v01'||kind==='p3'){
                await p.getByRole('button',{name:catalog['ui.Sessions'][0],exact:true}).click();
                const open=p.getByRole('button',{name:/22:15/}).first();
                await open.press('Enter');
                assert.equal(await p.locator('.expanded .edit-time,.expanded .calendar-basis').count(),0);
                assert.equal(await p.locator('.expanded .session-actions .link').count(),2);
                await open.press('Enter');
                await p.getByRole('button',{name:/14:00.*15:30/s}).first().click();
                assert.equal(await p.locator('.calendar-basis:visible').count(),0);
                await p.getByRole('button',{name:catalog['records.edit'][0],exact:true}).click();
                await p.locator('dialog').waitFor();
                assert.equal(await p.locator('select.language').count(),1);
                const cancel=p.waitForResponse(r=>r.url()===origin+'/cancel');
                await p.getByRole('button',{name:catalog['ui.Cancel'][0],exact:true}).click();
                assert.equal((await (await cancel).json()).mode,'browse');
                assert.equal(count('/begin'),1);
                assert.equal(await p.locator('dialog').count(),0);
                await p.getByRole('button',{name:'XXGame B',exact:true}).click();
                await p.getByRole('combobox',{name:catalog['ui.Date'][0],exact:true}).selectOption('day');
                await p.getByLabel(catalog['records.day'][0],{exact:true}).fill('2032-03-26');
                assert.equal(await p.locator('.session-toggle').count(),1);
                const add=p.getByRole('button',{name:catalog['records.addEnd'][0],exact:true});
                const opening=Date.now();
                await add.press('Enter');
                await p.locator('dialog').waitFor();
                if(kind==='p3'){
                    const opened=Date.now();
                    const input=p.locator('.session dialog input[type=time]:visible');
                    assert.equal(await input.count(),1);
                    await input.fill('23:00');
                    await find('.save-edit:enabled').waitFor();
                    assert.match(await find('.edit-preview').innerText(),/7 小时 45 分.*\+4 小时 15 分/);
                    assert.equal(snapshot().sessions[320].versions.length,1);
                    await p.locator('dialog .language').selectOption('3');
                    assert.match(await input.inputValue(),/^23:00/);
                    await p.locator('dialog .language').selectOption('1');
                    const saving=Date.now();
                    await click('.save-edit');
                    await p.locator('dialog').waitFor({state:'detached'});
                    await p.locator('.edit-note').filter({hasText:'已保存'}).waitFor();
                    assert.equal(count('/commit'),1);
                    assert.equal(count('/begin'),2);
                    assert.equal(snapshot().sessions[320].versions.length,2);
                    assert.equal(await p.getByLabel(catalog['records.day'][0],{exact:true}).inputValue(),'2032-03-26');
                    console.error('P3 open_ms='+(opened-opening)+' saved_ms='+(Date.now()-saving)+' clicks=1 delta_minutes=255');
                    await end();return;
                }
                const release=p.waitForResponse(r=>r.url()===origin+'/cancel');
                await p.getByRole('button',{name:catalog['ui.Cancel'][0],exact:true}).click();
                assert.equal((await (await release).json()).mode,'browse');
                assert.equal(count('/begin'),2);
                assert.equal(await p.locator('.session-toggle').count(),1);
                assert.equal(snapshot().sessions[320].versions.length,1);
            }
            assert.equal(count('/guide')+count('/commit'),0);
            console.error('P1 '+kind+' ready_and_check_ms='+(Date.now()-start));
            await end();
            return;
        }
        if(kind==='large')p.setDefaultTimeout(60000);
        await find('.edit-bar[data-mode=guide]').waitFor();
        await find('.welcome-band .logo').waitFor();
        const marks=await p.locator('header .brand .logo,.welcome-band .logo').evaluateAll(nodes=>nodes.map(mark=>({
            hidden:mark.getAttribute('aria-hidden'),transform:getComputedStyle(mark).transform,
            bars:[...mark.children].map(bar=>{
                const css=getComputedStyle(bar);
                return [css.width,css.height,css.backgroundImage,css.opacity];
            })
        })));
        assert.equal(marks.length,2);
        assert.equal(marks[0].hidden,'true');
        assert.equal(marks[0].bars.length,3);
        assert.deepEqual(marks[1],marks[0]);
        const ready=async()=>find('.start-review:enabled').waitFor();
        const advanced=async()=>{
            await click('.guide-card details>summary');
            await click('.guide-card details details>summary');
        };
        await ready();
        const first=Date.now();
        assert.equal(await p.locator('nav,.hero,.fill-calendar,.review-controls').count(),0);
        assert.equal(await find('.expiry').isVisible(),false);
        assert.equal(count('/review'),1);
        assert.equal(count('/commit'),0);
        assert.equal(p.url(),origin+'/');
        const initialDocument=await p.locator('html').elementHandle();
        await find('select.language').selectOption(String(lang));
        assert.equal(await p.locator('html').getAttribute('lang'),['zh-CN','zh-TW','en-US','ja-JP'][lang-1]);
        assert.equal(count('/review'),1);
        if(kind==='welcome'){
            const content=await find('.guide-card').innerText();
            assert.match(content,/18/);assert.match(content,/23.*20/);
            assert.match(content,/2026-12-14.*2026-12-20/);
            const toggle=find('.guide-card summary');
            await toggle.focus();await p.keyboard.press('Enter');
            const items=await p.locator('.welcome-games .row').allInnerTexts();
            assert.equal(items.length,4);
            assert.match(items.join(' '),/12.*40.*5.*40.*3.*5.*1.*55/s);
            await p.keyboard.press('Enter');
            await p.setViewportSize({width:360,height:740});
            await find('select.language').selectOption(String(lang%4+1));
            assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
            await find('select.language').selectOption(String(lang));
            assert.equal(count('/review'),1);
            assert(snapshot().sessions.every(s=>!s.counted&&s.versions.length===1));
        }
        if(kind==='large'){
            assert.match(await find('.welcome-batch').innerText(),/10,000.*1/);
            assert.equal(count('/selection'),53);
        }
        if(kind==='zero')assert((await find('.guide-net').innerText()).includes(catalog['ui.0Seconds'][lang-1]));
        if(kind==='full'){
            assert((await find('.guide-card').innerText()).includes(catalog['wizard.found.other'][lang-1].replace('{count}',3)));
            assert.match(await find('.guide-net').innerText(),/1/);
        }
        if(kind==='later')await click('.later-review');
        else if(kind==='off'){await advanced();await click('.dismiss-guide');}
        else if(kind==='close'){await p.close();return;}
        else{
            if(['partial','resume','full'].includes(kind)){
                // S13 has matching endpoints but no rule. Only the user's
                // explicit choice in advanced options can fill both days.
                await advanced();
                assert.equal(await find('.welcome-offset').isChecked(),false);
                if(kind==='partial'){
                    await click('.welcome-choices .select-all');await click('.pick-session');
                }
                await click('.welcome-offset');await ready();
                assert.match(await find('.welcome-body .warn').textContent(),/^$/);
            }
            assert.equal(count('/commit'),0);
            if(kind==='full'&&lang===3){
                await p.route('**/commit',async r=>{await r.fetch();await r.abort();},{times:1});
            }
            const clicking=Date.now();
            if(kind==='welcome'){
                await find('.start-review').focus();
                await p.keyboard.press('Enter');
            }else await find('.start-review').evaluate(node=>{node.click();node.click();});
            if(kind==='full'&&lang===3){
                await p.getByRole('button',{name:catalog['review.check'][2]}).click();
                assert.equal(count('/result'),1);
            }
            await find('.edit-bar[data-mode=browse]').waitFor();
            await find('.import-result').waitFor();
            const now=Date.now();
            console.error('S13 '+kind+' language='+lang+' dispatch_ms='+dispatch+' host_ms='+host+
                ' browser_ms='+browserMs+' ready_ms='+(first-start)+' pause_ms='+(clicking-first)+
                ' click_to_overview_ms='+(now-clicking)+' total_ms='+(now-began+host)+' previews='+count('/review'));
            assert.equal(count('/commit'),1);
            assert.equal(await p.locator('.start-review,.finish-guide').count(),0);
            if(kind==='welcome'){
                assert.match(await find('.import-result').innerText(),/18/);
                assert.equal(await p.locator('.timeline .piece').count(),18);
                assert.equal(snapshot().sessions.filter(s=>s.counted&&s.versions.length===2).length,18);
                assert.equal(await p.locator('.guide-card,.exceptions,.record-hint').count(),0);
                assert.equal(await p.locator('.import-result').count(),1);
                const firstBar=find('.timeline .piece');
                await firstBar.press('Enter');
                assert.equal(await p.locator('.session-toggle[aria-expanded=true]').count(),1);
                await p.keyboard.press('Escape');
                await find('.timeline .piece:focus').waitFor();
                await find('.overview-records').press('Enter');
                assert.equal(await p.locator('.session-toggle').count(),10);
                assert.equal(await find('select:has(option[value=estimated])').inputValue(),'all');
                await p.keyboard.press('Escape');
                assert.equal(await p.locator('.hero').count(),1);
                assert.equal(count('/commit'),1);
                assert.equal(count('/begin'),0);
            }
            if(kind==='undated'){
                assert.equal(await p.locator('.timeline .piece').count(),0);
                assert(snapshot().sessions.every(s=>s.counted&&s.periods.length===0));
            }
            if(kind==='large'){
                assert.equal(snapshot().sessions.filter(s=>s.counted).length,10000);
                await click('.resume-guide');await ready();
                assert.equal(count('/resume'),1);
                assert.equal(count('/selection'),54);
                await click('.start-review');
                await find('.edit-bar[data-mode=browse]').waitFor();
                assert.deepEqual(snapshot().batches.map(g=>g.members.length),[10000,1]);
            }
        }
        await find('.edit-bar[data-mode=browse]').waitFor();
        assert(await initialDocument.evaluate(node=>node===document.documentElement));
        assert.equal(await p.locator('.hero').count(),1);
        assert.equal(p.context().pages().length,1);
        assert.equal(count('/exchange'),1);
        assert.equal(count('/guide'),kind==='large'?2:1);
        if(['partial','later'].includes(kind))await find('.resume-guide').waitFor();
        if(['welcome','zero','large'].includes(kind)){await end();return;}
        if(['full','resume'].includes(kind)){
            assert((await find('.calendar-status').innerText()).includes('2'+catalog['ui.h'][lang-1]));
            assert.equal(await p.locator('.timeline .piece').count(),4);
            assert.equal(await p.locator('.rank-item').count(),2);
            // F has no whole-session calendar evidence. Only after entering
            // browsing may the user opt in to a separate calendar operation.
            assert.equal(await p.locator('.fill-calendar').count(),1);
            assert.equal(count('/begin'),0);
            assert.match(await find('.timeline .piece').getAttribute('aria-label'),/2024-06-10/);
            assert.equal(await find('[data-day="2024-06-11"]').getAttribute('data-micros'),'3600000000');
            await find('.week-selector').selectOption({index:0});
            await click('.recent-week');
            assert.equal(await p.locator('.timeline .piece').count(),4);
            const data=snapshot();
            assert.equal(data.sessions.filter(s=>s.counted).length,4);
            assert.deepEqual(data.sessions.map(s=>s.periods.length),[0,1,1,0]);
            if(kind==='full'){
                await click('.import-undo');
                await find('.review .save-review').waitFor();
                assert.equal(count('/commit'),1);
                const cancelled=p.waitForResponse(r=>r.url()===origin+'/cancel');
                await click('.review-cancel');
                assert.equal((await cancelled).status(),200);
            }
            assert.equal(data.sessions.reduce((a,s)=>a+s.versions.length-1,0),3);
        }
        await records(4);
        await end();
    }finally{await b.close();}
})().catch(e=>{console.error(e.stack?.replace(/https?:\S+/g,'[local]').slice(0,430));process.exitCode=1;});
