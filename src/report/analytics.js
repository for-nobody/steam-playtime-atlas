// Format 1 query contract. Session/game indices are scoped to a single immutable
// data version. Inclusive integer civil days, half-open UTC microsecond spans.
// null keys selects all games; an empty list selects none.
const Stats = (() => {
    'use strict';
    const minute = 60000000n, hour = 60n * minute, day = 24n * hour;
    const floor = (n,d) => n/d - (n%d < 0n ? 1n : 0n);
    const dayAt = (us,offset) => Number(floor(BigInt(us)+BigInt(offset)*minute,day));
    const date = (us,offset) => new Date(Number(floor(BigInt(us)+BigInt(offset)*minute,1000n))).toISOString();
    const short = (s,seconds) => s.span && BigInt(s.span[1])-BigInt(s.span[0]) < BigInt(seconds)*1000000n;
    const monday = d => d - ((d+3)%7+7)%7;
    const current = s => s.open || s.versions.at(-1);
    function localDay(p) {
        if (!p) return null;
        if (p.local) return Date.parse(p.local.slice(0,10)+'T00:00:00Z') / 86400000;
        return p.utc!=null && p.offset!=null ? dayAt(p.utc,p.offset) : null;
    }

    // Only independently documented periods authorize local allocation.
    function split(s, emit) {
        const [start,end] = s.span.map(BigInt);
        let prev = start;
        for (const [a,b,offset] of s.periods) {
            let left=BigInt(a);
            const right=BigInt(b);
            if (prev<left) emit(prev,left,null,null);
            while(left<right) {
                const d=dayAt(left,offset);
                const edge=BigInt(d+1)*day-BigInt(offset)*minute;
                const next=right<edge?right:edge;
                emit(left,next,d,offset);
                left=next;
            }
            prev=right;
        }
        if (prev<end) emit(prev,end,null,null);
    }

    // Keep per-session gaps visible even when an overlapping game supplies
    // a date for the global union. Only stored periods can draw a game lane.
    function needsDates(s) {
        if(!s.counted)return false;
        const [a,b]=s.span.map(BigInt);
        return b-a>s.periods.reduce((n,[start,end])=>n+BigInt(end)-BigInt(start),0n);
    }

    function habits(days,bins,lastDay) {
        const weeks=new Set(), support=Array.from({length:12},()=>new Set());
        const hits=Array(12).fill(0);
        let streak=0, longest=0, previous=null, peak=null;
        for (const d of [...days.keys()].sort((a,b)=>a-b)) {
            const week=monday(d);
            weeks.add(week);
            streak=previous===d-1 ? streak+1 : 1;
            previous=d;
            if (streak>longest) longest=streak;
            if (peak===null || days.get(d)>days.get(peak)) peak=d;
            bins.get(d)?.forEach((duration,i)=>{
                if (duration>=30n*minute) {hits[i]++;support[i].add(week);}
            });
        }
        if (previous!==lastDay) streak=0;
        const rank=hits.map((_,i)=>i).sort((a,b)=>hits[b]-hits[a]);
        const best=rank[0], lead=hits[best]-hits[rank[1]], threshold=Math.max(2,Math.ceil(days.size/10));
        const sufficient=days.size>=10 && weeks.size>=3;
        const clear=3*hits[best]>=days.size && support[best].size>=3 && lead>=threshold;
        const preference=!sufficient?'sparse':clear?best*2:'dispersed';
        return {preference,hits,weeks:weeks.size,support:support.map(s=>s.size),lead,threshold,streak,longest,peak};
    }

    function archive(data,keys=null) {
        const q=query(data,{keys});
        const starts=[];
        let longestId=null, longestDuration=null;
        for(const id of q.candidates){
            const s=data.sessions[id], start=current(s).start;
            if(start && start.utc!=null && [1,2,4].includes(start.source)) starts.push(id);
            if(!s.counted) continue;
            const duration=BigInt(s.span[1])-BigInt(s.span[0]);
            if(longestDuration===null || duration>longestDuration) {
                longestId=id;
                longestDuration=duration;
            }
        }
        const startTime=id=>BigInt(current(data.sessions[id]).start.utc);
        starts.sort((a,b)=>startTime(a)<startTime(b)?-1:startTime(a)>startTime(b)?1:a-b);
        return {...q,first:starts[0],latest:starts.at(-1),longestId,longestDuration};
    }

    function query(data,{keys=null,from=null,to=null,include=null,version=data.version}={}) {
        if (version!==data.version) throw Error('Snapshot version mismatch');
        const selected=new Set(keys??data.games.map((_,i)=>i));
        const whole=from===null && to===null;
        const inside=d=>whole || (d!==null && (from===null || d>=from) && (to===null || d<=to));
        const ids=new Set(), candidates=new Set(), days=new Map(), bins=new Map(), events=new Map();
        const tails=new Map(), parts=[], intervals=[], byGame=data.games.map(()=>0n), conflicts=new Set();
        let total=0n,sum=0n,unknown=0n,conflict=0n,overlap=0n;
        function event(at,id,part) {
            if (!events.has(at)) events.set(at,new Map());
            events.get(at).set(id,part);
        }
        data.sessions.forEach((s,id)=>{
            // Scope the union before cutting it into days. Hiding a short row
            // is a presentation choice and never supplies this predicate.
            if (!selected.has(s.game)||include&&!include(s,id)) return;
            if (!s.counted) {
                const v=current(s);
                const day=localDay(v?.start)??(s.state==='Estimated'?null:localDay(v?.end));
                if (inside(day)) candidates.add(id);
                if (!whole&&s.state==='Provisional') split(s,(_a,_b,d)=>{
                    if (inside(d)) candidates.add(id);
                });
                return;
            }
            if (s.span[0]===s.span[1]) {
                const d=localDay(current(s).start);
                if (inside(d)) {ids.add(id); candidates.add(id);}
                return;
            }
            split(s,(a,b,d,offset)=>{
                const part={a,b,d,offset,id,game:s.game};

                event(a,id,part);event(b,id,null);
            });
        });
        const live=new Map();
        let a=null;
        for (const b of [...events.keys()].sort((x,y)=>x<y?-1:x>y?1:0)) {
            if (live.size) {
                const dates=new Set(),offsets=new Set(),games=new Set();
                for (const p of live.values()) {
                    games.add(p.game);
                    if(p.d!==null) {dates.add(p.d); offsets.add(p.offset);}
                }
                const d=dates.size===1?[...dates][0]:null;
                const length=b-a;
                if(!dates.size) unknown+=length;
                if(dates.size>1) {
                    conflict+=length;
                    for(const [id,part] of live)if(part.d!==null)conflicts.add(id);
                }
                if(inside(d)) {
                    const offset=offsets.size===1?[...offsets][0]:null;
                    total+=length;
                    if (games.size>1) overlap+=length;
                    for (const game of games) {byGame[game]+=length;sum+=length;}
                    for (const [id,p] of live) {
                        if(!whole && p.d!==d) continue;
                        ids.add(id); candidates.add(id);
                        if (d===null || p.d!==d) continue;
                        const prev=tails.get(id);
                        if(prev && prev.b===a && prev.d===d && prev.offset===p.offset) prev.b=b;
                        else {
                            const clip={...p,a,b};
                            parts.push(clip);
                            tails.set(id,clip);
                        }
                    }
                    intervals.push({a,b,d,offset,games:[...games],extra:length*BigInt(games.size-1)});
                    if (d!==null) {
                        days.set(d,(days.get(d)||0n)+length);
                        if (!bins.has(d)) bins.set(d,Array(12).fill(0n));
                        if(offset!==null) {
                            const origin=BigInt(d)*day-BigInt(offset)*minute;
                            for(let left=a;left<b;) {
                                const k=Number((left-origin)/(2n*hour));
                                const edge=origin+BigInt(k+1)*2n*hour;
                                const right=edge<b?edge:b;
                                bins.get(d)[k]+=right-left;
                                left=right;
                            }
                        }
                    }
                }
            }
            for (const [id,part] of events.get(b)) {
                if (part) live.set(id,part); else live.delete(id);
            }
            a=b;
        }
        const lastDay=data.offset===null?null:dayAt(data.cutoff,data.offset);
        const assigned=[...days.values()].reduce((s,t)=>s+t,0n);
        return {ids,candidates,parts,intervals,total,sum,duplicate:sum-total,overlap,byGame,days,conflicts,
            unknown,conflict,assigned,average:days.size?assigned/BigInt(days.size):null,
            ...habits(days,bins,lastDay===null?null:Math.min(to??lastDay,lastDay))};
    }
    return {query,archive,minute,hour,day,dayAt,date,short,monday,current,localDay,split,needsDates};
})();
if (typeof module !== 'undefined') module.exports=Stats;
