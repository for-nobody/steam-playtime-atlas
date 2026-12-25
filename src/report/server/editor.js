// All authority stays inside this document's closure. The shell has no embedded data.
let launch=location.hash.slice(1);
history.replaceState(null,'','/');
let auth=null,deadline=0,closed=false,timer,editor,probe=false;
function lock(message=tr('ui.EditingExpiredReopenFromTheTrayOrD')){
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
    editor.countdown.textContent=tr('ui.TimeLeft')+Math.floor(seconds/60)+tr('ui.minLabel278')+seconds%60+tr('ui.seconds')+(seconds<=60?tr('ui.ExpiringSoon'):'');
    editor.countdown.classList.toggle('warn',seconds<=60);
}
async function checkGrant(){
    if(!auth||probe||document.hidden)return;
    probe=true;
    try{await post('snapshot',{check:true});tick();}
    catch{if(!closed)lock(tr('ui.ConnectionLostReopenTheEditorToChe'));}
    finally{probe=false;}
}
document.addEventListener('visibilitychange',()=>{tick();checkGrant();});
function amount(value,sign=false){
    if(value==null)return tr('ui.Unknown');
    let n=BigInt(value);
    const prefix=n<0n?'−':sign&&n>0n?'+':'';
    if(n<0n)n=-n;
    const fraction=String(n%1000000n).padStart(6,'0').replace(/0+$/,'');
    return prefix+(n/1000000n)+(fraction?'.'+fraction:'')+tr(n===1000000n?'second':'ui.seconds');
}
function attach({el,box,button,span,endpointText,offsetText,showRecords,refresh,clear,languagePicker,finish},snapshot){
    const countdown=span('expiry'),note=box('edit-note row wrap');
    note.setAttribute('role','status');
    let lastLanguage=I18n.index;
    const announce=(...items)=>{note.retranslate=null;note.replaceChildren(...items);};
    const renew=button(tr('ui.Extend'),async()=>{
        renew.disabled=true;
        try{await post('snapshot',{renew:true});tick();}
        catch{announce(tr('ui.CouldNotExtendCheckTheLocalEditor'));}
        finally{renew.disabled=false;}
    });
    const exit=button(tr('ui.EndEditing'),async()=>{
        exit.disabled=true;
        try{await post('close');auth=null;lock(tr('ui.EditingEndedYouCanCloseThisTab'));}
        catch{lock(tr('ui.CloseUnconfirmedEndAllEditingFromT'));}
    });
    const reload=button(tr('ui.RefreshRecords'),async()=>{
        reload.disabled=true;
        try{await latest();}catch{announce(tr('ui.RefreshFailedTryAgainLater'));}
        finally{reload.disabled=false;}
    });
    const toolbar=box('edit-bar row wrap',el('strong','',tr('ui.LocalEditor')),countdown,renew,reload,exit,note);
    async function endGuide(state){
        if(closed)return;
        try{
            await post('guide',{state});
            auth=null;closed=true;clearInterval(timer);editor.snapshot=null;
            finish();editor=null;
        }catch{if(!closed)announce(t('wizard.finishError'));}
    }
    function localize(){
        if(!editor)return;
        if(lastLanguage!==I18n.index){lastLanguage=I18n.index;note.retranslate?.();note.firstChild?.retranslate?.();}
        renew.textContent=tr('ui.Extend');exit.textContent=tr('ui.EndEditing');reload.textContent=tr('ui.RefreshRecords');
        toolbar.firstElementChild.textContent=tr('ui.LocalEditor');tick();
        if(editor.snapshot.restricted){
            const pending=editor.snapshot.sessions.some((m,i)=>m.allowed&&editor.snapshot.data.sessions[i].eligibility==='ready');
            toolbar.replaceChildren(el('strong','',t('wizard.local')),countdown,reload,
                button(t(pending?'wizard.later':'wizard.finish'),()=>endGuide(pending?2:3),'finish-guide'),
                ...(pending?[button(t('wizard.off'),()=>endGuide(4),'link')]:[]),note);
        }
    }
    const latest=async()=>{
        const next=await post('snapshot');
        if(!closed){refresh(next);localize();}
        return next;
    };
    const locate=handle=>{
        const id=editor.snapshot.sessions.findIndex(s=>s.handle===handle);
        if(id>=0){
            showRecords(editor.snapshot.data.sessions[id].game,id);
            document.querySelector('.session-toggle[aria-expanded=true]')?.focus({preventScroll:true});
        }
    };
    function saved(handle,published,localizing=false){
        const target=handle?button(tr('ui.FindSession'),()=>locate(handle),'link'):null;
        const rebuild=button(tr('ui.RebuildOfflineReportOnly'),async()=>{
            rebuild.disabled=true;
            try{
                if((await post('rebuild')).published){saved(handle,true);return;}
            }catch{}
            rebuild.disabled=false;
        });
        announce(published?tr('ui.ChangesSaved'):tr('ui.SavedOfflineReportStillOutOfDate'),...(published?[]:[rebuild]),...(target?[target]:[]));
        note.retranslate=()=>saved(handle,published,true);if(localizing)return;
        (document.querySelector('.session-toggle[aria-expanded=true]')||target||renew).focus({preventScroll:true});
        if(!published||!document.querySelector('.expanded'))toolbar.scrollIntoView({block:'nearest'});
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
            const fmt=key==='pending'?(n,sign)=>((sign&&n>0?'+':'')+n+tr('ui.sessions')):amount;
            const diff=a[key]==null||b[key]==null?tr('ui.Unknown'):fmt(BigInt(b[key])-BigInt(a[key]),true);
            grid.append(span('',label+'　'+fmt(a[key])+' → '+fmt(b[key])),el('strong','',tr('ui.Change')+diff));
        }
        return box('edit-preview stack',box('values',side(tr('ui.BeforeSave'),a),side(tr('ui.AfterSave'),b)),grid);
    }
    function edit(action,label,target,id=null,offer=null){
        const game=id===null;
        const handle=target.handle;
        const row=game?null:editor.snapshot.data.sessions[id];
        const current=row&&row.versions.at(-1);
        let renderedPreview,lastError;
        let parent=target.parent,revision=0,pair=null,busy=false,stale=false,checking=false;
        const dialog=el('dialog','editor');
        dialog.setAttribute('aria-label',label);
        const fields=box('stack'),output=box('stack'),error=box('edit-error');
        error.setAttribute('role','status');output.setAttribute('aria-live','polite');
        const caption=box('sub',editor.snapshot.data.games[game?editor.snapshot.games.indexOf(target):row.game].name,
            game?'':' · V'+parent);
        const heading=box('row wrap',el('h2','',label),languagePicker(true));
        const content=box('stack',heading,caption,fields,output,error);
        const field=(name,type,value='')=>{
            const input=el(type==='textarea'?'textarea':'input','');
            if(type!=='textarea')input.type=type;
            input.setAttribute('aria-label',name);input.autocomplete='off';input.spellcheck=false;input.value=value;
            return input;
        };
        const controls={},getValue={};
        if(current)fields.append(summary(current));
        if(offer)fields.append(el('strong','',tr('ui.SuggestedValue')),summary(offer.values));
        if(action==='time'){
            for(const [key,name] of [['start',tr('ui.Start')],['end',tr('ui.End')]]){
                const p=current[key],local=p?.local||'';
                const day=field(name+tr('ui.Date'),'date',local.slice(0,10));
                const time=field(name+tr('ui.Time'),'time');time.step='1';time.value=local.slice(11,19);
                const offset=field(name+tr('ui.Offset'),'number',p?.offset??'');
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
                fields.append(box('edit-point',el('label','',name+tr('ui.Date'),day),el('label','',name+tr('ui.TimeSeconds'),time),el('label','',name+tr('ui.OffsetMinutes'),offset)));
            }
            fields.append(box('sub',tr('ui.UseRecordedLocalTimesEnterUTCOffse')));
        }
        const reason=field(tr('ui.ReasonForChange'),'textarea'),alias=field(tr('ui.GameAlias'),'textarea',target.alias??'');
        if(action==='alias')fields.append(el('label','',tr('ui.GameAlias'),alias));
        else if(!['clear','accept','reject'].includes(action))fields.append(el('label','',tr('ui.ReasonOptional'),reason));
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
        const review=button(tr('ui.PreviewChanges'),async()=>{
            if(stale){
                review.disabled=true;
                try{
                    const next=await latest();
                    const i=(game?next.games:next.sessions).findIndex(x=>x.handle===handle);
                    if(i<0||offer&&!next.sessions[i].offers.some(o=>o.handle===offer.handle))throw Error();
                    parent=(game?next.games:next.sessions)[i].parent;
                    caption.replaceChildren(tr('ui.ReloadedCompareTheNewValuesWithYou'),game?next.data.games[i].name:
                        box('','V'+parent,summary(next.data.sessions[i].versions.at(-1))));
                    stale=false;review.textContent=tr('ui.PreviewChanges');invalidate();
                }catch{error.textContent=tr('ui.TargetChangedOrUnavailableCancelAn');}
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
                    output.replaceChildren(tr('ui.RepeatedLocalTimeSelectTheActualOf'),box('row wrap',
                        p.offsets.map(m=>button(offsetText(m),()=>{controls[p.choose].value=m;invalidate();}))));
                }else{
                    renderedPreview=p;
                    pair={preview:p.preview,request:p.request};
                    output.replaceChildren(previewPane(p));
                    confirm.disabled=false;confirm.focus();
                }
                output.scrollIntoView({block:'nearest'});
            }catch(e){if(turn===revision)failure(e.message);}
            finally{review.disabled=false;}
        });
        function invalidate(){
            revision++;pair=null;renderedPreview=null;lastError=null;confirm.disabled=true;output.replaceChildren();error.textContent='';
        }
        function failure(code){
            invalidate();lastError=code;
            if(['PREVIEW_STALE','REVISION_CONFLICT'].includes(code)){
                stale=true;
                error.textContent=tr('ui.RecordsOrTotalsChangedYourDraftIsK');
                review.textContent=tr('ui.Reload');review.focus();
            }else{
                error.textContent=({NO_CHANGE:tr('ui.NoChanges'),INPUT:tr('ui.EnterADateTimeWithSecondsAndAValid'),GAP:tr('ui.ThisLocalTimeDoesNotExist'),ORDER:tr('ui.EndCannotPrecedeStart'),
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
        confirm.disabled=true;
        fields.addEventListener('input',invalidate);
        dialog.oncancel=e=>{if(busy)e.preventDefault();};
        dialog.onclose=()=>{revision++;dialog.remove();if(checking&&pair)leave();};
        dialog.retranslate=()=>{
            const title=tr('ui.'+({time:'EditSession',undo:'UndoLastChange',restore:'RestoreSession',exclude:'ExcludeSession',
                accept:'AcceptSuggestion',reject:'RejectSuggestion',alias:'EditAlias',clear:'ClearAlias',
                restoreGame:'RestoreGame',excludeGame:'ExcludeGame'})[action]);
            heading.replaceChildren(el('h2','',title),languagePicker(true));dialog.setAttribute('aria-label',title);
            cancel.textContent=tr(checking?'ui.ExitAndRecheck':'ui.Cancel');
            review.textContent=tr(stale?'ui.Reload':'ui.PreviewChanges');
            confirm.textContent=tr(checking?'ui.CheckSaveStatus':'ui.ConfirmSave');
            if(current)fields.firstChild.replaceWith(summary(current));
            if(offer)fields.querySelector('strong').textContent=tr('ui.SuggestedValue');
            for(const [i,point] of fields.querySelectorAll('.edit-point').entries()){
                const name=tr(i?'ui.End':'ui.Start');
                [...point.children].forEach((node,j)=>{
                    node.firstChild.nodeValue=name+tr(['ui.Date','ui.TimeSeconds','ui.OffsetMinutes'][j]);
                    node.lastChild.setAttribute('aria-label',name+tr(['ui.Date','ui.Time','ui.Offset'][j]));
                });
                if(i)point.nextSibling.textContent=tr('ui.UseRecordedLocalTimesEnterUTCOffse');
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
        document.body.append(dialog);dialog.showModal();
    }
    function session(id,s,v){
        const target=editor.snapshot.sessions[id];
        if(s.open||!target)return span('sub',tr('ui.StillOpenEditingUnavailable'));
        const action=(op,name,offer)=>button(name,()=>edit(op,name,target,id,offer),op==='time'?'edit-strong':'');
        return box('row wrap',action('time',tr('ui.EditSession')),s.versions.length>1?action('undo',tr('ui.UndoLastChange')):null,
            v.excluded?action('restore',tr('ui.RestoreSession')):action('exclude',tr('ui.ExcludeSession')),
            target.offers.map(o=>box('row wrap',summary(o),action('accept',tr('ui.AcceptSuggestion'),o),action('reject',tr('ui.RejectSuggestion'),o))));
    }
    function game(id){
        const target=editor.snapshot.games[id];
        const action=(op,name)=>button(name,()=>edit(op,name,target));
        return box('row wrap',action('alias',tr('ui.EditAlias')),target.alias!=null?action('clear',tr('ui.ClearAlias')):null,
            editor.snapshot.data.games[id].excluded?action('restoreGame',tr('ui.RestoreGame')):action('excludeGame',tr('ui.ExcludeGame')));
    }
    async function setLocale(locale){
        try{const r=await post('language',{locale});if(!r.published)announce(t('error.savedOfflineOld'));}
        catch{announce(t('settings.pageOnly'));}
    }
    function describe(v){
        const point=p=>[tr('ui.Unknown'),tr('ui.Observed'),tr('ui.Recovered'),tr('ui.Estimated'),tr('ui.UserConfirmed')][p.source]+' · '+['',tr('ui.Seconds'),tr('ui.Milliseconds'),tr('ui.Microseconds')][p.precision];
        return point(v.start)+' → '+point(v.end)+' · '+[tr('ui.Unknown'),tr('ui.Normal'),tr('ui.ProcessCrash'),tr('ui.SteamInterrupted'),tr('ui.SystemShutdown'),tr('ui.SystemInterrupted')][v.ending]+' · '+[tr('ui.Unknown'),tr('ui.Suspected'),tr('ui.Confirmed')][v.confidence];
    }
    editor={snapshot,toolbar,countdown,clear,game,session,post,latest,announce,amount,setLocale,describe,localize,finish:endGuide};
    localize();
    return editor;
}
(async()=>{
    if(!launch)return lock();
    const request=post('exchange',{launch});launch='';
    auth=await request;
    const snapshot=await post('snapshot');
    if(closed)return;
    I18n.use(snapshot.data.locale?snapshot.data.locale-1:snapshot.system);
    mount(helpers=>attach(helpers,snapshot));tick();
    let count=0;
    timer=setInterval(()=>{tick();if(++count%10===0)checkGrant();},1000);
})().catch(()=>lock());
