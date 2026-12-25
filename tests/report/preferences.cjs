'use strict';
const {chromium}=require('playwright');
const assert=require('node:assert/strict'),{pathToFileURL}=require('node:url');
const messages=require('../../src/messages.json');
module.exports=async function preferences(cfg,ask){
    const browser=await chromium.launch({channel:'msedge',headless:true,
        args:['--disable-background-networking','--disable-sync','--disable-component-update']});
    const ctx=await browser.newContext({locale:'zh-CN',colorScheme:'light',reducedMotion:'reduce',
        viewport:{width:360,height:810},hasTouch:true,serviceWorkers:'block'});
    const issues=[],shell=[];
    let p;
    const open=async(url,denied=false)=>{
        p=await ctx.newPage();p.setDefaultTimeout(8500);
        if(denied)await p.addInitScript(()=>{Object.defineProperty(window,'indexedDB',{get(){throw new DOMException('disabled','SecurityError');}});});
        p.on('pageerror',()=>issues.push('script'));
        p.on('request',req=>{if(!req.url().startsWith('file:')&&new URL(req.url()).origin!==new URL(url).origin)issues.push('external');});
        p.on('request',req=>{
            if(!req.url().endsWith('/preferences'))return;
            const {action}=req.postDataJSON();
            if(action==='folder'||action==='login')shell.push(action);
        });
        await p.goto(url);
        await p.waitForSelector('html:not(.restoring) nav');
    };
    const nav=i=>p.locator('nav .nav-item').nth(i).tap();
    const loc=s=>p.locator(s);
    const startup=async n=>{
        await loc('.startup-choice').selectOption(String(n));
        await p.waitForFunction(n=>document.querySelector('.startup-choice:enabled')?.value===String(n),n);
        assert.equal(await loc('.startup input').isChecked(),false);
    };
    const saved=()=>p.waitForSelector('.appearance-status[data-state="settings.localSaved"],.appearance-status[data-state="settings.browserSaved"]');
    const help=async(i,from='header')=>{
        const trigger=loc(from+' .help-open');
        await trigger.focus();
        await p.keyboard.press('Enter');
        await loc('.task-help').waitFor();
        assert.equal(await loc('.task-help h2').innerText(),messages['tips.open'][i]);
        assert((await loc('.task-help').innerText()).includes(messages['tips.updatePath'][i]));
        await p.keyboard.press('Escape');
        await loc('.task-help').waitFor({state:'detached'});
        assert.equal(await trigger.evaluate(e=>e===document.activeElement),true);
    };
    const settings=async(local)=>{
        await nav(3);
        assert.equal(await loc('.settings-group').count(),6);
        assert.equal(await loc('select.language').count(),1);
        assert.equal(await loc('.settings-group .hero,.settings-group .art').count(),0);
        assert.equal(await loc('.startup-choice').count(),Number(local));
        assert.equal(await loc('.import-history').count(),Number(local));
        assert.equal(await loc('.image-options input').first().isVisible(),false);
        assert(!/#(?:[a-f0-9]{6})|16 MiB/iu.test(await loc('main').innerText()));
        if(local)await loc('.startup-choice:enabled').waitFor();
    };
    const language=async(i,local)=>{
        await loc('.language').selectOption(String(i+1));
        await loc('.language-status[data-state="settings.'+(local?'local':'browser')+'Saved"]').waitFor();
        await help(i);
        assert(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    };
    const configure=async()=>{
        await loc('.appearance .switch button').last().tap();await saved();
        await loc('.swatch').nth(1).tap();await saved();
        await loc('.motion-options summary').click();
        await loc('.motion-options select').selectOption('extra');await saved();
        await loc('.effects input[type=checkbox]').first().uncheck();await saved();
    };
    const restored=async local=>{
        await settings(local);
        assert.equal(await loc('.language').inputValue(),'4');
        assert.equal(await loc('.swatch').nth(1).getAttribute('aria-pressed'),'true');
        assert.equal(await loc('.effects input[type=checkbox]').first().isChecked(),false);
        assert.equal(await loc('.effects select').inputValue(),'extra');
        assert.equal(await loc('html.light').count(),0);
        assert.equal(await loc('html.protect').count(),1);
        assert.equal(await loc('.appearance .switch button').last().getAttribute('aria-pressed'),'true');
    };
    try{
        const file=pathToFileURL(cfg.file).href;
        await open(file);await settings(false);
        for(let i=0;i<4;i++)await language(i,false);
        await configure();await p.close();await open(file);await restored(false);
        await nav(2);await loc('.record-hint button').click();
        assert.equal(await loc('.record-hint').count(),0);
        await help(3);await p.reload();await loc('html:not(.restoring) nav').waitFor();await nav(2);
        assert.equal(await loc('.record-hint').count(),0);
        await p.close();
        await open(file,true);await nav(2);assert.equal(await loc('.record-hint').count(),0);
        await help(0);await settings(false);await loc('.swatch').nth(2).tap();
        await loc('.appearance-status[data-state="settings.notSaved"]').waitFor();
        await p.close();
        await open(cfg.url);await nav(2);
        await loc('.record-hint').waitFor();
        const written=p.waitForResponse(r=>r.url().endsWith('/preferences')&&r.status()===200);
        await loc('.session-toggle').first().tap();await written;
        assert.equal(await loc('.record-hint').count(),0);
        if(await loc('.game-picker').isVisible())await loc('.game-picker').click();
        await loc('.archive-item').nth(1).click();
        await loc('.game-actions summary').click();
        await p.getByRole('button',{name:messages['ui.EditAlias'][0],exact:true}).click();
        const draft=loc('dialog.editor textarea').first();
        await draft.fill('XXGame A');
        await help(0,'dialog.editor');
        assert.equal(await draft.inputValue(),'XXGame A');
        await p.keyboard.press('Escape');
        await loc('dialog.editor').waitFor({state:'detached'});
        await settings(true);
        assert.equal(await loc('.startup-choice').inputValue(),'0');
        assert.equal(await loc('.language').inputValue(),'1');
        for(let i=0;i<4;i++)await language(i,true);
        await startup(1);await startup(2);await configure();
        await loc('.login-options summary').click();
        assert.deepEqual(shell,[]);
        await loc('.startup input').check();
        await loc('.startup-choice:enabled').waitFor();
        assert.equal(await loc('.startup input').isChecked(),false);
        assert.equal(await loc('.startup output').innerText(),messages['settings.notSaved'][3]);
        const next=await ask('browse');
        assert.notEqual(new URL(next).port,new URL(cfg.url).port);
        await p.close();await open(next);await nav(2);
        assert.equal(await loc('.record-hint').count(),0);
        await restored(true);
        assert.equal(await loc('.startup-choice').inputValue(),'2');
        await loc('.reset-appearance').click();
        await loc('.wall-status[data-state="wall.cleared"]').waitFor();
        await loc('.startup-choice:enabled').waitFor();
        assert.equal(await loc('.startup-choice').inputValue(),'2');
        assert.equal(await loc('.language').inputValue(),'4');
        assert.equal(await loc('.swatch').first().getAttribute('aria-pressed'),'true');
        assert.equal(await loc('.effects input[type=checkbox]').first().isChecked(),true);
        await startup(0);await p.close();
        await open(await ask('browse'));await settings(true);
        assert.equal(await loc('.startup-choice').inputValue(),'0');
        assert.deepEqual(shell,['login']);
        assert.deepEqual(issues,[]);
        console.error('M11F settings=6 modes=3 languages=4 offline-denied=1 login-denied=1 choices=0/1/2/0 hints=2 drafts=1 ports=3');
    }finally{await browser.close();}
};
