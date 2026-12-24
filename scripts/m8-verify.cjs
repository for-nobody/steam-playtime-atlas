'use strict';
// Only print fixed labels, test names from this inventory, counts and durations.
// Never replay arbitrary child output (even on failure).
const fs=require('node:fs'),os=require('node:os'),path=require('node:path');
const {spawn,spawnSync}=require('node:child_process');
const {createHash}=require('node:crypto');
const {performance}=require('node:perf_hooks');
const [mode,option,fault]=process.argv.slice(2);
const portable=['kit-auto','kit-desktop','kit-failure'].includes(option);
const failureOnly=option==='kit-failure';
const candidate=mode.toLowerCase()==='candidate',desktop=option==='desktop'||option==='kit-desktop';
const kit=path.resolve(__dirname,'../..');
const evidence={mode:option,utc:new Date().toISOString(),steps:{},samples:[],release:null};
const root=path.resolve(__dirname,'..');
const started=performance.now();
const elapsed=()=>Math.ceil(performance.now()-started);
const inventory=[
    ['M8A-01','edit_cases::m8a_01_inputs','precision=1us cross_day=9000+16200 zero=0 folds=2 byte_limit=4096 writes=0'],
    ['M8A-02','edit_cases::m8a_02_chains','S321 +465/+255/-1 S329=2700 T16=null/10800/12600/10800 reopened=6'],
    ['M8A-03','edit_cases::m8a_03_decisions','reject=0 accept=1 policy/session=6/5/6h alias=conflict'],
    ['M8B-01','edit_cases::m8b_01_races','stale=0_writes renewed=+195 conflicts=session,alias,policy,decision'],
    ['M8B-02','edit_cases::m8b_02_replay','queue=8 busy=1 duplicate=1 lookup=original conflict=1 stale_writes=0'],
    ['M8B-03','edit_cases::m8b_03_crashes','pre=0 post=1 replay=1 verified=2'],
    ['M8C-01','edit_cases::host::m8c_01_grants',['c1']],
    ['M8C-02','edit_cases::host::m8c_02_boundary',['c2']],
    ['M8C-03','edit_cases::host::m8c_03_limits',['c3','idle','maximum','all']],
    ['M8D-01','m8d_01_editor_owner'],
    ['M8D-02','edit_cases::host::m8d_02_03_browser',['ui']],
    ['M8D-03','edit_cases::host::m8d_02_03_browser',['ui']]
];
const full=inventory.map(([id])=>id), results=new Map(), failed=[];
const completed=new Map();
let env,dir;
function requireThat(condition){if(!condition)throw Error('receipt');}
function exact(actual,expected){
    requireThat(expected.length>0&&new Set(expected).size===expected.length&&actual.length===expected.length);
    for(const entry of expected)requireThat(actual.filter(x=>x===entry).length===1);
}
function rust(text,names){
    const observed=Array.from(text.matchAll(/^test ([a-zA-Z0-9_:]+) \.\.\. ok\r?$/gm),m=>m[1]);
    exact(observed,names);
    requireThat(text.split('test result:').length===2&&
        text.includes('test result: ok. '+names.length+' passed; 0 failed; 0 ignored;'));
}
const prompts={
    'standalone-open':'确认独立编辑页已打开。在 22 秒内用页面按钮关闭，保留数据原样。',
    'tray-pause-open':'核对托盘和转发打开的标签。25 秒内用托盘暂停采集。',
    'paused-edit-close-all':'确认新增独立标签。从托盘再次打开，核对独立授权。在场次记录展开唯一的合成场次。50 秒内排除该场次、预览、确认保存，再从托盘结束全部编辑。',
    'tray-exit':'确认编辑失效且托盘仍在。15 秒内退出托盘。',
    'desktop-complete':'现场进程已回收。'
};
function run(exe,args,timeout,opts={}){
    return new Promise((resolve,reject)=>{
        const proc=spawn(exe,args,{cwd:root,env:{...env,...opts.vars},windowsHide:true,stdio:['ignore','pipe','pipe']});
        let output='',err='',expired=false,last='';
        function terminate(){
            expired=true;
            if(proc.pid&&proc.exitCode===null){
                // Only our own test tree. Never terminate a user's default browser.
                if(!opts.interactive)spawnSync(path.join(process.env.SystemRoot,'System32','taskkill.exe'),
                    ['/PID',String(proc.pid),'/T','/F'],{windowsHide:true,timeout:5000,stdio:'ignore'});
                proc.kill();
            }
        }
        const timer=setTimeout(terminate,timeout*1000);
        proc.stdout.setEncoding('utf8');proc.stderr.setEncoding('utf8');
        proc.stdout.on('data',s=>{
            output+=s;
            if(opts.interactive){
                const lines=(last+s).split(/\r?\n/);last=lines.pop();
                for(const line of lines){
                    if(line.startsWith('OBS ')&&Object.hasOwn(prompts,line.slice(4)))console.log(prompts[line.slice(4)]);
                    if(/^SAMPLE (?:(?:standalone|tray)_pid=\d+ listeners=1|paused_cursor_delta=0 data_version_delta=1 listeners=0)$/.test(line)){
                        console.log(line);evidence.samples.push(line);
                    }
                }
            }
            if(output.length>4000000)terminate();
        });
        proc.stderr.on('data',s=>{err+=s;if(err.length>4000000)terminate();});
        proc.on('error',()=>{clearTimeout(timer);reject(Error('tool'));});
        proc.on('close',code=>{
            clearTimeout(timer);
            if(expired)return reject(Error('timeout'));
            if(code!==(opts.code??0)){
                for(const [,name] of inventory)if(output.includes('test '+name+' ... FAILED'))console.log('FAILED '+name);
                return reject(Error('child'));
            }
            if(/cleanup failed|storage fixture cleanup|sample-[a-f0-9]{16}|X-Atlas-CSRF|Bearer |127\.0\.0\.1:\d+\/#/i.test(output+err))return reject(Error('privacy-or-cleanup'));
            if(opts.stderr!==undefined&&(err!==opts.stderr||output))return reject(Error('category'));
            resolve(output);
        });
    });
}
async function step(label,work){
    const start=elapsed();
    try{const data=await work();completed.set(label,data);console.log(label+' PASS ms='+(elapsed()-start));}
    catch(e){
        const kind=['child','receipt','timeout','tool','privacy-or-cleanup','category','blocked'].includes(e.message)?e.message:'environment';
        failed.push(label);console.log(label+' FAIL '+kind+' ms='+(elapsed()-start));
    }finally{evidence.steps[label]={passed:completed.has(label),ms:elapsed()-start};}
}
const node=(...args)=>run(process.execPath,args,20);
const cargo=(...args)=>run('cargo.exe',args,120);
async function tests(label,target,names,options={}){
    console.log(label+' selected='+names.join(','));
    await step(label,async()=>{
        const exe=portable?path.join(kit,'runner',target+'.exe'):'cargo.exe';
        const prefix=portable?[]:['test','--locked','--offline','--test',target,'--'];
        const out=await run(exe,[...prefix,
            '--exact',...names,'--test-threads=3',...(options.interactive?['--ignored','--nocapture']:['--show-output'])],
            options.interactive?160:110,options);
        rust(out,names);
        evidence.steps[label+'-tests']=names;
        console.log(label+' executed='+names.length);
        return out;
    });
}
function receipt(id,state){
    requireThat((failureOnly?id==='M8D-01-browser-failure':full.includes(id))&&!results.has(id));
    results.set(id,state);console.log(id+' '+state);
}
function verifyGroup(id,name,proof){
    const label=id==='M8D-01'?'owner':id.startsWith('M8D')?'browser':id.slice(0,3);
    const out=completed.get(label);
    if(!out||!out.includes('test '+name+' ... ok'))return 'FAIL';
    if(typeof proof==='string'){
        if(out.split(id+' '+proof).length!==2)return 'FAIL';
    }else if(proof){
        for(const part of proof){
            const frames=Array.from(out.matchAll(new RegExp('^driver '+part+' verified release-(\\d+) wall_ms=(\\d+)\\r?$','gm')));
            if(frames.length!==1||Number(frames[0][1])>=2000||Number(frames[0][2])===0)return 'FAIL';
            if(id!=='M8D-03')console.log(part+' stopped_ms='+frames[0][1]+' wall_ms='+frames[0][2]);
        }
    }
    if(id==='M8C-02'&&candidate&&!completed.has('browser'))return 'FAIL';
    if(id==='M8D-01'){
        const timing=out.match(/M8D-01 injected ipc=deduplicated paused=1 cursor=unchanged failed_launch=revoked standalone_ms=(\d+) paused_ms=(\d+)/);
        if(!timing||!completed.has('release-empty'))return 'FAIL';
        console.log('owner standalone_ms='+timing[1]+' paused_ms='+timing[2]);
        if(!desktop)return 'BLOCKED';
        if(!completed.has('desktop')||!completed.has('observation'))return 'FAIL';
    }
    if(id==='M8D-02'&&!out.includes('M8D-02 verified v0-v3 race decisions=2 cursors=unchanged'))return 'FAIL';
    if(id==='M8D-03'&&(!out.includes('M8D-03 verified locked rebuild=1')||!completed.has('publication')))return 'FAIL';
    return 'PASS';
}
async function negative(){
    const pick=fault.toLowerCase();
    if(pick==='child')await run(process.execPath,['-e','process.exit(9)'],5);
    else {
        const actual={missing:full.slice(1),empty:[],duplicate:full.concat(full[0])}[pick];
        exact(actual,full);
    }
}
async function observe(){
    const readline=require('node:readline').createInterface({input:process.stdin,output:process.stdout});
    try{
        const answer=await new Promise(resolve=>{
            const timer=setTimeout(()=>resolve(''),20000);
            readline.question('已核对独立启动、转发及新标签、暂停编辑、结束全部和托盘退出时输入 PASS。缺证据请留空。\n',
                reply=>{clearTimeout(timer);resolve(reply);});
        });
        requireThat(answer==='PASS');
    }finally{readline.close();}
}
async function verify(){
    requireThat(process.platform==='win32'&&['quick','candidate'].includes(mode.toLowerCase()));
    const outside=p=>{
        const rel=path.relative(root,p);
        return path.isAbsolute(p)&&(rel.startsWith('..'+path.sep)||path.isAbsolute(rel));
    };
    requireThat(outside(fs.realpathSync(os.tmpdir())));
    if(portable){
        requireThat(candidate&&process.env.ATLAS_M8_KIT_MODE===option);
        console.log('Prebuilt guest subset. Host-only builds and legacy CLI regressions are recorded separately.');
    }
    dir=fs.mkdtempSync(path.join(os.tmpdir(),'atlas-m8-check-'));
    const local=path.join(dir,'local'),tmp=path.join(dir,'tmp');
    fs.mkdirSync(local);fs.mkdirSync(tmp);
    const target=portable?path.join(kit,'candidate'):process.env.CARGO_TARGET_DIR||path.join(os.tmpdir(),'atlas-m8-build');
    requireThat(outside(target));
    if(!portable)fs.mkdirSync(target,{recursive:true});
    requireThat(outside(fs.realpathSync(target)));
    env={...process.env,LOCALAPPDATA:local,TEMP:tmp,TMP:tmp,CARGO_TARGET_DIR:target,CARGO_NET_OFFLINE:'true',CARGO_TERM_COLOR:'never'};
    for(const k in env)if(/^ATLAS_(TEST|M\d)/i.test(k))delete env[k];
    if(failureOnly){
        evidence.release=createHash('sha256').update(fs.readFileSync(path.join(target,'release','PlaytimeAtlas.exe'))).digest('hex');
        console.log('仅测试默认浏览器启动失败。如浏览器实际打开，请立即关闭本页编辑，本次将保留缺口。');
        await tests('failure-probe','resident_product',['desktop::m8d_01_desktop'],{interactive:true,
            vars:{ATLAS_TEST_M8_DESKTOP:'offline-disposable',ATLAS_TEST_M8_OBSERVE_FAILURE:'yes'}});
        const out=completed.get('failure-probe');
        receipt('M8D-01-browser-failure',out?.includes('OBS failure-revoked')?'PASS':
            out?.includes('OBS failure-unavailable')?'BLOCKED':'FAIL');
        return;
    }
    console.log(mode+' scope='+(candidate?'12 including gated desktop':'A-C only')+' desktop='+desktop);
    await step('numeric',async()=>{
        await node('--check','scripts/m8-preview-check.cjs');
        const text=await node('scripts/m8-preview-check.cjs','.');
        requireThat(text.includes('6 snapshots matched, 3 negative controls rejected'));
    });
    await step('analytics',async()=>requireThat((await node('tests/report/analytics.cjs')).includes('tick comparisons 800 passed')));
    await step('javascript',async()=>{
        for(const script of ['src/report/app.js','src/report/server/editor.js','tests/report/editor.cjs','scripts/m8-verify.cjs'])await node('--check',script);
    });
    if(!portable)await step('format',()=>cargo('fmt','--all','--','--check'));
    const flags=['--locked','--offline'];
    if(candidate&&!portable){
        await step('check',()=>cargo('check',...flags,'--all-targets'));
        await step('clippy',()=>cargo('clippy',...flags,'--all-targets','--','-D','warnings'));
        await step('release',()=>cargo('build',...flags,'--release','--bin','PlaytimeAtlas'));
    }
    if(candidate){
        await step('release-empty',async()=>{
            requireThat(portable||completed.has('release'));
            const exe=path.join(target,'release','PlaytimeAtlas.exe');
            evidence.release=createHash('sha256').update(fs.readFileSync(exe)).digest('hex');
            console.log('release sha256='+evidence.release);
            const before=JSON.stringify(fs.readdirSync(local));
            for(const [arg,stderr] of [['--verify','VERIFY_NOT_INITIALIZED\n'],['--report','REPORT_DATA_FAILED\n'],['--dashboard','REPORT_DATA_FAILED\n']]){
                await run(exe,[arg],10,{code:1,stderr});
                requireThat(JSON.stringify(fs.readdirSync(local))===before&&!fs.existsSync(path.join(local,'SteamPlaytimeAtlas')));
            }
        });
    }
    for(const letter of ['A','B','C']){
        const label='M8'+letter;
        const names=inventory.filter(([id])=>id.startsWith(label)).map(([,name])=>name);
        await tests(label,'timing_snapshot',names,{vars:candidate&&letter==='C'?{ATLAS_TEST_M8_COMBINED:'yes'}:{}});
    }
    if(candidate){
        await tests('owner','resident_product',[inventory[9][1]]);
        await tests('browser','timing_snapshot',[inventory[10][1]]);
        const publication=['m7h_01_complete_only','m7h_02_interruption','m7h_03_locked','m7h_04_faults',
            'm7h_05_late_work','m7h_06_reuse','m7h_07_foreign_objects','m7h_08_rebuild'];
        await tests('publication','timing_snapshot',publication.map(n=>'report_cases::publication::'+n));
        await tests('report','timing_snapshot',[
            ...['m7a_01_paging','m7a_02_frozen_while_busy','m7a_03_identities','m7a_04_t16','m7a_05_classification',
                'm7a_06_cutoff','m7a_07_partial','m7a_08_periods','m7a_09_failed_page','m7c_allowlist','m7f_documents'].map(n=>'report_cases::'+n),
            'report_fixture::m7b_v01_rust_engine','report_fixture::m7c_single_document']);
        if(!portable)await tests('resident','resident_product',['m7i_short_and_rebuild_are_isolated','m7i_pipe_waits_for_publication_and_honors_pause','m7i_unavailable_and_single_log_recover']);
        if(!portable)for(const [target,name] of Object.entries({
            cli:'unimplemented_and_invalid_requests_have_no_side_effects',
            timing_pipeline:'m4g_09_cli_remains_separate_and_explicit_source_does_not_fall_back',
            storage_verify:'arguments_and_version_pass_through_without_touching_storage',
            recovery_pipeline:'m5f_08_explicit_root_and_release_cli_are_isolated',
            resident_host:'m6a_07_existing_mode_dispatch_keeps_the_short_lifecycle_contract',
            lifecycle:'dispatch_can_return_without_initializing'
        }))await tests(target,target,[name]);
        if(desktop&&completed.has('release-empty')&&completed.has('owner')){
            await tests('desktop','resident_product',['desktop::m8d_01_desktop'],{interactive:true,vars:{ATLAS_TEST_M8_DESKTOP:'offline-disposable'}});
            if(completed.has('desktop'))await step('observation',async()=>{
                const out=completed.get('desktop');
                for(const key of Object.keys(prompts))requireThat(out.includes('OBS '+key));
                await observe();
            });
        }
        if(!portable)await step('worktree',async()=>{
            await run('git.exe',['diff','--check'],15);
            await run('git.exe',['diff','--cached','--check'],15);
        });
    }
    const list=candidate?inventory:inventory.slice(0,9);
    for(const row of list)receipt(row[0],verifyGroup(...row));
    exact([...results.keys()],candidate?full:full.slice(0,9));
}
(async()=>{
    let code=0;
    try{
        if(fault){
            await negative();console.log('negative control unexpectedly accepted');return;
        }
        await verify();
        if(failed.length||[...results.values()].includes('FAIL'))code=1;
        else if([...results.values()].includes('BLOCKED'))code=2;
    }catch(e){
        console.log(fault?'negative control rejected':'verification incomplete');
        code=1;
    }finally{
        if(dir){
            try{
                // Windows may create this empty cache skeleton under a private LOCALAPPDATA.
                for(const leaf of ['local/Microsoft/Windows/Caches','local/Microsoft/Windows','local/Microsoft','local','tmp']){
                    const entry=path.join(dir,leaf);
                    if(!fs.existsSync(entry))continue;
                    requireThat(fs.lstatSync(entry).isDirectory()&&fs.realpathSync(entry)===entry);
                    fs.rmdirSync(entry);
                }
                fs.rmdirSync(dir);console.log('cleanup PASS');
            }catch{console.log('cleanup FAIL retained isolated resources');code=1;}
        }
        const ms=elapsed();
        console.log('groups='+results.size+' elapsed_ms='+ms+' over_budget='+(ms>(candidate?600000:90000))+' exit='+code);
        if(portable&&process.env.ATLAS_M8_KIT_MODE===option){
            try{
                fs.writeFileSync(path.join(process.env.ATLAS_M8_WORK,'summary.json'),
                    JSON.stringify({...evidence,groups:Object.fromEntries(results),failed,ms,exit:code},null,2)+'\n',{flag:'wx'});
            }catch{console.log('receipt write failed');code=1;}
        }
        process.exitCode=code;
    }
})();
