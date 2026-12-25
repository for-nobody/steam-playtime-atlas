// Applies an additive section to the task index. Never changes product or archive files.
'use strict';
const fs=require('node:fs');
const path=require('node:path');
const assert=require('node:assert/strict');
const root=path.resolve(__dirname,'..');
const tasks=path.join(root,'docs/tasks');
const index=path.join(tasks,'README.md');
const cards=[
  {
    "id": "M11A",
    "file": "M11A_BASELINE_AND_SHARED_UI.md",
    "title": "启动与权限基线、共用组件与四语",
    "dep": "M10F 修复版基线",
    "n": 7
  },
  {
    "id": "M11B",
    "file": "M11B_FIRST_RUN.md",
    "title": "欢迎卡片与一次确认导入",
    "dep": "M11A",
    "n": 8
  },
  {
    "id": "M11C",
    "file": "M11C_SESSION_BROWSER.md",
    "title": "场次记录、游戏档案与筛选",
    "dep": "M11A",
    "n": 8
  },
  {
    "id": "M11D",
    "file": "M11D_EDIT_AND_BATCH.md",
    "title": "单场编辑、自动预览和批量管理",
    "dep": "M11B、M11C",
    "n": 8
  },
  {
    "id": "M11E",
    "file": "M11E_OVERVIEW_AND_CALENDAR.md",
    "title": "概览、活动日历与游戏分析",
    "dep": "M11B、M11C",
    "n": 7
  },
  {
    "id": "M11F",
    "file": "M11F_SETTINGS_AND_PREFERENCES.md",
    "title": "设置分层、偏好持久化与外观",
    "dep": "M11A",
    "n": 7
  },
  {
    "id": "M11G",
    "file": "M11G_TRAY_AND_ENTRY_POINTS.md",
    "title": "托盘、按需浏览与关闭回收",
    "dep": "M11D、M11E、M11F",
    "n": 7
  },
  {
    "id": "M11H",
    "file": "M11H_RELEASE_TOOLING.md",
    "title": "四语交付文案与 1.1.1 构建工具",
    "dep": "M11G",
    "n": 5
  },
  {
    "id": "M11I",
    "file": "M11I_LOCAL_REGRESSION.md",
    "title": "无虚拟机回归、体验验收与资源记录",
    "dep": "M11H",
    "n": 9
  },
  {
    "id": "M11J",
    "file": "M11J_CLEAN_BUILD_AND_PACKAGE.md",
    "title": "干净重编译与本地发布包",
    "dep": "M11I",
    "n": 6
  },
  {
    "id": "M11K",
    "file": "M11K_GITHUB_RELEASE.md",
    "title": "GitHub 正式发布与回下载",
    "dep": "M11J",
    "n": 5
  }
];
const total=cards.reduce((a,c)=>a+c.n,0);
const mode=process.argv[2]||'check';
const section=[
'## M11 · 体验优化与 v1.1.1',
'',
'**当前版本路线**　v1.0.0 → v1.1.1。跳过 v1.1.0，保留 M10F 内部候选和 M10G 的 DEFERRED 历史。下方早期里程碑说明仅供查证。旧发版指令不作为本轮操作入口。',
'',
'[开工与范围](../design/M11/README.md) · [启动与操作引导](../design/M11/INTERACTION.md) · [逐页决议](../design/M11/UX.md) · [合成验收](../design/M11/VALIDATION.md) · [回归与发布](../design/M11/RELEASE.md)',
'',
'**当前卡**　M11A 待领取。共 '+cards.length+' 张卡，清单 0/'+total+'，验收 PASS 0、FAIL 0、BLOCKED 0、NOT_RUN '+total+'。每次流转更新本段数字、状态、链接和当前卡。',
'',
'| 卡号 | 原卡 | 前置 | 清单 | 验收组 | 状态 |',
'| --- | --- | --- | --- | --- | --- |',
...cards.map(c=>'| '+c.id+' | ['+c.title+']('+c.file+') | '+c.dep+' | 0/'+c.n+' | '+c.n+' | TODO |'),
'',
'### 给 Codex 的起始指令',
'',
'先读本节和页尾隐私、流转与归档规则，再读 docs/design/M11/README.md 与 INTERACTION.md。默认双击直接浏览，点击目标就地修改，独立文件保持只读。Win32 选择框仅在设置中主动开启后显示。优先恢复未完成的活动卡，否则按表领取第一张依赖满足的 TODO。按卡实施、实测、回填，移动原卡并更新索引。每卡收尾运行 node scripts/m11-plan.cjs check。',
'',
'体验调整全部完成后执行 M11I 本机回归和资源记录，限 Windows 11 x64、合成库、无头浏览器和托盘模型，不启用 VM。M11J 只重编译并核验正式本地包。M11K 单列已授权的远端操作，发布前核实目标及权限。不得将任务卡本身当作发布授权。',
'',
''].join('\n');
function read(file){
  assert(fs.lstatSync(file).isFile(),'expected regular file: '+path.basename(file));
  return new TextDecoder('utf-8',{fatal:true,ignoreBOM:true}).decode(fs.readFileSync(file));
}
function verify(value){
  const names=[...value.matchAll(/^## M11\b.*$/gm)];
  assert.equal(names.length,1,'M11 section must occur once');
  const p=names[0].index,end=value.indexOf('\n## M10 ',p);
  assert(end>p,'expected M11 before historical M10');
  const part=value.slice(p,end);
  const files=['','complete_tasks/'].flatMap(dir=>fs.readdirSync(path.join(tasks,dir)).filter(f=>/^M11[A-Z]_.*\.md$/.test(f)).map(f=>dir+f));
  assert.equal(files.length,cards.length,'unexpected active or archived card(s)');
  assert.equal(part.split('\n').filter(x=>/^\| M11[A-Z] \|/.test(x)).length,cards.length,'index size');
  let done=0,completed=0;
  const counts={PASS:0,FAIL:0,BLOCKED:0,NOT_RUN:0};
  for(const c of cards){
    const found=files.filter(f=>path.basename(f).startsWith(c.id+'_'));
    assert.equal(found.length,1,c.id+' must be unique');
    const name=found[0], archived=name.startsWith('complete_tasks/');
    assert.equal(path.basename(name),c.file);
    const body=read(path.join(tasks,name));
    const status=body.match(/^\*\*状态\*\*\s+([A-Z_]+)/m)?.[1];
    assert(['TODO','IN_PROGRESS','BLOCKED','DONE'].includes(status),c.id+' bad status');
    assert.equal(archived,status==='DONE',c.id+' archive mismatch');
    const line=part.split('\n').find(x=>x.startsWith('| '+c.id+' |'));
    assert(line&&line.includes(']('+name+')'),c.id+' broken index');
    const values=line.split('|').map(x=>x.trim());
    assert.equal(values[6],status,c.id+' index status mismatch');
    const items=body.match(/^- \[[ xX]\] /gm)||[];
    const ticks=items.filter(x=>/\[[xX]\]/.test(x)).length;
    assert.equal(items.length,c.n,c.id+' checklist');
    completed+=ticks;
    if(status==='TODO')assert.equal(ticks,0,c.id+' unclaimed checklist');
    assert.equal(values[4],ticks+'/'+c.n,c.id+' index progress');
    assert.equal(values[5],String(c.n),c.id+' expected row count');
    const tests=body.split('\n').filter(x=>x.startsWith('| '+c.id+'-')&&/^\| M11[A-Z]-\d/.test(x));
    assert.equal(tests.length,c.n,c.id+' matrix');
    const batches=new Map();
    for(const raw of body.split('\n').filter(x=>x.startsWith('| '+c.id+'-R'))){
      const cells=raw.split('|').map(x=>x.trim());
      assert(!batches.has(cells[1]),c.id+' duplicate batch');
      batches.set(cells[1],cells.slice(2,7));
    }
    tests.forEach((s,i)=>{
      const t=s.split('|').map(x=>x.trim());
      assert.equal(t[1],c.id+'-'+String(i+1).padStart(2,'0'));
      assert(['PASS','FAIL','BLOCKED','NOT_RUN'].includes(t[6]),t[1]+' invalid result');
      counts[t[6]]++;
      if(t[6]==='PASS'){
        assert(t[4]&&t[4]!=='—'&&t[5]&&t[5]!=='—',t[1]+' missing evidence');
        const refs=t[5].match(/M11[A-Z]-R[0-9]+/g)||[];
        assert(refs.length&&refs.every(id=>{
          const fields=batches.get(id);
          return fields&&fields.length===5&&fields.every(x=>x&&x!=='—'&&x!=='待填');
        }),t[1]+' missing test batch');
      }
      if(status==='TODO')assert.equal(t[6],'NOT_RUN',t[1]+' initial status');
      if(archived)assert.equal(t[6],'PASS',t[1]+' incomplete');
    });
    if(archived){assert.equal(ticks,c.n);done++}
  }
  const summary=part.split('\n').find(x=>x.startsWith('**当前卡**'));
  assert(summary&&summary.includes('清单 '+completed+'/'+total),'index checklist total');
  for(const [result,n] of Object.entries(counts)){
    const got=summary.match(new RegExp('(?:^|[^A-Z_])'+result+' +([0-9]+)'));
    assert(got&&Number(got[1])===n,'index outcome '+result+' should be '+n);
  }
  for(const f of ['README.md','INTERACTION.md','UX.md','VALIDATION.md','RELEASE.md','welcome.json'])read(path.join(root,'docs/design/M11',f));
  read(path.join(root,'scripts/m11-ux-check.cjs'));
  assert(read(path.join(tasks,'complete_tasks/M10G_BUILD_AND_RELEASE.md')).includes('DEFERRED'),'M10G history changed');
  return 'M11 cards='+cards.length+' cases='+total+' done='+done+' passed='+counts.PASS+' (structure only)';
}
function main(){
  assert(['init','print','check'].includes(mode)&&process.argv.length<=3,'use init, check or print');
  if(mode==='print'){process.stdout.write(section);return}
  assert(read(path.join(root,'Cargo.toml')).includes('name = "steam-playtime-atlas"'),'wrong project');
  const old=read(index);
  if(mode==='check'||/^## M11\b/m.test(old)){console.log(verify(old));return}
  const anchors=[...old.matchAll(/^## M10 ·/gm)];
  assert.equal(anchors.length,1,'expected one M10 heading, use print for manual merge');
  const at=anchors[0].index,windows=old.includes('\r\n');
  assert(!/^#+ .*M11[A-Z]?\b/m.test(old),'existing M11 content, use print');
  const next=old.slice(0,at)+(windows?section.replaceAll('\n','\r\n'):section)+old.slice(at);
  const receipt=verify(next);
  const tmp=path.join(tasks,'.m11-index-'+process.pid+'.tmp');
  fs.writeFileSync(tmp,next,{flag:'wx'});
  try{
    assert.equal(read(index),old,'index changed during preparation');
    fs.renameSync(tmp,index);
  }finally{if(fs.existsSync(tmp))fs.unlinkSync(tmp)}
  assert.equal(read(index),next);
  console.log('Inserted M11 before M10. '+receipt);
}
try{main()}catch(e){console.error('M11 plan: '+e.message);process.exitCode=1}
