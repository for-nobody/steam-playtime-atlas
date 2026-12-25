// Local edits use per-tab handles. Offline reports only need ordinal indices.
function reviewControls({el,box,button,span,details,select,checkBox,endpointText,offsetText,
        duration,dates,showRecords,getData,getEditor,focusBatch,openCalendar,goReview,render,languagePicker}){
    const selected=new Set();
    let scope='',matched=[],manual=false,includeHidden=true;
    const groupFor=(s)=>getData().batches.findLast(g=>g.members.some(([i,r])=>getData().sessions[i]===s&&r===s.versions.length-1));
    const meta=i=>getEditor()?.snapshot.sessions[i];
    const eligible=i=>getData().sessions[i].eligibility==='ready'&&meta(i)?.allowed!==false;
    const all=()=>getData().sessions.map((_,i)=>i);
    const checked=()=>all().filter(i=>eligible(i)&&selected.has(meta(i)?.handle));
    const primary=(key,fn,cls='')=>button(t(key),fn,'edit-strong '+cls);
    const change=(ids,label,short=0)=>{
        const apply=()=>{
            const next=ids.filter(i=>includeHidden||!Stats.short(getData().sessions[i],short));
            const keep=new Set(next.filter(eligible).map(i=>meta(i).handle));
            const removed=checked().filter(i=>!keep.has(meta(i).handle));
            if(removed.length&&!window.confirm(t('scope.remove')+' · '+removed.length+'\n'+removed.slice(0,12).map(describe).join('\n')))return;
            selected.clear();keep.forEach(h=>selected.add(h));matched=next;scope=label;manual=false;
            render();
        };
        if(label==='scope.all'||label==='scope.game'){
            const hidden=ids.filter(i=>eligible(i)&&Stats.short(getData().sessions[i],short)).length;
            if(!window.confirm(t(label)+' · '+t('scope.outside')+' · '+ids.filter(eligible).length))return;
            includeHidden=!hidden||window.confirm(t('scope.hidden')+' · '+hidden+'?');
        }else includeHidden=true;
        apply();
    };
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
        const h=meta(i).handle;
        const input=checkBox(t('scope.mark')+' '+describe(i),selected.has(h),v=>{
            if(v)selected.add(h);else selected.delete(h);
            manual=true;scope='scope.mark';render();
        });
        input.className='pick-session';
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
            if(batch.length)panel.append(box('row wrap',primary('calendar.fill',()=>dialog(batch,'calendar','calendar.fill',false,null,batch,true),'fill-calendar'),
                span('sub',batch.length+' / '+gaps.length)));
            if(possible.length<gaps.length)panel.append(span('sub',t('calendar.manual')));
        }else panel.append(span('sub',t('calendar.open')));
        return panel;
    }
    function controls(visible,page,game,short){
        const ids=checked();
        const review=primary('batch.preview',()=>dialog(ids,'confirm',scope,false,null,manual?ids:matched),'review-preview');
        review.disabled=!ids.length||ids.length>10000;
        return box('card stack review-controls',span('sub',t('scope.date')),
            box('row wrap',button(t('scope.page'),()=>change(page,'scope.page'),'pick-page'),
                button(t(getEditor().snapshot.restricted?'review.all':'scope.filtered'),()=>change(visible,'scope.filtered'),'pick-filter'),
                game===null?null:button(t('scope.game'),()=>change(all().filter(i=>getData().sessions[i].game===game),'scope.game',short),'pick-game'),
                button(t('scope.all'),()=>change(all(),'scope.all',short),'pick-all')),
            box('row wrap',span('selection-count',t(scope||'scope.checked')+' · '+ids.length),
                button(t('scope.none'),()=>{selected.clear();matched=[];scope='';render();},'link'),review),
            ids.length>10000?span('warn',t('review.limit')):null);
    }
    function history(){
        const data=getData(),e=getEditor();
        if(!data.batches.length)return null;
        const list=details(t('batch.history')+' · '+data.batches.length);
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
    function dialog(ids,action,label,auto=false,group=null,range=ids,filling=false){
        const e=getEditor(),data=getData(),chosen=new Set(ids),basis=new Map(),groups=new Map();
        const dlg=el('dialog','editor review'),form=box('stack'),out=box('stack'),error=box('edit-error');
        const heading=box('row wrap',el('h2','',t(label)),languagePicker(true));
        const reason=el('textarea','');reason.maxLength=4096;
        reason.setAttribute('aria-label',t('scope.reason'));
        let pair=null,busy=false,checking=false,revision=0,receipt=null,receiptPreview=null;
        const cancel=button(t('review.close'),()=>dlg.close(),'review-cancel');
        const preview=primary('batch.preview',request,'preview-review');
        const commit=primary('review.commit',save,'save-review');
        const actions=box('row wrap edit-actions',cancel,preview,commit);
        const count=box('sub review-match');
        const skipped=range.filter(i=>!eligible(i));
        function reset(){
            revision++;pair=null;commit.hidden=true;preview.disabled=!chosen.size;
            out.replaceChildren();error.textContent='';
            count.textContent=[[t('scope.match'),range.length],[t('readyCount'),action==='confirm'?range.length-skipped.length:ids.length],
                [t('scope.checked'),chosen.size],[t('scope.unchecked'),ids.length-chosen.size],
                [t('scope.skip'),action==='confirm'?skipped.length:0]].map(v=>v.join(' ')).join(' · ');
        }
        function waiting(value){
            busy=value;
            for(const node of dlg.querySelectorAll('button,textarea,select:not(.language),input'))node.disabled=value;
            preview.disabled=value||!chosen.size;
        }
        for(const i of ids){
            const v=Stats.current(data.sessions[i]),a=v.start?.offset,b=v.end?.offset;
            const {zone,fixed}=meta(i);
            // These are visible proposals for review, never edits. No recorded
            // evidence or no duration means no new period can be proposed.
            const span=data.sessions[i].span, positive=span[0]!==span[1];
            basis.set(i,positive?(zone?2:fixed?1:0):0);
            const key=JSON.stringify([zone,fixed,a,b,positive]);
            if(!groups.has(key))groups.set(key,[]);
            groups.get(key).push(i);
        }
        function fields(){
            form.replaceChildren(count,span('sub',t('scope.impact')+' '+t('review.manual')));
            if(action!=='undo')form.append(el('strong','',t('calendar.choose')),
                span('sub',t('calendar.scope')));
            for(const members of groups.values()){
                const v=Stats.current(data.sessions[members[0]]),a=v.start?.offset,b=v.end?.offset;
                const offsets=(a==null?'?':offsetText(a))+' → '+(b==null?'?':offsetText(b));
                const {zone,fixed}=meta(members[0]);
                const group=details(t('review.group')+' · '+(zone||'')+' '+offsets+' · '+members.length);
                group.open=ids.length<=6;
                const choices=[];
                if(zone)choices.push([2,t('review.rule')+' · '+zone]);
                if(fixed)choices.push([1,t('time.wholeOffset',{offset:offsetText(a)})]);
                if(!filling)choices.push([0,t('time.totalOnly')]);
                if(action!=='undo'){
                    const s=data.sessions[members[0]];
                    if(s.span[0]===s.span[1])form.append(span('sub',t('calendar.zero')));
                    else {
                        const message=span('warn');
                        const hint=()=>{message.textContent=basis.get(members[0])===0?t('calendar.noBars'):'';};
                        const input=select(t('review.group')+' '+offsets,choices,basis.get(members[0]),n=>{
                            members.forEach(i=>basis.set(i,Number(n)));hint();reset();
                        },'review-basis');
                        hint();form.append(input,message);
                    }
                }
                for(const i of members){
                    const s=data.sessions[i],v=Stats.current(s);
                    const toggle=action==='confirm'||filling?checkBox(t('scope.mark')+' '+i,chosen.has(i),on=>{
                        if(on)chosen.add(i);else chosen.delete(i);reset();
                    }):null;
                    group.append(box('stack review-line',box('row',toggle,span('',describe(i))),
                        span('sub',duration(BigInt(s.span[1])-BigInt(s.span[0]))+' · '+e.describe(v)),
                        meta(i).offers.length?span('warn',t('review.suggestion')):null));
                }
                form.append(group);
            }
            if(action==='confirm'&&skipped.length)form.append(details(t('scope.skip')+' · '+skipped.length,
                ...skipped.map(i=>box('sub',describe(i)+' · '+why(data.sessions[i])))));
            form.append(el('label','stack',t('scope.reason'),reason));
        }
        async function request(){
            if(busy||checking||!chosen.size)return;
            reset();const n=revision;waiting(true);
            try{
                if(action!=='undo'){
                    const items=[...chosen].map(i=>[meta(i).handle,meta(i).parent,basis.get(i)||0]);
                    for(let seq=0;seq<items.length;seq+=192)
                        await e.post('selection',{seq,total:items.length,items:items.slice(seq,seq+192)});
                }
                const p=await e.post('review',{action,...(group===null?{}:{group}),...(reason.value?{reason:reason.value}:{})});
                if(revision!==n||!dlg.open)return;
                pair=p;drawPreview();
            }catch(err){error.textContent=t(err.message==='REVISION_CONFLICT'?'error.stale':'review.failed');}
            finally{waiting(false);}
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
            commit.hidden=false;commit.textContent=t(action==='undo'?'batch.undo':'review.commit');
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
                commit.textContent=plural(includesDates?'calendar.confirm':modes.has(0)?'calendar.only':'batch.confirm',chosen.size);
                if(modes.has(0))out.append(span('warn',t('calendar.noBars')));
            }else if(filling)commit.textContent=plural('calendar.apply',chosen.size);
        }
        async function save(){
            if(busy||!pair||!dlg.open)return;
            waiting(true);
            try{
                const {preview,request}=pair;
                const result=await e.post(checking?'result':'commit',{preview,request});
                if(result.status!=='saved')throw Error('unknown');
                receipt=result;receiptPreview=pair;
                await e.latest();selected.clear();scope='';dlg.close();
                saved(result,receiptPreview,action,chosen.size);
            }catch(err){
                if(receipt){error.textContent=t('review.saved')+' · '+t('review.check');}
                else if(['PREVIEW_STALE','REVISION_CONFLICT','NOT_SAVED','NO_CHANGE','BUSY','INVALID'].includes(err.message)){
                    reset();error.textContent=t('error.stale');waiting(false);return;
                }
                checking=true;commit.textContent=t('review.check');commit.disabled=false;
                cancel.disabled=false;
            }finally{busy=false;}
        }
        reason.oninput=reset;
        dlg.oncancel=event=>{if(busy)event.preventDefault();};
        dlg.onclose=()=>{revision++;dlg.remove();};
        dlg.append(heading,form,out,error,actions);
        fields();reset();document.body.append(dlg);dlg.showModal();
        dlg.retranslate=()=>{
            heading.replaceChildren(el('h2','',t(label)),languagePicker(true));
            reason.setAttribute('aria-label',t('scope.reason'));
            cancel.textContent=t('review.close');preview.textContent=t('batch.preview');
            const old=pair,rev=revision;fields();reset();revision=rev;pair=old;drawPreview();if(busy)waiting(true);
            if(checking){commit.textContent=t('review.check');waiting(true);busy=false;commit.disabled=false;cancel.disabled=false;}
        };
        if(auto)request();
    }
    function saved(result,p,action,n,localizing=false){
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
        note.retranslate=()=>saved(result,p,action,n,true);
        e.announce(note);
        if(!localizing)note.scrollIntoView({block:'center'});
    }
    function why(s){
        if(s.eligibility==='formal')return t('state.counted');
        return s.eligibility==='ready'?t('readyCount'):t('why.'+s.eligibility);
    }
    function wizard(view,before){
        const data=getData(),e=getEditor(),restricted=e?.snapshot.restricted;
        const ids=all().filter(eligible);
        const manual=all().filter(i=>!['formal','excluded','open','ready'].includes(data.sessions[i].eligibility));
        const later=e?.snapshot.stage===2;
        const excluded=data.sessions.filter(s=>s.eligibility==='excluded').length;
        const open=data.sessions.filter(s=>s.eligibility==='open'&&!data.games[s.game].excluded).length;
        const more=data.sessions.filter(s=>s.eligibility==='ready').length-ids.length;
        const range=dates(data);
        const help=details(t('wizard.openHelp'),t('review.help'));
        const card=box('card stack guide-card');
        if(location.hash==='#readonly')card.append(span('warn',t('wizard.readOnlyFallback')));
        if(!data.sessions.length){
            card.append(t('wizard.emptyData'));
        }else if(!ids.length){
            card.append(box('row wrap',span('',t(restricted?'wizard.done':before.ids.size===data.sessions.length?'wizard.all':'wizard.empty')),
                manual.length?button(t('wizard.manual')+' · '+manual.length,()=>goReview(false),'link'):null,
                more?span('sub',t('wizard.beyond')):null));
        }else{
            {
                const after=Stats.query({...data,sessions:data.sessions.map((s,i)=>eligible(i)?{...s,counted:true,state:'Formal'}:s)});
                const sum=ids.reduce((n,i)=>n+BigInt(data.sessions[i].span[1])-BigInt(data.sessions[i].span[0]),0n);
                const info=box('stack',span('sub',range+' · '+t('review.games')+' '+data.games.length+' · '+t('review.visible')+' '+data.sessions.length),
                    box('row wrap',t('state.counted')+' '+before.ids.size+' · '+duration(before.total)+' · '+t('state.manual')+' '+manual.length+
                        ' · '+t('state.excluded')+' '+excluded+' · '+t('review.open')+' '+open),
                    el('strong','guide-net',t('wizard.net',{duration:duration(after.total-before.total)})),
                    span('sub',t('review.raw')+' '+duration(sum)+' · '+t('wizard.overlap')+' · '+t('wizard.partial')));
                card.append(el('h2','',plural('wizard.found',ids.length)),later?details(t('wizard.partialCount'),info):info);
            }
            if(e)card.append(box('row wrap',primary(later?'wizard.resume':'wizard.review',()=>goReview(),'start-review'),
                restricted?button(t('wizard.later'),()=>e.finish(2),'later-review'):null));
            else card.append(box('row wrap',button(t('state.estimated')+' · '+ids.length,()=>goReview(),'field'),help,
                button(t('wizard.later'),()=>{card.hidden=true;},'link')));
        }
        if(more&&ids.length)card.append(span('sub',t('wizard.beyond')));
        if(card.childElementCount||card.textContent)view.append(card);
    }
    return {row,controls,history,single,allocation,why,badge,eligible,wizard,clear(){selected.clear();scope='';matched=[];}};
}
