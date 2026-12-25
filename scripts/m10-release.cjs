// M10 local checks only. No git changes, uploads, desktop acceptance or VM scripts.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const {createHash} = require('node:crypto');
const {spawnSync} = require('node:child_process');
const root = fs.realpathSync(path.resolve(__dirname, '..'));
const version = '1.1.0';
const product = 'PlaytimeAtlas.exe';
const read = p => fs.readFileSync(path.resolve(root, p));
const sha = p => createHash('sha256').update(read(p)).digest('hex');
const check = (ok, why) => { if (!ok) throw new Error(why); };
const env = process.env;

function run(exe, args, label, silent = false) {
    const start = Date.now();
    console.log('START ' + label);
    const result = spawnSync(exe, args, {
        cwd: root, env, encoding: 'utf8', windowsHide: true, maxBuffer: 32 * 1024 * 1024,
        stdio: ['ignore', 'pipe', silent ? 'pipe' : 'inherit']
    });
    if (!silent && result.stdout) process.stdout.write(result.stdout);
    console.log('END ' + label + ' code=' + result.status + ' ms=' + (Date.now() - start));
    check(!result.error && result.status === 0, label + ' failed or incomplete');
    return result.stdout.replaceAll('\r', '');
}

function manifest() {
    const toml = read('Cargo.toml').toString().replaceAll('\r', '');
    const lock = read('Cargo.lock').toString().replaceAll('\r', '');
    const entry = 'name = "steam-playtime-atlas"\nversion = "' + version + '"\n';
    check(toml.includes('[package]\n' + entry) && lock.includes('[[package]]\n' + entry),
        'package version mismatch');
    check(/^license = "MIT"$/m.test(toml) && /^publish = false$/m.test(toml),
        'unexpected license or Cargo registry setting');
    const terms = read('LICENSE').toString();
    check(terms.startsWith('MIT License') && terms.includes('Permission is hereby granted') &&
        terms.includes('THE SOFTWARE IS PROVIDED "AS IS"'), 'MIT text missing');
    console.log('package=' + version + ' license=MIT lock_sha256=' + sha('Cargo.lock'));
}
function inventory() {
    const entries = ['Cargo.toml','Cargo.lock','.cargo/config.toml'];
    for (const dir of ['src','tests','scripts']) {
        const visit = folder => {
            for (const item of fs.readdirSync(path.join(root,folder),{withFileTypes:true})) {
                const name = folder+'/'+item.name;
                if (item.isDirectory()) visit(name);
                else { check(item.isFile(), 'unexpected link'); entries.push(name); }
            }
        };
        visit(dir);
    }
    for(const name of ['cases.json','QUICKSTART.md','RELEASE_NOTES.md'])entries.push('docs/design/M10/'+name);
    const rows=entries.sort().map(name=>sha(name)+'  '+name+'\n').join('');
    const sum=createHash('sha256').update(rows).digest('hex');
    console.log('input_files='+entries.length+' input_sha256='+sum);
    return {sum,rows};
}
function validateCandidate(bytes) {
    check(bytes.subarray(0,2).toString()==='MZ' && bytes.includes(Buffer.from('PlaytimeAtlas '+version+'\n')),
        'wrong candidate version');
}
function checkNotices(bytes) {
    const terms=bytes.toString();
    check(/SQLCipher/i.test(terms)&&/OpenSSL/i.test(terms)&&!/\b(TODO|FIXME|PLACEHOLDER)\b/i.test(terms),
        'third-party notices missing');
}
function negativeControls() {
    const assert=require('node:assert/strict');
    const guide=read('docs/design/M10/QUICKSTART.md').toString();
    for(const label of ['简体中文','繁體中文','English','日本語']){
        check(guide.includes('## '+label),'missing quickstart translation');
    }
    for(const block of guide.split(/^## /m).slice(1)){
        for(const item of ['--dashboard','--report','--once','Dashboard.html','playtime.db','playtime.key']){
            check(block.includes(item),'incomplete quickstart section '+item);
        }
    }
    check(outside(os.tmpdir()),'use external TEMP for synthetic cases');
    const base=fs.mkdtempSync(path.join(os.tmpdir(),'atlas-package-check-')),dir=path.join(base,'sample');
    fs.mkdirSync(dir);
    const dest=name=>path.join(dir,name);
    const notices=path.join(base,'test-only.txt');
    fs.writeFileSync(notices,'Synthetic control SQLCipher OpenSSL');
    for (const k of ['LICENSE','QUICKSTART.md','THIRD-PARTY-NOTICES.txt']){
        fs.copyFileSync(k==='LICENSE'?path.join(root,k):k==='QUICKSTART.md'?path.join(root,'docs/design/M10',k):notices,dest(k));
    }
    const old=Buffer.from('MZ PlaytimeAtlas 1.0.0\n');
    fs.writeFileSync(dest(product),old);
    const attempt=()=>audit(dir,sha(dest(product)),notices);
    assert.throws(attempt,/wrong candidate version/);
    assert.throws(()=>audit(dir,'0'.repeat(64),notices),/unexpected file contents/);
    fs.writeFileSync(dest(product),'MZ PlaytimeAtlas '+version+'\n');
    fs.copyFileSync(path.join(root,'docs/design/M9/QUICKSTART.md'),dest('QUICKSTART.md'));
    assert.throws(attempt,/unexpected file contents QUICKSTART/);
    fs.unlinkSync(dest('QUICKSTART.md'));
    assert.throws(attempt,/unexpected or missing/);
    fs.writeFileSync(dest('QUICKSTART.md'),guide);
    fs.writeFileSync(dest('unexpected.txt'),'synthetic');
    assert.throws(attempt,/unexpected or missing/);
    assert.throws(()=>checkNotices(Buffer.from('TODO SQLCipher OpenSSL')));
    console.log('package negatives=6 (synthetic files only)');
}
function frontend() {
    negativeControls();
    run(process.execPath, ["scripts/m10-locales.cjs"],"M10 catalog");
    run(process.execPath, ["scripts/m10-reference.cjs"],"M10 vectors");
    for (const script of ['src/report/app.js','src/report/review.js','src/report/background.js','src/report/i18n.js',
        'tests/report/m10.cjs','tests/report/marker.cjs','tests/report/startup.cjs','tests/report/wall.cjs','tests/report/state.cjs','src/report/server/editor.js','tests/report/editor.cjs',
        'tests/report/browser.cjs','scripts/m8-preview-check.cjs','tests/report/analytics.cjs']) {
        run(process.execPath, ['--check', script], script);
    }
    const preview = run(process.execPath, ['scripts/m8-preview-check.cjs', '.'], 'M8 preview');
    const stats = run(process.execPath, ['tests/report/analytics.cjs'], 'M7 analytics');
    check(preview.includes('6 snapshots matched, 3 negative controls rejected') &&
        stats.includes('tick comparisons 800 passed'), 'missing numerical receipts');
}
function outside(p) {
    const rel = path.relative(root, fs.realpathSync(p));
    return path.isAbsolute(rel) || rel === '..' || rel.startsWith('..' + path.sep);
}
function prepare(mode) {
    check(process.platform === 'win32' && process.arch === 'x64', 'Windows x64 required');
    const rust = run('rustc.exe', ['-vV'], 'rustc');
    check(/^host: x86_64-pc-windows-msvc$/m.test(rust), 'expected native MSVC toolchain');
    check(!env.CARGO_BUILD_TARGET && !env.RUSTC_WRAPPER && !env.RUSTC_WORKSPACE_WRAPPER &&
        !env.OPENSSL_DIR && !env.OPENSSL_LIB_DIR && !env.OPENSSL_NO_VENDOR, 'review target, wrappers or OpenSSL overrides');
    check(env.OPENSSL_RUST_USE_NASM === '0' && path.isAbsolute(env.OPENSSL_SRC_PERL || '') &&
        fs.statSync(env.OPENSSL_SRC_PERL).isFile(), 'configure native Perl and vendored OpenSSL');
    if (mode === 'test') {
        check(path.isAbsolute(env.ATLAS_TEST_SQLITE3 || '') && fs.statSync(env.ATLAS_TEST_SQLITE3).isFile(),
            'ordinary SQLite control required');
    }
    check(!Object.keys(env).some(k => /^ATLAS_/i.test(k) &&
        k.toUpperCase() !== 'ATLAS_TEST_BROWSER' && k.toUpperCase() !== 'ATLAS_TEST_SQLITE3' && k.toUpperCase() !== 'ATLAS_RELEASE_TARGET_DIR'), 'unset stale test controls');
    const target = env.CARGO_TARGET_DIR;
    check(target && path.isAbsolute(target) && outside(os.tmpdir()) && outside(path.dirname(target)),
        'use absolute external target with an existing parent and external TEMP');
    if (mode === 'build') {
        check(!env.CARGO_BUILD_BUILD_DIR && !env.CARGO_BUILD_TARGET_DIR, 'remove Cargo directory overrides');
        fs.mkdirSync(target); // deliberately refuse an existing directory, even if it is empty
    } else if (mode === 'test' && !fs.existsSync(target)) {
        fs.mkdirSync(target);
    }
    check(outside(target) && fs.lstatSync(target).isDirectory(), 'external target required');
    env.CARGO_NET_OFFLINE = 'true';
    env.CARGO_TERM_COLOR = 'never';
    env.CARGO_INCREMENTAL = '0';
    return path.join(target, 'release', product);
}
function identify(exe) {
    const line = run(exe, ['--version'], 'version', true);
    check(line.trim() === 'PlaytimeAtlas ' + version, 'unexpected executable version');
    const bytes=read(exe);
    validateCandidate(bytes);
    for (const name of [root,env.USERPROFILE,env.CARGO_TARGET_DIR,env.CARGO_HOME].filter(Boolean)){
        for(const enc of ['utf8','utf16le'])for(const p of [name,name.replaceAll('\\','/')]){
            check(!bytes.includes(Buffer.from(p,enc)),'absolute build path in EXE');
        }
    }
    check(!/[a-z]:[\\/][^\x00\r\n]{0,300}\.pdb/i.test(bytes.toString('latin1')),'absolute symbol path');
    const fingerprint = sha(exe);
    console.log(line.trim() + ' bytes=' + fs.statSync(exe).size + ' sha256=' + fingerprint);
    return fingerprint;
}
const ignored = ['desktop::m8d_01_desktop', 'm9_resources::record'];
const anchors = [
    'upgrade::m10a_languages','upgrade::m10a_encrypted_v1_upgrade_and_failures','help_is_read_only',
    ...['m10b_original_endpoints_and_exceptions','m10b_live_review','m10c_chunks','m10c_scale',
        'm10c_failure_stale_and_undo','m10c_selection','m10c_independent_edits_and_conflicts',
        'm10d_calendar_projections','m10d_calendar_choices','m10_calendar_visibility','m10e_languages','m10e_wallpaper','m10e_authority'].map(n=>'m10::'+n),
    ...['first_foreground','remaining','fallback_and_dismiss','tray_paused'].map(n=>'m10_startup::m10e_'+n),
    'f01_and_g01_keep_generation_and_line_order',
    'ordinary_sqlite_reads_its_own_data_and_rejects_encrypted_schema',
    'm4e_01_per_app_and_global_unions_have_independent_totals',
    'm4f_01_ordinary_midnight_preserves_the_whole_session',
    'r02_recover_exit_and_reopen', 'l01_pause_resume_and_reopen',
    'm7i_short_and_rebuild_are_isolated', 'edit_cases::m8a_02_chains',
    'edit_cases::m8b_02_replay', 'edit_cases::host::m8c_02_boundary',
    'm8d_01_editor_owner', 'edit_cases::host::m8d_02_03_browser'
];
function regression(output) {
    const lines = output.replaceAll('\r','').split('\n');
    const totals = [...output.matchAll(/test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out/g)];
    check(totals.length > 0 && totals.every(m => +m[2] === 0 && +m[4] === 0 && +m[5] === 0),
        'missing totals, failed or filtered tests');
    const targets=['lib','main',...fs.readdirSync(path.join(root,'tests')).filter(k=>k.endsWith('.rs')).map(k=>k.slice(0,-3)).sort()];
    check(totals.length===targets.length,'missing test target');
    for(const [i,m] of totals.entries()){
        check((+m[1]>0 || targets[i]==='main') && +m[3]===(targets[i]==='resident_product'?2:0),'unexpected empty or ignored tests');
        console.log('target='+targets[i]+' passed='+m[1]+' ignored='+m[3]);
    }
    const passed = totals.reduce((n,m) => n + Number(m[1]), 0);
    const skipped = totals.reduce((n,m) => n + Number(m[3]), 0);
    check(skipped === ignored.length && ignored.every(k => lines.some(s => s.startsWith('test ' + k + ' ... ignored'))),
        'review ignored test inventory');
    for (const k of anchors) {
        check(lines.includes('test ' + k + ' ... ok'), 'missing test receipt ' + k);
    }
    check(passed >= anchors.length, 'empty test run');
    console.log('regression passed=' + passed + ' ignored=' + skipped + ' targets=' + totals.length);
}
function resourceReceipt(s) {
    check(/test result: ok\. 1 passed; 0 failed; 0 ignored;/.test(s) && s.includes('M9 WORKER seconds=') &&
        s.includes('private_ws_mean_mb=') && s.includes('process_write_bytes=') &&
        /M9 PRODUCT exe_bytes=[1-9]\d* report_us=\d+ html_bytes=[1-9]\d* unchanged=1/.test(s),
        'incomplete resource sample');
}
function audit(dir, fingerprint, notices) {
    check(dir && notices && /^[a-f0-9]{64}$/i.test(fingerprint || ''), 'audit <folder> <EXE SHA256> <reviewed notices>');
    dir = path.resolve(dir);
    check(outside(dir) && fs.lstatSync(dir).isDirectory(), 'use an external package directory');
    const files = {'LICENSE':'LICENSE', 'QUICKSTART.md':'docs/design/M10/QUICKSTART.md',
        'THIRD-PARTY-NOTICES.txt':path.resolve(notices)};
    const expected = [...Object.keys(files),product].sort();
    check(JSON.stringify(fs.readdirSync(dir).sort()) === JSON.stringify(expected), 'unexpected or missing package entries');
    for (const key of expected) {
        const file = path.join(dir,key);
        const st = fs.lstatSync(file);
        check(st.isFile() && st.size > 0, 'expected regular nonempty file ' + key);
        const digest = key === product ? fingerprint.toLowerCase() : sha(files[key]);
        check(sha(file) === digest, 'unexpected file contents ' + key);
        if(key===product)validateCandidate(read(file));
        if(key==='THIRD-PARTY-NOTICES.txt')checkNotices(read(file));
    }
    console.log('four expected files, contents match approved inputs');
}
function main([mode,...args]) {
    manifest();
    if (mode === 'check' && !args.length) {frontend(); inventory();return;}
    if (mode === 'audit' && args.length === 3) return audit(...args);
    check(['test','record','build'].includes(mode) && !args.length,
        'use check | test | record | build | audit <folder> <EXE SHA256> <notices>');
    const exe = prepare(mode);
    const flags = ['--locked','--offline','--release'];
    const cargo = (cmd, ...tail) => run('cargo.exe', [cmd,...flags,...tail], 'cargo ' + cmd + ' ' + mode);
    if (mode === 'test') {
        frontend();
        const before=inventory();
        const html=fs.mkdtempSync(path.join(os.tmpdir(),'atlas-html-'));
        env.ATLAS_TEST_HTML=html;
        env.ATLAS_TEST_BROWSER='msedge';
        run('cargo.exe',['fmt','--all','--check'],'format');
        run('cargo.exe',['clippy',...flags,'--all-targets','--','-D','warnings'],'clippy');
        const output = cargo('test','--all-targets','--','--test-threads=2','--format','pretty');
        regression(output);
        delete env.ATLAS_TEST_HTML;
        run(process.execPath,['tests/report/browser.cjs',html],'dashboard');
        run(process.execPath,['tests/report/state.cjs',html],'state');
        const hash=identify(exe);
        const after=inventory();
        check(after.sum===before.sum,'candidate inputs changed during test');
        fs.writeFileSync(path.join(env.CARGO_TARGET_DIR,'m10-inputs.txt'),after.rows);
        fs.writeFileSync(path.join(env.CARGO_TARGET_DIR,'m10-receipt.json'),JSON.stringify({hash,inputs:after.sum}));
    } else if (mode === 'record') {
        const initial = identify(exe);
        const receipt=JSON.parse(read(path.join(env.CARGO_TARGET_DIR,'m10-receipt.json')));
        check(initial===receipt.hash && receipt.inputs===inventory().sum,'test the current candidate first');
        const output = cargo('test','--test','resident_product','--','--ignored','--exact',
            'm9_resources::record','--nocapture','--test-threads=1');
        resourceReceipt(output);
        check(initial === sha(exe), 'test EXE changed during measurement');
    } else {
        cargo('build','--bin','PlaytimeAtlas');
        identify(exe);
        run('dumpbin.exe', ['/dependents',exe], 'runtime dependencies');
    }
}
if (require.main === module) {
    try { main(process.argv.slice(2)); }
    catch (e) {
        console.error('M10 incomplete. ' + (e.code || e.message));
        process.exitCode = 1;
    }
}
module.exports = { regression, resourceReceipt, audit, anchors, ignored };
