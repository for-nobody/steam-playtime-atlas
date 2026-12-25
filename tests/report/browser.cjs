'use strict';
const {chromium}=require('playwright');
const fs=require('node:fs'), path=require('node:path'),assert=require('node:assert/strict');
const {pathToFileURL}=require('node:url');
const dir=path.resolve(process.argv[2]), result=path.join(dir,process.argv[3]||'audit');
fs.mkdirSync(result);
const copy=path.join(result,'单份 副本 #1');
fs.mkdirSync(copy);
const target=path.join(copy,'快照 %.html');
fs.copyFileSync(path.join(dir,'dashboard.html'),target);
const url=pathToFileURL(target).href;
const issues=[];
(async()=>{
    const b=await chromium.launch({channel:process.env.ATLAS_TEST_BROWSER||'chrome',headless:true,args:['--disable-background-networking','--disable-component-update','--disable-sync','--host-resolver-rules=MAP * ~NOTFOUND']});
    console.log('Browser',b.version());
    try{
        const context=await b.newContext({locale:'zh-CN',offline:true,viewport:{width:754,height:904},colorScheme:'dark',reducedMotion:'reduce'});
        const p=await context.newPage();
        p.on('websocket',()=>issues.push('socket'));
        p.on('worker',()=>issues.push('worker'));
        p.setDefaultTimeout(3000);
        context.on('request',r=>{if(!r.url().startsWith('file:')||r.resourceType()!=='document') issues.push('request '+r.resourceType());});
        p.on('console',m=>{if(m.type()==='error')issues.push('console error');});
        p.on('pageerror',e=>issues.push(e.message));
        p.on('dialog',async d=>{issues.push('dialog');await d.dismiss();});
        const open=async name=>{await p.goto(name?pathToFileURL(path.join(dir,name+'.html')).href:url);};
        const btn=name=>p.getByRole('button',{name,exact:true});
        const nav=async name=>btn(name).first().click();
        const body=()=>p.locator('body').innerText();
        const has=async pattern=>assert.match(await body(),pattern);
        const shot=async name=>p.screenshot({path:path.join(result,name+'.png'),fullPage:true,animations:'disabled'});
        const size=async (width,height=920)=>p.setViewportSize({width,height});
        const widthOk=async()=>assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
        await p.goto(url+'#pending');
        assert.equal(await p.locator('h1').innerText(),'场次记录');
        assert.equal(await p.getByRole('combobox',{name:'列表状态'}).inputValue(),'pending');
        await p.goto('about:blank');
        await open();
        await shot('actual');
        await has(/私人快照 · 未加密/);
        await has(/概览/);await has(/只读/);
        await has(/2032-03-28 23:00/);await has(/生成/);
        assert.equal(p.url(),url);
        assert.equal(fs.readdirSync(copy).length,1);
        const session=await context.newCDPSession(p);
        const checkMarker=()=>require('./marker.cjs')(p,session);
        const freeze=await body();
        await session.send('Emulation.setTimezoneOverride',{timezoneId:'Asia/Shanghai'});
        await session.send('Page.setWebLifecycleState',{state:'frozen'});
        await p.waitForTimeout(450);
        await session.send('Page.setWebLifecycleState',{state:'active'});
        await session.send('Emulation.setTimezoneOverride',{timezoneId:'America/New_York'});
        await p.reload();
        assert.equal(await body(),freeze);
        const offsets=[];
        for(const width of [360,999,1000,1440]){
            await size(width);offsets.push(await checkMarker());
        }
        await size(1280);await nav('折叠导航');
        for(const label of ['活动日历','场次记录','设置','概览']){
            await btn(label).first().focus();await p.keyboard.press('Enter');
            assert.equal(await p.locator('h1').innerText(),label);
            assert.equal(await p.locator('nav [aria-current]').getAttribute('aria-label'),label);
            offsets.push(await checkMarker());
        }
        await p.keyboard.press('Escape');await has(/设置/);
        await size(360);
        await widthOk();
        await p.getByText('如何修改',{exact:true}).click();
        await has(/--dashboard/);
        assert.equal(await p.locator('a,form,iframe,object,[onclick]').count(),0);
        assert.equal(p.url(),url);
        assert.deepEqual(fs.readFileSync(target),fs.readFileSync(path.join(dir,'dashboard.html')));
        assert.match(await p.locator('nav').ariaSnapshot(),/场次记录/);
        console.log('single file, frozen reload, zones, keyboard, navigation, read-only');
        await open('text');
        const attack="XXGame \"'\\\n</script><img src=x onerror=alert(1)>&😀\u2028\u2029";
        assert.equal(await p.locator('.game-name').first().textContent(),attack);
        assert.equal(await p.locator('script').count(),2);
        assert.equal(await p.locator('img,iframe,[onerror],[src]').count(),0);
        await widthOk();await nav('场次记录');
        await p.getByLabel('列表状态').selectOption('revised');
        await p.locator('.session-toggle').first().click();
        assert.equal(await p.locator('.expanded > .reason').textContent(),'当前修正原因　'+attack);
        await p.getByText('日期与短场次').click();
        await p.getByLabel('起始日期').fill('2040-01-01');
        await has(/无匹配/);
        await nav('设置');await nav('浅色');await nav('后退');
        assert.equal(await p.getByLabel('起始日期').inputValue(),'2040-01-01');
        assert.ok(await p.locator('html.light').count());
        await open('open');await has(/暂计/);await has(/45 分/);
        await open('zero');await has(/部分来源/);await nav('场次记录');await has(/已计入/);
        await open('empty');await has(/没有记录/);await has(/覆盖未知/);
        await open('broken');await has(/快照不可用/);
        console.log('untrusted text, states, history, bad payload');

        await size(754,904);await open();await widthOk();
        await has(/29 小时/);await has(/7 天有记录.*15 场已计入/);
        await has(/33 小时 30 分/);await has(/4 小时 30 分/);
        const list=sel=>p.locator(sel).allInnerTexts();
        assert.deepEqual(await list('.time-row strong'),['4:00','2:30','5:30','4:30','3:30','6:00','3:00']);
        assert.deepEqual(await list('.rank-item strong'),['17 小时 15 分','8 小时 45 分','7 小时 30 分']);
        for(const [cls,word] of [['question',/待确认/],['live',/45 分/]]){
            const e=p.locator('.times .'+cls).first();
            await e.focus();assert.match(await e.getAttribute('aria-label'),word);
        }
        await nav('上一周');await has(/19 小时/);await has(/6 天有记录.*7 场已计入/);
        assert.deepEqual(await list('.rank-item strong'),['10 小时 30 分','5 小时','3 小时 30 分']);
        await nav('下一周');await has(/29 小时/);
        const v01=require('../../docs/design/M7/fixtures/V01-sessions.json');
        const minutes=new Map();
        for(const s of v01.sessions){
            const v=s.versions?.at(-1);
            if(v?.state!=='formal')continue;
            for(let at=Date.parse(v.start);at<Date.parse(v.end);at+=60000){
                const d=new Date(at+36000000).toISOString().slice(0,10);
                if(!minutes.has(d))minutes.set(d,new Set());minutes.get(d).add(at);
            }
        }
        const tiles=p.locator('.heat-grid button.tile');
        const heat=await tiles.evaluateAll(all=>all.map(t=>[t.dataset.day,t.dataset.micros,t.title]));
        assert.equal(heat.length,365);
        assert.equal(heat[0][0],'2031-03-30');assert.equal(heat.at(-1)[0],'2032-03-28');
        assert.equal(heat.filter(t=>t[1]!=='0').length,223);
        for(const [day,time,title] of heat){
            assert.equal(Number(time),(minutes.get(day)?.size||0)*60000000);
            assert.ok(title.includes('周'+'日一二三四五六'[new Date(day).getUTCDay()]));
        }
        await p.getByLabel('热力图范围').selectOption('2032');
        assert.equal(await tiles.count(),366);assert.equal(await p.locator('[data-day="2032-02-29"]').count(),1);
        assert.equal(await p.locator('[data-day="2032-03-29"]').isDisabled(),true);
        const cell=p.locator('[data-day="2032-03-27"]');
        await cell.focus();await has(/2032-03-27 周六 · 6 小时/);
        for(const target of [cell,p.locator('.heat-month').nth(1),p.getByText('年度日历',{exact:true}),p.locator('.rank-item').nth(0),p.getByText('查看详情',{exact:true})]){
            await target.click();
            assert.ok(['活动日历','场次记录'].includes(await p.locator('h1').innerText()));
            await nav('后退');
            assert.equal(await p.getByLabel('热力图范围').inputValue(),'2032');
        }
        await size(360);await widthOk();await shot('narrow');
        // Scope edge cases are copies of the actual file with synthetic model inputs.
        async function variant(name,patch){
            const text=fs.readFileSync(target,'utf8');
            const copy=text.replace(/(<script id="snapshot" type="application\/json">)(.*?)(<\/script>)/s,(_,a,json,b)=>{
                const data=JSON.parse(json);patch(data);
                return a+JSON.stringify(data).replaceAll('<','\\u003c')+b;
            });
            const file=path.join(result,name+'.html');
            fs.writeFileSync(file,copy);
            await p.goto(pathToFileURL(file).href);
            await has(/私人快照/);await widthOk();
        }
        await variant('zero-only',d=>{
            const s=d.sessions[326];s.span[1]=s.span[0];s.periods=[];s.versions[0].end=s.versions[0].start;d.sessions=[s];
        });await has(/0 秒/);await has(/1 场已计入/);
        await variant('missing',d=>{d.sessions=[d.sessions[320]]});await has(/仅有未计入/);
        await variant('long',d=>{
            const s=d.sessions[326];d.sessions=[];d.games=[];
            for(let i=0;i<24;i++){
                d.games.push({name:'XXGame '+String(i).repeat(60),excluded:false});
                const r=structuredClone(s);
                if(i>2)r.span[1]=r.periods[0][1]=String(BigInt(r.span[0])+1000000n);
                d.sessions.push({...r,game:i});
            }
        });assert.equal(await p.locator('.rank-item').count(),24);
        assert.equal(await p.locator('.tiny').count(),21);
        await nav('上一周');await has(/所选周没有已分日的场次/);
        console.log('weekly, heat 365 + 366, route return x5, narrow and four synthetic states');
        await size(744,860);await open();await nav('活动日历');
        await shot('calendar');await widthOk();
        const metrics=()=>list('.metrics strong');
        const tick=name=>p.getByRole('checkbox',{name,exact:true});
        const game=c=>tick('XXGame '+c);
        const only=c=>nav('只看 XXGame '+c);
        const dateCell=d=>p.locator('[data-date="'+d+'"]');
        assert.deepEqual(await metrics(),['65 小时','18 天','27 场','3 小时 37 分']);
        assert.deepEqual(await list('.choice .sub'),['33 小时','19 小时 15 分','17 小时 15 分']);
        await has(/4 小时 30 分/);
        await game('C').click();assert.ok(await tick('全部游戏').evaluate(e=>e.indeterminate));
        await game('A').click();await has(/数据过于稀疏/);
        await game('B').click();await has(/尚未选择/);
        assert.equal((await metrics()).length,0);
        await nav('全选');await only('A');
        assert.deepEqual(await metrics(),['33 小时','12 天','12 场','2 小时 45 分']);
        await has(/20:00 – 22:00/);await has(/2032-03-27 · 5 小时/);
        await only('B');await has(/数据过于稀疏/);
        await tick('全部游戏').click();
        await dateCell('2032-03-27').click();
        const union=()=>p.locator('.union').count();
        assert.equal((await metrics())[0],'6 小时');assert.equal(await union(),1);
        await p.locator('summary').filter({hasText:'重叠明细'}).click();
        await has(/XXGame A、XXGame B/);await shot('day');
        await game('C').click();assert.equal((await metrics())[0],'5 小时');assert.equal(await union(),1);
        await game('A').click();await game('C').click();assert.equal((await metrics())[0],'4 小时');assert.equal(await union(),0);
        await only('A');assert.equal((await metrics())[0],'5 小时');assert.equal(await union(),0);
        await tick('全部游戏').click();await nav('月');
        for (const [d,value] of [['24','3 小时'],['25','1 小时 15 分']]){
            await dateCell('2032-03-'+d).click();
            await p.locator('.calendar-main details').filter({hasText:'全程 4 小时 15 分'}).locator('summary').first().click();
            await has(/全程 4 小时 15 分/);await has(new RegExp('本日 '+value));await nav('后退');
        }
        await game('C').click();await nav('年');
        assert.equal(await p.locator('.small-month').count(),12);assert.equal(await p.locator('.trend-item').count(),12);
        await dateCell('2032-02-29').click();await has(/2032-02-29/);
        await nav('后退');await dateCell('2032-01-31').click();
        await nav('月');await nav('下一周期');assert.equal(await p.locator('.chosen').getAttribute('data-date'),'2032-02-29');
        await nav('时间轴');await p.locator('.day-link').first().click();await nav('后退');
        assert.equal(await p.locator('.day-link').count(),29);assert.equal(await game('C').isChecked(),false);
        await size(360);await widthOk();await shot('calendar-narrow');
        await nav('月历');await dateCell('2032-02-10').focus();await p.keyboard.press('Enter');await has(/2032-02-10/);
        for(const delta of [60,-60]){
            await variant('clock'+delta,d=>{
                const s=d.sessions[326];const a=BigInt(Date.parse('2032-03-28T00:00:00Z'))*1000n;
                const edge=a+7200000000n,b=a+86400000000n-BigInt(delta)*60000000n;
                s.span=[String(a),String(b)];s.periods=[[String(a),String(edge),0],[String(edge),String(b),delta]];
                d.sessions=[s];d.offset=delta;d.cutoff=String(b-1n);
            });
            await nav('活动日历');await nav('日');await has(new RegExp((delta>0?'23':'25')+' 小时 · 时钟偏移变化'));
            await widthOk();
        }
        await variant('conflict',d=>{
            const a=d.sessions[326],b=structuredClone(a),c=d.sessions[327];
            b.game=1;b.periods[0][2]=-840;c.periods=[];d.sessions=[a,b,c];
        });
        await nav('活动日历');await has(/未分日 1 小时 30 分 · 日期冲突 1 小时 30 分/);
        await open();await p.locator('.rank-item').first().click();await nav('查看场次');
        assert.equal(await p.locator('h1').innerText(),'场次记录');await nav('后退');await nav('后退');
        await has(/29 小时/);
        console.log('calendar selections, membership, year, month, day, leap, clock, conflicts and return');
        await size(761,1119);await open();await nav('场次记录');
        await nav('XXGame B');
        const rows=p.locator('.session-toggle'), detail=p.locator('.expanded');
        const drop=(name,value)=>p.getByLabel(name,{exact:true}).selectOption(value);
        const side=await list('.archive-item .sub');
        assert.deepEqual(side,['329 场','119 场','100 场','110 场']);
        assert.deepEqual(await metrics(),['273 小时 30 分','100 场','99 天','2 天']);
        await has(/最长连续 3 天/);await has(/2031-01-05 15:45/);await has(/2032-03-28 14:00/);
        await has(/2031-05-31 12:30 至 2031-05-31 19:30/);await has(/18:00 – 20:00 · 52\/99 天/);
        await rows.nth(2).click();await has(/15:15 – 未知/);
        assert.equal(await detail.getByText('查看历史修改').count(),0);
        assert.equal(await p.locator('.session-grid.sub span').count(),5);await shot('records');
        await rows.nth(1).click();await p.getByText('查看历史修改',{exact:true}).click();
        await has(/19:04:00/);await has(/20:50:00/);await has(/V2 · 修正 · 当前生效/);await has(/未填写/);
        await size(748,1133);await shot('history');
        await p.getByText('日期与短场次').click();
        await p.getByLabel('起始日期').fill('2032-03-01');
        await drop('列表状态','uncounted');assert.equal(await rows.count(),1);assert.equal((await metrics())[0],'273 小时 30 分');
        await nav('清除');await drop('排序','old');
        assert.match(await rows.first().innerText(),/2031-01-05/);
        const seen=new Set();
        for(let page=1;page<=17;page++){
            for(const id of await rows.evaluateAll(nodes=>nodes.map(n=>n.dataset.row)))seen.add(id);
            if(page!==17)await nav('下一页');
        }
        assert.equal(seen.size,100);assert.equal(await btn('下一页').isDisabled(),true);
        await open('before');await nav('场次记录');await has(/待接受建议 1 项/);
        await rows.first().click();await p.getByText('查看历史修改',{exact:true}).click();
        await has(/23:30:00/);await has(/V3 · 撤销 · 当前生效/);
        assert.equal(await p.locator('.revision').count(),4);
        await open('after');await nav('场次记录');
        assert.doesNotMatch(await body(),/待接受建议/);
        await rows.nth(1).click();await p.getByText('查看历史修改',{exact:true}).click();
        await has(/V1 · 接受建议/);await has(/22:10:00/);
        await open('before');await nav('场次记录');await has(/待接受建议 1 项/);
        await open();await nav('活动日历');await game('C').click();await nav('查看场次');
        await nav('下一页');await rows.first().click();await nav('查看当天');
        assert.equal(await game('C').isChecked(),false);
        await nav('后退');assert.equal(await rows.first().getAttribute('aria-expanded'),'true');
        await nav('分析此游戏');await has(/已选 1 \/ 3/);assert.ok(await p.locator('.focus-session').count());
        await nav('后退');await has(/2 \/ /);await nav('后退');assert.equal(await game('C').isChecked(),false);
        await variant('short',d=>{
            const base=d.sessions[326],missing=d.sessions[320];
            d.sessions=[0,2,3,5].map((n,i)=>{
                const s=structuredClone(base);s.versions[0].start.utc=s.span[0]=s.periods[0][0]=String(BigInt(s.span[0])+BigInt(i)*10000000n);
                s.versions[0].start.local='2032-03-28T09:30:'+i+'0.000000';s.span[1]=s.periods[0][1]=String(BigInt(s.span[0])+BigInt(n)*1000000n);
                const end=s.versions[0].end;
                end.utc=s.span[1];end.local='2032-03-28T09:30:'+i+n+'.000000';
                return s;
            });
            const ex=structuredClone(d.sessions[3]);ex.counted=false;ex.versions[0].excluded=true;
            missing.versions[0].start=null;missing.state='MissingStart';
            d.sessions.push(missing,ex);
        });
        await nav('场次记录');await p.getByText('日期与短场次').click();await drop('隐藏短场次','5');
        await has(/隐藏 3 场/);assert.equal(await rows.count(),3);assert.equal((await metrics())[0],'10 秒');
        await rows.last().click();assert.equal(await btn('查看当天').isDisabled(),true);
        await nav('清除');await drop('列表状态','excluded');assert.equal(await rows.count(),1);
        await rows.first().click();await detail.getByText('如何修改').click();await has(/无法修改/);
        assert.equal(await p.locator('form,[contenteditable]').count(),0);
        await size(360);await widthOk();
        console.log('archive, 17 pages, history T16/T17, filters, read-only, return');

        await size(1024,860);await open();await nav('设置');
        await shot('appearance');
        assert.equal(await p.locator('main .hero').count(),0);
        assert.equal(await btn('查看场次').count(),0);
        assert.equal(await p.locator('.swatch').count(),4);
        const lightMode=()=>p.locator('html.light').count();
        await p.emulateMedia({colorScheme:'light',reducedMotion:'no-preference'});
        await p.waitForSelector('html.light');
        await nav('深色');assert.equal(await lightMode(),0);
        const color=p.getByLabel('自定义颜色');
        for(const name of ['晴空蓝','薄荷绿','暮光紫','捕获红'])await nav(name);
        assert.equal(await color.inputValue(),'#d0000c');
        await shot('red');
        for(const value of ['#ffffff','#000000']) {
            await color.fill(value);
            assert.equal(await color.inputValue(),value);
        }
        await nav('恢复默认值');
        const file=p.locator('input[type=file]');
        const slide=async(name,value)=>{
            const r=p.getByLabel(name,{exact:true});
            await r.focus();await r.press('Home');
            await r.evaluate((e,v)=>{e.value=v;e.dispatchEvent(new Event('input',{bubbles:true}));},String(value));
            assert.equal(await r.inputValue(),String(value));
        };
        const zlib=require('node:zlib');
        function png(kind){
            const u32=x=>{const b=Buffer.alloc(4);b.writeUInt32BE(x);return b;};
            function chunk(name,bytes){
                const part=Buffer.concat([Buffer.from(name),bytes]);
                return Buffer.concat([u32(bytes.length),part,u32(zlib.crc32(part))]);
            }
            const n=128,raw=Buffer.alloc(n*(1+3*n));
            for(let y=0;y<n;y++)for(let x=0;x<n;x++){
                const i=y*(3*n+1)+1+x*3;
                raw.fill([255,0,(x>>4^y>>4)&1?255:0,(x^y)&1?255:0][kind],i,i+3);
            }
            return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',Buffer.concat([u32(n),u32(n),Buffer.from([8,2,0,0,0])])),
                chunk('IDAT',zlib.deflateSync(raw)),chunk('IEND',Buffer.alloc(0))]);
        }
        const upload=buffer=>file.setInputFiles({name:'fixture.png',mimeType:'image/png',buffer});
        for(const mode of ['浅色','深色','跟随系统']){
            await nav(mode);
            for(let k=0;k<4;k++){
                await upload(png(k));await p.waitForTimeout(70);
                await has(/本机图片已应用/);
                for(const [blur,opacity] of [[0,45],[12,72],[40,95]]){
                    await slide('背景模糊',blur);await slide('面板不透明度',opacity);
                    assert.equal(await p.locator('#wall').evaluate(e=>getComputedStyle(e).filter),'blur('+blur+'px)');
                    if(!blur) await shot('wall-'+mode+'-'+k);
                }
            }
        }
        const prior=await p.locator('#wall canvas').evaluate(e=>e.toDataURL());
        await file.setInputFiles([]);
        await upload(Buffer.from('broken'));await has(/保留原背景/);
        const large=png(0);large.writeUInt32BE(50000,16);await upload(large);
        assert.equal(await p.locator('#wall canvas').evaluate(e=>e.toDataURL()),prior);
        for(const choice of ['extra','off','auto'])await drop('文字衬底',choice);
        await nav('概览');
        offsets.push(await checkMarker());
        assert.equal(await p.locator('main .hero').count(),1);
        assert.equal(await p.locator('main .hero .art').isVisible(),false);
        assert.equal(await p.locator('main .hero').evaluate(e=>getComputedStyle(e).backgroundImage),'none');
        await nav('设置');
        assert.equal(await p.locator('main .hero').count(),0);
        await nav('回到内置背景');
        await nav('概览');
        assert.equal(await p.locator('main .hero .art').isVisible(),true);
        await nav('设置');
        await p.getByRole('slider',{name:'鼠标白光'}).press('ArrowRight');assert.equal(await p.getByRole('slider',{name:'鼠标白光'}).inputValue(),'46');await p.getByRole('slider',{name:'鼠标白光'}).press('ArrowLeft');
        await nav('深色');await nav('暮光紫');
        await slide('背景模糊',12);await slide('面板不透明度',72);
        await p.mouse.move(320,390);
        await p.waitForSelector('html.illuminated');
        await shot('pointer');
        const at=await p.locator('html').evaluate(e=>[e.style.getPropertyValue('--px'),e.style.getPropertyValue('--py')]);
        assert.deepEqual(at,['320px','390px']);
        await p.mouse.move(612,360,{steps:12});await p.mouse.wheel(0,150);await size(1440,900);
        for(const glow of [0,45,100]){
            await slide('鼠标白光',glow);await p.mouse.move(350+glow,300);
            await p.waitForTimeout(300);
            assert.equal(await p.locator('.illuminated').count(),glow?1:0);
        }
        await session.send('Animation.enable');
        await session.send('Performance.enable');
        const frames=()=>p.evaluate(()=>window.testFrames);
        await p.evaluate(()=>{let count=0;const raf=window.requestAnimationFrame.bind(window);Object.defineProperty(window,'testFrames',{get:()=>count});window.requestAnimationFrame=cb=>{count++;return raf(cb)};});
        const beforeIdle=await frames();
        await p.waitForTimeout(400);
        const afterIdle=await frames();
        assert.equal(beforeIdle,afterIdle);
        await p.evaluate(()=>window.dispatchEvent(new Event('blur')));
        assert.equal(await p.locator('.lit').count(),0);
        await tick('启用动效').click();assert.equal(await p.locator('.lit').count(),0);
        await tick('启用动效').click();
        await p.emulateMedia({reducedMotion:'reduce',forcedColors:'active'});await p.mouse.move(403,380);
        await p.waitForTimeout(150);assert.equal(await p.locator('.lit').count(),0);
        await widthOk();await shot('contrast');await p.emulateMedia({forcedColors:'none'});
        for(const width of [1440,1024,754,503,377,360]){
            await session.send("Emulation.setDeviceMetricsOverride",{width,height:900,deviceScaleFactor:width===503?1.5:width===377?2:1,mobile:false});
            for(const name of ['概览','活动日历','场次记录','设置']){
                await nav(name);await widthOk();
                offsets.push(await checkMarker());
                assert.equal(await p.locator('html').evaluate(e=>e.style.getPropertyValue('--base')),'#7944C6');
                if(width===1024||width===360)await shot('theme-'+width+'-'+name);
            }
        }
        console.log('Navigation positions',offsets.length,'max CSS px',Math.max(...offsets));
        await session.send('Emulation.clearDeviceMetricsOverride');
        const touch=await b.newContext({locale:'zh-CN',offline:true,hasTouch:true,viewport:{width:360,height:820}});
        const tp=await touch.newPage();
        await tp.goto(url);await tp.getByRole('button',{name:'设置',exact:true}).tap();
        assert.equal(await tp.locator('.lit').count(),0);
        await touch.close();
        await open();assert.equal(await p.locator('#wall canvas').evaluate(e=>e.width),1120);
        assert.deepEqual(fs.readFileSync(target),fs.readFileSync(path.join(dir,'dashboard.html')));
        console.log('palette x4, background x36, controls, touch, 24 layout checks');

        await size(1024);await open('q01');
        await nav('活动日历');await dateCell('2032-01-02').click();
        assert.equal((await metrics())[0],'6 小时');
        assert.deepEqual((await list('.choice .sub')).slice(0,3),['5 小时','2 小时','2 小时']);
        await game('C').click();assert.equal((await metrics())[0],'5 小时');
        await game('A').click();await game('C').click();assert.equal((await metrics())[0],'4 小时');
        await shot('q01');
        const snapshot=async name=>{
            const doc=fs.readFileSync(path.join(dir,name+'.html'),'utf8');
            assert.doesNotMatch(doc,/PRIVATE-|QQQQQQQQ/);
            return JSON.parse(doc.split('<script id="snapshot" type="application/json">')[1].split('</script>')[0]);
        };
        const {query,minute,hour,dayAt}=require('../../src/report/analytics.js');
        const raw=await snapshot('dashboard'), revised=await snapshot('corrected');
        const day=dayAt(revised.sessions[320].span[0],600);
        const diff=(fn)=>fn(revised)-fn(raw);
        assert.equal(diff(d=>query(d,{keys:[1]}).total),465n*minute);
        assert.equal(diff(d=>query(d,{from:day,to:day}).total),255n*minute);
        assert.equal(diff(d=>d.sessions.filter(s=>s.state==='MissingEnd').length),-1);
        assert.deepEqual(raw.sessions[328],revised.sessions[328]);
        await open('corrected');await has(/33 小时 15 分/);
        await nav('场次记录');await nav('XXGame B');assert.equal((await metrics())[0],'281 小时 15 分');
        await open();await has(/29 小时/);
        await open('private');assert.doesNotMatch(await p.content()+await p.title()+p.url(),/PRIVATE-|QQQQQQQQ/);
        console.log('Q01, U01 and S321 +465/+255/-1');
        const bulk=await snapshot('t22'), full=query(bulk,{});
        assert.equal(full.total,7304n*hour);assert.equal(full.ids.size,7304-215);
        assert.equal(full.days.size,3653);
        assert.equal(bulk.sessions[0].versions.length,3);
        const dates=[...full.days.keys()].sort((a,b)=>a-b);
        for (const i of [0,1,1500,3651,3652]) assert.equal(full.days.get(dates[i]),i===0||i===3652?hour:2n*hour);
        const first=performance.now();
        await open('t22');await has(/概览/);await widthOk();
        const ready=performance.now();await nav('活动日历');
        const start=performance.now();await game('A').click();await widthOk();
        const filtered=performance.now();
        const heap=await session.send('Runtime.getHeapUsage');
        await p.evaluate(()=>{
            const raf=window.requestAnimationFrame.bind(window);
            let count=0;
            Object.defineProperty(window,'testFrames',{get:()=>count});
            window.requestAnimationFrame=cb=>{count++;return raf(cb)};
        });
        await p.waitForTimeout(300);
        const idleStart=await frames();
        await p.waitForTimeout(1000);
        const idle=(await frames())-idleStart;
        assert.equal(idle,0);
        console.log('T22 idle_ms=1000 new_frames='+idle);
        await shot('t22');
        console.log('T22 first_ms='+Math.round(ready-first)+' calendar_ms='+Math.round(start-ready)+' filter_ms='+Math.round(filtered-start)+' js_used='+heap.usedSize);

        assert.deepEqual(issues,[]);
        console.log('external requests / script errors 0');
    }finally{await b.close();}
})().catch(e=>{console.error(e.message.slice(0,350));process.exitCode=1;});
