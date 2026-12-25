function mount(attach){
let editor;
const $ = s=>document.querySelector(s);
const {hour:H,minute:M,day:D,date,dayAt,current,localDay,monday}=Stats;
const main=$('main'), header=$('header'), footer=$('footer');
const isoDay=d=>date(BigInt(d)*D,0).slice(0,10);
const parseDay=s=>Date.parse(s+'T00:00:00Z')/86400000;
const pad=x=>String(x).padStart(2,'0');
const civil=d=>new Date(d*86400000);
const monthOf=d=>civil(d).getUTCMonth()+1;
const yearOf=d=>civil(d).getUTCFullYear();
const dayOf=d=>civil(d).getUTCDate();
const weekdays=()=>t('date.weekdays').split(' ');
const weekday=d=>weekdays()[d-monday(d)];
const fullWeekday=name=>t('date.weekday',{name});
const monthName=m=>I18n.index===2?new Date(Date.UTC(2000,m-1,1)).toLocaleString('en',{month:'short',timeZone:'UTC'}):m+tr('ui.Month');
const md=new Intl.DateTimeFormat('en-US',{month:'short',day:'numeric',timeZone:'UTC'});
const dayText=d=>I18n.index===2?md.format(civil(d)):monthOf(d)+tr('ui.Label1')+dayOf(d)+tr('ui.day');
const offsetText=m=>m==null?'UTC':'UTC'+(m<0?'−':'+')+pad(Math.floor(Math.abs(m)/60))+':'+pad(Math.abs(m)%60);
const stamp=(value,offset=0)=>date(value,offset??0).slice(0,16).replace('T',' ')+' '+offsetText(offset);
const {duration,sessions}=I18n;
const precise=us=>duration(us,{exact:true});
const dayCount=n=>plural('count.days',n);
const paths={
    home:'M3 10 12 2l9 8v11h-6v-8H9v8H3Z',calendar:'M3 5h18v16H3ZM7 2v6m10-6v6M3 10h18m-13 5h1m5 0h1',
    list:'M8 5h13M8 12h13M8 19h13M3 5h.5M3 12h.5M3 19h.5',
    palette:'M12 2a10 10 0 1 0 0 20c6 0-1-7 5-7 8 0 6-13-5-13ZM7 9h1m3-3h1m4 2h1M6 14h1',
    back:'M20 12H4m7-7-7 7 7 7',right:'m9 5 7 7-7 7',
    eye:'M1 12C6 3 18 3 23 12 18 21 6 21 1 12ZM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
    clock:'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM12 6v6l4 2'
};
function icon(name){
    const ns='http://www.w3.org/2000/svg';
    const svg=document.createElementNS(ns,'svg'), path=document.createElementNS(ns,'path');
    svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');
    path.setAttribute('d',paths[name]);svg.append(path);return svg;
}
function el(tag,cls,...children){
    const e=document.createElement(tag);
    e.className=cls;
    e.append(...children.flat().filter(x=>x!==null&&x!==undefined&&x!==false));
    return e;
}
const box=(cls,...kids)=>el('div',cls,...kids);
const span=(cls,...kids)=>el('span',cls,...kids);
function brandMark(){
    const mark=span('logo',...Array.from({length:3},()=>el('i','')));
    mark.setAttribute('aria-hidden','true');
    return mark;
}
const title=t=>el('h2','',t);
function button(label,fn,cls='',hint=''){
    const b=el('button',cls,label);
    if(hint){b.setAttribute('aria-label',hint);b.title=hint;}
    b.onclick=fn;return b;
}
function select(label,items,value,onChange,cls=''){
    const e=el('select',cls);
    e.setAttribute('aria-label',label);
    for(const [key,text] of items) e.add(new Option(text,key,false,String(key)===String(value)));
    e.onchange=()=>onChange(e.value);
    return e;
}
function details(label,...children){return el('details','',el('summary','',label),...children);}
function check(data){
    const number=s=>typeof s==='string'&&/^-?\d{1,19}$/.test(s);
    const offset=m=>Number.isInteger(m)&&Math.abs(m)<=1439;
    const valid=p=>p===null || ((p.utc===null||number(p.utc))&&(p.offset===null||offset(p.offset))&&
        (p.local===null||typeof p.local==='string')&&[1,2,3].includes(p.precision)&&[0,1,2,3,4].includes(p.source));
    if(data.format!==1 || ![data.version,data.generated,data.cutoff].every(number) ||
        !(data.offset===null||offset(data.offset)) || !Object.hasOwn(coverage,data.coverage) ||
        !Array.isArray(data.games)|| !Array.isArray(data.sessions) ||
        !data.games.every(g=>typeof g.name==='string' && typeof g.excluded==='boolean')) throw Error();
    for(const s of data.sessions){
        if(!Number.isInteger(s.game)||!data.games[s.game]||!Object.hasOwn(labels,s.state)||s.state==='Excluded'||typeof s.counted!=='boolean'||
            !Array.isArray(s.versions)||!Array.isArray(s.periods)||Boolean(s.open)!==(s.versions.length===0) ||
            Boolean(s.open)!==['Pending','Provisional'].includes(s.state)) throw Error();
        for(const v of s.open?[s.open]:s.versions)
            if (![v.start,v.end,v.last].every(valid)||typeof v.excluded!=='boolean'||
                !(v.reason===null||typeof v.reason==='string')) throw Error();
        if(s.counted!==(s.state==='Formal'&&!data.games[s.game].excluded&&!current(s).excluded)) throw Error();
        if(!s.span) {
            if(s.periods.length||['Formal','Provisional'].includes(s.state))throw Error();
            continue;
        }
        if(s.span.length!==2||!s.span.every(number)||BigInt(s.span[0])>BigInt(s.span[1]))throw Error();
        let prev=BigInt(s.span[0]);
        for(const [a,b,m] of s.periods){
            if(!number(a)||!number(b)||!offset(m)||BigInt(a)<prev||BigInt(a)>BigInt(b)||BigInt(b)>BigInt(s.span[1])) throw Error();
            prev=BigInt(b);
        }
    }
    return data;
}



let labels,coverage,pages,endReasons,actions,palettes;
function modeLabel(){
    if(!editor)return t('mode.offline');
    if(editor.snapshot.restricted)return t('mode.guide');
    return t(editor.snapshot.mode==='explicit'?'mode.edit':'mode.browse');
}
function localize(){
    labels={Formal:tr('ui.Counted'),Estimated:tr('ui.Estimated'),MissingStart:tr('ui.MissingStart'),
        MissingEnd:t('state.missingEnd'),Unreliable:tr('ui.UnreliableTime'),Conflict:tr('ui.TimeConflict'),
        UtcUnresolved:t('state.unresolved'),Pending:t('state.unfinished'),Provisional:t('state.playing')};
    coverage={Unknown:tr('ui.CoverageUnknown'),Unavailable:tr('ui.SourceUnavailable'),Partial:tr('ui.PartialCoverage'),Complete:tr('ui.AvailableLogsProcessed')};
    pages=[tr('ui.Overview'),tr('ui.Calendar'),tr('ui.Sessions'),tr('ui.Settings')];
    endReasons=[tr('ui.Unknown'),tr('ui.Normal'),tr('ui.ProcessCrash'),tr('ui.SteamInterrupted'),tr('ui.SystemShutdown'),tr('ui.SystemInterrupted')];
    actions=[tr('ui.OriginalRecord'),tr('ui.Correction'),tr('ui.Undo'),tr('ui.RestoreOriginal'),tr('ui.ExclusionChange'),tr('ui.AcceptSuggestion')];
    palettes=[
    [tr('ui.SkyBlue'),'#0067B9','#071b38','#34318e','#6be6ff'],
    [tr('ui.MintGreen'),'#008675','#031a28','#105476','#85ffe1'],
    [tr('ui.TwilightPurple'),'#7944C6','#190f30','#702178','#ffb3ee'],
    [tr('ui.SignalRed'),'#D0000C','#210c22','#82052c','#ffb488']
];
    labels.Excluded=tr('ui.Excluded');
    document.title='Playtime Atlas · '+modeLabel();
    editor?.localize();
    for(const g of data?.games||[])if(g.unverified)g.name=t('unverified')+' '+g.unverified;
}
const appIcons=['home','calendar','list','palette'];
let data,cut,keys,ui,historyStack=[];
const tone=i=>['#64affb','#ba99fc','#50d7bc','#f7bf73','#f68ca5'][i] || 'hsl('+(i*137%360)+' 65% 65%)';
function dot(i){const e=span('dot');e.style.backgroundColor=tone(i);return e;}
const gameLabel=i=>span('game-name',dot(i),data.games[i].name);
const excludedRecord=s=>data.games[s.game].excluded||current(s).excluded;
const stateLabel=s=>excludedRecord(s)?labels.Excluded:labels[s.state];

const query=(keys=null,from=null,to=null)=>Stats.query(data,{keys,from,to});
function capture(){
    return {ui:structuredClone(ui),scroll:window.scrollY,focus:[...document.querySelectorAll('button,select,input,summary')].indexOf(document.activeElement)};
}
function change(patch,push=false){
    if(ui.page===2&&ui.batch&&!review.retain(patch,ui))return render(capture());
    const old=capture();
    if(push){historyStack.push(old);if(historyStack.length>48)historyStack.shift();}
    Object.assign(ui,patch);
    render(push?null:old,old.ui.page>ui.page);
}
function go(page,patch={}){
    change({page,highlight:null,...(page===2?recordDefaults():{}),...patch},true);
}
function back(){
    if(ui.page===2&&ui.batch&&!review.retain({page:null},ui))return;
    const old=historyStack.pop();if(!old)return;
    ui=old.ui;render(old,true);
}
function analyze(game,d=ui.anchor,level='month'){go(1,{selection:[game],anchor:d,level,style:'timeline',wantedDay:dayOf(d)});}
function showRecords(game=null,id=null){
    go(2,{game,expanded:id});
}
function problem(){
    header.replaceChildren(privacy());footer.replaceChildren();
    main.replaceChildren(box('card',tr('ui.SnapshotUnavailableRegenerateItOnT')));
}
function privacy(){
    return span('privacy',icon('eye'),span('',editor?t('report.private'):t('ui.PrivateReportUnencrypted'),
        editor?null:el('strong','offline-label',t('mode.offline'))));
}
function editHelp(){
    const text=editor?t(editor.snapshot.restricted?'report.guideHelp':'ui.ExpandASessionEditItAndPreviewTheI'):
        t('ui.ReadOnlyCopyOpenTheEditorFromTheTr')+' '+t('ui.ReadOnlyReportUseTheTrayEditorOrDa');
    return details(t('ui.HowToEdit'),el('p','',text));
}
function renderFooter(){
    const sync=details(t('ui.SyncAndCoverage'),
        box('',t('report.recordedTime')+' · '+coverage[data.coverage]),
        box('',t('ui.AsOf')+stamp(data.cutoff,data.offset)+' · v'+data.version+' · '+t('ui.Format')+data.format),
        box('',t('ui.Generated')+stamp(data.generated,data.offset)),
        box('',t('ui.LastUpdate')+(data.committed?stamp(data.committed[1])+' · v'+data.committed[0]:t('ui.Unknown'))),
        box('',t('ui.LastFullSync')+(data.complete?stamp(data.complete[1])+' · v'+data.complete[0]:t('ui.Unknown'))),
        box('',t('ui.SourcesToCheck')+data.reviews+t('ui.PendingSuggestions')+data.suggestions+t('ui.OnlyReadableLocalLogsAreIncluded')));
    sync.className='sync-details';
    footer.replaceChildren(box('row wrap',span('report-mode',modeLabel()),editHelp(),
        data.coverage==='Complete'?null:span('warn',coverage[data.coverage]),
        span('push',t('ui.AsOf')+stamp(data.cutoff,data.offset)),sync));
}
// Match the indicator's anchor in each layout. Positioning belongs to CSS,
// so transient animation transforms cannot displace the final marker.
function navAnchor(tab){
    if(!tab)return null;
    const r=tab.getBoundingClientRect();
    return matchMedia('(min-width:1000px)').matches
        ? {x:r.left,y:r.top+r.height/2}
        : {x:r.left+r.width/2,y:r.bottom};
}
function render(old=null,reverse=false) {
    if(editor?.locked)return;
    try {
        const draft=$('dialog.inline-editor[open]');
        if(draft)document.body.append(draft);
        localize();
        document.body.classList.toggle('welcoming',!!editor?.snapshot.restricted);
        if(editor?.snapshot.restricted){
            header.replaceChildren(box('brand',brandMark(),el('strong','','Playtime Atlas')));
            footer.replaceChildren();
            const view=box('welcome-view');
            main.replaceChildren(box('row wrap welcome-tools',editor.toolbar,languageSlot()),view);
            review.welcome(view);
            if(old)document.querySelector('select.language')?.focus({preventScroll:true});
            return;
        }
        const lastMark=navAnchor($('nav .nav-item[aria-current=page]'));
        const nav=el('nav','');
        pages.forEach((p,i)=>{
            const b=button([icon(appIcons[i]),span('',p)],()=>{if(ui.page!==i)go(i);},'nav-item',p);
            if(ui.page===i)b.setAttribute('aria-current','page');nav.append(b);
        });
        header.replaceChildren(box('brand',brandMark(),el('strong','','Playtime Atlas'),privacy()),nav,helpButton());
        if(lastMark && animated()){
            const tab=nav.querySelector('.nav-item[aria-current=page]'),next=navAnchor(tab);
            if(next&&(lastMark.x!==next.x||lastMark.y!==next.y)){
                tab.animate([{transform:'translate('+(lastMark.x-next.x)+'px,'+(lastMark.y-next.y)+'px)'},{transform:'translate(0,0)'}],{pseudoElement:'::after',duration:200,easing:'ease-out'});
            }
        }
        schedule();
        const prev=button(icon('back'),back,'icon',tr('ui.Back'));prev.disabled=!historyStack.length;
        const tools=box('tools'),heading=box('heading',prev,el('h1','',pages[ui.page]),tools);
        prev.title=tr('ui.ReturnToThePreviousView');
        main.replaceChildren(heading);
        if(!editor&&location.hash.startsWith('#readonly-')&&ui.page!==0){
            const notice=box('card warn readonly-fallback',t('wizard.readOnlyFallback'));
            notice.setAttribute('role','status');main.append(notice);
        }
        if(editor?.snapshot.restricted)heading.append(languageSlot());
        if(editor)main.append(editor.toolbar);
        if(!data.sessions.length) main.append(box('card',tr('ui.NoRecords')));
        const view=box('view'+(reverse?' reverse':''));
        main.append(view);
        const total=ui.page<2?query(ui.page===1?ui.selection:null):null;
        [overview,calendar,records,appearance][ui.page](view,tools,total);
        renderFooter();
        draft?.pin();
        const focus=old&&document.querySelectorAll('button,select,input,summary')[old.focus];
        (focus||main).focus({preventScroll:true});
        window.scrollTo(0,old?.scroll||0);
        if(!old && ui.page===1 && ui.highlight!=null) {const target=$('.focus-session');if(target){target.focus({preventScroll:true});target.scrollIntoView({block:'center'});}}
        if(!old&&ui.page===2&&ui.expanded!=null){
            const target=$('.session-toggle[aria-expanded=true]');
            target?.focus({preventScroll:true});target?.scrollIntoView({block:'center'});
        }
    } catch {problem();}
}
let review,preferred=0;
function languageSlot(){
    return span('language-slot',$('dialog[open]')?null:languagePicker());
}
function languagePicker(dialog=null){
    // A modal owns the only picker while open. Return it to the current
    // page even if a refresh or a language change rebuilt the background.
    if(dialog&&!dialog.isConnected){
        $('main .language')?.remove();
        dialog.addEventListener('close',()=>{
            const slot=$('main .language-slot');
            if(slot&&!$('dialog[open]'))slot.replaceChildren(languagePicker());
        },{once:true});
    }
    const choice=select(t('settings.language'),[[0,t('settings.system')],...I18n.names.map((name,i)=>[i+1,name])],preferred,v=>{
        preferred=Number(v);
        I18n.use(editor&&!preferred?editor.snapshot.system:I18n.resolve(preferred,navigator.languages));
        const dlg=document.querySelector('dialog[open]'),scroll=dlg?.scrollTop;
        render(capture());
        if(dialog&&dlg){dlg.retranslate?.();dlg.scrollTop=scroll;dlg.querySelector('.language')?.focus({preventScroll:true});}
        if(canPersist())saveLanguage(preferred);
    },'language');
    choice.title=t('settings.language');
    return dialog&&!editor?.snapshot.restricted?box('row wrap',choice,helpButton()):choice;
}
function goReview(estimates=true){
    go(2,{filter:estimates?'estimated':'all'});
}
function setBatch(active){
    ui.batch=active;
    render(capture());
    const focus=$(active?'.select-all':'.toggle-batch')||$('.session-toggle')||$('.record-filters select');
    focus?.focus({preventScroll:true});
}
function resetNavigation(){
    cut=dayAt(data.cutoff,data.offset??0);keys=data.games.map((_,i)=>i);
    historyStack=[];
    ui={page:0,week:monday(cut),heat:'rolling',anchor:cut,level:'month',style:'grid',selection:keys,
        ...recordDefaults()};
}
function finish(next){
    if(editor.locked||next.mode!==(next.restricted?'guide':'browse'))throw Error('Invalid transition');
    data=check(next.data);
    editor.snapshot=next;
    review.clear();
    resetNavigation();
    const last=latestDay(query());
    if(last!==null)Object.assign(ui,activityRange(last));
    // No pending decode or guide-only preference may persist on transition.
    imageToken++;sequence++;languageIndex++;trial=false;wallState='';appearanceState='';languageState='';hintReady=false;
    prefs={...defaults};applyTheme();
    if(photo)changePhoto(null);
    restore=restoreAppearance();
    render();
}
function start(){
    try{
        if(attach) editor=attach({el,button,box,span,endpointText,offsetText,showRecords,refresh,
            languagePicker,finish,clear(){review?.clear();data=null;keys=[];historyStack=[];ui={};photo?.close();photo=null;imageToken++;}});
        data=check(editor?editor.snapshot.data:JSON.parse($('#snapshot').textContent));
        preferred=data.locale||0;
        I18n.use(editor&&!preferred?editor.snapshot.system:I18n.resolve(preferred,navigator.languages));
        review=reviewControls({el,box,button,span,brandMark,details,select,checkBox,endpointText,offsetText,duration,
            dates:d=>{
                const days=d.sessions.flatMap(s=>[current(s).start,current(s).end].map(localDay)).filter(n=>n!==null).sort((a,b)=>a-b);
                return days.length?isoDay(days[0])+' – '+isoDay(days.at(-1)):t('review.unknown');
            },
            showRecords,getData:()=>data,getEditor:()=>editor,focusBatch,setBatch,openCalendar:d=>daysRoute(d,'day',keys,'timeline'),goReview,languagePicker});
        resetNavigation();
        // A tray link only selects an initial view. It never starts an edit.
        const initial=editor?editor.snapshot.destination:
            location.hash==='#pending'?'pending':location.hash.startsWith('#readonly-')?location.hash.slice(10):'overview';
        if(initial==='records')ui.page=2;
        if(initial==='pending'){ui.page=2;ui.filter='pending';}
        if(initial==='history'){ui.page=2;ui.filter='estimated';}
        if(initial==='diagnostics'){ui.page=3;ui.diagnostics=true;}
        startTheme();restore=restoreAppearance();
        if(initial==='diagnostics')restore.then(()=>{
            const target=$('.diagnostics summary');
            if(ui.page===3&&target){target.focus({preventScroll:true});target.scrollIntoView({block:'center'});}
        });
        document.addEventListener('keydown',e=>{
            if(e.key!=='Escape'||e.isComposing||e.defaultPrevented||$('dialog[open]'))return;
            if(ui.page===2&&ui.batch){e.preventDefault();review.exit();}
            else if(historyStack.length)back();
        });
        render();
    } catch {problem();}
}
// Preserve selections by the per-tab handles even if synchronization inserted rows.
function refresh(next){
    const old=capture(), prev=editor.snapshot;
    const mapping=key=>{
        const index=new Map(next[key].map((v,i)=>[v.handle,i]));
        return i=>index.get(prev[key][i]?.handle)??null;
    };
    const game=mapping('games'),session=mapping('sessions');
    data=check(next.data);cut=dayAt(data.cutoff,data.offset??0);keys=data.games.map((_,i)=>i);
    // An explicit refresh can pick up a tray language change. Keep a local
    // choice while its save is pending, failed, or a draft still owns it.
    if(!next.restricted&&languageState!=='wall.pending'&&languageState!=='settings.notSaved'&&
        !$('dialog[open]')&&data.locale!==prev.data.locale&&data.locale!==preferred){
        preferred=data.locale||0;
        I18n.use(preferred?preferred-1:next.system);
        languageState='';
    }
    for(const state of [ui,...historyStack.map(h=>h.ui)]){
        state.game=game(state.game);state.expanded=session(state.expanded);state.highlight=session(state.highlight);
        if(state.selection===undefined||state.selection.length===prev.games.length)state.selection=keys;
        else state.selection=state.selection.map(game).filter(n=>n!==null);
        if(state.subset)state.subset=state.subset.map(game).filter(n=>n!==null);
    }
    editor.snapshot=next;render(old);
}
const yearStart=y=>parseDay(String(y).padStart(4,'0')+'-01-01');
function origins(){
    let first=cut;
    for(const s of data.sessions){
        const point=localDay(current(s).start);
        if(point!==null && Number.isFinite(point))first=Math.min(first,point);
    }
    return first;
}
function latestDay(q,include=()=>true){
    let last=null;
    for(const p of q.parts)if(include(p)&&p.d<=cut&&(last===null||last<p.d))last=p.d;
    return last;
}
function activityRange(day){
    return {week:monday(day),anchor:day,wantedDay:dayOf(day),heat:day<cut-364?yearOf(day):'rolling'};
}
// Route from the refreshed, committed projection, including midnight splits.
// A batch can predate this week or overlap an older game without adding time.
function focusBatch(batch,move){
    const ids=new Set(batch.members.map(([i])=>i));
    const day=latestDay(query(),p=>ids.has(p.id));
    if(move&&day!==null){
        const range=activityRange(day);
        Object.assign(ui,range);
        for(const h of historyStack)if(h.ui.page===0)Object.assign(h.ui,range);
        if(ui.page<2)render(capture());
    }
    return day;
}
function weekText(d){
    const next=d+6;
    const y=yearOf(d)!==yearOf(cut)||yearOf(d)!==yearOf(next);
    if(I18n.index===2)return (y?yearOf(d)+' ':'')+dayText(d)+' – '+(yearOf(d)!==yearOf(next)?yearOf(next)+' ':'')+dayText(next);
    return (y?yearOf(d)+tr('ui.Label49'):'')+monthOf(d)+tr('ui.Label1')+dayOf(d)+tr('ui.Label50')+
        (monthOf(next)!==monthOf(d)?monthOf(next)+tr('ui.Label1'):'')+dayOf(next)+tr('ui.day');
}
function weekPicker(tools){
    const choices=[];
    const first=monday(origins());
    for(let d=monday(cut);d>=Math.max(first-7,monday(cut)-5200*7);d-=7) choices.push([d,weekText(d)]);
    if(!choices.some(([d])=>d===ui.week))choices.push([ui.week,weekText(ui.week)]);
    const next=button('›',()=>change({week:ui.week+7}),'icon',tr('ui.NextWeek'));
    next.disabled=ui.week>=monday(cut);
    tools.append(button('‹',()=>change({week:ui.week-7}),'icon',tr('ui.PreviousWeek')),
        select(tr('ui.SelectWeek'),choices,ui.week,v=>change({week:Number(v)}),'week-selector'),next);
}
// Stats.query is the sole source of range totals. A known zero is a session,
// whereas an empty range and a range of uncounted records have no duration.
function rangeSummary(q){
    const counted=q.ids.size,records=q.candidates.size;
    return {
        playtime:counted?duration(q.total):t(records?'ui.Unknown':'range.empty'),
        days:dayCount(q.days.size),
        sessions:sessions(counted),
        counted:plural('count.counted',counted),
        records:sessions(records),
        active:plural('count.active',q.days.size),
        average:q.average===null?'—':duration(q.average)
    };
}
function calculation(q){
    if(!q.ids.size||(!q.duplicate&&q.total%M===0n))return null;
    const breakdown=details(t(q.duplicate?'range.details':'range.exact'));
    const line=(label,us)=>box('row wrap',t(label),span('push',precise(us)));
    if(q.duplicate)breakdown.append(line('ui.SumAcrossGames',q.sum),line('ui.OverlapsRemoved',-q.duplicate));
    breakdown.append(line('ui.TimeWithoutOverlaps',q.total));
    breakdown.className='totals';
    return breakdown;
}
function hero(label,q,empty){
    const summary=rangeSummary(q);
    const text=!q.ids.size&&[...q.candidates].every(i=>excludedRecord(data.sessions[i]))?t('range.empty'):summary.playtime;
    const sep=text.indexOf(' ');
    const meta=q.ids.size?[summary.active,summary.counted].join(' · '):empty;
    return box('card hero',box('art',el('i',''),el('i',''),el('i',''),el('i','')),
        box('row',icon('clock'),label),
        box('value',span('large',sep<0?text:text.slice(0,sep)),sep<0?'':text.slice(sep)),
        box('row wrap meta',meta,button([t('calendar.allRecords'),icon('right')],()=>showRecords(),'field push overview-records')));
}
function daysRoute(anchor,level='day',selection=keys,style='grid'){go(1,{anchor,level,selection,style,wantedDay:dayOf(anchor)});}
const ratio=(value,total)=>total?Number(value*1000000000n/total)/10000000+'%':'0%';
function trackBar(i,us,max){
    const fill=box('fill');fill.style.backgroundColor=tone(i);fill.style.width=ratio(us,max);
    return box('track',fill);
}
function rank(q,anchor){
    const ids=keys.filter(i=>q.byGame[i]>0n || [...q.ids].some(id=>data.sessions[id].game===i));
    ids.sort((a,b)=>q.byGame[a]===q.byGame[b]?a-b:q.byGame[a]>q.byGame[b]?-1:1);
    const openGame=i=>analyze(i,latestDay(q,p=>p.game===i)??anchor);
    const content=box('card rank',box('row',title(tr('ui.PlaytimeByGame')),
        ids.length?button([tr('ui.GameAnalysis'),icon('right')],()=>openGame(ids[0]),'link'):null));
    const list=box('ranks');
    for(const i of ids) {
        const b=button([box('row',gameLabel(i),el('strong','push',duration(q.byGame[i]))),
            trackBar(i,q.byGame[i],q.byGame[ids[0]])],()=>openGame(i),'rank-item');
        list.append(b);
    }
    if (!ids.length) list.append(t('calendar.emptyWeek'));
    content.append(list);
    const explanation=calculation(q);
    if(explanation)content.append(explanation);
    return content;
}
function chartLegend(q,selection){
    const games=new Set(q.parts.map(p=>p.game));
    for(const i of q.candidates){
        const s=data.sessions[i];
        if(s.counted||excludedRecord(s))continue;
        const point=current(s).start??current(s).end;
        if(s.state==='Provisional'?s.periods.length:!s.span&&point?.offset!=null&&point.utc!==null)games.add(s.game);
    }
    return games.size?box('row wrap legend',selection.filter(i=>games.has(i)).map(i=>gameLabel(i))):null;
}
function rangeParts(q,d){
    const pieces=q.parts.filter(p=>p.d===d).map(p=>({...p,kind:'Formal'}));
    for(const id of q.candidates){
        const s=data.sessions[id];
        if(s.counted||excludedRecord(s))continue;
        if(s.state==='Provisional'){
            Stats.split(s,(a,b,day,offset)=>{if(day===d)pieces.push({id,game:s.game,a,b,d,offset,kind:s.state});});
        }else if(!s.span && !excludedRecord(s)){
            const point=current(s).start||current(s).end;
            if(localDay(point)!==d||point.utc===null||point.offset===null)continue;
            const a=BigInt(point.utc);
            pieces.push({id,game:s.game,a,b:a,d,offset:point.offset,kind:s.state});
        }
    }
    return pieces;
}
function lane(pieces,d,frame=null){
    const bar=box('lane'),ends=[];
    for(const p of pieces){
        const origin=BigInt(d)*D-BigInt(p.offset)*M;
        p.left=p.a-(frame?.start??origin);
        p.right=p.b-(frame?.start??origin);
    }
    const width=frame?.length??D;
    pieces.sort((a,b)=>a.left===b.left?a.game-b.game:a.left<b.left?-1:1);
    for(const p of pieces){
        let k=ends.findIndex(end=>end<=p.left);
        if(k<0)k=ends.length;
        ends[k]=p.right;
        const point=p.a===p.b;
        const hint=[data.games[p.game].name,isoDay(d),date(p.a,p.offset).slice(11,19),offsetText(p.offset),labels[p.kind],
            point?'':duration(p.b-p.a)].join(' ');
        const b=button(point?'?':'',()=>showRecords(p.game,p.id),'piece '+(point?'question':p.kind==='Provisional'?'live':''),hint);
        b.style.setProperty('--game',tone(p.game));
        b.style.left=ratio(p.left,width);b.style.width=point?'14px':ratio(p.right-p.left,width);
        b.style.setProperty('--line',k);
        if(!point&&p.b-p.a<15n*M)b.classList.add('tiny');
        if(ui.highlight===p.id&&ui.page===1)b.classList.add('focus-session');
        bar.append(b);
    }
    bar.style.setProperty('--lines',Math.max(1,ends.length));return bar;
}
function times(q,from,to,selection,week=false){
    const board=box('timeline');
    board.append(box('time-row axis',span('',tr('ui.Date')),box('ticks',['00','06','12','18','24'].map(t=>span('',t))),span('',tr('ui.Duration'))));
    for(let d=from;d<=to;d++){
        const parts=rangeParts(q,d);
        const link=button(dayOf(d)+tr('ui.Label63')+weekday(d),()=>daysRoute(d,'day',selection),'day-link',t('calendar.dayLink',{day:isoDay(d)}));
        link.disabled=d>cut;
        const us=q.days.get(d);
        const zero=!us&&[...q.ids].some(i=>localDay(current(data.sessions[i]).start)===d);
        const time=d>cut?tr('ui.Future'):us||zero?duration(us??0n):'—';
        board.append(box('time-row',link,lane(parts,d),el('strong','',time)));
    }
    return box('card times',box('row wrap',title(week?tr('ui.DailyActivity'):tr('ui.DailyTimeline')),
        week?button([tr('ui.Calendar'),icon('right')],()=>daysRoute(Math.min(cut,to),'month'),'link'):null),
        board,chartLegend(q,selection));
}
function heatLevel(t){return !t?0:t<H?1:t<2n*H?2:t<4n*H?3:4;}
function heatmap(){
    const rolling=ui.heat==='rolling';
    const from=rolling?cut-364:yearStart(Number(ui.heat));
    const to=rolling?cut:yearStart(Number(ui.heat)+1)-1;
    const q=query(null,from,to),first=monday(from),oldest=origins();
    const options=[['rolling',tr('ui.Last365Days')]];
    for(let y=yearOf(cut);y>=yearOf(origins());y--)options.push([y,I18n.index===2?String(y):y+tr('ui.year')]);
    const header=box('row wrap',title(tr('ui.Activity')+dayCount(q.days.size)),
        box('row wrap',select(tr('ui.HeatmapRange'),options,ui.heat,heat=>change({heat})),
        button([tr('ui.YearCalendar'),icon('right')],()=>daysRoute(Math.min(to,cut),'year'),'link')));
    const grid=box('heat-grid'),wrap=box('heat-scroll',grid);
    const readout=span('sub',tr('ui.DailyPlaytimeWithoutOverlaps'));
    readout.setAttribute('aria-live','polite');
    grid.style.setProperty('--weeks',Math.ceil((to-first+1)/7));
    function at(e,c,r){
        e.style.gridColumn=c;e.style.gridRow=r;grid.append(e);
    }
    for(const i of [0,2,4,6])at(span('sub',fullWeekday(weekdays()[i])),1,i+2);
    const zeros=new Set([...q.ids].map(id=>localDay(current(data.sessions[id]).start)));
    for(let d=from;d<=to;d++){
        const col=2+Math.floor((d-first)/7);
        if(d===from || (dayOf(d)===1&&d-from>12&&to-d>8)){
            const m=button(monthName(monthOf(d)),()=>daysRoute(d,'month'),'heat-month',isoDay(d).slice(0,7));
            m.disabled=d>cut;
            at(m,col,1);
        }
        const value=q.days.get(d),future=d>cut;
        const zero=!value&&!future&&zeros.has(d);
        const absent=!value&&!future&&!zero&&(data.coverage!=='Complete'||d<oldest);
        const desc=future?tr('ui.Future'):value?duration(value):zero?tr('ui.0Seconds'):absent?tr('ui.NoCoverageEvidence'):tr('ui.NoActivity');
        const text=isoDay(d)+tr('ui.Label63')+weekday(d)+' · '+desc;
        const cell=button('',()=>daysRoute(d),'tile level'+heatLevel(value),text);
        cell.disabled=future;cell.dataset.day=isoDay(d);cell.dataset.micros=String(value??0n);
        if(absent)cell.classList.add('absent');
        if(zero)cell.classList.add('zero');
        cell.onfocus=cell.onmouseenter=()=>{readout.textContent=text;};
        at(cell,col,(d-first)%7+2);
    }
    const scale=box('row scale',tr('ui.Less'),[0,1,2,3,4].map(i=>span('tile level'+i)),tr('ui.More'));
    scale.title=tr('ui.NoneUnder1H1ToUnder2H2ToUnder4H4HO');
    return box('card heat',header,wrap,box('row wrap',readout,details(tr('ui.Scale'),scale.title),span('push'),scale));
}
function summary(q,from,to){
    const resume=review.wizard();
    const status=box('card exceptions row wrap',resume);
    let manual=0,ready=0;
    data.sessions.forEach((s,id)=>{
        if(!needsAction(s,id))return;
        if(review.eligible(id))ready++;else manual++;
    });
    if(ready&&!resume)status.append(button(t('calendar.estimates',{sessions:sessions(ready)}),()=>{
        go(2,{filter:'estimated',onlyReady:true});
    },'link overview-estimates'));
    if(manual)status.append(button([t('calendar.followUp',{sessions:sessions(manual)}),icon('right')],
        ()=>go(2,{filter:'manual'}),'link attention'));
    let unfinished=0,playing=0,live=0n,hasTime=false;
    for(const id of q.candidates){
        const s=data.sessions[id];
        if(!s.open||excludedRecord(s))continue;
        if(s.state==='Provisional'){
            playing++;
            Stats.split(s,(a,b,d)=>{if(d!==null&&d>=from&&d<=to){live+=b-a;hasTime=true;}});
            if(s.span[0]===s.span[1])hasTime=true;
        }else unfinished++;
    }
    const open=filter=>go(2,{start:isoDay(from),end:isoDay(to),filter});
    if(playing)status.append(button([icon('clock'),labels.Provisional+' '+(hasTime?duration(live):t('state.noDate'))],
        ()=>open('live'),'link live-sessions'));
    if(unfinished)status.append(button(labels.Pending+' · '+sessions(unfinished),()=>open('unfinished'),'link'));
    return status.childElementCount?status:null;
}
function dateCoverage(total,selection){
    const allocation=review.allocation(total);
    if(!allocation&&!total.conflict)return null;
    const d=details(t('range.totalOnly'),allocation,
        total.conflict?box('warn',t('ui.LifetimeTotalsOnlyUnallocated')+precise(total.unknown)+t('ui.DateConflicts')+precise(total.conflict)):null,
        button(t('calendar.coverage'),()=>go(2,{game:selection.length===1?selection[0]:null,
            subset:selection.length===keys.length?null:selection,filter:'undated'}),'link'));
    d.className='calendar-coverage';
    return d;
}
function overview(view,tools,total){
    if(!editor&&(location.hash==='#readonly'||location.hash.startsWith('#readonly-'))){
        const notice=box('card warn readonly-fallback',t('wizard.readOnlyFallback'));
        notice.setAttribute('role','status');view.append(notice);
    }
    weekPicker(tools);
    const from=ui.week,to=from+6,q=query(null,from,to),anchor=Math.min(cut,to);
    const latest=latestDay(total),gaps=dateCoverage(total,keys);
    const lifetime=total.ids.size>0&&!q.ids.size&&latest===null&&ui.week===monday(cut);
    const label=t(ui.week===monday(cut)?'calendar.thisWeek':'calendar.selectedWeek');
    const uncounted=[...q.candidates].some(i=>!excludedRecord(data.sessions[i]));
    view.append(lifetime?hero(t('calendar.overall'),total):
        hero(label,q,uncounted?tr('ui.OnlyUncountedSessions'):t('calendar.emptyWeek')));
    const status=summary(q,from,to);
    if(status)view.append(status);
    if(gaps||(!q.ids.size&&latest!==null)){
        const panel=box('card row wrap calendar-status');
        if(!lifetime)panel.append(span('',t('calendar.overall')+' '+duration(total.total)));
        if(!q.ids.size&&latest!==null)panel.append(button(t('calendar.recent')+' · '+isoDay(latest),()=>change(activityRange(latest),true),'link recent-week'));
        if(gaps)panel.append(gaps);
        const explanation=lifetime&&calculation(total);
        if(explanation)panel.append(explanation);
        view.append(panel);
    }
    view.append(box('overview-grid',times(q,from,to,keys,true),rank(q,anchor)),heatmap());
}
function period(anchor,level){
    const year=yearOf(anchor),month=monthOf(anchor);
    if(level==='year') return [yearStart(year),yearStart(year+1)-1];
    if(level==='month') return [anchor-dayOf(anchor)+1,parseDay(year+'-'+pad(month)+'-01')+new Date(Date.UTC(year,month,0)).getUTCDate()-1];
    return [anchor,anchor];
}
function stepBy(d,unit,delta){
    if(unit==='day')return d+delta;
    const month=monthOf(d)-1+(unit==='year'?12:1)*delta;
    const last=new Date(Date.UTC(yearOf(d),month+1,0)).getUTCDate();
    return Date.UTC(yearOf(d),month,Math.min(ui.wantedDay||dayOf(d),last))/86400000;
}
function segments(label,items,selected,onClick){
    const group=box('switch');group.setAttribute('aria-label',label);
    for(const [v,text] of items){
        const b=button(text,()=>onClick(v));b.setAttribute('aria-pressed',v===selected);group.append(b);
    }
    return group;
}
function checkBox(text,active,onChange){
    const e=el('input','');e.type='checkbox';e.checked=active;
    e.setAttribute('aria-label',text);
    e.onchange=()=>onChange(e.checked);return e;
}
function gameFilter(from,to){
    const all=ui.selection.length===keys.length;
    const master=checkBox(tr('ui.AllGames'),all,checked=>change({selection:checked?keys:[]}));
    master.indeterminate=!all&&ui.selection.length>0;
    const search=el('input','game-search');
    search.type='search';search.value=ui.calendarSearch||'';
    search.placeholder=t('records.search');search.setAttribute('aria-label',t('calendar.search'));
    const results=box('stack selection-list');
    const sidebar=box('card games stack',box('row',title(tr('ui.Game')),span('sub',tr('ui.Selected')+ui.selection.length+' / '+keys.length)),
        search,box('row master-choice',master,button(t('ui.AllGames'),()=>change({selection:keys,calendarSearch:''}),'link')),results);
    const miss=span('sub',t('calendar.inactive'));
    for(const i of keys){
        const name=data.games[i].name;
        const toggle=checkBox(name,ui.selection.includes(i),checked=>change({selection:checked?
            [...ui.selection,i].sort((a,b)=>a-b):ui.selection.filter(k=>k!==i)}));
        // Independent values must include a game's own reliable dates, even
        // when another game places the same interval on a different date.
        const independent=query([i],from,to);
        const one=button([gameLabel(i),span('sub',independent.ids.size?duration(independent.total):'—')],
            ()=>change({selection:[i]}),'choice',name);
        results.append(box('choose',toggle,one));
    }
    const filter=()=>{
        ui.calendarSearch=search.value;
        const needle=search.value.trim().toLowerCase();
        let found=0;
        for(const i of keys){
            const show=data.games[i].name.toLowerCase().includes(needle);
            results.children[i].hidden=!show;
            if(show)found++;
        }
        miss.hidden=found!==0;
    };
    results.append(miss);search.oninput=filter;filter();
    return sidebar;
}
function rangeBar(){
    const d=ui.anchor;
    const crumbs=box('row crumbs');
    const depth=['year','month','day'];
    const text=I18n.index===2?[String(yearOf(d)),civil(d).toLocaleString('en',{month:'long',timeZone:'UTC'}),String(dayOf(d))]:[yearOf(d)+tr('ui.year'),monthOf(d)+tr('ui.month'),dayOf(d)+tr('ui.day')];
    const set=level=>change({level},true);
    for(let i=0;i<=depth.indexOf(ui.level);i++){
        if(i)crumbs.append(icon('right'));
        crumbs.append(ui.level===depth[i]?el('strong','',text[i]):button(text[i],()=>set(depth[i]),'link'));
    }
    const step=n=>change({anchor:stepBy(d,ui.level,n),wantedDay:ui.wantedDay||dayOf(d)},true);
    const next=button('›',()=>step(1),'icon',tr('ui.NextPeriod'));
    next.disabled=period(stepBy(d,ui.level,1),ui.level)[0]>cut;
    return box('row wrap',crumbs,box('row push',button('‹',()=>step(-1),'icon',tr('ui.PreviousPeriod')),
        segments(tr('ui.CalendarLevel'),[['year',tr('ui.Year')],['month',tr('ui.Month')],['day',tr('ui.Day')]],ui.level,set),next));
}
function habit(q){
    const best=typeof q.preference==='number'?pad(q.preference)+':00 – '+pad(q.preference+2)+':00':null;
    const desc=best|| (q.preference==='sparse'?tr('ui.TooLittleActivityToEstimate'):tr('ui.NoClearTimePreference'));
    return details(tr('ui.UsualTime')+desc+(best?' · '+q.hits[q.preference/2]+'/'+dayCount(q.days.size):''),
        box('sub',q.days.size+tr('ui.activeDaysOver')+q.weeks+tr('ui.weeksASlotEarnsAVoteFor30MinutesAD')+q.lead+tr('ui.daysMinimum')+q.threshold+tr('ui.daysLabel110')),
        box('votes',q.hits.map((n,i)=>box('sub',pad(i*2)+'–'+pad(i*2+2)+tr('ui.hLabel111')+n+'/'+dayCount(q.days.size)+' · '+plural('count.weeks',q.support[i])))));
}
function analysis(q,game){
    const peak=q.peak;
    const clear=typeof q.preference==='number';
    return box('card stack game-analysis',box('row wrap',gameLabel(game),
        button(tr('ui.GameLibrary'),()=>go(2,{game,profile:true}),'link')),
        clear?span('',t('ui.UsualTime')+pad(q.preference)+':00 – '+pad(q.preference+2)+':00'):null,
        peak===null?null:button(tr('ui.LongestDay')+isoDay(peak)+' · '+duration(q.days.get(peak)),()=>daysRoute(peak,'day',[game]),'link'));
}
function monthGrid(year,month,q,mini=false){
    const start=parseDay(year+'-'+pad(month)+'-01'),end=period(start,'month')[1];
    const grid=box(mini?'month-grid mini':'month-grid');
    for(const name of weekdays())grid.append(span('week-label',mini?name[0]:fullWeekday(name)));
    for(let d=monday(start);d<start;d++)grid.append(span('empty'));
    for(let d=start;d<=end;d++){
        const us=q.days.get(d);
        const parts=rangeParts(q,d);
        const zero=!us&&[...q.ids].some(id=>localDay(current(data.sessions[id]).start)===d);
        const label=d>cut?tr('ui.Future'):us||zero?duration(us??0n):'—';
        const e=button(String(dayOf(d)),()=>daysRoute(d,'day',ui.selection,ui.style),
            'date-cell'+(mini?' level'+heatLevel(us):'')+(ui.anchor===d?' chosen':''),
            isoDay(d)+' '+label+' '+parts.map(p=>data.games[p.game].name+' '+labels[p.kind]).join(' '));
        e.disabled=d>cut;e.dataset.date=isoDay(d);
        if(!mini && d<=cut){
            const strip=lane(parts,d);
            for(const piece of strip.querySelectorAll('button')){
                const clone=span(piece.className,piece.textContent);
                clone.style.cssText=piece.style.cssText;piece.replaceWith(clone);
            }
            e.append(strip,span('cell-time',label));
        }
        grid.append(e);
    }
    return grid;
}
function yearGrid(year,q){
    const curve=box('trend'),calendars=box('months');
    const totals=Array(12).fill(0n);
    for(const [d,t] of q.days) totals[monthOf(d)-1]+=t;
    const max=totals.reduce((a,b)=>a>b?a:b);
    totals.forEach((total,i)=>{
        const m=i+1,anchor=parseDay(year+'-'+pad(m)+'-01');
        const goMonth=()=>daysRoute(anchor,'month',ui.selection);
        const mark=span('month-bar');mark.style.height=ratio(total,max);
        const b=button([mark,monthName(m)],goMonth,'trend-item',monthName(m)+' '+duration(total));
        b.disabled=anchor>cut;curve.append(b);
        const name=button(monthName(m),goMonth,'link');name.disabled=b.disabled;
        calendars.append(box('small-month',name,monthGrid(year,m,q,true)));
    });
    return box('card stack',title(tr('ui.MonthlyTrend')),curve,calendars);
}
function monthPanel(q){
    const switcher=segments(tr('ui.MonthView'),[['grid',tr('ui.Grid')],['timeline',tr('ui.Timeline')]],ui.style,style=>change({style},true));
    if(ui.style==='timeline'){
        const [from,to]=period(ui.anchor,'month');
        const board=times(q,from,to,ui.selection);
        board.firstChild.append(switcher);return board;
    }
    return box('card stack',box('row',title(tr('ui.MonthlyActivityCalendar')),switcher),
        monthGrid(yearOf(ui.anchor),monthOf(ui.anchor),q),
        chartLegend(q,ui.selection));
}
function dayPanel(q){
    const d=ui.anchor;
    const board=box('card stack',title(isoDay(d)+tr('ui.ActivityByHour')));
    const parts=rangeParts(q,d);
    const offsets=parts.filter(p=>p.offset!==null).sort((a,b)=>a.a<b.a?-1:1);
    // A clock change requires adjacent documented periods on the same session.
    const transitions=[];
    for(const part of offsets){
        const before=offsets.find(p=>p.id===part.id&&p.b===part.a&&p.offset!==part.offset);
        if(before&&!transitions.some(t=>t.at===part.a)) transitions.push({at:part.a,from:before.offset,to:part.offset});
    }
    let frame=null;
    if(transitions.length){
        const start=BigInt(d)*D-BigInt(transitions[0].from)*M;
        const end=BigInt(d+1)*D-BigInt(transitions.at(-1).to)*M;
        if(end>start)frame={start,length:end-start};
    }
    const count=frame?Number(frame.length/H):24;
    const axis=box('ticks day-axis');
    for(let h=0;h<=count;h+=frame?1:4){
        let caption=pad(h);
        if(frame){
            const instant=frame.start+BigInt(h)*H;
            const offset=transitions.filter(t=>t.at<=instant).at(-1)?.to??transitions[0].from;
            caption=date(instant,offset).slice(11,13);
            axis.append(span('',caption,el('small','',offsetText(offset))));
        }else axis.append(span('',caption));
    }
    if(frame)board.append(box('sub',duration(frame.length)+tr('ui.OffsetChangedTicksShowTheRecordedO')));
    const chart=box('day-tracks',axis);
    if(frame)chart.classList.add('irregular');
    const zeros=new Set([...q.ids].map(i=>data.sessions[i]).filter(s=>s.span[0]===s.span[1]).map(s=>s.game));
    let tracks=0;
    for(const game of ui.selection){
        const shown=parts.filter(p=>p.game===game);
        if(!shown.length&&!zeros.has(game))continue;
        tracks++;
        chart.append(gameLabel(game),shown.length?lane(shown,d,frame):span('sub zero-point',t('calendar.zeroPoint')));
    }
    if(tracks)board.append(box('chart-scroll',chart));
    if(q.overlap){
        const union=q.intervals.filter(p=>p.d===d&&p.offset!=null);
        const track=box('lane union');
        for(const p of union){
            const item=span('piece');
            item.style.backgroundColor=p.games.length>1?'var(--accent)':'var(--sub)';
            item.style.left=ratio(p.a-(frame?.start??BigInt(d)*D-BigInt(p.offset)*M),frame?.length??D);
            item.style.width=ratio(p.b-p.a,frame?.length??D);
            track.append(item);
        }
        const combined=box('day-tracks',span('',tr('ui.CombinedTimeline')),track);
        if(frame)combined.classList.add('irregular');
        const overlap=details(tr('ui.OverlapsConcurrent')+duration(q.overlap)+tr('ui.DuplicatedTime')+duration(q.duplicate),
            box('chart-scroll',combined),
            ...q.intervals.filter(p=>p.games.length>1).map(p=>box('sub',p.games.map(i=>data.games[i].name).join('、')+'　'+
                date(p.a,p.offset??0).slice(11,19)+' – '+date(p.b,p.offset??0).slice(11,19)+' '+offsetText(p.offset)+tr('ui.Overlap')+duration(p.extra))));
        overlap.className='overlap-details';
        board.append(overlap);
    }
    board.append(title(tr('ui.SessionsThatDay')));
    if(!q.candidates.size)board.append(box('sub',tr('ui.NoSessionsWithAKnownDate')));
    for(const id of q.candidates){
        const s=data.sessions[id];
        const t=q.parts.filter(p=>p.id===id).reduce((sum,p)=>sum+p.b-p.a,0n);
        const point=v=>v?.local?.slice(0,19).replace('T',' ')??(v?.utc?stamp(v.utc,v.offset):tr('ui.Unknown'));
        board.append(details(data.games[s.game].name+' · '+stateLabel(s)+tr('ui.OnThisDay')+(s.counted?precise(t):tr('ui.Uncounted')),
            box('',point(current(s).start)+' – '+point(current(s).end)),
            box('row',tr('ui.FullDuration')+precise(wholeDuration(s)),
                button(tr('ui.SessionDetails'),()=>showRecords(s.game,id),'link push'))));
    }
    return board;
}
function calendar(view,_tools,total){
    const [from,to]=period(ui.anchor,ui.level);
    const right=box('stack calendar-main',rangeBar());
    view.append(box('cal-layout',gameFilter(from,to),right));
    if(!ui.selection.length){
        right.append(box('card stack',tr('ui.NoGamesSelected'),button(tr('ui.SelectAll'),()=>change({selection:keys}),'field')));
        return;
    }
    const q=query(ui.selection,from,to),range=rangeSummary(q);
    const metric=(label,value)=>box('metric',span('sub',label),el('strong','',value));
    const stats=details(t('calendar.detail'),box('sub',t('calendar.activeOnly')),ui.selection.length===1?habit(q):null);
    stats.className='calendar-details';
    const caption=ui.level==='day'&&q.candidates.size?t('calendar.dayRecords',{sessions:range.records}):tr('ui.ViewSessions');
    const summaryBox=box('card summary-box',box('metrics',
        metric(t('calendar.playtime'),range.playtime),metric(t('calendar.days'),range.days),
        metric(t('calendar.plays'),range.sessions),metric(t('calendar.average'),range.average)),
        box('row wrap',calculation(q),
            stats,button([caption,icon('right')],()=>go(2,{game:ui.selection.length===1?ui.selection[0]:null,
                subset:ui.selection.length===keys.length?null:ui.selection,start:isoDay(from),end:isoDay(to)}),'link push calendar-records')));
    right.append(summaryBox);
    const gaps=dateCoverage(total,ui.selection);
    if(gaps)summaryBox.append(gaps);
    const last=latestDay(total);
    if(!q.days.size&&last!==null)summaryBox.append(button(t('calendar.recentDay')+' · '+isoDay(last),()=>daysRoute(last,'day',ui.selection,'timeline'),'link recent-day'));
    if(ui.selection.length===1)right.append(analysis(q,ui.selection[0]));
    right.append(ui.level==='year'?yearGrid(yearOf(ui.anchor),q):ui.level==='month'?monthPanel(q):dayPanel(q));
}
function timestamp(p,offset){
    const iso=date(p.utc,offset);
    const micros=(BigInt(p.utc)%1000000n+1000000n)%1000000n;
    return iso.slice(0,20)+String(micros).padStart(6,'0');
}
function endpointText(p,exact=false){
    if(!p)return tr('ui.Unknown');
    const s=p.local|| (p.utc!==null?timestamp(p,p.offset??0):null);
    if(!s)return tr('ui.Unknown');
    const size=exact?[0,19,23,26][p.precision]:(s.slice(17,19)==='00'?16:19);
    return s.slice(0,size).replace('T',' ')+(exact?' '+(p.offset===null?(p.local?tr('ui.OffsetUnknown'):'UTC'):offsetText(p.offset)):'');
}
const wholeDuration=s=>s.span===null?null:BigInt(s.span[1])-BigInt(s.span[0]);
function badge(i){
    const b=span('badge',icon(i===null?'list':['home','palette','calendar'][i%3]));
    b.style.color=i===null?'var(--accent)':tone(i);return b;
}
function recordKeys(){return ui.game!==null?[ui.game]:ui.subset||keys;}
function recordDefaults(){
    return {game:null,subset:null,expanded:null,loaded:10,order:'new',filter:'all',onlyReady:false,
        start:'',end:'',short:0,source:'all',period:'all',search:'',picker:false,advanced:false,
        profile:false,batch:false};
}
function recordScope(){
    return ui.game!==null?data.games[ui.game].name:ui.subset?
        tr('ui.SelectedGames')+plural('count.games',ui.subset.length):tr('ui.AllGames');
}
function disclosure(label,key,...content){
    const d=details(label,...content);
    d.open=ui[key];
    d.ontoggle=()=>{if(d.isConnected)ui[key]=d.open;};
    return d;
}
function reselect(patch,push=false){
    change({loaded:10,expanded:null,...patch},push);
}
function archiveNav(){
    const counts=data.games.map(()=>0);
    data.sessions.forEach(s=>counts[s.game]++);
    const list=box('stack archive-games');
    const search=el('input','game-search');
    search.type='search';search.value=ui.search;search.placeholder=t('records.search');
    search.setAttribute('aria-label',search.placeholder);
    const show=()=>{
        const match=ui.search.trim().toLowerCase();
        const found=keys.filter(i=>data.games[i].name.toLowerCase().includes(match));
        list.replaceChildren();
        for(const i of [null,...found]){
            const name=i===null?tr('ui.AllGames'):data.games[i].name;
            const b=button([i===null?icon('list'):dot(i),span('archive-name',name),
                span('sub push',sessions(i===null?data.sessions.length:counts[i]))],
                ()=>reselect({game:i,subset:null,picker:false,search:'',profile:false},true),'archive-item',name);
            b.setAttribute('aria-pressed',ui.game===i&&!ui.subset);list.append(b);
        }
        if(!found.length&&match)list.append(span('sub',t('ui.NoMatches')));
    };
    search.oninput=()=>{ui.search=search.value;show();};
    show();
    const picker=button([icon('list'),recordScope(),'⌄'],()=>{ui.picker=!ui.picker;
        picker.setAttribute('aria-expanded',String(ui.picker));
        if(ui.picker)search.focus();
    },'game-picker');
    picker.setAttribute('aria-expanded',String(ui.picker));
    return box('card archive-nav',picker,box('stack archive-options',search,list));
}
function profile(q){
    const selected=recordKeys(),range=rangeSummary(q);
    const metric=(label,value,caption)=>box('metric',span('sub',label),el('strong','',value),span('sub',caption));
    const at=id=>id===undefined?tr('ui.Unknown'):endpointText(current(data.sessions[id]).start);
    const longest=q.longestId===null?null:current(data.sessions[q.longestId]);
    return box('stack profile',
        box('row wrap',title(t('records.lifetime')),
            button([tr('ui.AnalyzeInCalendar'),icon('right')],()=>daysRoute(latestDay(q)??ui.anchor,'month',selected),'link push')),
        box('metrics',metric(tr('ui.TotalPlaytime'),range.playtime,tr('ui.CountedSessionsOnly')),
            metric(tr('ui.TotalSessions'),range.records,range.counted),
            metric(tr('ui.DaysPlayed'),range.days,tr('ui.ByLocalDay')),
            metric(tr('ui.CurrentStreak'),data.offset===null?tr('ui.CutoffDateUnknown'):dayCount(q.streak),tr('ui.LongestStreak')+dayCount(q.longest))),
        calculation(q),
        box('extremes',box('',span('sub',tr('ui.FirstRecordedStart')),box('',at(q.first))),
            box('',span('sub',tr('ui.LatestStart')),box('',at(q.latest)))),
        box('row wrap',span('sub',tr('ui.LongestSession')),el('strong','',precise(q.longestDuration)),
            longest?endpointText(longest.start)+tr('ui.to')+endpointText(longest.end):''),
        habit(q),review.allocation(q),q.conflict?span('warn',t('review.conflict')+' · '+duration(q.conflict)):null);
}


function historyValues(v){
    return box('sub',endpointText(v.start,true)+tr('ui.to')+endpointText(v.end,true),
        box('',[null,tr('ui.Complete'),tr('ui.StartMissing'),tr('ui.EndMissing'),tr('ui.Conflict')][v.completeness]+' · '+endReasons[v.ending]+' · '+(v.excluded?tr('ui.Excluded'):tr('ui.NotExcluded'))));
}
function versions(s,operations){
    const list=details(tr('ui.RevisionHistory'));
    s.versions.forEach((v,n)=>{
        const group=operations.get(v);
        const name=group?t(['','estimate.accepted','review.calendar','batch.undo'][group]):actions[v.action??0];
        const section=box('revision stack',el('strong','','V'+n+' · '+name+(n===s.versions.length-1?tr('ui.Current'):'')));
        if(n){
            section.append(box('sub',date(v.modified,0).replace('T',' ').slice(0,19)+' UTC'),
                tr('ui.Before'),historyValues(s.versions[n-1]),tr('ui.After'));
        }
        section.append(historyValues(v));
        if(n&&v.reason?.trim())section.append(box('reason',tr('ui.Reason')+v.reason));
        list.append(section);
    });
    return list;
}
function inspectSession(s,id,operations){
    const v=current(s),d=localDay(v.start)??localDay(v.end);
    const today=button([tr('ui.ViewDay'),icon('right')],()=>daysRoute(d,'day',recordKeys()),'link');
    today.disabled=d===null;
    const anchor=d??ui.anchor;
    const analyzeOne=button([tr('ui.AnalyzeGame'),icon('right')],()=>go(1,{anchor,wantedDay:dayOf(anchor),
        level:'month',selection:[s.game],style:'timeline',highlight:id}),'link');
    const explanation=box('expanded stack',
        box('',endpointText(v.start)+tr('ui.to')+endpointText(v.end)),
        d===null?box('sub',tr('ui.StartDateUnavailableCheckTheFullHi')):null,
        s.open?box('sub',tr('ui.AsOf')+stamp(data.cutoff,data.offset)):null);
    const advanced=details(t('records.advanced'),box('sub',tr('ui.OriginalAssessment')+
        endReasons[(s.versions[0]||v).ending]+' · '+[tr('ui.Unknown'),tr('ui.Suspected'),tr('ui.Confirmed')][(s.versions[0]||v).confidence],
        data.games[s.game].excluded?tr('ui.GameExcluded'):v.excluded?tr('ui.SessionExcluded'):'',s.candidate?tr('ui.CandidateNotApplied'):''));
    for(const [name,p] of [[tr('ui.Start'),v.start],[tr('ui.End'),v.end],[tr('ui.LastReliableTime'),v.last]]){
        const utc=p?.utc!=null?timestamp(p,0).slice(0,[0,19,23,26][p.precision]).replace('T',' ')+' UTC':null;
        advanced.append(box('sub',name+'　'+endpointText(p,true),
            p?' · '+[tr('ui.Unknown'),tr('ui.Observed'),tr('ui.Recovered'),tr('ui.Estimated'),tr('ui.UserConfirmed')][p.source]+' · '+
                ['',tr('ui.Seconds'),tr('ui.Milliseconds'),tr('ui.Microseconds')][p.precision]+(utc?' · '+utc:tr('ui.UTCUnknown')):''));
    }
    advanced.append(historyValues(v),span('sub',review.why(s)+' '+review.badge(s)));
    if(v.action&&v.reason?.trim())advanced.append(box('reason',tr('ui.CurrentReason')+v.reason));
    if(s.versions.length>1)advanced.append(versions(s,operations));
    const local=editor&&!editor.snapshot.restricted,excluded=excludedRecord(s);
    const {time,undo,exclusion,offers}=local?editor.session(id,s,v):{};
    const single=review.single(id);
    const confirm=review.eligible(id)&&single;
    if(single&&!confirm)advanced.append(single);
    const primary=excluded?null:confirm||time;
    explanation.append(box('row wrap session-actions',primary,today,analyzeOne,!editor?editHelp():null));
    if(offers?.length)explanation.append(box('stack suggestions',title(t('records.suggestion')),offers));
    if(time)explanation.append(details(t('records.more'),box('row wrap',time!==primary?time:null,exclusion,undo)));
    if(Stats.needsDates(s))explanation.append(span('sub',t('range.totalOnly')));
    explanation.append(advanced);
    return explanation;
}
// Batch imports and calendar attribution both use Replace. Only a standalone
// replacement that actually moved an endpoint is a manual time edit.
function manuallyTimed(s,operations){
    const changed=(a,b)=>a?.utc!==b?.utc||a?.local!==b?.local||a?.offset!==b?.offset;
    return s.versions.some((v,i)=>{
        if(!i||v.action!==1||operations.has(v))return false;
        const prior=s.versions[i-1];
        return changed(v.start,prior.start)||changed(v.end,prior.end);
    });
}
function hasOffer(i){return !!editor?.snapshot.sessions[i]?.offers?.length;}
function needsAction(s,i){
    return !excludedRecord(s)&&!s.open&&(!s.counted||hasOffer(i));
}
function recordRows(archive,operations){
    const from=ui.start?parseDay(ui.start):null,to=ui.end?parseDay(ui.end):null;
    const include=(s,i)=>{
        const v=current(s),excluded=excludedRecord(s);
        if(ui.onlyReady&&!review.eligible(i))return false;
        if(ui.source!=='all'&&![v.start,v.end].some(p=>p?.source===Number(ui.source)))return false;
        switch(ui.filter){
            case 'counted':return s.counted;
            case 'uncounted':return !s.counted;
            case 'excluded':return excluded;
            case 'estimated':return !excluded&&s.state==='Estimated';
            case 'pending':return needsAction(s,i);
            case 'manual':return needsAction(s,i)&&!review.eligible(i);
            case 'suggestions':return !excluded&&hasOffer(i);
            case 'live':return !excluded&&s.state==='Provisional';
            case 'unfinished':return !excluded&&s.state==='Pending';
            case 'revised':return manuallyTimed(s,operations);
            case 'undated':return archive.conflicts.has(i)||Stats.needsDates(s)||(localDay(v.start)??localDay(v.end))===null;
            default:return true;
        }
    };
    const q=from===null&&to===null&&ui.filter==='all'&&!ui.onlyReady&&ui.source==='all'?
        archive:Stats.query(data,{keys:recordKeys(),from,to,include});
    const visible=[...q.candidates].filter(i=>!Stats.short(data.sessions[i],ui.short));
    const start=i=>current(data.sessions[i]).start;
    visible.sort((a,b)=>{
        const x=start(a),y=start(b);
        if(!x||!y)return x?-1:y?1:a-b;
        let order;
        if(x.utc!=null&&y.utc!=null)order=BigInt(x.utc)<BigInt(y.utc)?-1:BigInt(x.utc)>BigInt(y.utc)?1:0;
        else if(x.utc!=null||y.utc!=null)return x.utc!=null?-1:1;
        else order=(x.local||'').localeCompare(y.local||'','en')||(x.offset??0)-(y.offset??0);
        return (ui.order==='new'?-order:order)||a-b;
    });
    const clipped=new Map();
    if(from!==null||to!==null){
        for(const {id,a,b} of q.parts)clipped.set(id,(clipped.get(id)||0n)+b-a);
    }
    return {q,visible,clipped,hidden:q.candidates.size-visible.length};
}
function sessionRow(id,operations,clipped){
    const s=data.sessions[id],v=current(s),start=localDay(v.start),end=localDay(v.end),d=start??end;
    const open=ui.expanded===id,excluded=excludedRecord(s);
    const stamp=d===null?t('review.unknown'):yearOf(d)===yearOf(cut)?dayText(d):isoDay(d);
    const time=(p,day)=>day===null?endpointText(p):endpointText(p).slice(11);
    const dateEnd=start!==null&&end!==null&&start!==end?isoDay(end)+' ':'';
    const times=v.start&&v.end?time(v.start,start)+' – '+dateEnd+time(v.end,end):
        v.start?t('records.starts',{time:time(v.start,start)}):v.end?t('records.ends',{time:time(v.end,end)}):'—';
    const total=wholeDuration(s),inside=clipped.get(id);
    const status=excluded?labels.Excluded:hasOffer(id)?t('records.suggestion'):s.counted?'':stateLabel(s);
    const row=button([
        recordKeys().length===1?null:gameLabel(s.game),
        span('when',stamp),span('clock',times),
        span('session-duration',precise(total),inside!=null&&inside!==total?
            box('sub',t('records.portion',{duration:precise(inside)})):null),
        span(needsAction(s,id)?'warn':'sub',status),span('arrow',icon('right'))
    ],()=>{
        if(!open)dismissRecordHint();
        change({expanded:open?null:id});
        const next=$('.session-toggle[data-row="'+id+'"]');
        next?.focus({preventScroll:true});next?.scrollIntoView({block:'nearest'});
    },'session-grid session-toggle');
    row.dataset.row=String(id);row.setAttribute('aria-expanded',String(open));
    const missing=!v.start||!v.end;
    const direct=!open&&editor&&!editor.snapshot.restricted&&missing&&!excluded&&!s.open?
        editor.session(id,s,v).time:null;
    return box('session',ui.batch?review.row(id):null,box('session-line',row,direct),
        open?inspectSession(s,id,operations):null);
}
function dateControl(key,label){
    const input=el('input','');input.type='date';input.setAttribute('aria-label',label);
    input.value=ui[key];input.onchange=()=>reselect({[key]:input.value,period:'custom'});
    return input;
}
function recordFilters(active,canSelect){
    const period=ui.period==='all'&&(ui.start||ui.end)?'custom':ui.period;
    const windows=[['all',t('ui.AllDates')]];
    if(data.offset!==null)windows.push(['7',t('records.week')],['30',t('records.month')]);
    windows.push(['day',t('records.day')],['custom',t('records.custom')]);
    const dates=select(t('ui.Date'),windows,period,p=>{
        const days=Number(p);
        reselect({period:p,start:days?isoDay(cut-days+1):p==='all'?'':ui.start,
            end:days?isoDay(cut):p==='all'?'':p==='day'?ui.start:ui.end});
    });
    const choices=[['all',t('ui.AllStatuses')],['pending',t('records.pending')],['revised',t('records.changed')],
        ['excluded',t('ui.Excluded')],['live',labels.Provisional],['unfinished',labels.Pending],
        ['estimated',t('state.estimated')],['manual',t('state.manual')],['counted',t('ui.Counted')],
        ['uncounted',t('ui.Uncounted')],['undated',t('records.undated')]];
    if(editor&&!editor.snapshot.restricted)choices.push(['suggestions',t('records.suggestion')]);
    const filter=select(t('ui.SessionStatus'),choices,ui.filter,filter=>reselect({filter}));
    const order=select(t('ui.Sort'),[['new',t('ui.NewestFirst')],['old',t('ui.OldestFirst')]],ui.order,order=>reselect({order}));
    const activeExtra=Number(ui.short>0)+Number(ui.onlyReady)+Number(ui.source!=='all');
    const more=disclosure(t('records.filters')+(activeExtra?' · '+activeExtra:''),'advanced',box('row wrap',
        select(t('ui.HideShortSessions'),[[0,t('ui.AllDurations')],[5,t('ui.HideUnder5Seconds')],[60,t('ui.HideUnder1Minute')],
            [300,t('ui.HideUnder5Minutes')]],ui.short,v=>reselect({short:Number(v)})),
        select(t('records.source'),[['all',t('records.anySource')],...[0,1,2,3,4].map(n=>[n,
            t(['ui.Unknown','ui.Observed','ui.Recovered','ui.Estimated','ui.UserConfirmed'][n])])],ui.source,source=>reselect({source})),
        el('label','row',checkBox(t('ready'),ui.onlyReady,onlyReady=>reselect({onlyReady})),t('ready'))));
    const clear=button(t('records.clear'),()=>reselect({...recordDefaults(),game:ui.game,subset:ui.subset,
        profile:ui.profile,batch:ui.batch},true),'link clear-filters');
    const basic=box('row wrap',dates,filter,order,active?clear:null);
    if(canSelect&&!ui.batch)basic.append(button(t('batch.enter'),()=>setBatch(true),'field push toggle-batch'));
    const jump=dateControl('start',t('records.day'));
    jump.onchange=()=>reselect({start:jump.value,end:jump.value});
    return box('stack record-filters',basic,period==='day'?jump:null,
        period==='custom'?box('row wrap',dateControl('start',t('ui.StartDate')),t('ui.toLabel225'),
            dateControl('end',t('ui.EndDate')),ui.start&&ui.end&&ui.start>ui.end?span('warn',t('records.dateOrder')):null):null,
        more);
}
function records(view){
    const archive=Stats.archive(data,recordKeys()),operations=new Map();
    for(const group of data.batches)for(const [id,revision] of group.members)
        operations.set(data.sessions[id].versions[revision],group.action);
    const {q,visible,hidden,clipped}=recordRows(archive,operations);
    const range=rangeSummary(q);
    const active=!!(ui.start||ui.end||ui.filter!=='all'||ui.short||ui.source!=='all'||ui.onlyReady||ui.order!=='new');
    const dates=ui.start||ui.end?(ui.start||t('ui.Any'))+' – '+(ui.end||t('ui.Any')):t('ui.AllDates');
    const summary=box('row wrap record-scope',title(recordScope()),
        el('strong','',range.playtime),span('',range.records),span('sub',range.counted),span('sub',dates),
        hidden?span('sub',t('ui.Hidden')+sessions(hidden)):null);
    if(editor&&!editor.snapshot.restricted&&ui.game!==null){
        const game=details(t('records.gameMenu'),editor.game(ui.game));
        game.className='game-actions';summary.append(game);
    }
    const history=disclosure(t('ui.GameLibrary'),'profile',profile(archive));
    history.className='archive-details';
    const candidates=editor?visible.filter(review.eligible):[];
    if(!candidates.length)ui.batch=false;
    const right=box('stack record-main',box('card stack record-head',summary,calculation(q),history),
        recordFilters(active,candidates.length));
    if(!editor&&visible.some(review.eligible))right.append(details(t('wizard.openHelp'),t('review.help')));
    if(data.suggestions&&!editor)right.append(span('sub',t('ui.PendingSuggestionsLabel215')+data.suggestions+t('ui.EffectiveRecordsAreUnchanged')));
    if(ui.expanded!==null){
        const index=visible.indexOf(ui.expanded);
        if(index<0)ui.expanded=null;
        else ui.loaded=Math.max(ui.loaded,index+1);
    }
    const loaded=visible.slice(0,ui.loaded);
    if(editor)review.sync(candidates);
    if(ui.batch)right.append(review.controls(candidates,ui.start?parseDay(ui.start):null,ui.end?parseDay(ui.end):null));
    if(!visible.length){
        if(data.sessions.length)right.append(box('card',t('ui.NoMatches')));
    }else{
        if(!ui.batch&&ui.expanded===null&&!data.suggestions&&!loaded.some(i=>needsAction(data.sessions[i],i))&&
            !$('.edit-note')?.textContent&&!editor?.snapshot.restricted){
            const hint=recordHint();if(hint)right.append(hint);
        }
        const list=box('card record-list'+(recordKeys().length===1?' one-game':''),
            loaded.map(id=>sessionRow(id,operations,clipped)));
        if(visible.length>loaded.length){
            const more=button(t('records.load'),()=>{
                const first=visible[loaded.length];
                change({loaded:ui.loaded+20});
                $('.session-toggle[data-row="'+first+'"]')?.focus({preventScroll:true});
            },'field load-records');
            list.append(box('row pager',span('sub',loaded.length+' / '+visible.length),more));
        }
        right.append(list);
    }
    if(data.batches.length)right.append(review.history());
    view.append(box('cal-layout',archiveNav(),right));
}

const systemDark=matchMedia('(prefers-color-scheme: dark)');
const reduce=matchMedia('(prefers-reduced-motion: reduce)');
localize();
const defaults={theme:'system',accent:palettes[0][1],blur:12,panel:72,glow:45,shield:'auto',motion:true,parallax:true};
let prefs={...defaults},photo=null,imageToken=0;
function mix(a,b,t){
    const component=(x,i)=>parseInt(x.slice(i,i+2),16);
    return '#'+[1,3,5].map(i=>Math.round(component(a,i)*(1-t)+component(b,i)*t).toString(16).padStart(2,'0')).join('');
}
function waves(canvas,base){
    const [,color,bg,shade,shine]=palettes.find(x=>x[1]===base)||['',base,mix(base,'#0a1322',.82),mix(base,'#362052',.5),mix(base,'#ffffff',.6)];
    const ctx=canvas.getContext('2d');
    canvas.width=1120;canvas.height=700;ctx.scale(2,2);
    ctx.fillStyle=bg;ctx.fillRect(0,0,560,350);
    const glow=ctx.createRadialGradient(322,79,10,307,90,251);
    [shine,mix(color,shine,.35),bg].forEach((c,i)=>glow.addColorStop([0,.42,1][i],c));
    ctx.fillStyle=glow;ctx.fillRect(0,0,560,350);
    const curves=[
        'M12 284C260 269 212 16 414 -73L590 -50L580 380L0 380Z',
        'M-10 304C255 300 260 16 483 -24L600 -25L590 380L-10 389Z',
        'M240 348C363 140 494 30 594 20L590 370Z',
        'M83 385C254 348 213 18 590 106L590 189C267 62 315 390 76 395Z',
        'M-40 206C176 392 354 150 592 192L580 412L-28 314Z',
        'M115 389C250 194 436 331 598 157L595 260C386 415 282 256 122 419Z'
    ];
    curves.forEach((d,i)=>{
        const p=new Path2D(d),grad=ctx.createLinearGradient(90,300,480,50);
        const colors=i>=4?[shade,color,shade,shine,color]:[bg,shade,color,shine,bg];
        colors.forEach((c,j)=>grad.addColorStop([0,.28,.65,.82,1][j],c));
        ctx.fillStyle=grad;ctx.fill(p);
        ctx.save();ctx.clip(p);
        for(let j=0;j<25;j++){
            ctx.lineWidth=(j+1)*3;
            ctx.strokeStyle=j===0?shine:'#ffffff04';ctx.stroke(p);
        }
        ctx.restore();
    });
}
// Inspect bounds before handing compressed input to a decoder. Never load SVG or animated images.
function imageSize(bytes){
    const v=new DataView(bytes.buffer);
    if(v.getUint32(0)===0x89504e47&&v.getUint32(4)===0x0d0a1a0a&&v.getUint32(12)===0x49484452){
        for(let i=8;i+12<=bytes.length;){
            if(v.getUint32(i+4)===0x6163544c)throw Error();
            i+=12+v.getUint32(i);
        }
        return [v.getUint32(16),v.getUint32(20)];
    }
    if(v.getUint16(0)===0xffd8){
        for(let i=2;i+8<bytes.length&&bytes[i]===255;){
            const type=bytes[i+1],size=v.getUint16(i+2);
            if([0xc0,0xc1,0xc2].includes(type))return [v.getUint16(i+7),v.getUint16(i+5)];
            if(size<2)break;
            i+=2+size;
        }
    }
    throw Error();
}
let wallState='',trial=false,sequence=0,writing=Promise.resolve(),restore;
let appearanceState='',languageState='',languageIndex=0,hintReady=false,hintSeen=false;
const themes=['system','light','dark'],shields=['auto','extra','off'];
const canPersist=()=>!editor?.locked&&!editor?.snapshot?.restricted;
const savedKey=()=>editor?'settings.localSaved':'settings.browserSaved';
function statusText(cls,key,message=key){
    const out=$('.'+cls);
    if(out){out.value=t(message);out.dataset.state=key;}
}
function wallStatus(key,message=key){
    wallState=key;wallMessage=message;
    statusText('wall-status',key,message);
}
let wallMessage='';
function preferenceStatus(key){
    appearanceState=key;
    statusText('appearance-status',key);
}
function changePhoto(bitmap){
    photo?.close();photo=bitmap;paint();
}
function saveLanguage(locale){
    const id=++languageIndex;
    languageState='wall.pending';statusText('language-status',languageState);
    const save=async()=>{
        if(!canPersist()||id!==languageIndex)return;
        let key=savedKey();
        try{
            if(editor)await editor.setLocale(locale);
            else await Wallpaper.access(null,{locale});
        }catch{key='settings.notSaved';}
        if(id===languageIndex){
            languageState=key;statusText('language-status',key);
            if(editor&&key==='settings.notSaved')editor.announce(t(key));
        }
    };
    writing=writing.then(save);
}
function saveAppearance(image){
    if(!canPersist())return Promise.resolve(false);
    const {theme,accent,glow,shield,motion,parallax}=prefs,id=++sequence;
    const {blur,panel}=trial&&trialBase?trialBase:prefs;
    const appearance={theme:themes.indexOf(theme),accent:parseInt(accent.slice(1),16),
        glow,shield:shields.indexOf(shield),motion,parallax};
    const token=imageToken;
    if(image!==undefined)wallStatus(image?'background.saving':'wall.pending');
    preferenceStatus('wall.pending');
    writing=writing.then(async()=>{
        if(!canPersist()||imageToken!==token)return false;
        try{
            await Wallpaper.access(editor,{blur,opacity:panel,appearance,image});
            if(imageToken!==token||!canPersist())return false;
            if(id===sequence)preferenceStatus(savedKey());
            if(image!==undefined)wallStatus(image?'wall.saved':'wall.cleared');
            return true;
        }catch{
            if(imageToken===token){
                if(id===sequence)preferenceStatus('settings.notSaved');
                if(image!==undefined)wallStatus(image===null?'wall.clearFailed':'wall.failed',
                    image===null?'wall.clearFailed':'settings.failedImage');
            }
            return false;
        }
    });
    return writing;
}
function readAppearance({appearance:a,blur=12,opacity=72}){
    if(!Number.isInteger(blur)||blur<0||blur>40||!Number.isInteger(opacity)||opacity<45||opacity>95)throw Error();
    const result={...defaults,blur,panel:opacity};
    if(!a)return result;
    if(!Number.isInteger(a.theme)||!themes[a.theme]||!Number.isInteger(a.shield)||!shields[a.shield]||
        !Number.isInteger(a.accent)||a.accent<0||a.accent>0xffffff||!Number.isInteger(a.glow)||a.glow<0||a.glow>100||
        typeof a.motion!=='boolean'||typeof a.parallax!=='boolean')throw Error();
    return {...result,theme:themes[a.theme],accent:'#'+a.accent.toString(16).toUpperCase().padStart(6,'0'),
        shield:shields[a.shield],glow:a.glow,motion:a.motion,parallax:a.parallax};
}
async function restoreAppearance(){
    if(!canPersist())return;
    const token=imageToken,prior=sequence,language=languageIndex;
    root.classList.add('restoring');
    try{
        const settings=await Wallpaper.access(editor)||{};
        if(imageToken!==token||!canPersist())return;
        let changed=false;
        if(!editor&&languageIndex===language&&Number.isInteger(settings.locale)&&settings.locale>=0&&settings.locale<=4){
            changed=preferred!==settings.locale;
            preferred=settings.locale;
            I18n.use(I18n.resolve(preferred,navigator.languages));
        }
        hintReady=true;hintSeen=hintSeen||settings.hintSeen===true;
        const next=readAppearance(settings);
        const bitmap=settings.image?await Wallpaper.decode(settings.image):null;
        if(imageToken!==token||!canPersist()){bitmap?.close();return;}
        if(prior===sequence)prefs=next;
        if(bitmap||prefs.accent!==defaults.accent)changePhoto(bitmap);
        applyTheme();
        if(changed||ui.page===3||ui.page===2&&!ui.expanded&&!$('dialog[open]'))render(capture());
    }catch{if(imageToken===token)wallStatus('wall.loadingFailed');}
    finally{root.classList.remove('restoring');}
}
async function builtIn(reset=false){
    const token=++imageToken;
    sequence++;trial=false;
    const before=prefs;
    if(reset)prefs={...defaults};
    applyTheme();
    const cleared=saveAppearance(null);
    const id=sequence;
    if(!await cleared){
        if(token===imageToken&&id===sequence&&reset){prefs=before;applyTheme();}
    }else if(token===imageToken)changePhoto(null);
    if(token===imageToken&&ui.page===3)render(capture());
}
let decoding=Promise.resolve();
function chooseImage(file){
    if(!file)return;
    const token=imageToken,temporary=trial;
    // Decode and save in selection order. A bad or unsaved replacement
    // must leave the previous image visible and persisted.
    decoding=decoding.then(async()=>{
        let bitmap,oversize=false;
        try{
            oversize=file.size>16*1024*1024;
            if(!file.size||oversize)throw Error();
            const [w,h]=imageSize(new Uint8Array(await file.arrayBuffer()));
            oversize=w*h>16000000||w>8192||h>8192;
            if(!w||!h||oversize)throw Error();
            bitmap=await createImageBitmap(file,{imageOrientation:'from-image'});
            if(bitmap.width*bitmap.height!==w*h)throw Error();
            const bytes=await Wallpaper.raster(bitmap);
            await restore;
            if(imageToken!==token)return;
            const reduced=await Wallpaper.decode(bytes);
            if(imageToken!==token){reduced.close();return;}
            const saved=temporary||await saveAppearance(bytes);
            if(!saved||imageToken!==token){reduced.close();return;}
            changePhoto(reduced);
            if(temporary)wallStatus('ui.ImageAppliedToThisPageOnly');
        }catch{
            if(imageToken===token)wallStatus('ui.UnreadableOrOversizedImagePrevious',
                oversize?'settings.imageLimit':'settings.imageType');
        }finally{bitmap?.close();}
    });
}
function paint(){
    const canvas=document.createElement('canvas');
    if(photo){
        canvas.width=photo.width;canvas.height=photo.height;
        canvas.getContext('2d').drawImage(photo,0,0);
    }else waves(canvas,prefs.accent);
    $('#wall').replaceChildren(canvas);
    document.documentElement.classList.toggle('custom-wall',Boolean(photo));
}
const root=document.documentElement;
const animated=()=>prefs.motion&&!reduce.matches;
let pointer=null,lit=[],frameId=0;
function extinguish(){
    pointer=null;root.classList.remove('illuminated');
    for(const e of lit)e.classList.remove('lit');
    lit=[];
    if($('#wall'))$('#wall').style.transform='';
}
function illuminate(){
    frameId=0;
    if(editor?.locked||!pointer||!animated()||!prefs.glow||document.hidden)return extinguish();
    const {x,y}=pointer;
    root.style.setProperty('--px',x+'px');root.style.setProperty('--py',y+'px');
    root.classList.add('illuminated');
    const nearby=[];
    for(const e of document.querySelectorAll('.card,.field,.nav-item,h1,h2,.metric strong,.large')){
        const r=e.getBoundingClientRect();
        const distance=Math.hypot(Math.max(0,r.left-x,x-r.right),Math.max(0,r.top-y,y-r.bottom));
        if(distance<130)nearby.push([e,r,distance]);
    }
    for(const e of lit)e.classList.remove('lit');
    lit=[];
    for(const [e,r,distance] of nearby){
        e.style.setProperty('--x',(x-r.left)+'px');e.style.setProperty('--y',(y-r.top)+'px');
        e.style.setProperty('--shine',String(prefs.glow*(1-distance/130)/100));
        e.classList.add('lit');lit.push(e);
    }
    $('#wall').style.transform=prefs.parallax?'translate('+((x/innerWidth-.5)*8)+'px,'+((y/innerHeight-.5)*8)+'px)':'';
}
function schedule(){
    if(pointer && !frameId)frameId=requestAnimationFrame(illuminate);
}
function applyTheme(){
    if(editor?.locked)return;
    const dark=prefs.theme==='system'?systemDark.matches:prefs.theme==='dark';
    root.classList.toggle('light',!dark);
    root.classList.toggle('motion-off',!animated());
    root.classList.toggle('protect',prefs.shield==='extra'||(prefs.shield==='auto'&&(prefs.blur<8||prefs.panel<65)));
    const style=root.style;
    style.setProperty('--base',prefs.accent);
    style.setProperty('--accent',mix(prefs.accent,dark?'#ffffff':'#000000',dark ? .63 : .48));
    style.setProperty('--panel',prefs.panel/100);
    style.setProperty('--blur',prefs.blur+'px');
    style.setProperty('--glow',prefs.glow/100);
    if(!animated()||!prefs.glow)extinguish();else schedule();
}
function startTheme(){
    applyTheme();paint();
    systemDark.addEventListener('change',applyTheme);
    reduce.addEventListener('change',()=>{applyTheme();if(ui.page===3)render(capture());});
    document.addEventListener('pointermove',e=>{
        if(e.pointerType!=='mouse'||!animated()||!prefs.glow)return extinguish();
        pointer={x:e.clientX,y:e.clientY};schedule();
    },{passive:true});
    root.addEventListener('pointerleave',extinguish);
    window.addEventListener('blur',extinguish);
    document.addEventListener('visibilitychange',extinguish);
    document.addEventListener('scroll',schedule,true);
    window.addEventListener('resize',schedule);
    new ResizeObserver(schedule).observe(main);
}
function dismissRecordHint(){
    $('.record-hint')?.remove();
    if(hintSeen||!canPersist())return;
    hintSeen=true;
    // A denied write is optional. The manual help entry always stays available.
    Wallpaper.dismiss(editor).catch(()=>{});
}
function recordHint(){
    if(!hintReady||hintSeen||!canPersist())return null;
    return box('record-hint row wrap',t(editor?'tips.expand':'tips.read'),
        button(t('tips.dismiss'),()=>{dismissRecordHint();$('.session-toggle')?.focus({preventScroll:true});},'link push'));
}
function helpButton(){
    const opener=button(t('tips.open'),()=>{
        const panel=el('dialog','task-help');
        panel.setAttribute('aria-label',t('tips.open'));
        const close=button(t('tips.close'),()=>panel.close(),'field push');
        const topic=(key,body)=>box('help-topic stack',el('h3','',t(key)),el('p','',t(body)));
        const topics=[
            topic('tips.day','tips.days'),
            topic('tips.edit',editor?'tips.editPath':'ui.ReadOnlyCopyOpenTheEditorFromTheTr'),
            ...(editor?[topic('batch.enter','tips.batch'),topic('tips.undo','tips.undoPath')]:[]),
            topic('tips.update','tips.updatePath'),
            topic('tips.background',editor?'tips.backgroundPath':'settings.offline')
        ];
        if(ui.page===2)topics.unshift(topics.splice(1,1)[0]);
        if(ui.page===3)topics.unshift(topics.pop());
        panel.append(box('row wrap',title(t('tips.open')),close),...topics);
        panel.onclose=()=>{panel.remove();opener.focus({preventScroll:true});};
        document.body.append(panel);panel.showModal();
    },'help-open');
    return opener;
}
function settingsOptions(name,label,...children){
    const panel=details(t(label),box('stack option-fields',...children));
    panel.className='options '+name;panel.open=!!ui[name];
    panel.ontoggle=()=>{if(panel.isConnected)ui[name]=panel.open;};
    return panel;
}
function startupSettings(){
    if(!editor)return span('sub',t('settings.offline'));
    const status=el('output','sub');
    const panel=box('stack startup');
    const post=(action,value={})=>editor.post('preferences',{action,...value});
    const choices=select(t('settings.startup'),[[0,t('settings.open')],[2,t('settings.ask')],[1,t('settings.tray')]],
        0,v=>changeValue('startup',{choice:Number(v)}),'startup-choice');
    const login=checkBox(t('settings.signIn'),false,v=>changeValue('login',{enabled:v}));
    const repair=button(t('tray.repair'),()=>changeValue('login',{enabled:stored.login}),'field');
    const detail=span('sub');
    let stored=null;
    function buttons(){
        choices.disabled=!stored;
        choices.value=String(stored?.startup??'');
        login.checked=stored?.login||false;
        login.disabled=stored?.registered==null;
        repair.hidden=!stored||stored.registered==null||stored.registered===stored.login;
        detail.textContent=!stored?'':stored.registered==null?t('tray.unknownLogin'):
            stored.registered&&stored.allowed!==true?t(stored.allowed===false?'tray.disabled':'tray.unknownLogin'):'';
    }
    async function load(saved=false){
        try{
            stored=await post('read');
            if(saved)status.value=t('settings.localSaved');
        }catch{status.value=t('settings.notSaved');}
        buttons();
    }
    async function changeValue(action,body){
        choices.disabled=login.disabled=repair.disabled=true;
        status.value=t('wall.pending');
        try{
            const outcome=await post(action,body);
            if(!outcome.saved)throw Error();
            await load(true);
        }catch{
            status.value=t('settings.notSaved');
            await load();
        }finally{repair.disabled=false;}
    }
    buttons();
    panel.append(el('label','row wrap',t('settings.startup'),choices),span('sub',t('settings.next')),
        settingsOptions('login-options','settings.advanced',el('label','row wrap',login,t('settings.signIn')),
            span('sub',t('settings.signInHelp')),detail,repair),status);
    load();
    return panel;
}
function dataManagement(){
    const status=el('output','sub');
    const task=(key,action)=>button(t(key),async event=>{
        const b=event.currentTarget;
        b.disabled=true;
        try{
            if(action==='rebuild'){
                const r=await editor.post('rebuild');
                status.value=t(r.published?'settings.rebuilt':'tray.failed');
            }else{
                const r=await editor.post('preferences',{action:'folder'});
                if(!r.opened)throw Error();
                status.value='';
            }
        }catch{status.value=t(action==='rebuild'?'tray.failed':'settings.folderFailed');}
        finally{b.disabled=false;}
    },'field');
    const history=review.history('settings.history');
    const actions=editor?box('row wrap',task('tray.rebuild','rebuild'),task('tray.folder','folder')):null;
    return box('card stack settings-group management',title(t('settings.manage')),
        editor?box('row',button(t('settings.import'),()=>goReview(true),'field import-history')):
            details(t('ui.HowToEdit'),t('ui.ReadOnlyCopyOpenTheEditorFromTheTr')),
        history||details(t('settings.history'),t('settings.noHistory')),
        settingsOptions('maintenance','settings.maintenance',review.allocation(query()),actions,
            span('sub',t('settings.safety')),status));
}
let trialBase;
function appearance(view,tools){
    const scope=canPersist()?editor?'settings.local':'settings.storage':'settings.pageOnly';
    const group=(key,cls,...content)=>box('card stack settings-group '+cls,title(t(key)),...content);
    view.append(group('settings.general','general',
        box('row wrap',t('settings.language'),languageSlot(),
            el('output','sub language-status',t(languageState||scope))),startupSettings()));
    tools.append(button(tr('ui.RestoreDefaults'),()=>builtIn(true),'field reset-appearance'));
    function adjust(key,v,save=true){
        prefs[key]=v;applyTheme();
        if(save)saveAppearance();
    }
    function slider(key,name,min,max,unit){
        const e=el('input','');e.type='range';e.min=min;e.max=max;e.value=prefs[key];
        e.setAttribute('aria-label',name);
        const output=el('output','',e.value+unit);
        e.oninput=()=>{adjust(key,Number(e.value),false);output.value=e.value+unit;};
        e.onchange=async()=>{
            if(trial&&key!=='glow'){wallStatus('ui.ImageAppliedToThisPageOnly');return;}
            const material=key!=='glow';
            if(material)wallStatus('wall.pending');
            const saved=await saveAppearance();
            if(material)wallStatus(saved?'wall.material':'settings.notSaved');
        };
        return el('label','stack slider',box('row',name,output),e);
    }
    const accent=el('input','');accent.type='color';accent.value=prefs.accent;accent.setAttribute('aria-label',tr('ui.CustomColor'));
    const code=el('output','',prefs.accent);
    const swatches=box('swatches');
    function choose(color){
        adjust('accent',color);code.value=color;accent.value=color;
        [...swatches.children].forEach((b,i)=>b.setAttribute('aria-pressed',palettes[i][1]===color));
        if(!photo)paint();
    }
    for(const [label,color] of palettes){
        const canvas=el('canvas','');waves(canvas,color);
        const b=button([canvas,label],()=>choose(color),'swatch',label);
        b.setAttribute('aria-pressed',color===prefs.accent);
        swatches.append(b);
    }
    accent.oninput=()=>choose(accent.value.toUpperCase());
    const themeControls=segments(tr('ui.Theme'),[['system',tr('ui.UseSystem')],['light',tr('ui.Light')],['dark',tr('ui.Dark')]],prefs.theme,v=>{
        adjust('theme',v);render(capture());
    });
    view.append(group('settings.look','appearance',
        box('row wrap',themeControls,el('output','sub appearance-status',t(appearanceState||scope))),swatches,
        settingsOptions('custom-color','ui.CustomColor',box('row wrap',accent,code))));
    const status=el('output','sub wall-status',t(wallState?wallMessage:photo?'ui.CustomBackground':'ui.BuiltInBackground'));
    status.dataset.state=wallState;
    const temporary=checkBox(t('wall.try'),trial||!canPersist(),v=>{
        if(v)trialBase={blur:prefs.blur,panel:prefs.panel};
        else if(trialBase){Object.assign(prefs,trialBase);applyTheme();}
        trial=v;render(capture());
    });
    temporary.className='trial';temporary.disabled=!canPersist();
    const file=el('input','');file.type='file';file.hidden=true;file.accept='image/png,image/jpeg';
    file.onchange=()=>{chooseImage(file.files[0]);file.value='';};
    const background=group('settings.wall','material wallpaper',
        span('sub',t(canPersist()?editor?'wall.local':'wall.browser':'settings.pageOnly')),
        box('row wrap',file,button(tr('ui.ChooseLocalImage'),()=>file.click(),'field'),
            button(tr('ui.RestoreBuiltInBackground'),()=>builtIn(),'field')),
        status,settingsOptions('image-options','settings.imageOptions',
            span('sub',tr('ui.StillPNGOrJPEGUpTo16MiB16Megapixel')),
            el('label','row',temporary,t('wall.try')),
            slider('blur',tr('ui.BackgroundBlur'),0,40,' px'),slider('panel',tr('ui.PanelOpacity'),45,95,'%')));
    const motion=checkBox(tr('ui.EnableMotion'),prefs.motion,v=>{adjust('motion',v);render(capture());});
    const parallax=checkBox(tr('ui.SubtleParallax'),prefs.parallax,v=>adjust('parallax',v));
    parallax.disabled=!animated();
    const light=group('settings.motion','material effects',
        el('label','row',motion,tr('ui.EnableMotion')),
        span('sub',animated()?tr('ui.MoveThePointerNearCardEdgesToSeeLi'):(reduce.matches?tr('ui.SystemMotionIsReduced'):tr('ui.MotionDisabled'))+tr('ui.GlowAndParallaxPaused')),
        settingsOptions('motion-options','settings.advanced',
            el('label','row wrap',tr('ui.TextBackdrop'),select(tr('ui.TextBackdrop'),[['auto',tr('ui.Automatic')],['extra',tr('ui.Stronger')],['off',tr('ui.Off')]],prefs.shield,v=>adjust('shield',v),'push')),
            slider('glow',tr('ui.PointerGlow'),0,100,'%'),el('label','row',parallax,tr('ui.SubtleParallax'))));
    const project='github.com/for-nobody/steam-playtime-atlas';
    const about=group('tray.about','about',box('row wrap',el('strong','','Playtime Atlas '+AppVersion),
        span('sub',t('settings.license')+' · MIT')),box('row wrap',t('settings.project'),el('code','project-url',project)),
        settingsOptions('diagnostics','settings.diagnostics',span('',coverage[data.coverage]),
            span('',t('ui.Generated')+stamp(data.generated,data.offset)),
            span('',t('ui.Format')+data.format+' · v'+data.version),
            span('sub',t('ui.SourcesToCheck')+data.reviews+t('ui.PendingSuggestions')+data.suggestions+t('ui.OnlyReadableLocalLogsAreIncluded'))));
    view.append(box('materials',background,light),dataManagement(),about);
}
start();
}
