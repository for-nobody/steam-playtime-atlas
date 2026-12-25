function mount(attach){
let editor,ended=false;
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
const weekdays=()=>I18n.index===2?['Mon','Tue','Wed','Thu','Fri','Sat','Sun']:[...tr('ui.MTWTFSS')];
const weekday=d=>weekdays()[d-monday(d)];
const fullWeekday=name=>I18n.index===2?name:I18n.index===3?name+'曜':tr('ui.Week')+name;
const monthName=m=>I18n.index===2?new Date(Date.UTC(2000,m-1,1)).toLocaleString('en',{month:'short',timeZone:'UTC'}):m+tr('ui.Month');
const md=new Intl.DateTimeFormat('en-US',{month:'short',day:'numeric',timeZone:'UTC'});
const dayText=d=>I18n.index===2?md.format(civil(d)):monthOf(d)+tr('ui.Label1')+dayOf(d)+tr('ui.day');
const offsetText=m=>m==null?'UTC':'UTC'+(m<0?'−':'+')+pad(Math.floor(Math.abs(m)/60))+':'+pad(Math.abs(m)%60);
const stamp=(value,offset=0)=>date(value,offset??0).slice(0,16).replace('T',' ')+' '+offsetText(offset);
const duration=(us,compact=false)=>{
    if(us==null) return tr('ui.Unknown');
    if(!us) return compact?'0:00':tr('ui.0Seconds');
    if(us<M) return (Number(us)/1000000)+tr(us===1000000n?'second':'ui.seconds');
    const min=(us+M/2n)/M, h=min/60n, m=min%60n;
    return compact?h+':'+pad(m):[h?h+tr('ui.h'):'',m?m+tr('ui.min'):''].filter(Boolean).join(' ');
};
const paths={
    home:'M3 10 12 2l9 8v11h-6v-8H9v8H3Z',calendar:'M3 5h18v16H3ZM7 2v6m10-6v6M3 10h18m-13 5h1m5 0h1',
    list:'M8 5h13M8 12h13M8 19h13M3 5h.5M3 12h.5M3 19h.5',
    palette:'M12 2a10 10 0 1 0 0 20c6 0-1-7 5-7 8 0 6-13-5-13ZM7 9h1m3-3h1m4 2h1M6 14h1',
    back:'M20 12H4m7-7-7 7 7 7',right:'m9 5 7 7-7 7',menu:'M3 5h18M3 12h18M3 19h18',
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
        !(data.offset===null||offset(data.offset)) || !coverage[data.coverage] ||
        !Array.isArray(data.games)|| !Array.isArray(data.sessions) ||
        !data.games.every(g=>typeof g.name==='string' && typeof g.excluded==='boolean')) throw Error();
    for(const s of data.sessions){
        if(!Number.isInteger(s.game)||!data.games[s.game]||!labels[s.state]||typeof s.counted!=='boolean'||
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
function localize(){
    labels={Formal:tr('ui.Counted'),Estimated:tr('ui.Estimated'),MissingStart:tr('ui.MissingStart'),MissingEnd:tr('ui.NeedsReview'),Unreliable:tr('ui.UnreliableTime'),Conflict:tr('ui.TimeConflict'),UtcUnresolved:tr('ui.UTCUnresolved'),Pending:tr('ui.Pending'),Provisional:tr('ui.Provisional')};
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
    document.title='Playtime Atlas · '+t(editor?(editor.snapshot.restricted?'wizard.title':'mode.local'):'mode.offline');
    editor?.localize();
    for(const g of data?.games||[])if(g.unverified)g.name=t('unverified')+' '+g.unverified;
}
const appIcons=['home','calendar','list','palette'];
let data,cut,keys,ui,historyStack=[],collapsed=false;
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
    const old=capture();
    if(push){historyStack.push(old);if(historyStack.length>48)historyStack.shift();}
    Object.assign(ui,patch);
    render(push?null:old,old.ui.page>ui.page);
}
function go(page,patch={}){change({page,highlight:null,...patch},true);}
function back(){
    const old=historyStack.pop();if(!old)return;
    ui=old.ui;render(old,true);
}
function analyze(game,d=ui.anchor,level='month'){go(1,{selection:[game],anchor:d,level,style:'timeline',wantedDay:dayOf(d)});}
function showRecords(game=null,id=null){
    go(2,{game,subset:null,expanded:id,recordPage:1,filter:'all',start:'',end:'',short:0,order:'new'});
}
function problem(){
    header.replaceChildren();footer.replaceChildren();
    main.replaceChildren(box('card',tr('ui.SnapshotUnavailableRegenerateItOnT')));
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
        localize();
        const lastMark=navAnchor($('nav .nav-item[aria-current=page]'));
        const nav=el('nav','');
        pages.forEach((p,i)=>{
            const b=button([icon(appIcons[i]),span('',p)],()=>{if(ui.page!==i)go(i);},'nav-item',p);
            if(ui.page===i)b.setAttribute('aria-current','page');nav.append(b);
        });
        const menu=button(icon('menu'),()=>{collapsed=!collapsed;document.body.classList.toggle('collapsed',collapsed);},'menu',tr('ui.ToggleNavigation'));
        const logo=span('logo',...Array.from({length:3},()=>el('i','')));
        header.replaceChildren(box('brand',menu,logo,el('strong','','Playtime Atlas'),span('privacy',icon('eye'),editor?tr('ui.LocalEditorPrivateRecords'):tr('ui.PrivateReportUnencrypted'))),nav);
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
        heading.append(languagePicker());
        if(editor)main.append(editor.toolbar);
        if(!data.sessions.length) main.append(box('card',tr('ui.NoRecords')));
        const view=box('view'+(reverse?' reverse':''));
        main.append(view);
        const total=ui.page<2?query(ui.page===1?ui.selection:null):null;
        [overview,calendar,records,appearance][ui.page](view,tools,total);
        if(total?.conflict)view.append(box('card warn',tr('ui.LifetimeTotalsOnlyUnallocated')+duration(total.unknown)+tr('ui.DateConflicts')+duration(total.conflict)));
        const help=details(tr('ui.HowToEdit'),editor?tr('ui.ExpandASessionEditItAndPreviewTheI'):tr('ui.ReadOnlyCopyOpenTheEditorFromTheTr'));
        footer.replaceChildren(box('row wrap',span('',editor?tr('ui.LocalEditorRecordedLocalTime'):tr('ui.ReadOnlyLocalRecordsRecordedLocalT')),help,span('push',tr('ui.AsOf')+stamp(data.cutoff,data.offset)+' · v'+data.version)),
            box('row wrap',coverage[data.coverage],span('',tr('ui.Format')+data.format),span('push',tr('ui.Generated')+stamp(data.generated,data.offset))),
            details(tr('ui.SyncAndCoverage'),box('',tr('ui.LastUpdate')+(data.committed?stamp(data.committed[1])+' · v'+data.committed[0]:tr('ui.Unknown'))),
                box('',tr('ui.LastFullSync')+(data.complete?stamp(data.complete[1])+' · v'+data.complete[0]:tr('ui.Unknown'))),
                box('',tr('ui.SourcesToCheck')+data.reviews+tr('ui.PendingSuggestions')+data.suggestions+tr('ui.OnlyReadableLocalLogsAreIncluded'))));
        const focus=old&&document.querySelectorAll('button,select,input,summary')[old.focus];
        (focus||main).focus({preventScroll:true});
        window.scrollTo(0,old?.scroll||0);
        if(!old && ui.page===1 && ui.highlight!=null) {const target=$('.focus-session');if(target){target.focus({preventScroll:true});target.scrollIntoView({block:'center'});}}
        if(!old&&ui.page===2&&ui.expanded!=null) $('.expanded')?.scrollIntoView({block:'center'});
    } catch {problem();}
}
let review,preferred=0;
function languagePicker(dialog=false){
    const choice=select(t('settings.language'),[[0,t('settings.system')],...I18n.names.map((name,i)=>[i+1,name])],preferred,v=>{
        preferred=Number(v);
        I18n.use(editor&&!preferred?editor.snapshot.system:I18n.resolve(preferred,navigator.languages));
        const dlg=document.querySelector('dialog[open]'),scroll=dlg?.scrollTop;
        render(capture());
        if(dialog&&dlg){dlg.retranslate?.();dlg.scrollTop=scroll;dlg.querySelector('.language')?.focus({preventScroll:true});}
        if(editor&&!editor.snapshot.restricted)editor.setLocale(preferred);
    },'language');
    choice.title=t('settings.language');return choice;
}
function goReview(estimates=true){
    go(2,{filter:estimates?'estimated':'all',game:null,subset:null,short:0,onlyReady:false,start:'',end:'',recordPage:1,expanded:null});
}
function start(){
    try{
        if(attach) editor=attach({el,button,box,span,endpointText,offsetText,showRecords,refresh,
            languagePicker,finish(){ended=true;review.clear();editor=null;historyStack=[];ui.page=0;ui.expanded=null;render();},clear(){review?.clear();data=null;keys=[];historyStack=[];ui={};photo?.close();photo=null;imageToken++;}});
        data=check(editor?editor.snapshot.data:JSON.parse($('#snapshot').textContent));
        preferred=data.locale||0;
        I18n.use(editor&&!preferred?editor.snapshot.system:I18n.resolve(preferred,navigator.languages));
        review=reviewControls({el,box,button,span,details,select,checkBox,endpointText,offsetText,duration,
            dates:d=>{
                const days=d.sessions.flatMap(s=>[current(s).start,current(s).end].map(localDay)).filter(n=>n!==null).sort((a,b)=>a-b);
                return days.length?isoDay(days[0])+' – '+isoDay(days.at(-1)):t('review.unknown');
            },
            showRecords,getData:()=>data,getEditor:()=>editor,focusBatch,openCalendar:d=>daysRoute(d,'day',keys,'timeline'),goReview,render:()=>render(capture()),languagePicker});
        cut=dayAt(data.cutoff,data.offset??0);keys=data.games.map((_,i)=>i);
        ui={page:0,week:monday(cut),heat:'rolling',anchor:cut,level:'month',style:'grid',selection:keys,
            game:null,expanded:null,recordPage:1,order:'new',filter:'all',start:'',end:'',short:0};
        if(location.hash==='#pending'){ui.page=2;ui.filter='pending';}
        startTheme();restore=restoreAppearance();
        document.addEventListener('keydown',e=>{if(e.key==='Escape'&&!e.isComposing&&!$('dialog[open]')&&historyStack.length)back();});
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
function hero(label,us,meta){
    const text=duration(us),sep=text.indexOf(' ');
    return box('card hero',box('art',el('i',''),el('i',''),el('i',''),el('i','')),
        box('row',icon('clock'),label),
        box('value',span('large',sep<0?text:text.slice(0,sep)),sep<0?'':text.slice(sep)),
        box('meta',meta));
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
    content.append(list,box('totals',
        box('row',tr('ui.SumAcrossGames'),span('push',duration(q.sum))),
        box('row',tr('ui.OverlapsRemoved'),span('push',q.duplicate?'− '+duration(q.duplicate):tr('ui.None'))),
        box('row',tr('ui.TimeWithoutOverlaps'),span('push',duration(q.total)))));
    return content;
}
function legend(keys){
    return box('row wrap legend',keys.map(i=>gameLabel(i)));
}
function rangeParts(q,d){
    const pieces=q.parts.filter(p=>p.d===d).map(p=>({...p,kind:'Formal'}));
    for(const id of q.candidates){
        const s=data.sessions[id];
        if(s.counted)continue;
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
        const hint=[data.games[p.game].name,isoDay(d),date(p.a,p.offset).slice(11,19),labels[p.kind],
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
        const link=button(dayOf(d)+tr('ui.Label63')+weekday(d),()=>daysRoute(d,'day',selection),'day-link',isoDay(d));
        link.disabled=d>cut;
        const us=q.days.get(d);
        const zero=!us&&[...q.ids].some(i=>localDay(current(data.sessions[i]).start)===d);
        const time=d>cut?tr('ui.Future'):us?duration(us,true):zero?'0:00':'—';
        board.append(box('time-row',link,lane(parts,d),el('strong','',time)));
    }
    const shown=week?selection.filter(i=>[...q.candidates].some(id=>data.sessions[id].game===i)):selection;
    return box('card times',box('row',title(week?tr('ui.DailyActivity'):tr('ui.DailyTimeline')),week?button([tr('ui.Calendar'),icon('right')],()=>daysRoute(Math.min(cut,to),'month'),'link'):null),board,legend(shown));
}
function heatLevel(t){return !t?0:t<H?1:t<2n*H?2:t<4n*H?3:4;}
function heatmap(){
    const rolling=ui.heat==='rolling';
    const from=rolling?cut-364:yearStart(Number(ui.heat));
    const to=rolling?cut:yearStart(Number(ui.heat)+1)-1;
    const q=query(null,from,to),first=monday(from),oldest=origins();
    const options=[['rolling',tr('ui.Last365Days')]];
    for(let y=yearOf(cut);y>=yearOf(origins());y--)options.push([y,I18n.index===2?String(y):y+tr('ui.year')]);
    const header=box('row wrap',title(tr('ui.Activity')+q.days.size+tr('ui.days')),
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
    const groups={};let live=0n;
    for(const id of q.candidates){
        const s=data.sessions[id];if(s.counted)continue;
        const name=excludedRecord(s)?'Excluded':s.state;
        if(name==='Provisional') {
            Stats.split(s,(a,b,d)=>{if(d!==null&&d>=from&&d<=to)live+=b-a;});
        }
        groups[name]=(groups[name]||0)+1;
    }
    if(!Object.keys(groups).length)return null;
    return box('card exceptions row wrap',Object.entries(groups).map(([name,n])=>name==='Provisional'?
        span('row',icon('clock'),tr('ui.ProvisionalLabel82')+(live?duration(live):tr('ui.Unallocated'))):span('warn',n+tr('ui.sessions')+labels[name])),
        span('sub',tr('ui.AllUncounted')),button([tr('ui.ViewDetails'),icon('right')],()=>go(2,{game:null,subset:null,start:isoDay(from),end:isoDay(to),filter:'uncounted',recordPage:1,expanded:null,short:0}),'link push'));
}
function overview(view,tools,total){
    if(!ended)review.wizard(view,total);
    else view.append(box('card row wrap',t('wizard.left'),span('guide-total',t('ui.CombinedTotal')+' '+duration(total.total)),
        span('sub',t('review.remaining')+' '+data.sessions.filter(s=>s.eligibility==='ready').length),button(t('wizard.title'),()=>goReview(),'link')));
    weekPicker(tools);
    const from=ui.week,to=from+6,q=query(null,from,to),anchor=Math.min(cut,to);
    const empty=!q.ids.size;
    const meta=q.days.size+tr('ui.activeDays')+q.ids.size+tr('ui.countedSessions');
    const latest=latestDay(total),gaps=review.allocation(total);
    const lifetime=total.total>0n&&latest===null;
    const label=ui.week===monday(cut)?tr('ui.ThisWeekWithoutOverlaps'):t('calendar.week');
    view.append(lifetime?hero(t('calendar.total'),total.total,total.ids.size+tr('ui.countedSessions')+' · '+t('calendar.emptyWeek')):
        hero(label,empty?null:q.total,empty?(q.candidates.size&&!total.ids.size?tr('ui.OnlyUncountedSessions'):t('calendar.emptyWeek')):meta));
    if(gaps||(!q.days.size&&latest!==null)){
        const panel=box('card stack calendar-status');
        if(!lifetime)panel.append(box('row wrap',t('calendar.total')+' '+duration(total.total),
            !q.days.size&&latest!==null?button(t('calendar.recent')+' · '+isoDay(latest),()=>change(activityRange(latest),true),'link recent-week'):null));
        if(gaps)panel.append(gaps);
        view.append(panel);
    }
    view.append(box('overview-grid',times(q,from,to,keys,true),rank(q,anchor)),heatmap());
    const status=summary(q,from,to);if(status)view.append(status);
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
    const sidebar=box('card games stack',box('row',title(tr('ui.Game')),span('sub',tr('ui.Selected')+ui.selection.length+' / '+keys.length)),
        el('label','row',master,tr('ui.AllGames')));
    for(const i of keys){
        const active=ui.selection.includes(i);
        const toggle=checkBox(data.games[i].name,active,checked=>change({selection:checked?[...ui.selection,i].sort((a,b)=>a-b):ui.selection.filter(k=>k!==i)}));
        const independent=query([i],from,to);
        const one=button(tr('ui.Only'),()=>change({selection:[i]}),'link',tr('ui.ShowOnly')+data.games[i].name);
        sidebar.append(box('choose',el('label','row',toggle,box('choice',gameLabel(i),span('sub',independent.ids.size?duration(independent.total):'—'))),one));
    }
    sidebar.append(box('sub guide',tr('ui.EachGameIsShownSeparatelyTotalsRem')));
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
    return details(tr('ui.UsualTime')+desc+(best?' · '+q.hits[q.preference/2]+'/'+q.days.size+tr('ui.days'):''),
        box('sub',q.days.size+tr('ui.activeDaysOver')+q.weeks+tr('ui.weeksASlotEarnsAVoteFor30MinutesAD')+q.lead+tr('ui.daysMinimum')+q.threshold+tr('ui.daysLabel110')),
        box('votes',q.hits.map((n,i)=>box('sub',pad(i*2)+'–'+pad(i*2+2)+tr('ui.hLabel111')+n+'/'+q.days.size+tr('ui.daysLabel112')+q.support[i]+(I18n.index===2?' weeks':tr('ui.Week'))))));
}
function analysis(q,game){
    const peak=q.peak;
    return box('card stack',box('row wrap',gameLabel(game),button(tr('ui.GameLibrary'),()=>showRecords(game),'link')),
        habit(q),peak===null?tr('ui.NoCountedActiveDays'):button(tr('ui.LongestDay')+isoDay(peak)+' · '+duration(q.days.get(peak)),()=>daysRoute(peak,'day',[game]),'link'));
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
        const label=d>cut?tr('ui.Future'):us?duration(us,true):zero?'0:00':'—';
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
        const name=button(m+tr('ui.month'),goMonth,'link');name.disabled=b.disabled;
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
        box('row wrap',span('sub',tr('ui.Daily00002400')),span('push'),legend(ui.selection)));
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
    for(const game of ui.selection)chart.append(gameLabel(game),lane(parts.filter(p=>p.game===game),d,frame));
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
        chart.append(span('',tr('ui.CombinedTimeline')),track);
        const overlap=details(tr('ui.OverlapsConcurrent')+duration(q.overlap)+tr('ui.DuplicatedTime')+duration(q.duplicate),
            ...q.intervals.filter(p=>p.games.length>1).map(p=>box('sub',p.games.map(i=>data.games[i].name).join('、')+'　'+
                date(p.a,p.offset??0).slice(11,19)+' – '+date(p.b,p.offset??0).slice(11,19)+' '+offsetText(p.offset)+tr('ui.Overlap')+duration(p.extra))));
        board.append(overlap);
    }
    board.append(box('chart-scroll',chart),title(tr('ui.SessionsThatDay')));
    if(!q.candidates.size)board.append(box('sub',tr('ui.NoSessionsWithAKnownDate')));
    for(const id of q.candidates){
        const s=data.sessions[id];
        const t=q.parts.filter(p=>p.id===id).reduce((sum,p)=>sum+p.b-p.a,0n);
        const point=v=>v?.local?.slice(0,19).replace('T',' ')??(v?.utc?stamp(v.utc,v.offset):tr('ui.Unknown'));
        board.append(details(data.games[s.game].name+' · '+stateLabel(s)+tr('ui.OnThisDay')+(s.counted?duration(t):tr('ui.Uncounted')),
            box('',point(current(s).start)+' – '+point(current(s).end)),
            box('row',tr('ui.FullDuration')+duration(s.span?BigInt(s.span[1])-BigInt(s.span[0]):null),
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
    const q=query(ui.selection,from,to);
    const metric=(label,value)=>box('metric',span('sub',label),el('strong','',value));
    const summaryBox=box('card summary-box',box('metrics',
        metric(tr('ui.Playtime'),q.ids.size?duration(q.total):'—'),metric(tr('ui.ActiveDays'),q.days.size+tr('ui.days')),
        metric(tr('ui.CountedSessions'),q.ids.size+tr('ui.sessions')),metric(tr('ui.AveragePerActiveDay'),q.average===null?'—':duration(q.average))),
        box('row wrap',span('sub',q.duplicate?tr('ui.ConcurrentTimeRemoved')+duration(q.duplicate):tr('ui.NoConcurrentPlay')),
            button([tr('ui.ViewSessions'),icon('right')],()=>go(2,{game:ui.selection.length===1?ui.selection[0]:null,
                subset:ui.selection.length===keys.length?null:ui.selection,start:isoDay(from),end:isoDay(to),
                recordPage:1,filter:'all',short:0,expanded:null}),'link push')));
    right.append(summaryBox);
    const gaps=review.allocation(total);
    if(gaps)summaryBox.append(gaps);
    const last=latestDay(total);
    if(!q.days.size&&last!==null)summaryBox.append(button(t('calendar.recentDay')+' · '+isoDay(last),()=>daysRoute(last,'day',ui.selection,'timeline'),'link recent-day'));
    if(ui.selection.length===1)right.append(analysis(q,ui.selection[0]));
    right.append(ui.level==='year'?yearGrid(yearOf(ui.anchor),q):ui.level==='month'?monthPanel(q):dayPanel(q));
}
function endpointText(p,exact=false){
    if(!p)return tr('ui.Unknown');
    const s=p.local|| (p.utc!==null?date(p.utc,p.offset??0):null);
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
function archiveNav(){
    const side=box('card archive-nav',box('row',title(tr('ui.GameLibrary')),span('sub',keys.length+tr('ui.games'))));
    const counts=data.games.map(()=>0);
    data.sessions.forEach(s=>counts[s.game]++);
    for(const i of [null,...keys]){
        const name=i===null?tr('ui.AllGames'):data.games[i].name;
        const b=button([badge(i),box('stack',el('strong','',name),span('sub',(i===null?data.sessions.length:counts[i])+tr('ui.sessions')))],
            ()=>change({game:i,subset:null,expanded:null,recordPage:1,start:'',end:'',filter:'all',short:0},true),'archive-item',name);
        b.setAttribute('aria-pressed',ui.game===i&&!ui.subset);side.append(b);
    }
    side.append(box('sub guide',tr('ui.LifetimeStatisticsDateFiltersApply')));return side;
}
function profile(q){
    const game=ui.game,selected=recordKeys();
    const label=game!==null?data.games[game].name:ui.subset?tr('ui.SelectedGames')+selected.length+tr('ui.gamesCombined'):tr('ui.AllGamesCombined');
    const metric=(label,value,caption)=>box('metric',span('sub',label),el('strong','',value),span('sub',caption));
    const at=id=>id===undefined?tr('ui.Unknown'):endpointText(current(data.sessions[id]).start);
    const longest=q.longestId===null?null:current(data.sessions[q.longestId]);
    return box('card stack profile',
        box('row wrap',badge(game),box('identity',title(label),span('sub',tr('ui.HistoryLocallyAvailableRecords'))),
            button([tr('ui.AnalyzeInCalendar'),icon('right')],()=>daysRoute(latestDay(q)??ui.anchor,'month',selected),'link push')),
        box('metrics',metric(tr('ui.TotalPlaytime'),q.ids.size?duration(q.total):tr('ui.Unknown'),tr('ui.CountedSessionsOnly')),
            metric(tr('ui.TotalSessions'),q.candidates.size+tr('ui.sessions'),tr('ui.CountedLabel155')+q.ids.size+tr('ui.sessions')),
            metric(tr('ui.DaysPlayed'),q.days.size+tr('ui.days'),tr('ui.ByLocalDay')),
            metric(tr('ui.CurrentStreak'),data.offset===null?tr('ui.CutoffDateUnknown'):q.streak+tr('ui.days'),tr('ui.LongestStreak')+q.longest+tr('ui.days'))),
        box('extremes',box('',span('sub',tr('ui.FirstRecordedStart')),box('',at(q.first))),
            box('',span('sub',tr('ui.LatestStart')),box('',at(q.latest)))),
        box('row wrap',span('sub',tr('ui.LongestSession')),el('strong','',duration(q.longestDuration)),
            longest?endpointText(longest.start)+tr('ui.to')+endpointText(longest.end):''),
        habit(q),review.allocation(q),q.conflict?span('warn',t('review.conflict')+' · '+duration(q.conflict)):null);
}


function historyValues(v){
    return box('sub',endpointText(v.start,true)+tr('ui.to')+endpointText(v.end,true),
        box('',[null,tr('ui.Complete'),tr('ui.StartMissing'),tr('ui.EndMissing'),tr('ui.Conflict')][v.completeness]+' · '+endReasons[v.ending]+' · '+(v.excluded?tr('ui.Excluded'):tr('ui.NotExcluded'))));
}
function versions(s){
    const list=details(tr('ui.RevisionHistory'));
    s.versions.forEach((v,n)=>{
        const section=box('revision stack',el('strong','','V'+n+' · '+actions[v.action??0]+(n===s.versions.length-1?tr('ui.Current'):'')));
        if(n){
            section.append(box('sub',date(v.modified,0).replace('T',' ').slice(0,19)+' UTC'),
                tr('ui.Before'),historyValues(s.versions[n-1]),tr('ui.After'));
        }
        section.append(historyValues(v));
        if(n)section.append(box('reason',tr('ui.Reason')+(v.reason??tr('ui.NotProvided'))));
        list.append(section);
    });
    return list;
}
function inspectSession(s,id){
    const v=current(s),d=localDay(v.start);
    const status=s.counted?tr('ui.IncludedInTotals'):stateLabel(s)+tr('ui.UncountedLabel188');
    const explanation=box('expanded stack',
        box('',s.state==='MissingEnd'?tr('ui.TheStartIsKnownButTheEndIsMissingN'):status),
        box('sub',tr('ui.OriginalAssessment')+endReasons[(s.versions[0]||v).ending]+' · '+[tr('ui.Unknown'),tr('ui.Suspected'),tr('ui.Confirmed')][(s.versions[0]||v).confidence],
            data.games[s.game].excluded?tr('ui.GameExcluded'):v.excluded?tr('ui.SessionExcluded'):'',s.candidate?tr('ui.CandidateNotApplied'):''),
        v.action?box('reason',tr('ui.CurrentReason')+(v.reason??tr('ui.NotProvided'))):null);
    const more=details(tr('ui.TimesAndEvidence'));
    for(const [name,p] of [[tr('ui.Start'),v.start],[tr('ui.End'),v.end],[tr('ui.LastReliableTime'),v.last]]){
        more.append(box('sub',name+'　'+endpointText(p,true),p?' · '+[tr('ui.Unknown'),tr('ui.Observed'),tr('ui.Recovered'),tr('ui.Estimated'),tr('ui.UserConfirmed')][p.source]+' · '+['',tr('ui.Seconds'),tr('ui.Milliseconds'),tr('ui.Microseconds')][p.precision]+(p.utc===null?tr('ui.UTCUnknown'):''):''));
    }
    more.append(historyValues(v));
    explanation.append(more,box('row wrap',span('sub',review.why(s)+' '+review.badge(s)),review.single(id)));
    if(s.versions.length>1)explanation.append(versions(s));
    const today=button([tr('ui.ViewDay'),icon('right')],()=>daysRoute(d,'day',recordKeys()),'link');
    const analyzeOne=button([tr('ui.AnalyzeGame'),icon('right')],()=>go(1,{anchor:d,wantedDay:dayOf(d),level:'month',selection:[s.game],style:'timeline',highlight:id}),'link');
    if(d===null){
        today.disabled=true;analyzeOne.disabled=true;
        explanation.append(box('sub',tr('ui.StartDateUnavailableCheckTheFullHi')));
    }
    explanation.append(box('row wrap',today,analyzeOne,editor?(editor.snapshot.restricted?null:editor.session(id,s,v)):details(tr('ui.HowToEdit'),tr('ui.ReadOnlyReportUseTheTrayEditorOrDa'))));
    return explanation;
}
function recordRows(q){
    const from=ui.start?parseDay(ui.start):null,to=ui.end?parseDay(ui.end):null;
    const base=ui.filter!=='estimated'&&(from!==null||to!==null)?query(recordKeys(),from,to):q;
    const records=[...base.candidates].filter(i=>{
        const s=data.sessions[i],excluded=excludedRecord(s);
        const v=current(s),d=localDay(v.start??v.end);
        const estimated=!excluded&&s.state==='Estimated'&&(!ui.onlyReady||review.eligible(i))&&
            (from===null||d!==null&&d>=from)&&(to===null||d!==null&&d<=to);
        return {all:true,counted:s.counted,uncounted:!s.counted,excluded,estimated,
            pending:!s.counted&&!excluded&&!['Provisional','Estimated'].includes(s.state),
            live:s.state==='Provisional',revised:s.versions.length>1}[ui.filter];
    });
    const visible=records.filter(i=>!Stats.short(data.sessions[i],ui.short));
    const start=i=>current(data.sessions[i]).start;
    visible.sort((a,b)=>{
        const x=start(a),y=start(b);
        if(!x||!y)return x?-1:y?1:a-b;
        let order;
        if(x.utc!=null&&y.utc!=null) order=BigInt(x.utc)<BigInt(y.utc)?-1:BigInt(x.utc)>BigInt(y.utc)?1:0;
        else order=(x.local||'').localeCompare(y.local||'','en')||(x.offset??0)-(y.offset??0);
        return (ui.order==='new'?-order:order)||a-b;
    });
    return {visible,hidden:records.length-visible.length};
}
function sessionRow(id){
    const s=data.sessions[id],v=current(s);
    const d=localDay(v.start),open=ui.expanded===id;
    const end=endpointText(v.end);
    const from=endpointText(v.start);
    const dates=box('when',d===null?null:box('',isoDay(d)),d===null?from:from.slice(11),' – ',
        d!==null&&localDay(v.end)===d?end.slice(11):end);
    const row=button([
        box('',gameLabel(s.game),s.versions.length>1?span('revision-tag',tr('ui.RevisedV')+(s.versions.length-1)):null),
        dates,span('',duration(wholeDuration(s),true)),span(s.counted?'':'warn',stateLabel(s)),span('',open?'⌃':'⌄')
    ],()=>change({expanded:open?null:id}),'session-grid session-toggle');
    row.dataset.row=String(id);row.setAttribute('aria-expanded',String(open));
    return box('session',ui.filter==='estimated'?review.row(id):null,row,open?inspectSession(s,id):null);
}
function dateControl(key,label){
    const input=el('input','');input.type='date';input.setAttribute('aria-label',label);
    input.value=ui[key];input.onchange=()=>change({[key]:input.value,recordPage:1,expanded:null});
    return input;
}
function records(view){
    const q=Stats.archive(data,recordKeys());
    const {visible,hidden}=recordRows(q);
    const pages=Math.max(1,Math.ceil(visible.length/6));
    if(ui.expanded!==null&&visible.includes(ui.expanded))ui.recordPage=Math.floor(visible.indexOf(ui.expanded)/6)+1;
    ui.recordPage=Math.min(pages,Math.max(1,ui.recordPage));
    const page=n=>change({recordPage:n,expanded:null});
    const previous=button(tr('ui.PreviousPage'),()=>page(ui.recordPage-1),'field'),next=button(tr('ui.NextPage'),()=>page(ui.recordPage+1),'field');
    previous.disabled=ui.recordPage===1;next.disabled=ui.recordPage===pages;
    const start=(ui.recordPage-1)*6;
    const right=box('stack',profile(q));
    if(editor&&!editor.snapshot.restricted&&ui.game!==null)right.firstChild.append(editor.game(ui.game));
    if(data.suggestions)right.append(box('sub',tr('ui.PendingSuggestionsLabel215')+data.suggestions+tr('ui.EffectiveRecordsAreUnchanged')));
    const filter=select(tr('ui.SessionStatus'),[['all',tr('ui.AllStatuses')],['counted',tr('ui.Counted')],['uncounted',tr('ui.Uncounted')],['pending',tr('ui.NeedsReview')],['estimated',t('state.estimated')+' · '+[...q.candidates].filter(i=>data.sessions[i].state==='Estimated'&&!excludedRecord(data.sessions[i])).length],['live',tr('ui.Provisional')],['excluded',tr('ui.Excluded')],['revised',tr('ui.Revised')]],ui.filter,filter=>change({filter,recordPage:1,expanded:null}));
    const order=select(tr('ui.Sort'),[['new',tr('ui.NewestFirst')],['old',tr('ui.OldestFirst')]],ui.order,order=>change({order,recordPage:1,expanded:null}));
    const control=details(tr('ui.DatesAndShortSessions'),box('row wrap',dateControl('start',tr('ui.StartDate')),tr('ui.toLabel225'),dateControl('end',tr('ui.EndDate')),
        select(tr('ui.HideShortSessions'),[[0,tr('ui.AllDurations')],[5,tr('ui.HideUnder5Seconds')],[60,tr('ui.HideUnder1Minute')],[300,tr('ui.HideUnder5Minutes')]],ui.short,v=>change({short:Number(v),recordPage:1,expanded:null}))));
    control.open=ui.dateOpen===true;control.ontoggle=()=>{if(control.isConnected)ui.dateOpen=control.open;};
    const clear=button(tr('ui.Clear'),()=>change({short:0,start:'',end:'',recordPage:1,filter:'all',expanded:null}),'link');
    const range=ui.start||ui.end?(ui.start||tr('ui.Any'))+' – '+(ui.end||tr('ui.Any')):tr('ui.AllDates');
    right.append(box('row wrap',title(tr('ui.SessionList')),box('row push',filter,order)),
        box('row wrap sub',span('',range),span('',visible.length+tr('ui.records')),hidden?span('',tr('ui.Hidden')+hidden+tr('ui.sessions')):null,control,clear));
    if(ui.filter==='estimated'){
        right.append(el('label','row',checkBox(t('ready'),!!ui.onlyReady,v=>change({onlyReady:v,recordPage:1,expanded:null})),t('ready')),
            span('sub',t('scope.date')+' · '+t('review.unknown')+' '+visible.filter(i=>localDay(current(data.sessions[i]).start)===null).length));
        if(!editor)right.append(details(t('wizard.openHelp'),t('review.help')));
    }
    if(data.batches.length)right.append(review.history());
    if(editor&&ui.filter==='estimated')right.append(review.controls(visible,visible.slice(start,start+6),ui.game,ui.short));
    if(!visible.length)right.append(box('card',tr('ui.NoMatches')));
    else right.append(box('card record-list',
        box('session-grid sub',[tr('ui.Game'),tr('ui.LocalStartAndEnd'),tr('ui.DurationLabel240'),tr('ui.Status'),''].map(t=>span('',t))),
        visible.slice(start,start+6).map(sessionRow),
        box('row pager',previous,ui.recordPage+' / '+pages,next)));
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
const canPersist=()=>!ended&&!editor?.locked&&!editor?.snapshot?.restricted;
function wallStatus(key){
    wallState=key;
    const out=$('.wall-status');
    if(out){out.value=t(key);out.dataset.state=key;}
}
function changePhoto(bitmap){
    photo?.close();photo=bitmap;paint();
}
function saveAppearance(image){
    if(!canPersist()||trial){wallStatus('ui.ImageAppliedToThisPageOnly');return;}
    const settings={blur:prefs.blur,opacity:prefs.panel,image},e=editor,id=++sequence;
    wallStatus(image?'wall.saving':'wall.pending');
    writing=writing.then(async()=>{
        if(e?.locked)return;
        try{
            await Wallpaper.access(e,settings);
            if(id===sequence)wallStatus(image?'wall.saved':image===null?'wall.cleared':'wall.material');
        }catch{if(id===sequence)wallStatus(image===null?'wall.clearFailed':'wall.failed');}
    });
}
async function restoreAppearance(){
    if(!canPersist())return;
    const token=imageToken;
    root.classList.add('restoring');
    try{
        const settings=await Wallpaper.access(editor);
        if(!settings||imageToken!==token)return;
        const {image,blur,opacity}=settings;
        if(!Number.isInteger(blur)||blur<0||blur>40||!Number.isInteger(opacity)||opacity<45||opacity>95)throw Error();
        const bitmap=image?await Wallpaper.decode(image):null;
        if(imageToken!==token){bitmap?.close();return;}
        prefs.blur=blur;prefs.panel=opacity;
        changePhoto(bitmap);applyTheme();
        if(ui.page===3)render(capture());
    }catch{if(imageToken===token)wallStatus('wall.loadingFailed');}
    finally{root.classList.remove('restoring');}
}
function builtIn(reset=false){
    imageToken++;sequence++;trial=false;
    if(reset)prefs={...defaults};
    changePhoto(null);applyTheme();saveAppearance(null);render(capture());
}
let decoding=Promise.resolve();
function chooseImage(file){
    if(!file)return;
    const token=imageToken,temporary=trial;
    // Decode in selection order. A later invalid selection retains the last valid choice.
    decoding=decoding.then(async()=>{
        let bitmap;
        try{
            if(!file.size||file.size>16*1024*1024)throw Error();
            const [w,h]=imageSize(new Uint8Array(await file.arrayBuffer()));
            if(!w||!h||w*h>16000000||w>8192||h>8192)throw Error();
            bitmap=await createImageBitmap(file,{imageOrientation:'from-image'});
            if(bitmap.width*bitmap.height!==w*h)throw Error();
            const bytes=await Wallpaper.raster(bitmap);
            await restore;
            if(imageToken!==token)return;
            const reduced=await Wallpaper.decode(bytes);
            if(imageToken!==token){reduced.close();return;}
            changePhoto(reduced);
            if(temporary){sequence++;wallStatus('ui.ImageAppliedToThisPageOnly');}
            else saveAppearance(bytes);
        }catch{
            if(imageToken===token){sequence++;wallStatus('ui.UnreadableOrOversizedImagePrevious');}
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
function appearance(view,tools){
    const reset=()=>builtIn(true);
    view.append(box('card row wrap',t('settings.language'),languagePicker(),span('sub',editor&&!editor.snapshot.restricted?t('mode.local'):t('settings.pageOnly'))));
    view.append(box('card row wrap',button(t('wizard.title'),()=>goReview(),'field'),editor?null:details(t('wizard.openHelp'),t('review.help'))));
    tools.append(button(tr('ui.RestoreDefaults'),reset,'field'));
    function adjust(key,v){prefs[key]=v;applyTheme();}
    function slider(key,name,min,max,unit){
        const e=el('input','');e.type='range';e.min=min;e.max=max;e.value=prefs[key];
        e.setAttribute('aria-label',name);
        const output=el('output','',e.value+unit);
        e.oninput=()=>{adjust(key,Number(e.value));output.value=e.value+unit;};
        if(key!=='glow')e.onchange=()=>{imageToken++;saveAppearance();};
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
        const b=button([canvas,label,span('sub',color)],()=>choose(color),'swatch',label);
        b.setAttribute('aria-pressed',color===prefs.accent);
        swatches.append(b);
    }
    accent.oninput=()=>choose(accent.value.toUpperCase());
    const themes=segments(tr('ui.Theme'),[['system',tr('ui.UseSystem')],['light',tr('ui.Light')],['dark',tr('ui.Dark')]],prefs.theme,v=>{
        adjust('theme',v);render(capture());
    });
    view.append(box('card stack',box('row wrap',title(tr('ui.ThemeAndAccent')),themes),swatches,
        box('row wrap',tr('ui.CustomColor'),accent,code,span('sub push',tr('ui.ThemeAndAccentApplyToThisPageOnly')))));
    const status=el('output','sub wall-status',t(wallState||(photo?'ui.CustomBackground':'ui.BuiltInBackground')));
    status.dataset.state=wallState;
    const temporary=checkBox(t('wall.try'),trial||!canPersist(),v=>{trial=v;});
    temporary.className='trial';temporary.disabled=!canPersist();
    const file=el('input','');file.type='file';file.hidden=true;file.accept='image/png,image/jpeg';
    file.onchange=()=>{chooseImage(file.files[0]);file.value='';};
    const background=box('card stack material',title(tr('ui.BackgroundAndMaterials')),
        span('sub',t(canPersist()?editor?'wall.local':'wall.browser':'settings.pageOnly')),
        el('label','row',temporary,t('wall.try')),box('row wrap',file,
        button(tr('ui.ChooseLocalImage'),()=>file.click(),'field'),
        button(tr('ui.RestoreBuiltInBackground'),()=>builtIn(),'field')),
        status,span('sub',tr('ui.StillPNGOrJPEGUpTo16MiB16Megapixel')),
        slider('blur',tr('ui.BackgroundBlur'),0,40,' px'),slider('panel',tr('ui.PanelOpacity'),45,95,'%'));
    const motion=checkBox(tr('ui.EnableMotion'),prefs.motion,v=>{adjust('motion',v);render(capture());});
    const parallax=checkBox(tr('ui.SubtleParallax'),prefs.parallax,v=>adjust('parallax',v));
    parallax.disabled=!animated();
    const light=box('card stack material',title(tr('ui.LightingAndText')),
        el('label','row',tr('ui.TextBackdrop'),select(tr('ui.TextBackdrop'),[['auto',tr('ui.Automatic')],['extra',tr('ui.Stronger')],['off',tr('ui.Off')]],prefs.shield,v=>adjust('shield',v),'push')),
        slider('glow',tr('ui.PointerGlow'),0,100,'%'),
        box('row wrap',el('label','row',motion,tr('ui.EnableMotion')),el('label','row',parallax,tr('ui.SubtleParallax'))),
        span('sub',animated()?tr('ui.MoveThePointerNearCardEdgesToSeeLi'):(reduce.matches?tr('ui.SystemMotionIsReduced'):tr('ui.MotionDisabled'))+tr('ui.GlowAndParallaxPaused')));
    view.append(box('materials',background,light));
}
start();
}
