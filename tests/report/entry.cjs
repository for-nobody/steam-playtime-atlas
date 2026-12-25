'use strict';
const assert=require('node:assert/strict'),{chromium}=require('playwright');
const messages=require('../../src/messages.json');
// The tray issues real single-use launches directly to this process via stdin.
// Do not record addresses, bearer data or traces.
(async()=>{
    const {pages}=JSON.parse(require('node:fs').readFileSync(0,'utf8'));
    const browser=await chromium.launch({channel:'msedge',headless:true,
        args:['--disable-background-networking','--disable-sync','--disable-component-update']});
    try{
        const context=await browser.newContext({locale:'en-US',reducedMotion:'reduce',serviceWorkers:'block'});
        const tabs=[],issues=[],calls=[];
        for(const [i,url] of pages.entries()){
            const page=await context.newPage();
            tabs.push(page);page.setDefaultTimeout(10000);
            page.on('pageerror',()=>issues.push('script'));
            page.on('request',r=>{
                const current=new URL(r.url());
                if(current.origin!==new URL(pages[0]).origin)issues.push('external');
                if(r.method()==='POST')calls.push(current.pathname);
            });
            await page.goto(url);
            await page.locator('html:not(.restoring) .edit-bar[data-mode="browse"]').waitFor();
            assert.equal(await page.locator('html').getAttribute('lang'),'zh-CN');
            assert.equal(await page.locator('nav .nav-item').nth([0,2,2,3][i]).getAttribute('aria-current'),'page');
            assert.equal(await page.locator('.expiry-notice').isVisible(),false);
            assert.equal(await page.locator('.welcome-view,.offline-label').count(),0);
            if(i===1||i===2){
                assert.equal(await page.locator('select:has(option[value="estimated"])').inputValue(),i===1?'all':'pending');
                assert.equal(await page.locator('.session-toggle').count(),i===1?4:3);
            }
            if(i===3){
                await page.locator('.diagnostics[open] summary').waitFor();
                assert.equal(await page.locator('.startup-choice:enabled').inputValue(),'2');
                assert.equal(await page.locator('select.language').count(),1);
            }
        }
        const end=async page=>{
            await page.locator('.end-session').click();
            await page.locator('header').waitFor({state:'detached'});
            assert(!(await page.locator('body').innerText()).includes('XXGame'));
        };
        await end(tabs[0]);
        const p=tabs[1];
        await p.bringToFront();
        // Oldest is the ordinary observed row. Estimated rows prioritize confirmation.
        await p.locator('.session-toggle').last().click();
        const [begin]=await Promise.all([p.waitForResponse(r=>r.url().endsWith('/begin')),
            p.locator('.session-actions .edit-time').click()]);
        assert.equal((await begin.json()).mode,'scoped');
        await p.locator('dialog.inline-editor[open]').waitFor();
        const [cancel]=await Promise.all([p.waitForResponse(r=>r.url().endsWith('/cancel')),
            p.getByRole('button',{name:messages['ui.Cancel'][0],exact:true}).click()]);
        assert.equal((await cancel.json()).mode,'browse');
        assert.equal(context.pages().length,4);
        await end(tabs[3]);await end(tabs[2]);await end(p);
        assert.deepEqual(issues,[]);
        assert.deepEqual(['/exchange','/close','/begin','/cancel','/guide','/commit'].map(path=>calls.filter(route=>path===route).length),[4,4,1,1,0,0]);
        console.error('M11G Edge pages=4 rows=4 pending=3 diagnostics=1 begin=1 cancel=1 guide=0 commits=0 explicit_end=4');
    }finally{await browser.close();}
})().catch(error=>{console.error('M11G entry',error.name,error.stack?.match(/entry\.cjs:\d+/)?.[0]);process.exitCode=1;});
