// All authority stays inside this document's closure. The shell has no embedded data.
let launch=location.hash.slice(1);
history.replaceState(null,'','/');
let auth=null,deadline=0,closed=false,timer,editor,probe=false;
function lock(message='本机编辑已失效，请从托盘或 --dashboard 重新打开并核对历史。'){
    if(closed)return;
    if(auth)post('close',{},true).catch(()=>{});
    closed=true;auth=null;launch='';clearInterval(timer);
    if(editor){editor.locked=true;editor.clear();editor.snapshot=null;}
    document.body.replaceChildren();
    const main=document.createElement('main');
    main.textContent=message;main.tabIndex=-1;document.body.append(main);main.focus();
}
async function post(path,body={},keepalive=false){
    const headers={'Content-Type':'application/json'};
    if(auth){
        headers.Authorization='Bearer '+auth.token;
        headers['X-Atlas-CSRF']=auth.csrf;
    }else if(path!=='exchange')throw Error('EXPIRED');
    const sent=Date.now();
    const r=await fetch('/'+path,{method:'POST',mode:'same-origin',credentials:'omit',redirect:'error',
        cache:'no-store',headers,keepalive,body:JSON.stringify(body),signal:keepalive?undefined:AbortSignal.timeout(17000)});
    if(closed)throw Error('EXPIRED');
    if(r.status===401){auth=null;lock();throw Error('EXPIRED');}
    const result=await r.json();
    if(!r.ok)throw Error(result.error);
    if(result.remaining!=null)deadline=sent+result.remaining;
    return result;
}
function leave(){lock();}
window.addEventListener('pagehide',leave);
window.addEventListener('pageshow',e=>{if(e.persisted)lock();});
function tick(){
    if(closed||!editor)return;
    const seconds=Math.ceil((deadline-Date.now())/1000);
    if(seconds<=0){leave();return;}
    editor.countdown.textContent='剩余 '+Math.floor(seconds/60)+' 分 '+seconds%60+' 秒'+(seconds<=60?' · 即将失效':'');
    editor.countdown.classList.toggle('warn',seconds<=60);
}
async function checkGrant(){
    if(!auth||probe||document.hidden)return;
    probe=true;
    try{await post('snapshot',{check:true});tick();}
    catch{if(!closed)lock('连接已中断，请重新打开编辑并核对保存结果。');}
    finally{probe=false;}
}
document.addEventListener('visibilitychange',()=>{tick();checkGrant();});
function amount(value,sign=false){
    if(value==null)return '未知';
    let n=BigInt(value);
    const prefix=n<0n?'−':sign&&n>0n?'+':'';
    if(n<0n)n=-n;
    const fraction=String(n%1000000n).padStart(6,'0').replace(/0+$/,'');
    return prefix+(n/1000000n)+(fraction?'.'+fraction:'')+' 秒';
}
function attach({el,box,button,span,endpointText,offsetText,showRecords,refresh,clear},snapshot){
    const countdown=span('expiry'),note=box('edit-note row wrap');
    note.setAttribute('role','status');
    const announce=(...items)=>note.replaceChildren(...items);
    const renew=button('续期',async()=>{
        renew.disabled=true;
        try{await post('snapshot',{renew:true});tick();}
        catch{announce('暂时无法续期，请核对本机编辑状态。');}
        finally{renew.disabled=false;}
    });
    const exit=button('关闭本页编辑',async()=>{
        exit.disabled=true;
        try{await post('close');auth=null;lock('本页编辑已结束，可以关闭此标签。');}
        catch{lock('无法确认关闭，请从托盘结束全部编辑。');}
    });
    const reload=button('刷新记录',async()=>{
        reload.disabled=true;
        try{await latest();}catch{announce('刷新失败，请稍后重试。');}
        finally{reload.disabled=false;}
    });
    const toolbar=box('edit-bar row wrap',el('strong','','本机编辑'),countdown,renew,reload,exit,note);
    const latest=async()=>{
        const next=await post('snapshot');
        if(!closed)refresh(next);
        return next;
    };
    const locate=handle=>{
        const id=editor.snapshot.sessions.findIndex(s=>s.handle===handle);
        if(id>=0){
            showRecords(editor.snapshot.data.sessions[id].game,id);
            document.querySelector('.session-toggle[aria-expanded=true]')?.focus({preventScroll:true});
        }
    };
    function saved(handle,published){
        const target=handle?button('定位此场次',()=>locate(handle),'link'):null;
        const rebuild=button('仅重建离线报告',async()=>{
            rebuild.disabled=true;
            try{
                if((await post('rebuild')).published){saved(handle,true);return;}
            }catch{}
            rebuild.disabled=false;
        });
        announce(published?'记录已保存':'记录已保存，离线报告尚未更新',...(published?[]:[rebuild]),...(target?[target]:[]));
        (document.querySelector('.session-toggle[aria-expanded=true]')||target||renew).focus({preventScroll:true});
        if(!published||!document.querySelector('.expanded'))toolbar.scrollIntoView({block:'nearest'});
    }
    function summary(v){
        return box('sub',endpointText(v.start,true),el('br',''),endpointText(v.end,true),v.excluded?' · 已排除':'');
    }
    function previewPane(p){
        const {before:a,after:b}=p;
        const side=(title,v)=>box('stack',el('strong','',title),v.values?summary(v.values):
            box('sub',v.alias??'使用原名',v.excluded?' · 游戏已排除':' · 游戏未排除'));
        const grid=box('impact');
        for(const [key,label] of [['duration','本场'],['game','游戏累计'],['global','全局并集'],['provisional','暂计'],['unallocated','未分日'],['pending','待确认']]){
            if(key==='duration'&&!a.values)continue;
            const fmt=key==='pending'?(n,sign)=>((sign&&n>0?'+':'')+n+' 场'):amount;
            const diff=a[key]==null||b[key]==null?'未知':fmt(BigInt(b[key])-BigInt(a[key]),true);
            grid.append(span('',label+'　'+fmt(a[key])+' → '+fmt(b[key])),el('strong','','变化 '+diff));
        }
        return box('edit-preview stack',box('values',side('保存前',a),side('保存后',b)),grid);
    }
    function edit(action,label,target,id=null,offer=null){
        const game=id===null;
        const handle=target.handle;
        const row=game?null:editor.snapshot.data.sessions[id];
        const current=row&&row.versions.at(-1);
        let parent=target.parent,revision=0,pair=null,busy=false,stale=false,checking=false;
        const dialog=el('dialog','editor');
        dialog.setAttribute('aria-label',label);
        const fields=box('stack'),output=box('stack'),error=box('edit-error');
        error.setAttribute('role','status');output.setAttribute('aria-live','polite');
        const caption=box('sub',editor.snapshot.data.games[game?editor.snapshot.games.indexOf(target):row.game].name,
            game?'':' · V'+parent);
        const content=box('stack',el('h2','',label),caption,fields,output,error);
        const field=(name,type,value='')=>{
            const input=el(type==='textarea'?'textarea':'input','');
            if(type!=='textarea')input.type=type;
            input.setAttribute('aria-label',name);input.autocomplete='off';input.spellcheck=false;input.value=value;
            return input;
        };
        const controls={},getValue={};
        if(current)fields.append(summary(current));
        if(offer)fields.append(el('strong','','建议值'),summary(offer.values));
        if(action==='time'){
            for(const [key,name] of [['start','开始'],['end','结束']]){
                const p=current[key],local=p?.local||'';
                const day=field(name+'日期','date',local.slice(0,10));
                const time=field(name+'时间','time');time.step='1';time.value=local.slice(11,19);
                const offset=field(name+'偏移','number',p?.offset??'');
                offset.min='-1439';offset.max='1439';
                controls[key]=offset;
                const fingerprint=()=>[day.value,time.value,offset.value].join('|'),old=fingerprint();
                getValue[key]=()=>{
                    if(old===fingerprint())return;
                    if(!day.value||!time.value||!offset.validity.valid)throw Error('INPUT');
                    const parts=(day.value+'-'+time.value).split(/[-:]/).map(Number);
                    if(parts.length===5)parts.push(0);
                    return {time:parts,offset:offset.value===''?undefined:Number(offset.value)};
                };
                fields.append(box('edit-point',el('label','',name+'日期',day),el('label','',name+'时间（秒）',time),el('label','',name+'偏移（分钟）',offset)));
            }
            fields.append(box('sub','使用记录当地时间。缺少时区依据时请填写 UTC 偏移分钟，例如 UTC+10 为 600。未改动的端点保留原精度。'));
        }
        const reason=field('修改原因','textarea'),alias=field('游戏别名','textarea',target.alias??'');
        if(action==='alias')fields.append(el('label','','游戏别名',alias));
        else if(!['clear','accept','reject'].includes(action))fields.append(el('label','','修改原因（可选）',reason));
        const draft=()=>{
            const body={action,target:offer?.handle??handle,parent};
            if(action==='alias')body.alias=alias.value;
            if(reason.value)body.reason=reason.value;
            if(action==='time'){
                body.start=getValue.start();body.end=getValue.end();
                if(!body.start&&!body.end)throw Error('NO_CHANGE');
            }
            return body;
        };
        const cancel=button('取消',()=>dialog.close());
        const review=button('预览影响',async()=>{
            if(stale){
                review.disabled=true;
                try{
                    const next=await latest();
                    const i=(game?next.games:next.sessions).findIndex(x=>x.handle===handle);
                    if(i<0||offer&&!next.sessions[i].offers.some(o=>o.handle===offer.handle))throw Error();
                    parent=(game?next.games:next.sessions)[i].parent;
                    caption.replaceChildren('已重读，请核对新值与草稿。',game?next.data.games[i].name:
                        box('','V'+parent,summary(next.data.sessions[i].versions.at(-1))));
                    stale=false;review.textContent='预览影响';invalidate();
                }catch{error.textContent='目标已变化或不可用，请取消并重新检查。';}
                finally{review.disabled=false;}
                return;
            }
            invalidate();
            const turn=revision;
            review.disabled=true;
            try{
                const p=await post('preview',draft());
                if(closed||turn!==revision||!dialog.open)return;
                if(p.choose){
                    output.replaceChildren('当地时间重复，请选择实际偏移。',box('row wrap',
                        p.offsets.map(m=>button(offsetText(m),()=>{controls[p.choose].value=m;invalidate();}))));
                }else{
                    pair={preview:p.preview,request:p.request};
                    output.replaceChildren(previewPane(p));
                    confirm.disabled=false;confirm.focus();
                }
                output.scrollIntoView({block:'nearest'});
            }catch(e){if(turn===revision)failure(e.message);}
            finally{review.disabled=false;}
        });
        function invalidate(){
            revision++;pair=null;confirm.disabled=true;output.replaceChildren();error.textContent='';
        }
        function failure(code){
            invalidate();
            if(['PREVIEW_STALE','REVISION_CONFLICT'].includes(code)){
                stale=true;
                error.textContent='记录或统计已变化，草稿已保留。请重新读取后再预览。';
                review.textContent='重新读取';review.focus();
            }else{
                error.textContent=({NO_CHANGE:'内容没有变化。',INPUT:'请补全日期、时分秒和有效偏移。',GAP:'该当地时间不存在。',ORDER:'结束时间不能早于开始时间。',
                    LIMIT:'编辑队列已满，本次未保存，请稍后重新预览。',INVALID:'请核对日期、偏移与文字长度。',FORBIDDEN:'此项已失效，请重新打开核对历史。',BUSY:'写入者繁忙，请稍后重试。',NOT_SAVED:'本次未保存，请核对记录。'})[code]||'暂时无法完成，请稍后核对。';
            }
        }
        const confirm=button('确认保存',async()=>{
            if(busy||!pair)return;
            busy=true;review.disabled=cancel.disabled=confirm.disabled=true;
            const inputs=fields.querySelectorAll('input,textarea,button');
            inputs.forEach(x=>x.disabled=true);
            error.textContent=checking?'正在核实保存结果':'正在保存…';
            let result;
            try{result=await post(checking?'result':'commit',pair);}
            catch(e){
                if(['FORBIDDEN','REQUEST_CONFLICT'].includes(e.message)){
                    leave();return;
                }
                if(['PREVIEW_STALE','REVISION_CONFLICT','NOT_SAVED','NO_CHANGE'].includes(e.message)||
                    (!checking&&['BUSY','LIMIT'].includes(e.message))){
                    checking=false;failure(e.message);
                }else result={status:'checking'};
            }
            if(closed)return;
            if(result?.status==='saved'){
                pair=null;
                try{await latest();dialog.close();dialog.remove();saved(game?null:handle,result.published);}
                catch{if(!closed)lock(result.published?'记录已保存。请重新打开核对最新历史。':'记录已保存，离线报告尚未更新。请重新打开核对历史并仅重建报告。');}
                return;
            }
            if(result){
                // A missing response never authorizes a second submission.
                checking=true;
                confirm.textContent='查询保存结果';
                error.textContent=result.status==='unsubmitted'?'当前尚未提交。请再次查询或重新进入核对历史。':'正在核实保存结果，请查询结果或重新进入核对历史。';
                confirm.disabled=false;cancel.textContent='退出并重新核对';
            }else{
                inputs.forEach(x=>x.disabled=false);review.disabled=false;
                confirm.textContent='确认保存';cancel.textContent='取消';
            }
            busy=false;cancel.disabled=false;
        },'edit-strong');
        confirm.disabled=true;
        fields.addEventListener('input',invalidate);
        dialog.oncancel=e=>{if(busy)e.preventDefault();};
        dialog.onclose=()=>{revision++;dialog.remove();if(checking&&pair)leave();};
        dialog.append(content,box('row wrap edit-actions',cancel,review,confirm));
        document.body.append(dialog);dialog.showModal();
    }
    function session(id,s,v){
        const target=editor.snapshot.sessions[id];
        if(s.open||!target)return span('sub','未归档，暂不可修改');
        const action=(op,name,offer)=>button(name,()=>edit(op,name,target,id,offer),op==='time'?'edit-strong':'');
        return box('row wrap',action('time','修改场次'),s.versions.length>1?action('undo','撤销上次修改'):null,
            v.excluded?action('restore','恢复场次'):action('exclude','排除场次'),
            target.offers.map(o=>box('row wrap',summary(o),action('accept','接受建议',o),action('reject','拒绝建议',o))));
    }
    function game(id){
        const target=editor.snapshot.games[id];
        const action=(op,name)=>button(name,()=>edit(op,name,target));
        return box('row wrap',action('alias','修改别名'),target.alias!=null?action('clear','清除别名'):null,
            editor.snapshot.data.games[id].excluded?action('restoreGame','恢复游戏'):action('excludeGame','排除游戏'));
    }
    editor={snapshot,toolbar,countdown,clear,game,session};
    return editor;
}
(async()=>{
    if(!launch)return lock();
    const request=post('exchange',{launch});launch='';
    auth=await request;
    const snapshot=await post('snapshot');
    if(closed)return;
    mount(helpers=>attach(helpers,snapshot));tick();
    let count=0;
    timer=setInterval(()=>{tick();if(++count%10===0)checkGrant();},1000);
})().catch(()=>lock());
