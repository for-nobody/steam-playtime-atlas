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
const weekday=d=>'一二三四五六日'[d-monday(d)];
const dayText=d=>monthOf(d)+' 月 '+dayOf(d)+' 日';
const offsetText=m=>m==null?'UTC':'UTC'+(m<0?'−':'+')+pad(Math.floor(Math.abs(m)/60))+':'+pad(Math.abs(m)%60);
const stamp=(value,offset=0)=>date(value,offset??0).slice(0,16).replace('T',' ')+' '+offsetText(offset);
const duration=(us,compact=false)=>{
    if(us==null) return '未知';
    if(!us) return compact?'0:00':'0 秒';
    if(us<M) return (Number(us)/1000000)+' 秒';
    const min=(us+M/2n)/M, h=min/60n, m=min%60n;
    return compact?h+':'+pad(m):[h?h+' 小时':'',m?m+' 分':''].filter(Boolean).join(' ');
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
const labels={Formal:'已计入',Estimated:'估算',MissingStart:'缺少开始',MissingEnd:'待确认',Unreliable:'时间不可信',Conflict:'时间冲突',UtcUnresolved:'UTC 未确定',Pending:'待核对',Provisional:'暂计'};
const coverage={Unknown:'覆盖未知',Unavailable:'来源不可用',Partial:'部分来源',Complete:'本次来源完整'};
const pages=['概览','活动日历','场次记录','外观'];
const appIcons=['home','calendar','list','palette'];
let data,cut,keys,ui,historyStack=[],collapsed=false;
const tone=i=>['#64affb','#ba99fc','#50d7bc','#f7bf73','#f68ca5'][i] || 'hsl('+(i*137%360)+' 65% 65%)';
function dot(i){const e=span('dot');e.style.backgroundColor=tone(i);return e;}
const gameLabel=i=>span('game-name',dot(i),data.games[i].name);
const stateLabel=s=>data.games[s.game].excluded||current(s).excluded?'已排除':labels[s.state];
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
    main.replaceChildren(box('card','快照不可用，请从本机重新生成。'));
}
function render(old=null,reverse=false) {
    if(editor?.locked)return;
    try {
        const lastMark=$('[aria-current=page]')?.getBoundingClientRect();
        const nav=el('nav','');
        pages.forEach((p,i)=>{
            const b=button([icon(appIcons[i]),span('',p)],()=>{if(ui.page!==i)go(i);},'nav-item',p);
            if(ui.page===i)b.setAttribute('aria-current','page');nav.append(b);
        });
        const menu=button(icon('menu'),()=>{collapsed=!collapsed;document.body.classList.toggle('collapsed',collapsed);},'menu','折叠导航');
        const logo=span('logo',...Array.from({length:3},()=>el('i','')));
        header.replaceChildren(box('brand',menu,logo,el('strong','','Playtime Atlas'),span('privacy',icon('eye'),editor?'本机编辑 · 私人记录':'私人快照 · 未加密')),nav);
        if(lastMark && animated()){
            const tab=$('[aria-current=page]'), next=tab.getBoundingClientRect();
            tab.animate([{transform:'translate('+(lastMark.x-next.x)+'px,'+(lastMark.y-next.y)+'px)'},{transform:'translate(0,0)'}],{pseudoElement:'::after',duration:200,easing:'ease-out'});
        }
        schedule();
        const prev=button(icon('back'),back,'icon','后退');prev.disabled=!historyStack.length;
        const tools=box('tools'),heading=box('heading',prev,el('h1','',pages[ui.page]),tools);
        prev.title='返回上一视图';
        main.replaceChildren(heading);
        if(editor)main.append(editor.toolbar);
        if(!data.sessions.length) main.append(box('card','没有记录'));
        const view=box('view'+(reverse?' reverse':''));
        main.append(view);
        [overview,calendar,records,appearance][ui.page](view,tools);
        const total=query(ui.page===1?ui.selection:null);
        if(total.unknown||total.conflict) view.append(box('card warn','仅全历史计入 · 未分日 '+duration(total.unknown)+' · 日期冲突 '+duration(total.conflict)));
        const help=details('如何修改',editor?'展开场次记录，修改后先预览，再确认保存。':'这是只读副本。请从托盘打开本机编辑，或运行 PlaytimeAtlas --dashboard。');
        footer.replaceChildren(box('row wrap',span('',editor?'本机编辑 · 记录当地时间':'只读 · 本机记录 · 记录当地时间'),help,span('push','截至 '+stamp(data.cutoff,data.offset)+' · v'+data.version)),
            box('row wrap',coverage[data.coverage],span('','格式 '+data.format),span('push','生成 '+stamp(data.generated,data.offset))),
            details('同步与覆盖说明',box('','最近提交 '+(data.committed?stamp(data.committed[1])+' · v'+data.committed[0]:'未知')),
                box('','最近完整同步 '+(data.complete?stamp(data.complete[1])+' · v'+data.complete[0]:'未知')),
                box('','待复核来源 '+data.reviews+' · 待处理建议 '+data.suggestions+'。覆盖仅指可读取的本机来源。')));
        const focus=old&&document.querySelectorAll('button,select,input,summary')[old.focus];
        (focus||main).focus({preventScroll:true});
        window.scrollTo(0,old?.scroll||0);
        if(!old && ui.page===1 && ui.highlight!=null) {const target=$('.focus-session');if(target){target.focus({preventScroll:true});target.scrollIntoView({block:'center'});}}
        if(!old&&ui.page===2&&ui.expanded!=null) $('.expanded')?.scrollIntoView({block:'center'});
    } catch {problem();}
}
function start(){
    try{
        if(attach) editor=attach({el,button,box,span,endpointText,offsetText,showRecords,refresh,
            clear(){data=null;keys=[];historyStack=[];ui={};photo=null;imageToken++;}});
        data=check(editor?editor.snapshot.data:JSON.parse($('#snapshot').textContent));
        cut=dayAt(data.cutoff,data.offset??0);keys=data.games.map((_,i)=>i);
        ui={page:0,week:monday(cut),heat:'rolling',anchor:cut,level:'month',style:'grid',selection:keys,
            game:null,expanded:null,recordPage:1,order:'new',filter:'all',start:'',end:'',short:0};
        if(location.hash==='#pending'){ui.page=2;ui.filter='pending';}
        startTheme();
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
function weekText(d){
    const next=d+6;
    const y=yearOf(d)!==yearOf(cut)||yearOf(d)!==yearOf(next);
    return (y?yearOf(d)+' 年 ':'')+monthOf(d)+' 月 '+dayOf(d)+' 日 – '+
        (monthOf(next)!==monthOf(d)?monthOf(next)+' 月 ':'')+dayOf(next)+' 日';
}
function weekPicker(tools){
    const choices=[];
    const first=monday(origins());
    for(let d=monday(cut);d>=Math.max(first-7,monday(cut)-5200*7);d-=7) choices.push([d,weekText(d)]);
    if(!choices.some(([d])=>d===ui.week))choices.push([ui.week,weekText(ui.week)]);
    const next=button('›',()=>change({week:ui.week+7}),'icon','下一周');
    next.disabled=ui.week>=monday(cut);
    tools.append(button('‹',()=>change({week:ui.week-7}),'icon','上一周'),
        select('选择周',choices,ui.week,v=>change({week:Number(v)})),next);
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
    const content=box('card rank',box('row',title('游戏时长'),
        ids.length?button(['游戏分析',icon('right')],()=>analyze(ids[0],anchor),'link'):null));
    const list=box('ranks');
    for(const i of ids) {
        const b=button([box('row',gameLabel(i),el('strong','push',duration(q.byGame[i]))),
            trackBar(i,q.byGame[i],q.byGame[ids[0]])],()=>analyze(i,anchor),'rank-item');
        list.append(b);
    }
    if (!ids.length) list.append('无已计入场次');
    content.append(list,box('totals',
        box('row','各游戏合计',span('push',duration(q.sum))),
        box('row','扣除重叠',span('push',q.duplicate?'− '+duration(q.duplicate):'无')),
        box('row','去重时长',span('push',duration(q.total)))));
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
        }else if(!s.span && stateLabel(s)!=='已排除'){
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
    board.append(box('time-row axis',span('','日期'),box('ticks',['00','06','12','18','24'].map(t=>span('',t))),span('','时长')));
    for(let d=from;d<=to;d++){
        const parts=rangeParts(q,d);
        const link=button(dayOf(d)+' 周'+weekday(d),()=>daysRoute(d,'day',selection),'day-link',isoDay(d));
        link.disabled=d>cut;
        const us=q.days.get(d);
        const zero=!us&&[...q.ids].some(i=>localDay(current(data.sessions[i]).start)===d);
        const time=d>cut?'未来':us?duration(us,true):zero?'0:00':'—';
        board.append(box('time-row',link,lane(parts,d),el('strong','',time)));
    }
    const shown=week?selection.filter(i=>[...q.candidates].some(id=>data.sessions[id].game===i)):selection;
    return box('card times',box('row',title(week?'每日时段':'逐日时间轴'),week?button(['活动日历',icon('right')],()=>daysRoute(Math.min(cut,to),'month'),'link'):null),board,legend(shown));
}
function heatLevel(t){return !t?0:t<H?1:t<2n*H?2:t<4n*H?3:4;}
function heatmap(){
    const rolling=ui.heat==='rolling';
    const from=rolling?cut-364:yearStart(Number(ui.heat));
    const to=rolling?cut:yearStart(Number(ui.heat)+1)-1;
    const q=query(null,from,to),first=monday(from),oldest=origins();
    const options=[['rolling','近 365 天']];
    for(let y=yearOf(cut);y>=yearOf(origins());y--)options.push([y,y+' 年']);
    const header=box('row wrap',title('游戏活动　'+q.days.size+' 天'),
        box('row wrap',select('热力图范围',options,ui.heat,heat=>change({heat})),
        button(['年度日历',icon('right')],()=>daysRoute(Math.min(to,cut),'year'),'link')));
    const grid=box('heat-grid'),wrap=box('heat-scroll',grid);
    const readout=span('sub','每日去重时长');
    readout.setAttribute('aria-live','polite');
    grid.style.setProperty('--weeks',Math.ceil((to-first+1)/7));
    function at(e,c,r){
        e.style.gridColumn=c;e.style.gridRow=r;grid.append(e);
    }
    for(const i of [0,2,4,6])at(span('sub','周'+'一二三四五六日'[i]),1,i+2);
    const zeros=new Set([...q.ids].map(id=>localDay(current(data.sessions[id]).start)));
    for(let d=from;d<=to;d++){
        const col=2+Math.floor((d-first)/7);
        if(d===from || (dayOf(d)===1&&d-from>12&&to-d>8)){
            const m=button(monthOf(d)+'月',()=>daysRoute(d,'month'),'heat-month',isoDay(d).slice(0,7));
            m.disabled=d>cut;
            at(m,col,1);
        }
        const value=q.days.get(d),future=d>cut;
        const desc=future?'未来':value?duration(value):zeros.has(d)?'0 秒':data.coverage!=='Complete'||d<oldest?'无覆盖依据':'无活动';
        const text=isoDay(d)+' 周'+weekday(d)+' · '+desc;
        const cell=button('',()=>daysRoute(d),'tile level'+heatLevel(value),text);
        cell.disabled=future;cell.dataset.day=isoDay(d);cell.dataset.micros=String(value??0n);
        if(!value&&!future&&desc==='无覆盖依据')cell.classList.add('absent');
        if(desc==='0 秒')cell.classList.add('zero');
        cell.onfocus=cell.onmouseenter=()=>{readout.textContent=text;};
        at(cell,col,(d-first)%7+2);
    }
    const scale=box('row scale','少',[0,1,2,3,4].map(i=>span('tile level'+i)),'多');
    scale.title='无活动、少于 1 小时、1 至不足 2 小时、2 至不足 4 小时、至少 4 小时';
    return box('card heat',header,wrap,box('row wrap',readout,details('分档',scale.title),span('push'),scale));
}
function summary(q,from,to){
    const groups={};let live=0n;
    for(const id of q.candidates){
        const s=data.sessions[id];if(s.counted)continue;
        const name=stateLabel(s);
        if(name==='暂计') {
            Stats.split(s,(a,b,d)=>{if(d!==null&&d>=from&&d<=to)live+=b-a;});
        }
        groups[name]=(groups[name]||0)+1;
    }
    if(!Object.keys(groups).length)return null;
    return box('card exceptions row wrap',Object.entries(groups).map(([name,n])=>name==='暂计'?
        span('row',icon('clock'),'暂计 '+(live?duration(live):'未分日')):span('warn',n+' 场'+name)),
        span('sub','均未计入'),button(['查看详情',icon('right')],()=>go(2,{game:null,subset:null,start:isoDay(from),end:isoDay(to),filter:'uncounted',recordPage:1,expanded:null,short:0}),'link push'));
}
function overview(view,tools){
    weekPicker(tools);
    const from=ui.week,to=from+6,q=query(null,from,to),anchor=Math.min(cut,to);
    const empty=!q.ids.size;
    const meta=q.days.size+' 天有记录　·　'+q.ids.size+' 场已计入';
    view.append(hero('本周去重时长',empty?null:q.total,empty?(q.candidates.size?'仅有未计入场次':'本周无可定位记录'):meta),
        box('overview-grid',times(q,from,to,keys,true),rank(q,anchor)),heatmap());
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
    const master=checkBox('全部游戏',all,checked=>change({selection:checked?keys:[]}));
    master.indeterminate=!all&&ui.selection.length>0;
    const sidebar=box('card games stack',box('row',title('游戏'),span('sub','已选 '+ui.selection.length+' / '+keys.length)),
        el('label','row',master,'全部游戏'));
    for(const i of keys){
        const active=ui.selection.includes(i);
        const toggle=checkBox(data.games[i].name,active,checked=>change({selection:checked?[...ui.selection,i].sort((a,b)=>a-b):ui.selection.filter(k=>k!==i)}));
        const independent=query([i],from,to);
        const one=button('只看',()=>change({selection:[i]}),'link','只看 '+data.games[i].name);
        sidebar.append(box('choose',el('label','row',toggle,box('choice',gameLabel(i),span('sub',independent.ids.size?duration(independent.total):'—'))),one));
    }
    sidebar.append(box('sub guide','列表显示各游戏独立时长，右侧按所选游戏去重。'));
    return sidebar;
}
function rangeBar(){
    const d=ui.anchor;
    const crumbs=box('row crumbs');
    const depth=['year','month','day'];
    const text=[yearOf(d)+' 年',monthOf(d)+' 月',dayOf(d)+' 日'];
    const set=level=>change({level},true);
    for(let i=0;i<=depth.indexOf(ui.level);i++){
        if(i)crumbs.append(icon('right'));
        crumbs.append(ui.level===depth[i]?el('strong','',text[i]):button(text[i],()=>set(depth[i]),'link'));
    }
    const step=n=>change({anchor:stepBy(d,ui.level,n),wantedDay:ui.wantedDay||dayOf(d)},true);
    const next=button('›',()=>step(1),'icon','下一周期');
    next.disabled=period(stepBy(d,ui.level,1),ui.level)[0]>cut;
    return box('row wrap',crumbs,box('row push',button('‹',()=>step(-1),'icon','上一周期'),
        segments('日历层级',[['year','年'],['month','月'],['day','日']],ui.level,set),next));
}
function habit(q){
    const best=typeof q.preference==='number'?pad(q.preference)+':00 – '+pad(q.preference+2)+':00':null;
    const desc=best|| (q.preference==='sparse'?'数据过于稀疏，无法统计':'时段分布较分散，暂无明显偏好');
    return details('常用时段　'+desc+(best?' · '+q.hits[q.preference/2]+'/'+q.days.size+' 天':''),
        box('sub',q.days.size+' 活跃日，覆盖 '+q.weeks+' 个自然周。每段每日满 30 分钟记一票。至少 10 日和 3 周，最高票覆盖至少 3 周及三分之一活跃日，领先 '+q.lead+' 天，需至少 '+q.threshold+' 天。'),
        box('votes',q.hits.map((n,i)=>box('sub',pad(i*2)+'–'+pad(i*2+2)+' 时　'+n+'/'+q.days.size+' 天 · '+q.support[i]+' 周'))));
}
function analysis(q,game){
    const peak=q.peak;
    return box('card stack',box('row wrap',gameLabel(game),button('游戏档案',()=>showRecords(game),'link')),
        habit(q),peak===null?'没有正式活跃日':button('最长一天　'+isoDay(peak)+' · '+duration(q.days.get(peak)),()=>daysRoute(peak,'day',[game]),'link'));
}
function monthGrid(year,month,q,mini=false){
    const start=parseDay(year+'-'+pad(month)+'-01'),end=period(start,'month')[1];
    const grid=box(mini?'month-grid mini':'month-grid');
    for(const name of '一二三四五六日')grid.append(span('week-label',mini?name:'周'+name));
    for(let d=monday(start);d<start;d++)grid.append(span('empty'));
    for(let d=start;d<=end;d++){
        const us=q.days.get(d);
        const parts=rangeParts(q,d);
        const zero=!us&&[...q.ids].some(id=>localDay(current(data.sessions[id]).start)===d);
        const label=d>cut?'未来':us?duration(us,true):zero?'0:00':'—';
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
        const b=button([mark,m+'月'],goMonth,'trend-item',m+'月 '+duration(total));
        b.disabled=anchor>cut;curve.append(b);
        const name=button(m+' 月',goMonth,'link');name.disabled=b.disabled;
        calendars.append(box('small-month',name,monthGrid(year,m,q,true)));
    });
    return box('card stack',title('月度趋势'),curve,calendars);
}
function monthPanel(q){
    const switcher=segments('月视图',[['grid','月历'],['timeline','时间轴']],ui.style,style=>change({style},true));
    if(ui.style==='timeline'){
        const [from,to]=period(ui.anchor,'month');
        const board=times(q,from,to,ui.selection);
        board.firstChild.append(switcher);return board;
    }
    return box('card stack',box('row',title('每月活动日历'),switcher),
        monthGrid(yearOf(ui.anchor),monthOf(ui.anchor),q),
        box('row wrap',span('sub','每天 00:00 – 24:00'),span('push'),legend(ui.selection)));
}
function dayPanel(q){
    const d=ui.anchor;
    const board=box('card stack',title(isoDay(d)+' · 当天时段'));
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
    if(frame)board.append(box('sub',duration(frame.length)+' · 时钟偏移变化，刻度标明当时偏移'));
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
        chart.append(span('','去重轨道'),track);
        const overlap=details('重叠明细 · 同时运行 '+duration(q.overlap)+' · 重复累计 '+duration(q.duplicate),
            ...q.intervals.filter(p=>p.games.length>1).map(p=>box('sub',p.games.map(i=>data.games[i].name).join('、')+'　'+
                date(p.a,p.offset??0).slice(11,19)+' – '+date(p.b,p.offset??0).slice(11,19)+' '+offsetText(p.offset)+'　重复 '+duration(p.extra))));
        board.append(overlap);
    }
    board.append(box('chart-scroll',chart),title('当天场次'));
    if(!q.candidates.size)board.append(box('sub','没有可定位场次'));
    for(const id of q.candidates){
        const s=data.sessions[id];
        const t=q.parts.filter(p=>p.id===id).reduce((sum,p)=>sum+p.b-p.a,0n);
        const point=v=>v?.local?.slice(0,19).replace('T',' ')??(v?.utc?stamp(v.utc,v.offset):'未知');
        board.append(details(data.games[s.game].name+' · '+stateLabel(s)+' · 本日 '+(s.counted?duration(t):'未计入'),
            box('',point(current(s).start)+' – '+point(current(s).end)),
            box('row','全程 '+duration(s.span?BigInt(s.span[1])-BigInt(s.span[0]):null),
                button('场次详情',()=>showRecords(s.game,id),'link push'))));
    }
    return board;
}
function calendar(view){
    const [from,to]=period(ui.anchor,ui.level);
    const right=box('stack calendar-main',rangeBar());
    view.append(box('cal-layout',gameFilter(from,to),right));
    if(!ui.selection.length){
        right.append(box('card stack','尚未选择游戏',button('全选',()=>change({selection:keys}),'field')));
        return;
    }
    const q=query(ui.selection,from,to);
    const metric=(label,value)=>box('metric',span('sub',label),el('strong','',value));
    const summaryBox=box('card summary-box',box('metrics',
        metric('运行时长',q.ids.size?duration(q.total):'—'),metric('活跃天数',q.days.size+' 天'),
        metric('已计入场次',q.ids.size+' 场'),metric('活跃日均',q.average===null?'—':duration(q.average))),
        box('row wrap',span('sub',q.duplicate?'已扣除并行重叠 '+duration(q.duplicate):'无并行重叠'),
            button(['查看场次',icon('right')],()=>go(2,{game:ui.selection.length===1?ui.selection[0]:null,
                subset:ui.selection.length===keys.length?null:ui.selection,start:isoDay(from),end:isoDay(to),
                recordPage:1,filter:'all',short:0,expanded:null}),'link push')));
    right.append(summaryBox);
    if(ui.selection.length===1)right.append(analysis(q,ui.selection[0]));
    right.append(ui.level==='year'?yearGrid(yearOf(ui.anchor),q):ui.level==='month'?monthPanel(q):dayPanel(q));
}
function endpointText(p,exact=false){
    if(!p)return '未知';
    const s=p.local|| (p.utc!==null?date(p.utc,p.offset??0):null);
    if(!s)return '未知';
    const size=exact?[0,19,23,26][p.precision]:(s.slice(17,19)==='00'?16:19);
    return s.slice(0,size).replace('T',' ')+(exact?' '+(p.offset===null?(p.local?'偏移未知':'UTC'):offsetText(p.offset)):'');
}
const wholeDuration=s=>s.span===null?null:BigInt(s.span[1])-BigInt(s.span[0]);
function badge(i){
    const b=span('badge',icon(i===null?'list':['home','palette','calendar'][i%3]));
    b.style.color=i===null?'var(--accent)':tone(i);return b;
}
function recordKeys(){return ui.game!==null?[ui.game]:ui.subset||keys;}
function archiveNav(){
    const side=box('card archive-nav',box('row',title('游戏档案'),span('sub',keys.length+' 款')));
    const counts=data.games.map(()=>0);
    data.sessions.forEach(s=>counts[s.game]++);
    for(const i of [null,...keys]){
        const name=i===null?'全部游戏':data.games[i].name;
        const b=button([badge(i),box('stack',el('strong','',name),span('sub',(i===null?data.sessions.length:counts[i])+' 场'))],
            ()=>change({game:i,subset:null,expanded:null,recordPage:1,start:'',end:'',filter:'all',short:0},true),'archive-item',name);
        b.setAttribute('aria-pressed',ui.game===i&&!ui.subset);side.append(b);
    }
    side.append(box('sub guide','按完整历史统计。日期筛选只影响场次列表。'));return side;
}
function profile(q){
    const game=ui.game,selected=recordKeys();
    const label=game!==null?data.games[game].name:ui.subset?'所选 '+selected.length+' 款游戏汇总':'全部游戏汇总';
    const metric=(label,value,caption)=>box('metric',span('sub',label),el('strong','',value),span('sub',caption));
    const at=id=>id===undefined?'未知':endpointText(current(data.sessions[id]).start);
    const longest=q.longestId===null?null:current(data.sessions[q.longestId]);
    return box('card stack profile',
        box('row wrap',badge(game),box('identity',title(label),span('sub','历史档案 · 本机可见记录')),
            button(['在日历中分析',icon('right')],()=>daysRoute(ui.anchor,'month',selected),'link push')),
        box('metrics',metric('累计时长',q.ids.size?duration(q.total):'未知','仅含已计入场次'),
            metric('累计场次',q.candidates.size+' 场','已计入 '+q.ids.size+' 场'),
            metric('累计游玩天数',q.days.size+' 天','按当地自然日'),
            metric('当前连续',data.offset===null?'截止日期未知':q.streak+' 天','最长连续 '+q.longest+' 天')),
        box('extremes',box('',span('sub','首次可见启动'),box('',at(q.first))),
            box('',span('sub','最近一次启动'),box('',at(q.latest)))),
        box('row wrap',span('sub','最长单场'),el('strong','',duration(q.longestDuration)),
            longest?endpointText(longest.start)+' 至 '+endpointText(longest.end):''),
        habit(q));
}
const endReasons=['未知','正常','进程崩溃','Steam 中断','系统关闭','系统中断'];
const actions=['原始记录','修正','撤销','恢复原始','调整排除','接受建议'];
function historyValues(v){
    return box('sub',endpointText(v.start,true)+' 至 '+endpointText(v.end,true),
        box('',[null,'完整','缺起点','缺终点','冲突'][v.completeness]+' · '+endReasons[v.ending]+' · '+(v.excluded?'已排除':'未排除')));
}
function versions(s){
    const list=details('查看历史修改');
    s.versions.forEach((v,n)=>{
        const section=box('revision stack',el('strong','','V'+n+' · '+actions[v.action??0]+(n===s.versions.length-1?' · 当前生效':'')));
        if(n){
            section.append(box('sub',date(v.modified,0).replace('T',' ').slice(0,19)+' UTC'),
                '修改前',historyValues(s.versions[n-1]),'修改后');
        }
        section.append(historyValues(v));
        if(n)section.append(box('reason','原因　'+(v.reason??'未填写')));
        list.append(section);
    });
    return list;
}
function inspectSession(s,id){
    const v=current(s),d=localDay(v.start);
    const status=s.counted?'已计入正式时长':stateLabel(s)+' · 未计入';
    const explanation=box('expanded stack',
        box('',s.state==='MissingEnd'?'已知启动，缺少结束时间。时长未知，未计入合计。':status),
        box('sub','程序原判 · '+endReasons[(s.versions[0]||v).ending]+' · '+['未知','疑似','已确认'][(s.versions[0]||v).confidence],
            data.games[s.game].excluded?' · 游戏排除':v.excluded?' · 场次排除':'',s.candidate?' · 存在候选，未采纳':''),
        v.action?box('reason','当前修正原因　'+(v.reason??'未填写')):null);
    const more=details('时间与依据');
    for(const [name,p] of [['开始',v.start],['结束',v.end],['最后可靠',v.last]]){
        more.append(box('sub',name+'　'+endpointText(p,true),p?' · '+['未知','观测','恢复','估算','用户确认'][p.source]+' · '+['','秒','毫秒','微秒'][p.precision]+(p.utc===null?' · UTC 未定':''):''));
    }
    more.append(historyValues(v));
    explanation.append(more);
    if(s.versions.length>1)explanation.append(versions(s));
    const today=button(['查看当天',icon('right')],()=>daysRoute(d,'day',recordKeys()),'link');
    const analyzeOne=button(['分析此游戏',icon('right')],()=>go(1,{anchor:d,wantedDay:dayOf(d),level:'month',selection:[s.game],style:'timeline',highlight:id}),'link');
    if(d===null){
        today.disabled=true;analyzeOne.disabled=true;
        explanation.append(box('sub','无可定位的启动日期，请查看完整档案。'));
    }
    explanation.append(box('row wrap',today,analyzeOne,editor?editor.session(id,s,v):details('如何修改','此快照只读，无法修改。请使用托盘的打开本机编辑或 --dashboard。')));
    return explanation;
}
function recordRows(q){
    const from=ui.start?parseDay(ui.start):null,to=ui.end?parseDay(ui.end):null;
    const base=(from!==null||to!==null)?query(recordKeys(),from,to):q;
    const records=[...base.candidates].filter(i=>{
        const s=data.sessions[i],excluded=stateLabel(s)==='已排除';
        return {all:true,counted:s.counted,uncounted:!s.counted,excluded,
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
        else order=endpointText(x,true).localeCompare(endpointText(y,true));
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
        box('',gameLabel(s.game),s.versions.length>1?span('revision-tag','已修正 · V'+(s.versions.length-1)):null),
        dates,span('',duration(wholeDuration(s),true)),span(s.counted?'':'warn',stateLabel(s)),span('',open?'⌃':'⌄')
    ],()=>change({expanded:open?null:id}),'session-grid session-toggle');
    row.dataset.row=String(id);row.setAttribute('aria-expanded',String(open));
    return box('session',row,open?inspectSession(s,id):null);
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
    const previous=button('上一页',()=>page(ui.recordPage-1),'field'),next=button('下一页',()=>page(ui.recordPage+1),'field');
    previous.disabled=ui.recordPage===1;next.disabled=ui.recordPage===pages;
    const start=(ui.recordPage-1)*6;
    const right=box('stack',profile(q));
    if(editor&&ui.game!==null)right.firstChild.append(editor.game(ui.game));
    if(data.suggestions)right.append(box('sub','本机待接受建议 '+data.suggestions+' 项，不影响已生效记录。'));
    const filter=select('列表状态',[['all','全部状态'],['counted','已计入'],['uncounted','未计入'],['pending','待确认'],['live','暂计'],['excluded','已排除'],['revised','已修正']],ui.filter,filter=>change({filter,recordPage:1,expanded:null}));
    const order=select('排序',[['new','最新在前'],['old','最早在前']],ui.order,order=>change({order,recordPage:1,expanded:null}));
    const control=details('日期与短场次',box('row wrap',dateControl('start','起始日期'),'至',dateControl('end','结束日期'),
        select('隐藏短场次',[[0,'全部时长'],[5,'隐藏不足 5 秒'],[60,'隐藏不足 1 分钟'],[300,'隐藏不足 5 分钟']],ui.short,v=>change({short:Number(v),recordPage:1,expanded:null}))));
    control.open=ui.dateOpen===true;control.ontoggle=()=>{if(control.isConnected)ui.dateOpen=control.open;};
    const clear=button('清除',()=>change({short:0,start:'',end:'',recordPage:1,filter:'all',expanded:null}),'link');
    const range=ui.start||ui.end?(ui.start||'不限')+' – '+(ui.end||'不限'):'全部日期';
    right.append(box('row wrap',title('场次列表'),box('row push',filter,order)),
        box('row wrap sub',span('',range),span('',visible.length+' 场记录'),hidden?span('','隐藏 '+hidden+' 场'):null,control,clear));
    if(!visible.length)right.append(box('card','无匹配记录'));
    else right.append(box('card record-list',
        box('session-grid sub',['游戏','当地起止时间','全程','状态',''].map(t=>span('',t))),
        visible.slice(start,start+6).map(sessionRow),
        box('row pager',previous,ui.recordPage+' / '+pages,next)));
    view.append(box('cal-layout',archiveNav(),right));
}
const palettes=[
    ['晴空蓝','#0067B9','#071b38','#34318e','#6be6ff'],
    ['薄荷绿','#008675','#031a28','#105476','#85ffe1'],
    ['暮光紫','#7944C6','#190f30','#702178','#ffb3ee'],
    ['捕获红','#D0000C','#210c22','#82052c','#ffb488']
];
const systemDark=matchMedia('(prefers-color-scheme: dark)');
const reduce=matchMedia('(prefers-reduced-motion: reduce)');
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
async function chooseImage(file,status){
    if(!file)return;
    const token=++imageToken;
    let bitmap;
    try{
        if(!file.size||file.size>16*1024*1024)throw Error();
        const [w,h]=imageSize(new Uint8Array(await file.arrayBuffer()));
        if(!w||!h||w*h>16000000||w>8192||h>8192)throw Error();
        bitmap=await createImageBitmap(file);
        if(token!==imageToken)return;
        if(bitmap.width*bitmap.height!==w*h)throw Error();
        photo?.close();photo=bitmap;bitmap=null;
        paint();status.textContent='本机图片已应用，仅本页有效。';
    }catch{if(token===imageToken)status.textContent='无法读取或图片过大，保留原背景。';}
    finally{bitmap?.close();}
}
function paint(){
    const canvas=document.createElement('canvas');
    if(photo){
        canvas.width=photo.width;canvas.height=photo.height;
        canvas.getContext('2d').drawImage(photo,0,0);
    }else waves(canvas,prefs.accent);
    $('#wall').replaceChildren(canvas);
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
    const reset=()=>{
        prefs={...defaults};photo?.close();photo=null;imageToken++;applyTheme();paint();render(capture());
    };
    tools.append(button('恢复默认值',reset,'field'));
    const pending=data.sessions.findIndex(s=>!s.counted);
    const id=pending<0?0:pending;
    if(data.sessions[id]){
        const s=data.sessions[id],q=Stats.archive(data,[s.game]);
        const preview=hero(data.games[s.game].name,q.ids.size?q.total:null,
            [q.candidates.size+' 场 · '+endpointText(current(s).start)+' · '+stateLabel(s)+'　',button('查看场次',()=>showRecords(s.game,id),'field')]);
        view.append(preview);
    }
    function adjust(key,v){prefs[key]=v;applyTheme();}
    function slider(key,name,min,max,unit){
        const e=el('input','');e.type='range';e.min=min;e.max=max;e.value=prefs[key];
        e.setAttribute('aria-label',name);
        const output=el('output','',e.value+unit);
        e.oninput=()=>{adjust(key,Number(e.value));output.value=e.value+unit;};
        return el('label','stack slider',box('row',name,output),e);
    }
    const accent=el('input','');accent.type='color';accent.value=prefs.accent;accent.setAttribute('aria-label','自定义颜色');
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
    const themes=segments('主题',[['system','跟随系统'],['light','浅色'],['dark','深色']],prefs.theme,v=>{
        adjust('theme',v);render(capture());
    });
    view.append(box('card stack',box('row wrap',title('主题与强调色'),themes),swatches,
        box('row wrap','自定义颜色',accent,code,span('sub push','设置仅在当前页面有效，不写入快照。'))));
    const status=el('output','sub',photo?'使用本机图片':'使用内置背景');
    const file=el('input','');file.type='file';file.hidden=true;file.accept='image/png,image/jpeg';
    file.onchange=()=>{chooseImage(file.files[0],status);file.value='';};
    const background=box('card stack material',title('背景与材质'),box('row wrap',file,
        button('选择本机图片',()=>file.click(),'field'),
        button('回到内置背景',()=>{imageToken++;photo?.close();photo=null;paint();status.value='使用内置背景';},'field')),
        status,span('sub','静态 PNG 或 JPEG · 最大 16 MiB、1600 万像素，单边最多 8192 像素'),
        slider('blur','背景模糊',0,40,' px'),slider('panel','面板不透明度',45,95,'%'));
    const motion=checkBox('启用动效',prefs.motion,v=>{adjust('motion',v);render(capture());});
    const parallax=checkBox('轻微视差',prefs.parallax,v=>adjust('parallax',v));
    parallax.disabled=!animated();
    const light=box('card stack material',title('光影与文字'),
        el('label','row','文字衬底',select('文字衬底',[['auto','自动'],['extra','加强'],['off','关闭']],prefs.shield,v=>adjust('shield',v),'push')),
        slider('glow','鼠标白光',0,100,'%'),
        box('row wrap',el('label','row',motion,'启用动效'),el('label','row',parallax,'轻微视差')),
        span('sub',animated()?'将鼠标移至卡片边缘查看光照效果。':(reduce.matches?'系统已减少动态效果。':'已关闭动效。')+'追光和视差已暂停。'));
    view.append(box('materials',background,light));
}
start();
}
