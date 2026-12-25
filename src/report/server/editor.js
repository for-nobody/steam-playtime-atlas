// All authority stays inside this document's closure. The shell has no embedded data.
let launch=location.hash.slice(1);
history.replaceState(null,'','/');
let auth=null,deadline=0,maximum=0,closed=false,timer,editor,probe=false,switching=false;
let lastAction=0,lastStamp=0;
function lock(message=t('browse.expired')){
    if(closed)return;
    if(auth)post('close',{},true).catch(()=>{});
    closed=true;auth=null;launch='';clearInterval(timer);
    if(editor){editor.locked=true;editor.clear();editor.snapshot=null;}
    document.body.replaceChildren();
    const main=document.createElement('main');
    main.textContent=message;main.tabIndex=-1;document.body.append(main);main.focus();
    return main;
}
async function post(path,body={},keepalive=false,operation=null){
    const issued=auth;
    const headers={'Content-Type':'application/json'};
    if(auth){
        headers.Authorization='Bearer '+auth.token;
        headers['X-Atlas-CSRF']=auth.csrf;
    }else if(path!=='exchange')throw Error('EXPIRED');
    if(operation)headers['X-Atlas-Action']=operation;
    const sent=Date.now();
    const r=await fetch('/'+path,{method:'POST',mode:'same-origin',credentials:'omit',redirect:'error',
        cache:'no-store',headers,keepalive,body:JSON.stringify(body),signal:keepalive?undefined:AbortSignal.timeout(17000)});
    // Only the terminal acknowledgement may arrive after local revocation.
    // It carries no records, renewal, token or authority to resume browsing.
    if(path==='close'){
        if(!r.ok||(await r.json()).closed!==true)throw Error('CLOSE');
        return;
    }
    if(closed||issued!==auth)throw Error('EXPIRED');
    if(r.status===401){
        // A request started before the guide handoff can finish after revocation.
        if(!switching||path==='guide'||path==='resume'){auth=null;lock();}
        throw Error('EXPIRED');
    }
    const result=await r.json();
    if(closed||issued!==auth)throw Error('EXPIRED');
    if(!r.ok)throw Error(result.error);
    if(result.remaining!=null&&sent>=lastStamp){
        lastStamp=sent;
        deadline=sent+result.remaining;
        maximum=sent+result.maximum;
    }
    return result;
}
function leave(){lock();}
window.addEventListener('pagehide',leave);
window.addEventListener('pageshow',e=>{if(e.persisted)lock();});
function tick(){
    if(closed||!editor)return;
    const seconds=Math.ceil((deadline-Date.now())/1000);
    if(seconds<=0){leave();return;}
    const show=seconds<=60;
    // A modal makes the toolbar inert. Keep the same renewal action reachable
    // while editing, without duplicating it or replacing any draft fields.
    const modal=[...document.querySelectorAll('dialog[open]')].at(-1);
    const {notice,toolbar}=editor;
    if(modal&&notice.parentNode!==modal)modal.prepend(notice);
    else if(!modal&&notice.parentNode!==toolbar)toolbar.firstChild.after(notice);
    notice.hidden=!show;
    editor.renew.hidden=!show||maximum<=deadline;
    if(show)editor.countdown.textContent=t('browse.ending')+' · '+I18n.duration(BigInt(seconds)*1000000n);
}
async function checkGrant(){
    if(!auth||probe||document.hidden||switching)return;
    const issued=auth;
    probe=true;
    try{await post('snapshot',{check:true});tick();}
    catch{if(!closed&&issued===auth&&!switching)lock(t('browse.lost'));}
    finally{probe=false;}
}
document.addEventListener('visibilitychange',()=>{tick();checkGrant();});
// Timeouts are enforced by the host. Only intentional foreground input may
// extend idle time. Visibility changes, rendering and probes are passive.
function interact(event){
    if(!auth||!editor||closed||switching||document.hidden||!event.isTrusted||
        Date.now()-lastAction<15000||maximum<=deadline||deadline-Date.now()<=60000)return;
    lastAction=Date.now();
    post('activity').then(tick).catch(()=>{});
}
for(const event of ['pointerdown','keydown','wheel','input'])
    document.addEventListener(event,interact,{capture:true,passive:true});
function amount(value,sign=false){
    return I18n.duration(value,{sign,exact:true});
}
function attach({el,box,button,span,endpointText,offsetText,showRecords,refresh,clear,languagePicker,finish},snapshot){
    const countdown=span('expiry warn'),note=box('edit-note row wrap');
    note.setAttribute('role','status');
    let lastLanguage=I18n.index;
    const announce=(...items)=>{note.retranslate=null;note.replaceChildren(...items);};
    const renew=button(t('browse.continue'),async()=>{
        renew.disabled=true;
        try{await post('activity');tick();}
        catch{announce(tr('ui.CouldNotExtendCheckTheLocalEditor'));}
        finally{renew.disabled=false;}
    },'renew-session');
    const notice=box('expiry-notice row wrap',countdown,renew);
    countdown.setAttribute('role','timer');
    const exit=button(t('browse.end'),async()=>{
        exit.disabled=true;
        await transitions;
        if(closed)return;
        // Revoke locally as soon as the authenticated close has been sent.
        // An in-flight probe may fail when the listener drops its last tab.
        const acknowledgement=post('close',{},true);
        auth=null;
        const status=lock(t('browse.ending'));
        status.setAttribute('role','status');
        try{await acknowledgement;status.textContent=t('browse.ended');}
        catch{status.textContent=tr('ui.CloseUnconfirmedEndAllEditingFromT');}
    },'end-session');
    const reload=button(tr('ui.RefreshRecords'),async()=>{
        reload.disabled=true;
        try{await latest();}catch{announce(tr('ui.RefreshFailedTryAgainLater'));}
        finally{reload.disabled=false;}
    });
    const toolbar=box('edit-bar row wrap');
    async function endGuide(state,saved=false){
        const resume=state===0,mode=resume?'guide':'browse';
        if(closed||switching||resume===editor.snapshot.restricted)return false;
        switching=true;
        document.querySelector('main').inert=true;
        const issued=auth;
        try{
            const replacement=await (resume?post('resume'):post('guide',{state}));
            if(!replacement.token||!replacement.csrf||replacement.mode!==mode)throw Error('INVALID');
            auth=replacement;
            const next=await post('snapshot');
            if(next.restricted!==resume||next.mode!==mode)throw Error('INVALID');
            announce();finish(next);localize();
            return true;
        }catch{
            if(!closed){
                if(saved)lock(t('ui.SavedReopenToCheckTheLatestHistory'));
                else if(issued!==auth)lock(t('browse.lost'));
                else announce(t('wizard.finishError'));
            }
        }finally{
            switching=false;
            if(!closed){
                const main=document.querySelector('main');
                main.inert=false;
                if(issued!==auth)main.focus({preventScroll:true});
            }
        }
    }
    function localize(){
        if(!editor)return;
        if(lastLanguage!==I18n.index){lastLanguage=I18n.index;note.retranslate?.();note.firstChild?.retranslate?.();}
        renew.textContent=t('browse.continue');exit.textContent=t('browse.end');reload.textContent=tr('ui.RefreshRecords');
        toolbar.dataset.mode=editor.snapshot.mode;
        if(editor.snapshot.restricted){
            toolbar.replaceChildren(el('strong','',t('wizard.local')),notice,exit,note);
        }else toolbar.replaceChildren(el('strong','',t(editor.snapshot.mode==='explicit'?'mode.edit':'mode.browse')),notice,reload,exit,note);
        tick();
    }
    const latest=async()=>{
        const next=await post('snapshot');
        if(!closed&&!switching){refresh(next);localize();}
        return next;
    };
    // Serialize dialog transitions, including Escape while /begin is in flight.
    // A previous dialog never receives the next one's scope.
    let transitions=Promise.resolve();
    function operation(dialog){
        const owner=auth;
        const browse=['browse','scoped'].includes(editor.snapshot.mode);
        let key=null,completed=false;
        const serial=fn=>{
            const next=transitions.then(()=>{
                if(closed||auth!==owner||switching)throw Error('EXPIRED');
                return fn();
            });
            transitions=next.catch(()=>{});
            return next;
        };
        const begin=(target,members)=>serial(async()=>{
            if(dialog&&!dialog.open)throw Error('CANCELLED');
            if(members){
                for(let seq=0;seq<members.length;seq+=192){
                    if(dialog&&!dialog.open)throw Error('CANCELLED');
                    await post('selection',{seq,total:members.length,items:members.slice(seq,seq+192)});
                }
            }
            if(browse){
                const result=await post('begin',target);
                if(!result.scope||result.mode!=='scoped')throw Error('FORBIDDEN');
                key=result.scope;
            }
        });
        const send=(path,body)=>{
            // Independent previews may return out of order. The draft revision
            // decides which response can enable Save. Never parallelize writes.
            if(path==='preview'&&auth===owner&&dialog?.open&&!completed&&(!browse||key))return post(path,body,false,key);
            return serial(async()=>{
            if(dialog&&!dialog.open||completed||browse&&!key)throw Error('FORBIDDEN');
            const result=await post(path,body,false,path==='result'?null:key);
            if(result.status==='saved'){completed=true;key=null;}
            return result;
            });
        };
        dialog?.addEventListener('close',()=>{
            tick();
            if(!completed)serial(async()=>{
                if(!browse||key)await post('cancel',{},false,key);
                key=null;
            }).catch(()=>{if(!closed&&auth===owner&&!switching)lock(t('browse.lost'));});
        },{once:true});
        return {begin,send};
    }
    const locate=handle=>{
        const id=editor.snapshot.sessions.findIndex(s=>s.handle===handle);
        if(id>=0){
            showRecords(editor.snapshot.data.sessions[id].game,id);
            document.querySelector('.session-toggle[aria-expanded=true]')?.focus({preventScroll:true});
        }
    };
    function saved(handle,published,localizing=false){
        const index=handle&&editor.snapshot.sessions.findIndex(s=>s.handle===handle);
        const row=handle&&document.querySelector('.session-toggle[data-row="'+index+'"]');
        const target=handle?button(tr('ui.FindSession'),()=>locate(handle),'link'):null;
        const rebuild=button(tr('ui.RebuildOfflineReportOnly'),async()=>{
            rebuild.disabled=true;
            try{
                if((await post('rebuild')).published){saved(handle,true);return;}
            }catch{}
            rebuild.disabled=false;
        });
        announce(published?(handle&&!row?t('edit.moved'):tr('ui.ChangesSaved')):tr('ui.SavedOfflineReportStillOutOfDate'),...(published?[]:[rebuild]),...(target?[target]:[]));
        note.retranslate=()=>saved(handle,published,true);if(localizing)return;
        (row||document.querySelector('.session-toggle[aria-expanded=true]')||target||reload).focus({preventScroll:true});
        if(!published||handle&&!row)toolbar.scrollIntoView({block:'nearest'});
    }
    function summary(v){
        return box('sub',endpointText(v.start,true),el('br',''),endpointText(v.end,true),v.excluded?tr('ui.ExcludedLabel293'):'');
    }
    function previewPane(p){
        const {before:a,after:b}=p;
        const side=(title,v)=>box('stack',el('strong','',title),v.values?summary(v.values):
            box('sub',v.alias??tr('ui.UseOriginalName'),v.excluded?tr('ui.GameExcludedLabel295'):tr('ui.GameIncluded')));
        const grid=box('impact');
        for(const [key,label] of [['duration',tr('ui.Session')],['game',tr('ui.GameTotal')],['global',tr('ui.CombinedTotal')],['provisional',tr('ui.Provisional')],['unallocated',tr('ui.Unallocated')],['pending',tr('ui.NeedsReview')]]){
            if(key==='duration'&&!a.values)continue;
            const fmt=key==='pending'?(n,sign)=>(n<0?'-':sign&&n>0?'+':'')+I18n.sessions(Math.abs(Number(n))):amount;
            const diff=a[key]==null||b[key]==null?tr('ui.Unknown'):fmt(BigInt(b[key])-BigInt(a[key]),true);
            grid.append(span('',label+'　'+fmt(a[key])+' → '+fmt(b[key])),el('strong','',tr('ui.Change')+diff));
        }
        const detail=el('details','edit-detail',el('summary','',t('edit.impact')),box('values',side(tr('ui.BeforeSave'),a),side(tr('ui.AfterSave'),b)),grid);
        for(const day of [...new Set([...Object.keys(a.days),...Object.keys(b.days)])].sort()){
            if(a.days[day]!==b.days[day])detail.append(box('sub',day+' · '+amount(a.days[day]||0)+' → '+amount(b.days[day]||0)));
        }
        const delta=BigInt(b.global)-BigInt(a.global);
        const local=b.values?BigInt(b.duration??0)-BigInt(a.duration??0):null;
        const changed=b.values?tr('ui.Session')+' '+amount(a.duration)+' → '+amount(b.duration)+' · ':'';
        return box('edit-preview stack',el('strong','',changed+tr('ui.CombinedTotal')+' '+amount(delta,true)),
            local!==null&&b.duration!=null&&local!==delta&&b.counts[0]>=a.counts[0]&&BigInt(b.games.reduce((n,v)=>n+BigInt(v),0n))>BigInt(b.global)?span('sub',t('edit.overlap')):null,detail);
    }
    function edit(action,label,target,id=null,offer=null){
        const game=id===null;
        const handle=target.handle;
        const row=game?null:editor.snapshot.data.sessions[id];
        const current=row&&row.versions.at(-1);
        let renderedPreview,lastError,grant,delay,expiry;
        const advanced=el('details','edit-advanced',el('summary','',t('settings.advanced')));
        const extra=box('stack');advanced.append(extra);
        let parent=target.parent,revision=0,pair=null,busy=false,stale=false,checking=false;
        const dialog=el('dialog','editor'),op=operation(dialog);
        dialog.setAttribute('aria-label',label);
        const fields=box('stack'),output=box('stack'),error=box('edit-error');
        error.setAttribute('role','status');output.setAttribute('aria-live','polite');
        const caption=box('sub',editor.snapshot.data.games[game?editor.snapshot.games.indexOf(target):row.game].name);
        const heading=box('row wrap',el('h2','',label),languagePicker(dialog));
        const content=box('stack',heading,caption,fields,output,error);
        const field=(name,type,value='')=>{
            const input=el(type==='textarea'?'textarea':'input','');
            if(type!=='textarea')input.type=type;
            input.setAttribute('aria-label',name);input.autocomplete='off';input.spellcheck=false;input.value=value;
            return input;
        };
        const controls={},getValue={};
        const points={};
        if(current)fields.append(summary(current));
        if(offer)fields.append(el('strong','',tr('ui.SuggestedValue')),summary(offer.values));
        if(action==='time'){
            const missing=!current.start||!current.end;
            const allFields=el('details','edit-both',el('summary','',t('edit.adjust')));
            for(const [key,name] of [['start',tr('ui.Start')],['end',tr('ui.End')]]){
                const p=current[key],other=current[key==='start'?'end':'start'];
                const local=p?.local||'',base=p?.offset??other?.offset;
                const day=field(name+tr('ui.Date'),'date',(local||other?.local||'').slice(0,10));
                const time=field(name+tr('ui.Time'),'time',local.slice(11,19));time.step='1';
                const offset=field(name+tr('ui.Offset'),'text',base==null?'':offsetText(base).slice(3).replace('−','-'));
                offset.placeholder='±HH:MM';offset.maxLength=6;
                const parseOffset=()=>{
                    if(!offset.value)return undefined;
                    const m=/^([+-])([01][0-9]|2[0-3]):([0-5][0-9])$/.exec(offset.value);
                    if(!m)throw Error('OFFSET');
                    return (m[1]==='-'?-1:1)*(Number(m[2])*60+Number(m[3]));
                };
                controls[key]=offset;
                const fingerprint=()=>[day.value,time.value,offset.value].join('|'),old=fingerprint();
                let explicit=false;
                const change=()=>{explicit=true;};
                offset.addEventListener('input',change);
                points[key]={day,time,offset,choose(m){offset.value=offsetText(m).slice(3).replace('−','-');change();}};
                getValue[key]=()=>{
                    if(old===fingerprint())return;
                    if(!day.value||!time.value||!time.validity.valid)throw Error('INPUT');
                    const parts=(day.value+'-'+time.value).split(/[-:]/).map(Number);
                    if(parts.length===5)parts.push(0);
                    const minutes=parseOffset();
                    const rule=target.zoned?.[key==='start'?0:1];
                    if(!rule&&minutes==null)throw Error('OFFSET');
                    return {time:parts,offset:rule&&!explicit?undefined:minutes};
                };
                const line=box('edit-point',el('label','',name+tr('ui.Date'),day),el('label','',name+tr('ui.TimeSeconds'),time));
                if(!p&&base!=null)line.append(span('sub',offsetText(base)));
                (missing&&p?allFields:fields).append(line);
                extra.append(el('label','offset-field',name+tr('ui.Offset')+' · UTC',offset));
            }
            if(missing)fields.append(allFields);
            extra.append(box('sub offset-help',t('edit.offset')));
        }
        const reason=field(tr('ui.ReasonForChange'),'textarea'),alias=field(tr('ui.GameAlias'),'textarea',target.alias??'');
        if(action==='alias')fields.append(el('label','',tr('ui.GameAlias'),alias));
        else if(!['clear','accept','reject'].includes(action))extra.append(el('label','',tr('ui.ReasonOptional'),reason));
        if(extra.children.length)fields.append(advanced);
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
        const cancel=button(tr('ui.Cancel'),()=>dialog.close());
        const review=button(tr('ui.Reload'),async()=>{
            if(stale){
                review.disabled=true;
                try{
                    const next=await latest();
                    const i=(game?next.games:next.sessions).findIndex(x=>x.handle===handle);
                    if(i<0||offer&&!next.sessions[i].offers.some(o=>o.handle===offer.handle))throw Error();
                    parent=(game?next.games:next.sessions)[i].parent;
                    caption.replaceChildren(tr('ui.ReloadedCompareTheNewValuesWithYou'),game?next.data.games[i].name:
                        box('','V'+parent,summary(next.data.sessions[i].versions.at(-1))));
                    grant=null;stale=false;review.hidden=true;queue();
                }catch{error.textContent=tr('ui.TargetChangedOrUnavailableCancelAn');}
                finally{review.disabled=false;}
                return;
            }
            if(busy||checking||!dialog.open)return;
            invalidate();
            const turn=revision;
            review.disabled=true;
            try{
                const input=draft();
                if(!grant)grant=op.begin({action,target:input.target,parent});
                await grant;
                if(turn!==revision||!dialog.open)return;
                const p=await op.send('preview',input);
                if(closed||turn!==revision||!dialog.open)return;
                if(p.choose){
                    output.replaceChildren(tr('ui.RepeatedLocalTimeSelectTheActualOf'),box('row wrap',
                        p.offsets.map(m=>button(offsetText(m),()=>{points[p.choose].choose(m);queue();}))));
                }else{
                    renderedPreview=p;
                    pair={preview:p.preview,request:p.request};
                    output.replaceChildren(previewPane(p));
                    confirm.disabled=false;
                    expiry=setTimeout(()=>{if(dialog.open&&!busy&&pair)failure('PREVIEW_STALE');},119000);
                }
                error.textContent='';
            }catch(e){if(turn===revision&&dialog.open)failure(e.message);}
            finally{review.disabled=false;}
        });
        review.hidden=true;
        function queue(){
            if(busy||checking)return;
            invalidate();
            if(stale){failure('PREVIEW_STALE');return;}
            try{draft();}catch(e){if(e.message!=='NO_CHANGE')failure(e.message);return;}
            error.textContent=t('edit.working');
            delay=setTimeout(()=>review.onclick(),240);
        }
        function invalidate(){
            clearTimeout(delay);clearTimeout(expiry);
            revision++;pair=null;renderedPreview=null;lastError=null;confirm.disabled=true;output.replaceChildren();error.textContent='';
        }
        function failure(code){
            invalidate();lastError=code;grant=null;
            if(['PREVIEW_STALE','REVISION_CONFLICT'].includes(code)){
                stale=true;
                error.textContent=tr('ui.RecordsOrTotalsChangedYourDraftIsK');
                review.hidden=false;review.textContent=tr('ui.Reload');
            }else{
                if(code==='OFFSET'||code==='INVALID'&&action==='time')advanced.open=true;
                error.textContent=({OFFSET:t('edit.offset'),NO_CHANGE:tr('ui.NoChanges'),INPUT:tr('ui.EnterADateTimeWithSecondsAndAValid'),GAP:tr('ui.ThisLocalTimeDoesNotExist'),ORDER:tr('ui.EndCannotPrecedeStart'),
                    LIMIT:tr('ui.QueueFullNothingSavedPreviewAgainL'),INVALID:tr('ui.CheckDatesOffsetsAndTextLength'),FORBIDDEN:tr('ui.ExpiredReopenToCheckYourHistory'),BUSY:tr('ui.WriterBusyTryAgainLater'),NOT_SAVED:tr('ui.NotSavedCheckTheRecords')})[code]||tr('ui.CouldNotFinishCheckAgainLater');
            }
        }
        const confirm=button(tr('ui.ConfirmSave'),async()=>{
            if(busy||!pair)return;
            busy=true;review.disabled=cancel.disabled=confirm.disabled=true;
            const inputs=fields.querySelectorAll('input,textarea,button');
            inputs.forEach(x=>x.disabled=true);
            error.textContent=checking?tr('ui.CheckingSaveStatus'):tr('ui.Saving');
            let result;
            try{result=await op.send(checking?'result':'commit',pair);}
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
                catch{if(!closed)lock(result.published?tr('ui.SavedReopenToCheckTheLatestHistory'):tr('ui.SavedReopenToVerifyHistoryAndRebui'));}
                return;
            }
            if(result){
                // A missing response never authorizes a second submission.
                checking=true;
                confirm.textContent=tr('ui.CheckSaveStatus');
                error.textContent=result.status==='unsubmitted'?tr('ui.NotSubmittedYetCheckAgainOrReopenH'):tr('ui.CheckingTheSaveQueryItsStatusOrReo');
                confirm.disabled=false;cancel.textContent=tr('ui.ExitAndRecheck');
            }else{
                inputs.forEach(x=>x.disabled=false);review.disabled=false;
                confirm.textContent=tr('ui.ConfirmSave');cancel.textContent=tr('ui.Cancel');
            }
            busy=false;cancel.disabled=false;
        },'edit-strong');
        confirm.classList.add('save-edit');confirm.disabled=true;
        fields.addEventListener('input',queue);
        fields.addEventListener('compositionstart',invalidate);
        fields.addEventListener('compositionend',queue);
        dialog.oncancel=e=>{if(busy)e.preventDefault();};
        dialog.onclose=()=>{clearTimeout(delay);clearTimeout(expiry);revision++;dialog.remove();if(checking&&pair)leave();};
        dialog.retranslate=()=>{
            const title=tr('ui.'+({time:'EditSession',undo:'UndoLastChange',restore:'RestoreSession',exclude:'ExcludeSession',
                accept:'AcceptSuggestion',reject:'RejectSuggestion',alias:'EditAlias',clear:'ClearAlias',
                restoreGame:'RestoreGame',excludeGame:'ExcludeGame'})[action]);
            heading.replaceChildren(el('h2','',title),languagePicker(dialog));dialog.setAttribute('aria-label',title);
            cancel.textContent=tr(checking?'ui.ExitAndRecheck':'ui.Cancel');
            review.textContent=tr('ui.Reload');
            confirm.textContent=tr(checking?'ui.CheckSaveStatus':'ui.ConfirmSave');
            if(current)fields.firstChild.replaceWith(summary(current));
            if(offer)fields.querySelector('strong').textContent=tr('ui.SuggestedValue');
            advanced.firstChild.textContent=t('settings.advanced');
            if(action==='time'){
                const both=fields.querySelector('.edit-both summary');
                if(both)both.textContent=t('edit.adjust');
                extra.querySelector('.offset-help').textContent=t('edit.offset');
                for(const [key,{day,time,offset}] of Object.entries(points)){
                    const name=tr(key==='start'?'ui.Start':'ui.End');
                    for(const [input,label,aria] of [[day,'ui.Date','ui.Date'],[time,'ui.TimeSeconds','ui.Time'],[offset,'ui.Offset','ui.Offset']]){
                        input.parentNode.firstChild.nodeValue=name+tr(label)+(input===offset?' · UTC':'');
                        input.setAttribute('aria-label',name+tr(aria));
                    }
                }
            }
            for(const [input,key,captionKey] of [[reason,'ReasonForChange','ReasonOptional'],[alias,'GameAlias','GameAlias']]){
                input.setAttribute('aria-label',tr('ui.'+key));
                if(input.parentNode)input.parentNode.firstChild.nodeValue=tr('ui.'+captionKey);
            }
            if(renderedPreview)output.replaceChildren(previewPane(renderedPreview));
            if(lastError)failure(lastError);
            if(checking||busy)error.textContent=tr(checking?'ui.CheckingSaveStatus':'ui.Saving');
        };
        dialog.append(content,box('row wrap edit-actions',cancel,review,confirm));
        // Keep the form next to the actual record, including the direct
        // missing-end action. Reattach it after a locale or snapshot repaint.
        if(action==='time'){
            const inert=new Set();
            function release(){for(const node of inert)node.inert=false;inert.clear();}
            const anchor=()=>document.querySelector('.session-toggle[data-row="'+editor.snapshot.sessions.findIndex(s=>s.handle===handle)+'"]');
            dialog.classList.add('inline-editor');
            dialog.setAttribute('aria-modal','true');
            dialog.pin=()=>{
                release();
                const row=anchor()?.closest('.session');
                (row||document.body).append(dialog);
                dialog.classList.toggle('detached',!row);
                for(let child=dialog;child!==document.body;child=child.parentNode){
                    for(const node of child.parentNode.children)if(node!==child&&!node.inert){
                        node.inert=true;inert.add(node);
                    }
                }
            };
            const escape=ev=>{
                if(ev.key==='Escape'&&!ev.isComposing&&!busy&&!document.querySelector('.task-help[open]'))dialog.close();
            };
            dialog.addEventListener('close',()=>{
                release();document.removeEventListener('keydown',escape);
                anchor()?.focus({preventScroll:true});
            },{once:true});
            document.addEventListener('keydown',escape);
            dialog.pin();dialog.show();
            dialog.scrollIntoView({block:'nearest'});
            fields.querySelector('.edit-point input[type=time]')?.focus({preventScroll:true});
        }else{
            document.body.append(dialog);dialog.showModal();
        }

        grant=op.begin({action,target:offer?.handle??handle,parent});
        grant.catch(e=>{if(dialog.open&&!closed)failure(e.message);});
        if(action!=='time'&&action!=='alias')queue();
    }
    function session(id,s,v){
        const target=editor.snapshot.sessions[id];
        if(s.open||!target||editor.snapshot.restricted)return {};
        const action=(op,name,offer)=>button(name,()=>edit(op,name,target,id,offer),op==='time'?'edit-strong edit-time':'');
        const key=s.state==='MissingEnd'?'records.addEnd':s.state==='MissingStart'?'records.addStart':
            ['Unreliable','Conflict','UtcUnresolved'].includes(s.state)?'records.check':'records.edit';
        const time=action('time',t(key));
        const undo=s.versions.length>1?action('undo',tr('ui.UndoLastChange')):null;
        const exclusion=v.excluded?action('restore',tr('ui.RestoreSession')):action('exclude',tr('ui.ExcludeSession'));
        const offers=target.offers.map(o=>box('row wrap',summary(o),action('accept',tr('ui.AcceptSuggestion'),o),
            action('reject',tr('ui.RejectSuggestion'),o)));
        return {time,undo,exclusion,offers};
    }
    function game(id){
        const target=editor.snapshot.games[id];
        const action=(op,name)=>button(name,()=>edit(op,name,target));
        return box('row wrap',action('alias',tr('ui.EditAlias')),target.alias!=null?action('clear',tr('ui.ClearAlias')):null,
            editor.snapshot.data.games[id].excluded?action('restoreGame',tr('ui.RestoreGame')):action('excludeGame',tr('ui.ExcludeGame')));
    }
    async function setLocale(locale){
        const r=await post('language',{locale});
        if(!r.published)announce(t('error.savedOfflineOld'));
    }
    function describe(v){
        const point=p=>[tr('ui.Unknown'),tr('ui.Observed'),tr('ui.Recovered'),tr('ui.Estimated'),tr('ui.UserConfirmed')][p.source]+' · '+['',tr('ui.Seconds'),tr('ui.Milliseconds'),tr('ui.Microseconds')][p.precision];
        return point(v.start)+' → '+point(v.end)+' · '+[tr('ui.Unknown'),tr('ui.Normal'),tr('ui.ProcessCrash'),tr('ui.SteamInterrupted'),tr('ui.SystemShutdown'),tr('ui.SystemInterrupted')][v.ending]+' · '+[tr('ui.Unknown'),tr('ui.Suspected'),tr('ui.Confirmed')][v.confidence];
    }
    editor={snapshot,toolbar,notice,countdown,renew,clear,game,session,post,operation,latest,announce,amount,setLocale,describe,localize,finish:endGuide};
    localize();
    return editor;
}
(async()=>{
    if(!launch)return lock();
    const request=post('exchange',{launch});launch='';
    auth=await request;lastAction=Date.now();
    const snapshot=await post('snapshot');
    if(closed)return;
    I18n.use(snapshot.data.locale?snapshot.data.locale-1:snapshot.system);
    mount(helpers=>attach(helpers,snapshot));tick();
    let count=0;
    timer=setInterval(()=>{tick();if(++count%10===0)checkGrant();},1000);
})().catch(()=>lock());
