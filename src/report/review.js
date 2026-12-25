// Local edits use per-tab handles. Offline reports only need ordinal indices.
function reviewControls({el,box,button,span,brandMark,details,select,checkBox,endpointText,offsetText,
        duration,dates,showRecords,getData,getEditor,focusBatch,openCalendar,goReview,setBatch,languagePicker}){
    // Handles survive snapshot reordering. A changed revision is a different choice.
    const selected=new Map();
    let updateSelection;
    const groupFor=(s)=>getData().batches.findLast(g=>g.members.some(([i,r])=>getData().sessions[i]===s&&r===s.versions.length-1));
    const meta=i=>getEditor()?.snapshot.sessions[i];
    const eligible=i=>getData().sessions[i].eligibility==='ready'&&(!getEditor()||meta(i)?.allowed===true);
    const all=()=>getData().sessions.map((_,i)=>i);
    const picked=i=>selected.get(meta(i).handle)===meta(i).parent;
    const primary=(key,fn,cls='')=>button(t(key),fn,'edit-strong '+cls);
    function retain(patch,ui){
        if(!selected.size||!['game','page','subset','start','end','filter','source','short','onlyReady','batch']
            .some(k=>k in patch&&patch[k]!==ui[k]))return true;
        if(!window.confirm(t('edit.leave',{n:I18n.sessions(selected.size)})))return false;
        selected.clear();
        return true;
    }
    function sync(ids){
        if(!selected.size)return;
        const valid=new Map(ids.filter(picked).map(i=>[meta(i).handle,meta(i).parent]));
        if(valid.size===selected.size)return;
        selected.clear();
        valid.forEach((parent,h)=>selected.set(h,parent));
        getEditor().announce(t('batch.refreshed'));
    }
    function exit(){
        selected.clear();
        setBatch(false);
    }
    function describe(i){
        const data=getData(),s=data.sessions[i],v=Stats.current(s);
        return data.games[s.game].name+' · V'+(s.versions.length-1)+' · '+endpointText(v.start,true)+' – '+endpointText(v.end,true);
    }
    function badge(s){
        const g=groupFor(s);
        return g?.action===1?t('estimate.accepted'):g?.action===2?t('review.calendar'):'';
    }
    function row(i){
        if(!getEditor()||!eligible(i))return null;
        const {handle,parent}=meta(i);
        const input=checkBox(t('scope.mark')+' · '+describe(i),picked(i),on=>{
            if(on)selected.set(handle,parent);else selected.delete(handle);
            updateSelection();
        });
        input.className='pick-session';
        input.dataset.row=i;
        return input;
    }
    function single(i){
        const e=getEditor(),s=getData().sessions[i];
        if(!e)return null;
        if(eligible(i))return primary('estimate.confirm',()=>dialog([i],'confirm','estimate.confirm',true),'accept-estimate');
        if(!e.snapshot.restricted&&s.counted&&s.span[0]!==s.span[1])
            return button(t('review.calendar'),()=>dialog([i],'calendar','review.calendar'),'calendar-basis');
        return null;
    }
    function allocation(q){
        const gaps=[...q.ids].filter(i=>Stats.needsDates(getData().sessions[i]));
        if(!gaps.length)return null;
        const e=getEditor(),editable=e&&!e.snapshot.restricted;
        const panel=box('stack allocation',box('row wrap',
            el('strong','',plural('calendar.gaps',gaps.length)),
            q.unknown?span('',t('time.unallocated')+' '+duration(q.unknown)):null),
            span('sub',t('calendar.explain')));
        if(editable){
            const possible=gaps.filter(i=>meta(i)?.fixed||meta(i)?.zone);
            // Bound one preview. Successfully filled sessions leave this list.
            const batch=possible.slice(0,10000);
            if(batch.length)panel.append(box('row wrap',primary('calendar.fill',()=>dialog(batch,'calendar','calendar.fill',false,null,true),'fill-calendar'),
                span('sub',batch.length+' / '+gaps.length)));
            if(possible.length<gaps.length)panel.append(span('sub',t('calendar.manual')));
        }else panel.append(span('sub',t('calendar.open')));
        return panel;
    }
    function markAll(ids,on){
        selected.clear();
        if(on)for(const i of ids)selected.set(meta(i).handle,meta(i).parent);
        for(const input of document.querySelectorAll('.record-list .pick-session'))input.checked=on;
        updateSelection();
    }
    function controls(ids,from,to){
        const allText=t('batch.all',{n:I18n.sessions(ids.length)});
        const input=checkBox(allText,false,on=>markAll(ids,on));
        input.className='select-all';
        const count=span('selection-count'),limit=span('sub batch-limit');
        count.setAttribute('role','status');
        const confirm=primary('batch.next',()=>{
            const chosen=ids.filter(picked);
            if(!chosen.length||chosen.length!==selected.size)return;
            const batch=chosen.slice(0,10000);
            const crossing=batch.filter(i=>{
                const {start,end}=Stats.current(getData().sessions[i]);
                let last=Stats.localDay(end);
                if(last===null||last===Stats.localDay(start))return false;
                // The end is exclusive. An exact midnight adds no time to that day.
                if(end.local?/^00:00:00(?:\.0+)?$/.test(end.local.slice(11)):
                    (BigInt(end.utc)+BigInt(end.offset)*Stats.minute)%Stats.day===0n)last--;
                return (to!==null&&last>to)||(from!==null&&last<from);
            }).length;
            dialog(batch,'confirm','batch.question',true,null,false,{crossing,more:chosen.length-batch.length});
        },'confirm-selected');
        updateSelection=()=>{
            const n=selected.size;
            input.checked=n===ids.length;
            input.indeterminate=n>0&&!input.checked;
            count.textContent=t('batch.selected',{n:I18n.sessions(n)});
            confirm.disabled=!n;
            limit.hidden=n<=10000;
            limit.textContent=limit.hidden?'':t('welcome.batch',{n:I18n.sessions(10000),more:I18n.sessions(n-10000)});
        };
        updateSelection();
        return box('card row wrap review-controls',el('label','row',input,allText),count,
            button(t('ui.Cancel'),exit,'push exit-batch'),confirm,limit);
    }
    function history(title='batch.history'){
        const data=getData(),e=getEditor();
        if(!data.batches.length)return null;
        const list=details(t(title)+' · '+data.batches.length);
        list.className='batch-list card';
        data.batches.forEach((g,n)=>{
            const changed=g.members.filter(([i,r])=>data.sessions[i].versions.length!==r+1);
            const block=details('#'+(n+1)+' · '+t(['','estimate.accepted','review.calendar','batch.undo'][g.action])+
                ' · '+new Date(Number(BigInt(g.modified)/1000n)).toLocaleString(I18n.tag)+' · '+g.members.length);
            if(g.action!==3&&changed.length){
                block.append(box('warn',t('batch.conflict'),...changed.map(([i])=>box('',describe(i)))));
            }else if(g.action!==3&&e&&(!e.snapshot.restricted||e.snapshot.own.includes(n))){
                block.append(button(t('review.undo'),()=>dialog(g.members.map(v=>v[0]),'undo','review.undo',true,n),'batch-undo'));
            }
            if(g.reverses!=null)block.append('#'+(g.reverses+1));
            block.ontoggle=()=>{
                if(!block.open||block.dataset.ready)return;
                block.dataset.ready='1';
                for(const [i,r,b] of g.members){
                    const v=data.sessions[i].versions[r];
                    block.append(button(data.games[data.sessions[i].game].name+' · V'+(r-1)+' → V'+r+' · '+
                        endpointText(v.start,true)+' · '+(b===1?offsetText(v.start?.offset):t(b===2?'review.rule':'time.totalOnly')),
                        ()=>showRecords(data.sessions[i].game,i),'link'));
                }
            };
            list.insertBefore(block,list.children[1]||null);
        });
        return list;
    }
    function dialog(ids,action,label,auto=false,group=null,filling=false,batch=null){
        const e=getEditor(),data=getData(),chosen=new Set(ids),basis=new Map(),groups=new Map();
        const dlg=el('dialog','editor review'+(batch?' batch-confirm':'')),form=box('stack review-form'),
            out=box('stack review-impact'),error=box('edit-error'),summary=box('batch-summary');
        const op=e.operation(dlg);
        const heading=box('row wrap review-heading'),body=box('stack review-body');
        const extra=details('');extra.className='batch-details';
        const reason=el('textarea','');reason.maxLength=4096;
        const title=el('h2','');title.id='review-title';
        dlg.setAttribute('aria-labelledby',title.id);
        error.setAttribute('role','status');summary.setAttribute('aria-live','polite');
        let pair=null,busy=false,checking=false,revision=0,receipt=null,delay,expiry,stale=false;
        const cancel=button(t('ui.Cancel'),()=>dlg.close(),'review-cancel');
        const retry=button(t('settings.tryAgain'),async()=>{
            if(!stale)return request();
            waiting(true);
            try{
                await e.latest();
                dlg.close();
                e.announce(t('batch.refreshed'));
            }catch{error.textContent=t('ui.RefreshFailedTryAgainLater');waiting(false);}
        },'retry-review');
        const commit=primary(batch?'batch.accept':'review.commit',save,'save-review');
        const actions=box('row wrap edit-actions',cancel,commit);
        function reset(){
            clearTimeout(delay);clearTimeout(expiry);retry.hidden=true;
            revision++;pair=null;stale=false;commit.disabled=true;commit.hidden=!batch;
            out.replaceChildren();error.textContent='';summary.textContent='';
        }
        function failed(refresh){
            reset();stale=refresh;
            error.textContent=t(refresh?'batch.changed':'review.failed');
            retry.textContent=t(refresh?'ui.Reload':'settings.tryAgain');
            retry.hidden=false;
        }
        function changed(){
            reset();
            if(chosen.size)delay=setTimeout(request,240);
        }
        function waiting(value){
            busy=value;
            for(const node of dlg.querySelectorAll('button:not(.renew-session),textarea,select:not(.language),input'))node.disabled=value;
            commit.disabled=value||!pair;
        }
        for(const i of ids){
            const v=Stats.current(data.sessions[i]),a=v.start?.offset,b=v.end?.offset;
            const {zone,fixed}=meta(i);
            const span=data.sessions[i].span,positive=span[0]!==span[1];
            basis.set(i,positive?(zone?2:fixed&&action==='calendar'?1:0):0);
            const key=JSON.stringify([zone,fixed,a,b,positive]);
            if(!groups.has(key))groups.set(key,[]);
            groups.get(key).push(i);
        }
        function fields(){
            form.replaceChildren();
            if(action!=='undo')form.append(el('strong','',t('calendar.choose')),span('sub',t('calendar.scope')));
            for(const members of groups.values()){
                const first=members[0],v=Stats.current(data.sessions[first]),a=v.start?.offset,b=v.end?.offset;
                const offsets=(a==null?'?':offsetText(a))+' → '+(b==null?'?':offsetText(b));
                const {zone,fixed}=meta(first);
                const group=details(t('review.group')+' · '+(zone||'')+' '+offsets+' · '+I18n.sessions(members.length));
                const choices=[];
                if(zone)choices.push([2,t('review.rule')+' · '+zone]);
                if(fixed)choices.push([1,t('time.wholeOffset',{offset:offsetText(a)})]);
                if(!filling)choices.push([0,t('time.totalOnly')]);
                if(action!=='undo'){
                    const s=data.sessions[first];
                    if(s.span[0]===s.span[1])form.append(span('sub',t('calendar.zero')));
                    else {
                        const message=span('warn');
                        const hint=()=>{message.textContent=basis.get(first)===0?t('calendar.noBars'):'';};
                        const input=select(t('review.group')+' '+offsets,choices,basis.get(first),n=>{
                            members.forEach(i=>basis.set(i,Number(n)));hint();changed();
                        },'review-basis');
                        hint();form.append(input,message);
                    }
                }
                // Keep the preview light even for a full 10,000-session batch.
                let loaded=0;
                function showMore(){
                    group.querySelector('.more-members')?.remove();
                    for(const i of members.slice(loaded,loaded+100)){
                        const s=data.sessions[i],v=Stats.current(s);
                        const toggle=filling?checkBox(t('scope.mark')+' · '+describe(i),chosen.has(i),on=>{
                            if(on)chosen.add(i);else chosen.delete(i);changed();
                        }):null;
                        group.append(box('stack review-line',box('row',toggle,span('',describe(i))),
                            span('sub',duration(BigInt(s.span[1])-BigInt(s.span[0]),{exact:true})+' · '+e.describe(v)),
                            meta(i).offers.length?span('warn',t('review.suggestion')):null));
                        loaded++;
                    }
                    if(loaded<members.length)group.append(button(t('records.load')+' · '+loaded+' / '+members.length,showMore,'link more-members'));
                }
                if(ids.length===1&&!filling){
                    showMore();
                    form.prepend(group.lastChild);
                }else{
                    group.open=ids.length<=40;
                    if(group.open)showMore();
                    group.ontoggle=()=>{if(group.open&&!loaded)showMore();};
                    form.append(group);
                }
            }
            form.append(el('label','stack',t('scope.reason'),reason));
        }
        function layout(){
            reason.setAttribute('aria-label',t('scope.reason'));
            title.textContent=t(label,{n:I18n.sessions(ids.length)});
            heading.replaceChildren(title,languagePicker(dlg));
            cancel.textContent=t('ui.Cancel');
            commit.textContent=t(batch?'batch.accept':'review.commit');
            if(batch){
                extra.firstChild.textContent=t('ui.ViewDetails');
                extra.append(form,out);
                body.replaceChildren(heading,summary);
                if(batch.more)body.append(span('sub batch-limit',t('welcome.batch',{n:I18n.sessions(ids.length),more:I18n.sessions(batch.more)})));
                if(batch.crossing)body.append(span('sub batch-crossing',t('batch.cross',{n:I18n.sessions(batch.crossing)})));
                body.append(extra);
            }else body.replaceChildren(heading,form,out);
            body.append(error,retry);
            fields();
        }
        async function request(){
            if(busy||checking||!chosen.size||!dlg.open)return;
            if(data!==getData())return failed(true);
            reset();const n=revision;error.textContent=t('edit.working');
            try{
                const target=group===null?{action}:{action,group};
                const members=action==='undo'?null:[...chosen].map(i=>[meta(i).handle,meta(i).parent,basis.get(i)||0]);
                await op.begin(target,members);
                if(revision!==n||!dlg.open)return;
                const p=await op.send('review',{...target,...(reason.value?{reason:reason.value}:{})});
                if(revision!==n||!dlg.open)return;
                if(data!==getData())return failed(true);
                if(!p.preview||!p.request||p.before?.global==null||p.after?.global==null)throw Error('INVALID');
                error.textContent='';pair=p;drawPreview();
                expiry=setTimeout(()=>{
                    if(pair===p&&!checking&&!busy)failed(true);
                },119000);
            }catch(err){
                if(n!==revision||!dlg.open)return;
                failed(['REVISION_CONFLICT','PREVIEW_STALE'].includes(err.message));
            }
        }
        function drawPreview(){
            if(!pair)return;
            const {before:a,after:b}=pair;
            const metric=(name,x,y)=>box('row wrap',span('',name),span('push',e.amount(x)+' → '+e.amount(y)+' ('+e.amount(BigInt(y)-BigInt(x),true)+')'));
            const sum=x=>x.games.reduce((r,n)=>r+BigInt(n),0n);
            const daily=details(t('review.days'));
            for(const day of [...new Set([...Object.keys(a.days),...Object.keys(b.days)])].sort())
                if(a.days[day]!==b.days[day])daily.append(metric(day,a.days[day]||0,b.days[day]||0));
            const games=details(t('review.games'));
            a.games.forEach((n,i)=>games.append(metric(data.games[i].name,n,b.games[i])));
            const counts=details(t('review.visible'));
            ['state.counted','state.estimated','readyCount','state.manual','state.provisional','state.excluded'].forEach((k,i)=>
                counts.append(box('',t(k)+' '+a.counts[i]+' → '+b.counts[i])));
            out.replaceChildren(box('edit-preview stack',el('strong','',t('review.raw')+' '+e.amount(a.duration)),
                metric(t('review.net'),a.global,b.global),metric(t('review.sum'),sum(a),sum(b)),games,counts,
                metric(t('state.provisional'),a.provisional,b.provisional),metric(t('time.unallocated'),a.unknown,b.unknown),
                metric(t('review.conflict'),a.conflict,b.conflict),daily));
            if(batch){
                const net=BigInt(b.global)-BigInt(a.global);
                const games=plural('count.games',new Set(ids.map(i=>data.sessions[i].game)).size);
                summary.textContent=t(net?'batch.add':'batch.same',{games,time:duration(net,{exact:true})});
            }
            commit.disabled=false;commit.hidden=false;commit.textContent=t(action==='undo'?'batch.undo':'review.commit');
            if(action!=='undo'){
                // Repeat the exact whole-session assumptions next to the save
                // action even when the original choices have scrolled away.
                const choices=new Map();
                for(const i of chosen){
                    const s=data.sessions[i];
                    if(s.span[0]===s.span[1])continue;
                    const text=basis.get(i)===1?t('time.wholeOffset',{offset:offsetText(Stats.current(s).start.offset)}):
                        basis.get(i)===2?t('review.rule')+' · '+meta(i).zone:t('time.totalOnly');
                    choices.set(text,(choices.get(text)||0)+1);
                }
                for(const [text,n] of choices)out.append(el('strong','calendar-choice',text+' × '+n));
            }
            if(action==='confirm'){
                const modes=new Set([...chosen].filter(i=>data.sessions[i].span[0]!==data.sessions[i].span[1]).map(i=>basis.get(i)));
                const includesDates=modes.has(1)||modes.has(2);
                commit.textContent=batch?t('batch.accept'):plural(includesDates?'calendar.confirm':modes.has(0)?'calendar.only':'batch.confirm',chosen.size);
                if(modes.has(0))out.append(span('warn',t('calendar.noBars')));
            }else if(filling)commit.textContent=plural('calendar.apply',chosen.size);
        }
        async function save(){
            if(busy||!pair||!dlg.open)return;
            if(!checking&&data!==getData())return failed(true);
            waiting(true);
            try{
                const {preview,request}=pair;
                // A failed refresh does not invalidate a saved receipt. Once
                // acknowledged, only the snapshot may need to be retried.
                const result=receipt??await op.send(checking?'result':'commit',{preview,request});
                if(result.status!=='saved')throw Error('unknown');
                receipt=result;
                await e.latest();
                dlg.close();
                if(batch)setBatch(selected.size>0);
                saved(result,pair,action,chosen.size,false,!!batch);
            }catch(err){
                if(receipt){error.textContent=t('review.saved')+' · '+t('review.check');}
                else if(['PREVIEW_STALE','REVISION_CONFLICT','NOT_SAVED','NO_CHANGE','BUSY','INVALID'].includes(err.message)){
                    failed(true);waiting(false);return;
                }
                else error.textContent=t('welcome.uncertain');
                checking=true;commit.textContent=t('review.check');commit.disabled=false;
                cancel.disabled=false;
            }finally{busy=false;}
        }
        reason.oninput=changed;
        dlg.oncancel=event=>{if(busy)event.preventDefault();};
        dlg.onclose=()=>{
            revision++;clearTimeout(delay);clearTimeout(expiry);dlg.remove();
            if(batch&&!receipt)document.querySelector('.confirm-selected')?.focus({preventScroll:true});
        };
        dlg.append(body,actions);
        layout();reset();document.body.append(dlg);dlg.showModal();
        dlg.retranslate=()=>{
            layout();
            if(!retry.hidden)failed(stale);
            else if(!pair&&chosen.size)error.textContent=t('edit.working');
            drawPreview();if(busy)waiting(true);
            if(checking){
                if(receipt)error.textContent=t('review.saved')+' · '+t('review.check');
                commit.textContent=t('review.check');
                if(!busy){waiting(true);busy=false;commit.disabled=false;cancel.disabled=false;}
            }
        };
        if(auto)request();else changed();
    }
    function saved(result,p,action,n,localizing=false,keepPosition=false){
        const e=getEditor(),remaining=all().filter(eligible).length;
        const note=box('stack review-result',el('strong','',t('review.saved')+' · '+t(action==='confirm'?'state.counted':action==='undo'?'batch.undo':'review.calendar')+' '+n),
            span('',t('review.net')+' '+e.amount(BigInt(p.after.global)-BigInt(p.before.global),true)+' · '+
                t('time.unallocated')+' '+e.amount(p.after.unknown)+' · '+t('review.remaining')+' '+remaining));
        const batch=getData().batches[Number(result.object)-1];
        const day=focusBatch(batch,action!=='undo'&&!localizing);
        const browse=()=>day===null?goReview(false):openCalendar(day);
        if(action!=='undo'&&batch.members.some(([i])=>Stats.needsDates(getData().sessions[i])))
            note.append(span('warn',t('calendar.explain')));
        note.append(box('row wrap',button(t(day===null?'ui.Sessions':'review.days'),browse,'review-days'),button(t('batch.history'),()=>{
            goReview(false);const b=document.querySelector('.batch-list');if(b){b.open=true;b.querySelector('details').open=true;b.scrollIntoView();}
        }),action!=='undo'?button(t('review.undo'),()=>{
            const i=Number(result.object)-1;dialog(getData().batches[i].members.map(v=>v[0]),'undo','review.undo',true,i);
        }):null));
        if(!result.published)note.append(span('warn',t('error.savedOfflineOld')),button(t('rebuild'),async event=>{
            if((await e.post('rebuild')).published){result.published=true;event.target.previousSibling.remove();event.target.remove();}
        }));
        note.retranslate=()=>saved(result,p,action,n,true,keepPosition);
        e.announce(note);
        if(!localizing&&!keepPosition)note.scrollIntoView({block:'center'});
    }
    function why(s){
        if(s.eligibility==='formal')return t('state.counted');
        return s.eligibility==='ready'?t('readyCount'):t('why.'+s.eligibility);
    }
    // The selected handles, server preview and receipt have the lifetime of
    // this guide snapshot. Repainting for language changes reuses all three.
    let firstRun=null;
    function newGuide(data,e){
        const ready=all().filter(eligible),ids=ready.slice(0,10000);
        const model={data,ready,ids,chosen:new Set(ids),basis:new Map(),op:e.operation(null),
            sequence:0,expanded:false,custom:false,limit:40,busy:false,checking:false};
        for(const i of ids)model.basis.set(i,meta(i).zone?2:0);
        return model;
    }
    function prepare(m){
        const seq=++m.sequence;
        m.pair=null;m.error=null;
        clearTimeout(m.timer);
        m.draw();
        if(!m.chosen.size)return;
        m.timer=setTimeout(async()=>{
            if(firstRun!==m)return;
            const input=[...m.chosen].map(i=>[meta(i).handle,meta(i).parent,m.basis.get(i)]);
            try{
                await m.op.begin({action:'confirm'},input);
                if(seq!==m.sequence||firstRun!==m)return;
                const pair=await m.op.send('review',{action:'confirm'});
                if(seq!==m.sequence||firstRun!==m)return;
                m.pair=pair;
                clearTimeout(m.expiry);
                m.expiry=setTimeout(()=>{
                    if(firstRun===m&&m.pair===pair&&!m.busy&&!m.checking){
                        m.pair=null;m.error='error.stale';m.draw();
                    }
                },119000);
            }catch(err){
                if(seq!==m.sequence||firstRun!==m)return;
                m.error=err.message==='REVISION_CONFLICT'?'error.stale':'review.failed';
            }
            m.draw();
        },100);
    }
    async function importSelected(m){
        if(m.busy||!m.pair||firstRun!==m)return;
        const {request,preview}=m.pair,e=getEditor();
        m.busy=true;m.draw();
        try{
            const result=await m.op.send(m.checking?'result':'commit',{request,preview});
            if(result.status!=='saved')throw Error('unknown');
            if(!await e.finish(m.chosen.size<m.ready.length?2:3,true))return;
            const group=Number(result.object)-1;
            const members=getData().batches[group]?.members;
            if(!members){e.announce(t('ui.SavedReopenToCheckTheLatestHistory'));return;}
            const note=box('row wrap import-result');
            note.retranslate=()=>{
                note.replaceChildren(el('strong','',t('welcome.saved',{n:I18n.sessions(members.length)})),
                    button(t('ui.ViewSessions'),()=>{note.remove();showRecords();},'link import-view'),
                    button(t('welcome.undo'),()=>dialog(members.map(v=>v[0]),'undo','review.undo',true,group),'link import-undo'));
                if(!result.published)note.append(span('warn',t('error.savedOfflineOld')),button(t('rebuild'),async()=>{
                    try{if((await e.post('rebuild')).published){result.published=true;note.retranslate();}}catch{}
                }));
            };
            note.retranslate();e.announce(note);
        }catch(err){
            if(firstRun!==m)return;
            if(['REVISION_CONFLICT','PREVIEW_STALE','NOT_SAVED','NO_CHANGE','INVALID','LIMIT','BUSY'].includes(err.message)&&!m.checking){
                m.pair=null;m.error='error.stale';
            }else m.checking=true;
            m.busy=false;m.draw();
        }
    }
    function welcome(view){
        const data=getData(),e=getEditor(),fresh=firstRun?.data!==data;
        if(fresh)firstRun=newGuide(data,e);
        const m=firstRun;
        const title=el('h2',''),summary=box('guide-net'),range=box('sub'),
            warning=box('warn'),feedback=box('edit-error'),list=box('stack welcome-games');
        feedback.setAttribute('role','status');summary.setAttribute('aria-live','polite');
        const games=details(t('welcome.games'),list);
        games.open=m.expanded;games.ontoggle=()=>{m.expanded=games.open;};
        const manual=data.sessions.filter(s=>!['formal','excluded','open','ready'].includes(s.eligibility)).length;
        const counts=[['state.counted',data.sessions.filter(s=>s.counted).length],['state.manual',manual],
            ['state.excluded',data.sessions.filter(s=>s.eligibility==='excluded').length],
            ['review.open',data.sessions.filter(s=>s.eligibility==='open').length]];
        const info=box('sub',t('welcome.baseline',{n:I18n.sessions(data.sessions.length)}),
            counts.filter(([,n])=>n).map(([k,n])=>' · '+t(k)+' '+n));
        const adjust=details(t('welcome.adjust'));
        adjust.open=m.custom;
        const options=box('stack welcome-choices'),lines=box('stack welcome-lines');
        const off=button(t('wizard.off'),()=>e.finish(4),'link dismiss-guide');
        adjust.append(options,lines,off);
        games.append(info,adjust);
        const later=button(t('welcome.later'),()=>e.finish(2),'later-review');
        const action=primary('welcome.all',()=>importSelected(m),'start-review');
        const retry=button(t('ui.Reload'),async()=>{
            retry.disabled=true;
            try{await e.latest();}catch{retry.disabled=false;feedback.textContent=t('review.failed');}
        },'field reload-guide');
        const batch=box('sub welcome-batch');
        const pad=brandMark();
        const card=box('guide-card',box('welcome-band',pad,el('h1','',t('welcome.head'))),
            box('stack welcome-body',title,summary,range,warning,batch,span('sub',t('welcome.local')),games,feedback,retry),
            box('row wrap welcome-actions',action,later));
        view.append(card);
        function choices(){
            options.replaceChildren();
            lines.replaceChildren();
            if(!adjust.open)return;
            const byOffset=new Map();
            for(const i of m.ids)if(meta(i).fixed&&!meta(i).zone){
                const offset=Stats.current(data.sessions[i]).start.offset;
                if(!byOffset.has(offset))byOffset.set(offset,[]);
                byOffset.get(offset).push(i);
            }
            for(const [offset,ids] of byOffset){
                const assumption=checkBox(t('time.wholeOffset',{offset:offsetText(offset)})+' · '+I18n.sessions(ids.length),
                    m.basis.get(ids[0])===1,on=>{
                        for(const i of ids)m.basis.set(i,on?1:0);
                        prepare(m);
                    });
                assumption.className='welcome-offset';options.append(el('label','',assumption,assumption.getAttribute('aria-label')));
            }
            const label=t('batch.all',{n:I18n.sessions(m.ids.length)});
            const inputAll=checkBox(label,false,on=>{
                m.chosen=new Set(on?m.ids:[]);
                for(const input of lines.querySelectorAll('.pick-session'))input.checked=on;
                updateAll();prepare(m);
            });
            inputAll.className='select-all';
            function updateAll(){
                inputAll.checked=m.chosen.size===m.ids.length;
                inputAll.indeterminate=!!m.chosen.size&&!inputAll.checked;
            }
            updateAll();
            options.append(el('label','',inputAll,label));
            for(const i of m.ids.slice(0,m.limit)){
                const s=data.sessions[i],v=Stats.current(s);
                const input=checkBox(data.games[s.game].name+' · '+endpointText(v.start,true)+' – '+endpointText(v.end,true),
                    m.chosen.has(i),on=>{if(on)m.chosen.add(i);else m.chosen.delete(i);updateAll();prepare(m);});
                input.className='pick-session';lines.append(el('label','',input,input.getAttribute('aria-label')));
            }
            if(m.ids.length>m.limit)lines.append(button(t('welcome.choose')+' · '+m.limit+' / '+m.ids.length,()=>{
                m.limit+=100;choices();
            },'link'));
        }
        adjust.ontoggle=()=>{m.custom=adjust.open;choices();};
        choices();
        m.draw=()=>{
            const ids=[...m.chosen],n=ids.length,selected=ids.map(i=>data.sessions[i]),locked=m.busy||m.checking;
            const grouped=new Map();
            for(const s of selected)grouped.set(s.game,(grouped.get(s.game)||0)+1);
            const projected=Stats.query({...data,sessions:selected.map(s=>({...s,counted:true}))});
            list.replaceChildren(...[...grouped].map(([g,n])=>box('row wrap',span('',data.games[g].name),
                span('push',I18n.sessions(n)+' · '+duration(projected.byGame[g])))));
            title.textContent=n?plural('wizard.found',n):t('welcome.choose');
            const p=m.pair;
            const total=p?duration(BigInt(p.after.global)-BigInt(p.before.global),{exact:true}):null;
            summary.textContent=p?plural('count.games',grouped.size)+' · '+(counts[0][1]?
                t('welcome.add',{n:I18n.sessions(n),time:total}):t('welcome.total',{time:total})):n&&!m.error?t('welcome.pending'):'';
            const unknown=ids.filter(i=>!m.basis.get(i)&&Stats.needsDates({...data.sessions[i],counted:true})).length;
            range.textContent=n?dates({sessions:selected}):'';
            warning.textContent=[manual?t('state.manual')+' '+manual:'',unknown?t('welcome.unknown',{n:I18n.sessions(unknown)}):''].filter(Boolean).join(' · ');
            batch.textContent=m.ready.length>n?t('welcome.batch',{n:I18n.sessions(n),more:I18n.sessions(m.ready.length-n)}):'';
            feedback.textContent=m.checking?t('welcome.uncertain'):m.error?t(m.error):'';
            retry.hidden=!m.error;
            action.textContent=m.busy?t('ui.Saving'):m.checking?t('review.check'):n===m.ready.length&&!manual?
                t('welcome.all')+' →':t('welcome.some',{n:I18n.sessions(n)});
            action.disabled=!p||m.busy;
            later.disabled=locked;adjust.inert=locked;
        };
        if(fresh)prepare(m);else m.draw();
    }
    function wizard(){
        // Ordinary browsing only needs a way back into an unfinished guide.
        if(!getEditor()?.snapshot.resume)return null;
        return button(t('wizard.resume'),()=>getEditor().finish(0),'field resume-guide');
    }
    return {row,controls,history,single,allocation,why,badge,eligible,wizard,welcome,retain,sync,exit,clear(){if(firstRun){clearTimeout(firstRun.timer);clearTimeout(firstRun.expiry);firstRun=null;}selected.clear();updateSelection=null;}};
}
