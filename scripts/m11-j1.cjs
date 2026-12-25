// M11J1 is an independent pre-release increment. Only "init" edits the task index.
'use strict';
const fs=require('node:fs'), path=require('node:path'), assert=require('node:assert/strict');
const root=path.resolve(__dirname,'..'), tasks=path.join(root,'docs/tasks');
const index=path.join(tasks,'README.md'), file='M11J1_BATCH_CONFIRMATION.md';
const begin='<!-- M11J1 begin -->',end='<!-- M11J1 end -->';
const section=[begin,
'**发布前增量**　[M11J1 · 批量确认]('+file+')　·　[交互与复测](../design/M11/BATCH_CONFIRMATION.md)',
'',
'**M11J1 状态**　TODO　·　清单 0/10，PASS 0、FAIL 0、BLOCKED 0、NOT_RUN 10。',
'',
'本段优先于旧的下一步说明。原主卡统计单列。先完成 J1 本机改动、无 VM 回归与全新构建，再停在 M11K 等待发布。不得直接沿用旧包或归档 K。增量收尾运行 node scripts/m11-j1.cjs check。',
end].join('\n');
function read(f){
  assert(fs.lstatSync(f).isFile(),'需要普通文件 '+path.basename(f));
  return new TextDecoder('utf-8',{fatal:true,ignoreBOM:true}).decode(fs.readFileSync(f));
}
function one(values,name){
  assert.equal(values.length,1,'应唯一存在 '+name);
  return values[0];
}
function reference(){
  const w=JSON.parse(read(path.join(root,'docs/design/M11/welcome.json')));
  const rows=w.minutesByDay.flatMap((a,i)=>a.map((m,g)=>({m,g,i})).filter(x=>x.m>0));
  const span=rows.filter(x=>x.i===3||x.i===4);
  const stats=r=>[r.length,r.reduce((n,x)=>n+x.m,0)];
  assert.equal(w.firstDay,'2026-12-14');
  assert.deepEqual([stats(rows),stats(span),stats(span.filter(x=>x.g===0))],[[18,1400],[6,465],[2,225]]);
  // W18-S uses a separate set of synthetic durations in seconds.
  const shortSample=span.map(x=>x.m).filter(seconds=>seconds>=60);
  assert.deepEqual([shortSample.length,shortSample.reduce((sum,x)=>sum+x,0)],[4,390]);
  const q=JSON.parse(read(path.join(root,'docs/design/M10/cases.json')));
  function union(s){
    const pairs=[...s].map(k=>q.sessions[k].slice(1,3)).sort((a,b)=>a[0]-b[0]);
    let total=0,hi=-Infinity;
    for(const [a,b] of pairs){total+=Math.max(0,b-Math.max(a,hi));hi=Math.max(hi,b)}
    return total;
  }
  assert.deepEqual([union('FABZ'),union('FABZ')-union('F'),union('FNABZ')-union('FN')],[7200,3600,2700]);
}
function check(text){
  const pos=one([...text.matchAll(/^## M11\b.*$/gm)],'M11 标题').index;
  const start=text.indexOf(begin), finish=text.indexOf(end);
  const boundary=text.slice(pos+3).search(/^## /m);
  assert(start>pos&&finish>start&&(boundary<0||finish<pos+3+boundary),'增量段必须在 M11 内');
  assert(text.split(begin).length===2&&text.split(end).length===2,'增量段重复');
  const part=text.slice(start,finish);
  const dirs=['','complete_tasks/'];
  const entries=dirs.flatMap(d=>fs.readdirSync(path.join(tasks,d)).map(f=>d+f));
  const loc=one(entries.filter(f=>/^M11J1_.*\.md$/i.test(path.basename(f))),'M11J1 原卡');
  assert.equal(path.basename(loc),file);
  assert(part.includes(']('+loc+')'),'增量卡链接与当前位置不符');
  assert(part.includes('](../design/M11/BATCH_CONFIRMATION.md)'),'缺少增量决议链接');
  const body=read(path.join(tasks,loc));
  const status=body.match(/^\*\*状态\*\*\s+([A-Z_]+)/m)?.[1];
  assert(['TODO','IN_PROGRESS','BLOCKED','DONE'].includes(status),'增量卡状态错误');
  assert.equal(status==='DONE',loc.startsWith('complete_tasks/'),'归档位置与状态不符');
  assert.equal(part.match(/^\*\*M11J1 状态\*\*\s+([A-Z_]+)/m)?.[1],status,'索引与原卡状态不符');
  const list=body.match(/^- \[[ xX]\] /gm)||[];
  assert.equal(list.length,10,'清单项数');
  const ticks=list.filter(x=>/\[[xX]\]/.test(x)).length;
  const counts={PASS:0,FAIL:0,BLOCKED:0,NOT_RUN:0};
  const rows=body.split(/\r?\n/).filter(x=>x.startsWith('| M11J1-')).map(x=>x.split('|').map(y=>y.trim()));
  const tests=rows.filter(t=>/^M11J1-\d+$/.test(t[1]));
  const batches=rows.filter(t=>/^M11J1-R\d+$/.test(t[1]));
  assert.equal(new Set(batches.map(b=>b[1])).size,batches.length,'重复批次');
  assert.equal(tests.length,10,'验收行数');
  const populated=x=>Boolean(x)&&!['—','待填','-'].includes(x);
  tests.forEach((r,i)=>{
    assert.equal(r[1],'M11J1-'+String(i+1).padStart(2,'0'));
    assert(Object.hasOwn(counts,r[6]),r[1]+' 状态错误');
    counts[r[6]]++;
    if(r[6]==='PASS'){
      const refs=r[5].match(/M11J1-R\d+/g)||[];
      assert(populated(r[4])&&refs.length&&refs.every(ref=>batches.some(b=>b[1]===ref&&b.length===8&&b.slice(2,7).every(populated))),r[1]+' 缺少实际结果或有效批次');
    }
  });
  for(const summary of [part,body.split('**进度**').at(-1)]){
    assert(summary.includes('清单 '+ticks+'/10'),'清单统计不符');
    for(const [key,n] of Object.entries(counts)){
      const m=summary.match(new RegExp('\\b'+key+'\\s+(\\d+)'));
      assert(m&&Number(m[1])===n,key+' 统计不符');
    }
  }
  if(status==='TODO')assert(ticks===0&&counts.NOT_RUN===10,'待领取不能预填成绩');
  if(status==='DONE')assert(ticks===10&&counts.PASS===10,'未全通过不能归档');
  const k=one(entries.filter(f=>/^M11K_.*\.md$/i.test(path.basename(f))),'M11K 原卡');
  if(status!=='DONE')assert(!k.startsWith('complete_tasks/')&&!/^\*\*状态\*\*\s+DONE\b/m.test(read(path.join(tasks,k))),'M11K 已归档或已完成，请核实当前进度');
  read(path.join(root,'docs/design/M11/BATCH_CONFIRMATION.md'));
  reference();
  return 'M11J1 '+status+'  '+ticks+'/10  PASS '+counts.PASS+'  NOT_RUN '+counts.NOT_RUN+'  (structure + fixture arithmetic only)';
}
function main(){
  const mode=process.argv[2]||'check';
  assert(['print','init','check'].includes(mode)&&process.argv.length<=3,'init | print | check');
  if(mode==='print'){console.log(section);return}
  assert(read(path.join(root,'Cargo.toml')).includes('name = "steam-playtime-atlas"'),'项目不匹配');
  const old=read(index);
  if(mode==='check'||old.includes(begin)){console.log(check(old));return}
  assert(!old.includes('M11J1'),'发现已有增量，请检查后手工合并');
  const match=one([...old.matchAll(/^## M11\b[^\r\n]*/gm)],'M11 标题');
  const anchor=match.index+match[0].length;
  const nl=old.includes('\r\n')?'\r\n':'\n';
  const next=old.slice(0,anchor)+nl+nl+section.replaceAll('\n',nl)+nl+old.slice(anchor);
  const msg=check(next);
  const tmp=path.join(tasks,'.m11j1-'+process.pid+'.tmp');
  fs.writeFileSync(tmp,next,{flag:'wx'});
  try{
    assert.equal(read(index),old,'索引已变化，请重新核查');
    fs.renameSync(tmp,index);
  }finally{if(fs.existsSync(tmp))fs.unlinkSync(tmp)}
  assert.equal(read(index),next);
  console.log('已插入独立增量段。'+msg);
}
try{main()}catch(e){console.error(e.message);process.exitCode=1}
