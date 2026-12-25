'use strict';
const assert=require('node:assert/strict'),{chromium}=require('playwright'),os=require('node:os');
const {pathToFileURL}=require('node:url'),fs=require('node:fs'),path=require('node:path');
module.exports=async function wall(cfg,ask){
    const root=fs.mkdtempSync(path.join(os.tmpdir(),'atlas-appearance-')),profile=path.join(root,'profile');
    const copy=path.join(root,'copy.html'),file=pathToFileURL(cfg.file).href;
    const html=fs.readFileSync(cfg.file);
    fs.writeFileSync(copy,html,{flag:'wx'});
    let ctx,p;
    const boot=async()=>{
        ctx=await chromium.launchPersistentContext(profile,{channel:'msedge',headless:true,locale:'zh-CN',
            reducedMotion:'reduce',viewport:{width:1280,height:900},colorScheme:'dark',serviceWorkers:'block',
            args:['--disable-background-networking','--disable-sync','--disable-component-update']});
        await ctx.addInitScript(()=>{
            const close=ImageBitmap.prototype.close,create=window.createImageBitmap;
            window.live=0;
            window.createImageBitmap=async(...args)=>{const b=await create(...args);window.live++;return b;};
            ImageBitmap.prototype.close=function(){window.live--;close.call(this);};
        });
    };
    const heap=async stage=>{
        const dev=await ctx.newCDPSession(p);
        await dev.send('HeapProfiler.collectGarbage');
        const {usedSize}=await dev.send('Runtime.getHeapUsage');
        console.error('S16 '+stage+' js_bytes='+usedSize+' bitmaps='+await p.evaluate(()=>window.live));
        await dev.detach();
    };
    const nav=i=>p.locator('nav .nav-item').nth(i).click();
    const settings=async()=>{
        await nav(3);assert.equal(await p.locator('.hero').count(),0);assert.equal(await p.locator('.swatch').count(),4);
        assert.equal(await p.locator('.settings-group').count(),6);
        if(!await p.locator('.trial').isVisible())await p.locator('.image-options summary').click();
    };
    const ready=async()=>p.waitForSelector('html:not(.restoring) nav');
    const open=async(url=file)=>{
        p=await ctx.newPage();p.setDefaultTimeout(30000);
        await p.goto(url);await ready();
    };
    const upload=async buffer=>p.locator('input[type=file]').setInputFiles({name:'synthetic-unused-file.png',mimeType:'image/png',buffer});
    const status=s=>p.waitForFunction(s=>document.querySelector('.wall-status')?.dataset.state===s,s);
    const color=async(css,w=111,h=83)=>Buffer.from(await p.evaluate(([css,w,h])=>{
        const c=document.createElement('canvas');c.width=w;c.height=h;
        const g=c.getContext('2d');g.fillStyle=css;g.fillRect(0,0,w,h);
        return c.toDataURL().split(',')[1];
    },[css,w,h]),'base64');
    const check=async(w,blur=12,opacity=72)=>{
        await ready();
        await p.waitForFunction(w=>document.querySelector('#wall canvas')?.width===w,w);
        await settings();
        const values=await p.locator('.slider input').evaluateAll(list=>list.map(e=>Number(e.value)));
        assert.deepEqual(values.slice(0,2),[blur,opacity]);
    };
    const sliders=async(blur,opacity)=>{
        for(const [i,v] of [blur,opacity].entries()){
            await p.locator('.slider input').nth(i).evaluate((e,v)=>{
                e.value=v;e.dispatchEvent(new Event('input'));e.dispatchEvent(new Event('change'));
            },v);
            await status('wall.material');
        }
    };
    const pixels=async name=>{
        await p.screenshot({path:path.join(root,name+'-settings.png')});
        await nav(0);
        const hero=p.locator('.hero');
        await hero.scrollIntoViewIfNeeded();
        assert(await hero.isVisible());
        const box=await hero.boundingBox();
        const png=await p.screenshot({path:path.join(root,name+'.png')});
        return p.evaluate(async({png,x,y})=>{
            const image=new Image();image.src='data:image/png;base64,'+png;await image.decode();
            const canvas=document.createElement('canvas');canvas.width=image.width;canvas.height=image.height;
            const g=canvas.getContext('2d');g.drawImage(image,0,0);
            const rgb=(x,y)=>[...g.getImageData(x,y,1,1).data].slice(0,3);
            return [rgb(x,y),rgb(1262,875)];
        },{png:png.toString('base64'),x:Math.floor(box.x+box.width*.87),y:Math.floor(box.y+box.height*.5)});
    };
    const clear=async()=>{await p.locator('.material button').nth(1).click();await status('wall.cleared');};
    try{
        await boot();await open();await check(1120);
        await heap('baseline');
        const a=await color('#ff5200'),b=await color('#00ffd0',133);
        await pixels('builtin');await settings();
        await upload(a);await status('wall.saved');
        const warm=await pixels('warm');
        assert(!await p.locator('.hero .art').isVisible());
        await settings();await p.locator('.swatch').nth(2).click();
        await upload(b);await status('wall.saved');
        const cool=await pixels('cool');
        for(let i=0;i<2;i++){
            assert(warm[i][0]>cool[i][0]+3);
            assert(cool[i][1]>warm[i][1]+3);
        }
        console.error('S15 RGB hero/wall warm='+JSON.stringify(warm)+' cool='+JSON.stringify(cool));
        await p.emulateMedia({colorScheme:'light'});
        await settings();
        for(const css of ['#fff','#000']){
            await upload(await color(css));await status('wall.saved');await pixels(css==='#fff'?'white':'black');await settings();
        }
        await p.emulateMedia({forcedColors:'active'});await p.setViewportSize({width:360,height:850});
        assert(await p.locator('h1').isVisible());
        await p.emulateMedia({forcedColors:'none',colorScheme:'dark'});
        await p.setViewportSize({width:1280,height:900});
        const source=path.join(root,'synthetic-unused-file.png');
        fs.writeFileSync(source,a,{flag:'wx'});
        await p.locator('input[type=file]').setInputFiles(source);await status('wall.saved');fs.unlinkSync(source);
        await sliders(17,64);
        assert(fs.readFileSync(cfg.file).equals(html));
        await p.close();await open();await check(111,17,64);
        await ctx.close();await ask('rebuild');await boot();await open();await check(111,17,64);
        await p.locator('.trial').check();await upload(b);await check(133,17,64);
        await p.reload();await check(111,17,64);
        await upload(Buffer.from('invalid'));await status('ui.UnreadableOrOversizedImagePrevious');
        for(const buffer of [Buffer.alloc(16*1024*1024+1),await color('#123456',8200,1)]){
            await upload(buffer);await status('ui.UnreadableOrOversizedImagePrevious');
        }
        await p.evaluate(()=>{IDBObjectStore.prototype.put=()=>{throw new DOMException('full','QuotaExceededError');};});
        await upload(b);await status('wall.failed');
        assert.equal(await p.locator('#wall canvas').evaluate(c=>c.width),111);
        await p.reload();await check(111,17,64);
        for(let i=0;i<4;i++){await upload(a);await upload(b);}
        await check(133,17,64);await status('wall.saved');
        await p.waitForFunction(()=>window.live===1);
        await heap('after-eight');
        await upload(a);await clear();
        await check(1120,17,64);
        assert.equal(await p.evaluate(()=>window.live),0);
        await pixels('restored');assert(await p.locator('.hero .art').isVisible());
        await settings();await upload(a);await status('wall.saved');
        await open(pathToFileURL(copy).href);await check(1120);
        await open();await check(111,17,64);await clear();
        await ctx.close();await boot();await open();await check(1120,17,64);
        await open(cfg.url);await check(1120);
        await heap('before-large');
        const large=await color('#00ffd0',1920,1080);
        await upload(large);await status('wall.saved');await heap('after-large');await sliders(8,85);
        assert(await p.evaluate(async()=>!(await indexedDB.databases()).length&&!localStorage.length&&!sessionStorage.length&&!(await caches.keys()).length&&!location.hash));
        await p.close();
        const second=await ask('other');
        assert.notEqual(new URL(cfg.url).port,new URL(second).port);
        await open(second);await check(1632,8,85);await clear();await p.close();
        await open(await ask('other'));await check(1120,8,85);
        assert(!fs.readFileSync(cfg.file,'utf8').includes('synthetic-unused-file'));
        console.error('S16 Edge profile restarts=2 isolated copy=1 local sessions=3 clear=2');
    }finally{await ctx?.close();}
};
