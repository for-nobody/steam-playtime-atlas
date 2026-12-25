// M11 Windows release checks. No network, remote writes or interactive desktop tests.
// See docs/design/M11/RELEASE.md. Keep test and final CARGO_TARGET_DIR separate.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const {spawnSync} = require('node:child_process');
const {randomUUID} = require('node:crypto');
const {
    version,root,product,read,hash,sha,check,regular,outside,within,replace,receipt,head,freeze,verifySource,
    inventory,sameInputs,validateVersion,validateDocs,validateBinary,checkIdentity,packageStep
} = require('./m11-artifacts.cjs');
const env = process.env;
const flags = ['--locked','--offline','--release'];
const ignored = ['desktop::m8d_01_desktop','m9_resources::record'];
const batchCases = ['mixed','daily','short','locales','large'];
const batchTests = batchCases.map(name=>'m10_startup::m11_batch::m11j1_'+name);
const concurrent = 'm10::m11j1_concurrent';
const anchors = [
    'f01_and_g01_keep_generation_and_line_order',
    'ordinary_sqlite_reads_its_own_data_and_rejects_encrypted_schema',
    'm4e_01_per_app_and_global_unions_have_independent_totals',
    'm4f_01_ordinary_midnight_preserves_the_whole_session',
    'r02_recover_exit_and_reopen','l01_pause_resume_and_reopen',
    'm7i_short_and_rebuild_are_isolated','edit_cases::m8a_02_chains',
    'edit_cases::m8b_02_replay','edit_cases::host::m8c_02_boundary',
    'm8d_01_editor_owner','edit_cases::host::m8d_02_03_browser',
    'upgrade::m10a_languages','upgrade::m10a_encrypted_v1_upgrade_and_failures',
    'version_exits_without_creating_files','help_is_read_only',
    ...['m10b_original_endpoints_and_exceptions','m10b_live_review','m10c_chunks','m10c_scale',
        'm10c_failure_stale_and_undo','m10c_selection','m10c_independent_edits_and_conflicts',
        'm10d_calendar_projections','m10d_calendar_choices','m10_calendar_visibility',
        'm10e_languages','m10e_wallpaper','m10e_authority'].map(n=>'m10::'+n),
    ...['first_foreground','remaining','fallback_and_dismiss','tray_paused'].map(n=>'m10_startup::m10e_'+n),
    'm10_startup::m11a_processed_v01_opens_once_and_cancels_without_revisions',
    'm10_startup::m11a_browsing_releases_acquisition_and_coalesces_foregrounds',
    'm10_startup::m11a_no_snapshot_does_not_rebuild_on_fallback',
    'm10_startup::m11b_welcome','m10_startup::m11b_large',
    'm11_authority::m11a_07_object_action_cancel_and_receipt',
    'm11_authority::m11a_07_guide_rotation_and_batch_boundaries',
    'm11_authority::m11a_03_idle_and_absolute_clock',
    'm11_authority::m11b_resume_is_bounded_and_requires_a_fresh_preview',
    'm10::m11f_preferences','m11f_migration_preserves_v1_and_v2_settings_and_interruptions',
    'resident::chooser::tests::m11g_dialog_layout_and_keys',
    'resident::tray::tests::m11g_unshown_menu_order_and_dispatch',
    'm10_startup::m11_entry::m11g_choice_without_writer_and_read_only_report',
    'm10_startup::m11_entry::m11g_paused_tray_destinations_and_close_all',
    'm10_startup::m11_entry::m11g_standalone_process_reclaims_last_tab',
    'm11_smoke::isolated_product',
    ...batchTests,concurrent,
    'launch_preference_preserves_legacy_front_and_background_without_migration',
    'unknown_partial_paused_and_failed_statuses_remain_distinguishable',
    'repeatedly_building_native_menus_releases_all_user_handles'
];

function run(exe,args,label,quiet=false,includeStderr=false,cwd=root) {
    const start = Date.now();
    if (!quiet) console.log('START '+label);
    const result = spawnSync(exe,args,{cwd,env,encoding:'utf8',windowsHide:true,maxBuffer:64*1024*1024});
    const stdout = (result.stdout || '').replaceAll('\r','');
    const stderr = (result.stderr || '').replaceAll('\r','');
    if (!quiet) {
        if (stdout) process.stdout.write(stdout);
        if (stderr) process.stderr.write(stderr);
        console.log('END '+label+' code='+result.status+' ms='+(Date.now()-start));
    }
    check(!result.error && result.status===0,label+' failed or incomplete');
    return includeStderr ? stdout+'\n'+stderr : stdout;
}
function frontend(inputs) {
    validateDocs();
    run(process.execPath,['scripts/m11-controls.cjs'],'release controls');
    const scripts = inputs.files.filter(n=>/\.(?:c?js|mjs)$/.test(n));
    for (const file of scripts) run(process.execPath,['--check',file],'syntax '+file,true);
    console.log('JS syntax files='+scripts.length);
    for (const [script,patterns] of [
        ['scripts/m11-plan.cjs',[/M11 cards=11 cases=77/]],
        ['scripts/m11-j1.cjs',[/M11J1 (?:IN_PROGRESS|DONE) .*\(structure \+ fixture arithmetic only\)/]],
        ['scripts/m10-locales.cjs',[/catalog=\d+ locales=4 negatives=5 plural=0\/1\/2/]],
        ['tests/report/shared.cjs',[/4 locales/,/7 counts x 0\/1\/2/]],
        ['tests/report/analytics.cjs',[/V01 84 \+ empty 12, boundary groups 10, tick comparisons 800 passed/]],
        ['scripts/m8-preview-check.cjs',[/6 snapshots matched, 3 negative controls rejected/,/global \+195 min/]],
        ['scripts/m10-reference.cjs',[/vectors=13 reference=ok analytics=ok product_projection=not_supplied/]],
        ['scripts/m11-ux-check.cjs',[/W18: 4 games, 18 sessions, 6 days, 1400 min/,/S321 \+465\/\+255 min/,
            /120 min, 5 parts\. Two-game midnight: 4 parts/]]
    ]) {
        const result = run(process.execPath,[script,...(script.endsWith('plan.cjs')?['check']:[])],script);
        check(patterns.every(re=>re.test(result)),'missing assertions from '+script);
    }
}

// Discover the tests from the same compiled configuration. Verify names, counts
// and ignored identities per binary, even where different binaries reuse names.
function catalog(list,targets) {
    const groups = [];
    let names = [];
    for (const row of list.split('\n')) {
        if (row.endsWith(': test')) names.push(row.slice(0,-6));
        const end = row.match(/^(\d+) tests?, 0 benchmarks?$/);
        if (end) {
            check(names.length===Number(end[1]) && names.length===new Set(names).size,'partial or duplicate test listing');
            groups.push(names.sort());
            names = [];
        }
    }
    check(groups.length===targets.length && names.length===0,'missing test target');
    for (let i=0;i<groups.length;i++) check(groups[i].length || targets[i]==='main','empty target '+targets[i]);
    return groups;
}
function regression(output,groups,targets,required=anchors,log=console.log) {
    const blocks = output.split(/^(?=running \d+ tests?$)/m).filter(s=>s.startsWith('running '));
    check(blocks.length===groups.length && targets.length===groups.length && blocks.length,'missing test run');
    const successes = new Set();
    const summary = {};
    let passed = 0;
    for (const [i,block] of blocks.entries()) {
        const target = targets[i];
        check(Number(block.match(/^running (\d+) tests?$/m)?.[1])===groups[i].length,'incorrect run size '+target);
        const totals = [...block.matchAll(/^test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; 0 measured; 0 filtered out;/gm)];
        check(totals.length===1,'failed or filtered tests in '+target);
        const ok = [...block.matchAll(/^test (\S+) \.\.\. ok$/gm)].map(m=>m[1]);
        const skipped = [...block.matchAll(/^test (\S+) \.\.\. ignored(?:,.*)?$/gm)].map(m=>m[1]);
        check(skipped.length===+totals[0][2] && ok.length===+totals[0][1] &&
            skipped.sort().join() === (target==='resident_product' ? ignored.join() : ''),'unexpected pass/ignore count '+target);
        check([...ok,...skipped].sort().join('\n')===groups[i].join('\n'),'missing or extra test name '+target);
        ok.forEach(k=>successes.add(k));
        summary[target] = {passed:ok.length,ignored:skipped.length};
        passed += ok.length;
        log('target='+target+' passed='+ok.length+' ignored='+skipped.length);
    }
    for (const key of required) check(successes.has(key),'missing required test '+key);
    log('regression passed='+passed+' targets='+targets.length+' anchors='+required.length+' ignored='+ignored.length);
    return {passed,summary};
}
function batchSmoke(result) {
    for (const mode of ['batch','revert']) {
        check(result.includes('P7 mode='+mode+' closed_ms=') &&
            result.includes('M11 product '+mode+' verify=ok rebuild_bytes=') &&
            result.includes('M11J1 '+mode+' selected=2 commits=1 preview_ms='),
            'missing batch product observation '+mode);
    }
    check(result.includes('M11J1 offline copies=2 confirmed_min=130 restored_min=90 script_errors=0 other_requests=0') &&
        result.includes('M11J1 smoke eligible=2,0,2 members=2 undo=2 offline=2'),'incomplete batch smoke');
}
function focusedTests() {
    const tests = [
        ['timing_snapshot',['m10::m10d_calendar_projections','m10::m10c_scale','m10::m10e_languages',concurrent]],
        ['resident_product',['m10_startup::m10e_tray_paused','m10_startup::m10e_first_foreground',
            'm10_startup::m11b_welcome','m10_startup::m11_entry::m11g_standalone_process_reclaims_last_tab',
            'm11_smoke::isolated_product',...batchTests]]
    ];
    for (const [target,names] of tests) {
        if (target==='resident_product') env.ATLAS_TEST_M11_SAMPLE = '1';
        const result = run('cargo.exe',['test',...flags,'--test',target,'--','--exact',...names,
            '--nocapture','--test-threads=1'],'focused '+target,false,true);
        delete env.ATLAS_TEST_M11_SAMPLE;
        check(result.includes('test result: ok. '+names.length+' passed; 0 failed; 0 ignored;') &&
            names.every(k=>result.includes('test '+k+' ...')),'focused tests incomplete');
        if (target==='timing_snapshot') {
            check(result.includes('M10 projections=13 rust+preview+rebuild+html negative=2') &&
                result.includes('M10 S4 count=2048 ') && result.includes('M10 S4 count=1024 '),'missing S4 or actual projection');
            for (const mode of [0,1]) for (const lang of [1,2,3,4]) {
                check(result.includes('S11 mode='+mode+' language='+lang+' switch_ms='),'incomplete language matrix');
            }
        } else {
            for (const kind of ['full','browse']) for (const lang of [1,2,3,4]) {
                check(result.includes('S13 '+kind+' language='+lang+' sync=1 launches=1'),'incomplete startup matrix');
            }
            for (const lang of [1,2,3]) {
                check(result.includes('S13 welcome language='+lang+' sync=1 launches=1') &&
                    result.includes('S13 welcome language='+lang+' dispatch_ms='),'missing welcome timing');
            }
            check(result.includes('S13 tray paused guide_to_browse=1 close_ms='),'missing paused tray observation');
            for (const mode of ['close','timeout']) {
                check(result.includes('M11G P6 '+mode+' tabs=2 first_close_kept_other=1 final_listeners=0 process_exit_ms='),
                    'missing foreground shutdown measurement');
            }
            for (const phase of ['browse','edit']) for (const proc of ['product','edge_main']) {
                check(result.includes('P7 '+phase+' '+proc+' private_bytes='),'missing interactive resource observation');
            }
            check(result.includes('P7 mode=save closed_ms=') && result.includes('P7 mode=undo closed_ms=') &&
                result.includes('form_ms=') && result.includes('save_ms='),'missing interactive timings');
            for (const name of batchCases) check(result.includes('M11 batch '+name+' ok'),'missing batch case '+name);
            batchSmoke(result);
        }
    }
}
function resourceReceipt(s,size) {
    const rows = [...s.matchAll(/M9 (?:WORKER|PRODUCT) [^\r\n]+/g)].map(m=>m[0]);
    check(s.includes('test m9_resources::record ...') && s.includes('test result: ok. 1 passed; 0 failed; 0 ignored;') &&
        rows.length===4 && rows.slice(0,3).every(row=>row.startsWith('M9 WORKER ')) &&
        rows[3].startsWith('M9 PRODUCT '),'missing measurement or test receipt');
    const values = Object.fromEntries([...rows.join(' ').matchAll(/(\w+)=(-?\d+(?:[.,]\d+)?)/g)].map(
        ([,k,v])=>[k,Number(v.replace(',','.'))]));
    for (const field of ['seconds','logical','cpu_percent','samples','private_ws_mean_mb','private_ws_peak_mb',
        'private_ws_delta_mb','private_commit_peak_mb','process_write_bytes','handles_before','handles_after',
        'threads_before','threads_after','exe_bytes','report_us','html_bytes','unchanged']) {
        check(Number.isFinite(values[field]),'missing measurement '+field);
    }
    check(values.seconds>=60 && values.samples>1 && values.logical>0 && values.exe_bytes===size &&
        values.report_us>0 && values.html_bytes>0 && values.unchanged===1,'inconsistent resource sample');
    return values;
}
function prepare(mode) {
    check(process.platform==='win32' && process.arch==='x64','Windows x64 required');
    const target = env.CARGO_TARGET_DIR;
    check(target && path.isAbsolute(target),'set CARGO_TARGET_DIR');
    if (['build','build-j1'].includes(mode)) check(!fs.existsSync(target),'refusing an existing build directory');
    for (const key of Object.keys(env)) {
        if (/^ATLAS_/i.test(key)) check(/^ATLAS_(?:TEST_SQLITE3|TEST_BROWSER|M11_TEST_DIR|M11_RUST_SYSROOT)$/i.test(key),
            'remove stale test controls');
        check(!env[key] || !/^(?:RUSTC(?:_WORKSPACE)?_WRAPPER|CARGO_BUILD_(?:BUILD_DIR|TARGET|TARGET_DIR|RUSTC(?:_WORKSPACE)?_WRAPPER)|RUSTFLAGS|.*OPENSSL_(?:DIR|LIB_DIR|INCLUDE_DIR|NO_VENDOR))$/i.test(key),
            'review compiler, target and OpenSSL overrides');
    }
    check(env.OPENSSL_RUST_USE_NASM==='0' && path.isAbsolute(env.OPENSSL_SRC_PERL || '') &&
        fs.statSync(env.OPENSSL_SRC_PERL).isFile(),'configure native Perl');
    if (mode==='test') regular(env.ATLAS_TEST_SQLITE3);
    outside(env.CARGO_HOME);
    outside(os.tmpdir());
    const local = outside(env.LOCALAPPDATA);
    check(env.USERPROFILE && path.relative(path.join(env.USERPROFILE,'AppData','Local'),local)!=='' &&
        !fs.existsSync(path.join(local,'SteamPlaytimeAtlas')),'use an empty, isolated app data directory');
    check((env.CL || '').toLowerCase().includes('/d1trimfile:') &&
        env.CL.toLowerCase().includes(target.toLowerCase()),'set MSVC /d1trimfile to the current target');
    const rustFlags = (env.CARGO_ENCODED_RUSTFLAGS || '').split('\x1f');
    check(rustFlags.some(f=>f.startsWith('--remap-path-prefix='+root+'=')),'configure Rust source path remapping');
    env.CARGO_NET_OFFLINE = 'true';
    env.CARGO_TERM_COLOR = 'never';
    env.CARGO_INCREMENTAL = '0';
    const rust = run('rustc.exe',['-vV'],'rustc');
    check(/^host: x86_64-pc-windows-msvc$/m.test(rust),'native MSVC toolchain required');
    const cargo = run('cargo.exe',['-V'],'cargo');
    const settings = hash(JSON.stringify([rust,cargo,rustFlags,env.VCToolsVersion,env.WindowsSDKVersion,
        env.CL.replace(target,'<target>'),env.OPENSSL_RUST_USE_NASM,sha(env.OPENSSL_SRC_PERL)]));
    return {target,settings};
}
function identify(exe) {
    validateBinary(read(regular(exe)));
    const line = run(exe,['--version'],'version',true).trim();
    check(line==='PlaytimeAtlas '+version,'wrong program version');
    const fingerprint = sha(exe);
    console.log(line+' bytes='+fs.statSync(exe).size+' sha256='+fingerprint);
    return fingerprint;
}
function test(target,settings,inputs) {
    outside(target,!fs.existsSync(target));
    const base = head(run);
    receipt(target,'j1-test',{complete:false});
    frontend(inputs);
    run('cargo.exe',['fmt','--all','--check'],'format');
    run('cargo.exe',['clippy',...flags,'--all-targets','--','-D','warnings'],'strict Clippy');
    const cargo = ['test',...flags,'--all-targets','--'];
    const targets = ['lib','main',...fs.readdirSync(path.join(root,'tests'))
        .filter(n=>n.endsWith('.rs')).map(n=>n.slice(0,-3)).sort()];
    const list = run('cargo.exe',[...cargo,'--list','--format','pretty'],'list tests',true);
    const groups = catalog(list,targets);
    const listed = new Set(groups.flat());
    for (const name of [...anchors,...ignored]) check(listed.has(name),'missing required test '+name);
    const exe = path.join(target,'release',product);
    const initial = identify(exe);
    const html = fs.mkdtempSync(path.join(os.tmpdir(),'m11-'));
    env.ATLAS_TEST_BROWSER = 'msedge';
    env.ATLAS_TEST_HTML = html;
    const all = run('cargo.exe',[...cargo,'--test-threads=2','--format','pretty'],'all Release targets');
    delete env.ATLAS_TEST_HTML;
    const results = regression(all,groups,targets);
    const dashboard = run(process.execPath,['tests/report/browser.cjs',html],'offline dashboard');
    const states = run(process.execPath,['tests/report/state.cjs',html],'language independence');
    check(dashboard.includes('T22 first_ms=') && dashboard.includes('external requests / script errors 0') &&
        dashboard.includes('Navigation positions') && dashboard.includes('M11 calendar D2 games=100') &&
        dashboard.includes('329 records, history T16/T17') && states.includes('tiles=365 filters=6') &&
        states.includes('M11 records 240 games, D2 day slices, 5 versions') &&
        states.includes('4 locales'),'incomplete browser regressions');
    focusedTests();
    check(sha(exe)===initial,'candidate changed during test');
    sameInputs(inputs);
    check(base===head(run),'source base changed during test');
    replace(path.join(target,'m11-j1-inputs.sha256'),inputs.rows);
    receipt(target,'j1-test',{complete:true,id:randomUUID(),base,hash:initial,inputs:inputs.sum,settings,...results});
}
function checkedCandidate(dir,settings,inputs) {
    const previous = receipt(outside(dir),'j1-test');
    const file = regular(path.join(dir,'release',product));
    checkIdentity(previous,inputs,sha(file));
    check(previous.settings===settings && previous.passed>0 &&
        read(regular(path.join(dir,'m11-j1-inputs.sha256'))).toString()===inputs.rows,'test configuration or source list mismatch');
    return previous;
}
function record(target,settings,inputs) {
    const tested = checkedCandidate(target,settings,inputs);
    receipt(target,'j1-record',{complete:false});
    const exe = path.join(target,'release',product);
    const output = run('cargo.exe',['test',...flags,'--test','resident_product','--','--ignored','--exact',
        'm9_resources::record','--nocapture','--test-threads=1'],'worker and product sample');
    const sample = resourceReceipt(output,fs.statSync(exe).size);
    checkIdentity(tested,inputs,sha(exe));
    sameInputs(inputs);
    receipt(target,'j1-record',{complete:true,id:randomUUID(),test:tested.id,hash:tested.hash,inputs:inputs.sum,sample});
}
function evidence(dir,settings,inputs) {
    const tested = checkedCandidate(dir,settings,inputs);
    const recorded = receipt(dir,'j1-record');
    checkIdentity(recorded,inputs,tested.hash);
    check(recorded.test===tested.id && recorded.id && recorded.sample.seconds>=60,'missing matching test or sample');
    return {test:tested.id,record:recorded.id,hash:tested.hash,base:tested.base,settings,inputs:inputs.sum};
}
function freezeJ1(target,settings,inputs) {
    const prior = evidence(target,settings,inputs);
    check(prior.base===head(run),'source base changed after test');
    receipt(target,'j1-frozen',{complete:false});
    const source = freeze(run,inputs,target);
    verifySource(run,inputs,source);
    check(JSON.stringify(evidence(target,settings,inputs))===JSON.stringify(prior),'candidate changed during freeze');
    receipt(target,'j1-frozen',{complete:true,source,...prior});
    console.log('M11J1 frozen test='+prior.test+' record='+prior.record+' inputs='+inputs.sum);
}
function nativeBuild(target) {
    const build = path.join(target,'release','build');
    const files = fs.readdirSync(build,{recursive:true});
    const libs = {};
    const lines = files.filter(f=>['stdout','output'].includes(path.basename(f)) &&
        /^(?:openssl-sys|libsqlite3-sys)(?:-|[\\/])/.test(f))
        .map(f=>read(path.join(build,f)).toString()).join('\n').replaceAll('\r','').split('\n');
    check(lines.includes('cargo:vendored=1'),'no vendored OpenSSL build receipt');
    for (const lib of ['sqlcipher.lib','libcrypto.lib','libssl.lib']) {
        check(lines.includes('cargo:rustc-link-lib=static='+path.parse(lib).name),'no static link directive '+lib);
        const matches = files.filter(f=>path.basename(f)===lib);
        check(matches.length>0,'missing fresh '+lib);
        const file = path.join(build,matches[0]);
        libs[lib] = sha(regular(file));
        console.log(lib+' static=true bytes='+fs.statSync(file).size+' sha256='+libs[lib]);
    }
    return libs;
}
function remap(flags,dir) {
    const prefix = '--remap-path-prefix='+root+'=';
    const parts = flags.split('\x1f');
    check(parts.filter(f=>f.startsWith(prefix)).length===1 && !dir.includes('\x1f'),'ambiguous Rust source remapping');
    return parts.map(f=>f.startsWith(prefix) ? '--remap-path-prefix='+dir+'='+f.slice(prefix.length) : f).join('\x1f');
}
function build(target,settings,inputs,local=false) {
    const dir = outside(env.ATLAS_M11_TEST_DIR);
    check(!within(dir,target) && !within(target,dir),'separate candidate and clean targets required');
    const prior = evidence(dir,settings,inputs);
    let source = {kind:'committed',commit:head(run)};
    if (local) {
        const frozen = receipt(dir,'j1-frozen');
        check(Object.entries(prior).every(([k,v])=>frozen[k]===v) && frozen.source?.origin?.kind==='local-j1' &&
            frozen.source.origin.base===prior.base,'missing matching J1 freeze');
        source = frozen.source;
        check(source.dir===path.join(path.dirname(dir),'j1-source-'+inputs.sum.slice(0,20)) &&
            !within(source.dir,target) && !within(target,source.dir),'unexpected or overlapping snapshot directory');
    }
    verifySource(run,inputs,source);
    outside(target,true);
    // The compiler sees the same remapping and local Cargo configuration,
    // with the reviewed snapshot replacing only the physical workspace root.
    const original = env.CARGO_ENCODED_RUSTFLAGS;
    if (local) env.CARGO_ENCODED_RUSTFLAGS = remap(original,source.dir);
    try {
        run('cargo.exe',['build',...flags,'--bin','PlaytimeAtlas'],'clean build',false,false,source.dir || root);
    } finally { env.CARGO_ENCODED_RUSTFLAGS = original; }
    const exe = path.join(target,'release',product);
    const digest = identify(exe);
    const imports = run('dumpbin.exe',['/dependents',exe],'runtime dependencies');
    check(!/(?:libssl|libcrypto|sqlcipher|sqlite3)[^.\r\n]*\.dll/i.test(imports),'unexpected native dependency');
    const libs = nativeBuild(target);
    sameInputs(inputs);
    verifySource(run,inputs,source);
    check(JSON.stringify(evidence(dir,settings,inputs))===JSON.stringify(prior),'candidate changed during build');
    receipt(target,'build',{complete:true,id:randomUUID(),hash:digest,inputs:inputs.sum,settings,source,prior,libs});
}
function smoke(inputs) {
    const final = outside(env.CARGO_TARGET_DIR);
    const testDir = outside(env.ATLAS_M11_TEST_DIR);
    check(final!==testDir,'separate candidate and clean targets required');
    receipt(final,'smoke',{complete:false});
    packageStep('audit',[],run);
    const asset = receipt(final,'package');
    const unpacked = path.join(asset.out,'unpacked',product);
    check(sha(unpacked)===asset.hash,'unexpected unpacked program');
    // Keep test binaries in their own target. The chosen product path and
    // digest are sent only to the test host, never to a production code path.
    const original = env.CL;
    env.CL = original.replace(env.CARGO_TARGET_DIR,testDir);
    env.CARGO_TARGET_DIR = testDir;
    const {settings} = prepare('record');
    const prior = evidence(testDir,settings,inputs);
    check(JSON.stringify(receipt(final,'build').prior)===JSON.stringify(prior),'candidate changed after build');
    env.ATLAS_M11_SMOKE_EXE = unpacked;
    env.ATLAS_M11_SMOKE_SHA256 = asset.hash;
    const output = run('cargo.exe',['test',...flags,'--test','resident_product','--','--exact',
        'm11_smoke::isolated_product','--nocapture','--test-threads=1'],'unpacked product and isolated host',false,true);
    check(output.includes('M11 product unpacked=true sha256='+asset.hash) &&
        output.includes('M11 smoke EXE=version,verify,report,import,browse,save,undo,close offline=2 rejected=5') &&
        output.includes('test result: ok. 1 passed; 0 failed; 0 ignored;'),'incomplete smoke run');
    batchSmoke(output);
    check(JSON.stringify(evidence(testDir,settings,inputs))===JSON.stringify(prior),'candidate changed during smoke run');
    delete env.ATLAS_M11_SMOKE_EXE;
    delete env.ATLAS_M11_SMOKE_SHA256;
    env.CARGO_TARGET_DIR = final;
    env.CL = original;
    packageStep('audit',[],run);
    sameInputs(inputs);
    receipt(final,'smoke',{complete:true,build:asset.build,inputs:inputs.sum,hash:asset.hash,zip:asset.zip,prior,
        batch:{eligible:[2,0,2],members:2,undo:2,offline:2}});
}
function main([mode,...args]) {
    const expected = {check:0,test:0,record:0,build:0,'freeze-j1':0,'build-j1':0,notices:1,stage:3,seal:1,audit:0,smoke:0};
    check(args.length===expected[mode],
        'use check | test | record | freeze-j1 | build-j1 | build | notices <new file> | audit | smoke');
    validateVersion(...['Cargo.toml','Cargo.lock'].map(file=>read(file).toString().replaceAll('\r','')));
    check(read('LICENSE').toString().startsWith('MIT License'),'project license missing');
    if (mode==='notices') {
        check(path.isAbsolute(args[0]),'absolute notices path required');
        outside(path.dirname(args[0]));
        const terms = require('./m11-notices.cjs').generate(run,version);
        fs.writeFileSync(args[0],terms,{flag:'wx'});
        check(read(args[0]).toString()===terms,'notices read-back failed');
        return;
    }
    if (['stage','seal','audit'].includes(mode)) return packageStep(mode,args,run);
    const inputs = inventory();
    console.log('version='+version+' input_files='+inputs.files.length+' inputs_sha256='+inputs.sum+' lock_sha256='+sha('Cargo.lock'));
    if (mode==='check') {
        frontend(inputs);
        sameInputs(inputs);
        return;
    }
    if (mode==='smoke') return smoke(inputs);
    const {target,settings} = prepare(mode);
    if (mode==='build-j1') return build(target,settings,inputs,true);
    ({test,record,build,'freeze-j1':freezeJ1})[mode](target,settings,inputs);
}
if (require.main===module) {
    try { main(process.argv.slice(2)); }
    catch (e) {
        console.error('M11 incomplete. '+(e.code || e.message));
        process.exitCode=1;
    }
}
module.exports = {catalog,regression,resourceReceipt,ignored,anchors,remap,batchSmoke};
