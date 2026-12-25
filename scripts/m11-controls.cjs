// Synthetic controls only. Never run or publish the constructed PE header.
'use strict';
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const assert = require('node:assert/strict');
const {spawnSync} = require('node:child_process');
const {version,root,product,read,hash,outside,receipt,validateVersion,checkIdentity,audit,
    j1Changes,verifyCopy} = require('./m11-artifacts.cjs');
const {catalog,regression,resourceReceipt,ignored,remap,batchSmoke} = require('./m11-release.cjs');

function j1Controls() {
    const original = read('docs/design/M11/CANDIDATE_INPUTS.sha256').toString();
    const updated = ['docs/design/M11/QUICKSTART.md','docs/design/M11/RELEASE_NOTES.md',
        'src/messages.json','src/report/review.js','tests/report/m11-smoke.cjs','tests/support/m11_smoke.rs'];
    const added = ['docs/design/M11/BATCH_CONFIRMATION.md','scripts/m11-j1.cjs',
        'tests/report/m11-batch.cjs','tests/support/m11_batch.rs'];
    const row = name=>hash(name)+'  '+name+'\n';
    const modify = (rows,name)=>rows.replace(/[^\n]+\n/g,line=>line.endsWith('  '+name+'\n') ? row(name) : line);
    const rows = updated.reduce(modify,original)+added.map(row).join('');
    const changes = j1Changes({rows});
    assert.deepEqual(changes.changed.sort(),updated.sort());
    assert.deepEqual(changes.added,added);
    assert.throws(()=>j1Changes({rows:original}),/unexpected J1/);
    assert.throws(()=>j1Changes({rows:modify(rows,'Cargo.lock')}),/outside reviewed J1/);
    assert.throws(()=>j1Changes({rows:rows+row('src/new.rs')}),/unexpected J1/);
    assert.throws(()=>j1Changes({rows:rows.replace('  LICENSE\n','  src/new.rs\n')}),/missing original/);
    assert.throws(()=>j1Changes({rows:rows+row('LICENSE')}),/duplicate input/);
    assert.throws(()=>j1Changes({rows:rows+row('../input')}),/invalid or duplicate/);
    const flag = '--remap-path-prefix='+root+'=/source';
    const next = '--remap-path-prefix=isolated=/source';
    assert.equal(remap('before\x1f'+flag+'\x1fafter','isolated'),'before\x1f'+next+'\x1fafter');
    for (const input of ['wrong',flag+'\x1f'+flag]) assert.throws(()=>remap(input,'new'),/ambiguous Rust/);
    assert.throws(()=>batchSmoke('M11 smoke EXE=version,verify,report,import,browse,save,undo,close offline=2 rejected=5'),
        /missing batch product/);
    console.log('M11J1 controls passed: path scope, original inventory, remapping, missing batch evidence');
}

function testControls() {
    const [toml,lock] = ['Cargo.toml','Cargo.lock'].map(file=>read(file).toString().replaceAll('\r',''));
    const stale = text => text.replace('name = "steam-playtime-atlas"\nversion = "'+version,
        'name = "steam-playtime-atlas"\nversion = "1.1.0');
    validateVersion(toml,lock);
    assert.throws(()=>validateVersion(stale(toml),lock),/wrong Cargo/);
    assert.throws(()=>validateVersion(toml,stale(lock)),/wrong Cargo/);
    const inputs = {sum:hash('source')};
    const data = {hash:hash('exe'),inputs:inputs.sum};
    checkIdentity(data,inputs,data.hash);
    assert.throws(()=>checkIdentity(data,{sum:hash('new source')},data.hash),/stale input/);
    assert.throws(()=>checkIdentity(data,inputs,hash('new exe')),/stale input/);
    assert.throws(()=>outside(root),/separate local/);

    const targets = ['main','resident_product'];
    const list = '0 tests, 0 benchmarks\n\n'+ ['anchor','extra',...ignored].map(s=>s+': test\n').join('')+
        '\n4 tests, 0 benchmarks\n';
    const groups = catalog(list,targets);
    const summary = ' passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n';
    const output = 'running 0 tests\n\ntest result: ok. 0'+summary+'\nrunning 4 tests\n'+
        'test extra ... ok\ntest anchor ... ok\n'+ignored.map(s=>'test '+s+' ... ignored, intentional\n').join('')+
        'test result: ok. 2'+summary.replace('0 ignored','2 ignored');
    const run = (s,required=['anchor']) => regression(s,groups,targets,required,()=>{});
    assert.equal(run(output).passed,2);
    assert.throws(()=>catalog('0 tests, 0 benchmarks',['lib']),/empty target/);
    assert.throws(()=>catalog(list,[...targets,'absent']),/missing test target/);
    assert.throws(()=>catalog(list.replace('extra: test',''),targets),/partial or duplicate/);
    assert.throws(()=>run(''),/missing test run/);
    assert.throws(()=>run(output,['missing']),/missing required test/);
    assert.throws(()=>run(output.replace('test extra','test other')),/missing or extra/);
    assert.throws(()=>run(output.replace('0 filtered','1 filtered')),/failed or filtered/);
    assert.throws(()=>run(output.replace(ignored[0],'unexpected')),/unexpected pass/);
    assert.throws(()=>resourceReceipt('',100),/missing measurement/);
    console.log('M11 controls passed: versions, paths, stale source/EXE, empty, missing, filtered, ignored, sample');
}

function zipControls(base) {
    const file = path.join(__dirname,'package-m11.ps1');
    const zip = path.join(base,'SteamPlaytimeAtlas-v'+version+'-windows-x64.zip');
    const ps = (...args)=>spawnSync('powershell.exe',['-NoProfile','-NonInteractive',...args],{
        encoding:'utf8',windowsHide:true,env:{...process.env,M11_CONTROL:base,M11_ARCHIVE:zip,M11_SCRIPT:file}
    });
    const command = code=>{
        const result = ps('-Command',"$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.IO.Compression.FileSystem; "+code);
        assert.equal(result.status,0,'synthetic archive construction or parser failed');
    };
    const inspect = ()=>ps('-File',file,'-Inspect','-OutDir',base);
    command('$tokens=$null; $errors=$null; $null=[System.Management.Automation.Language.Parser]::ParseFile('+
        '$env:M11_SCRIPT,[ref]$tokens,[ref]$errors); if ($errors.Count) { throw "Parse error" }; '+
        '[IO.Compression.ZipFile]::CreateFromDirectory((Join-Path $env:M11_CONTROL stage),$env:M11_ARCHIVE)');
    const valid = inspect();
    assert.equal(valid.status,0,'PowerShell ZIP inspection failed');
    assert.match(valid.stdout,/M11 ZIP members=4 byte_comparison=ok/);
    command('Add-Type -AssemblyName System.IO.Compression; '+
        '$archive=[IO.Compression.ZipFile]::Open($env:M11_ARCHIVE,[IO.Compression.ZipArchiveMode]::Update); '+
        'try { $archive.GetEntry("LICENSE").Delete(); $null=$archive.CreateEntry("../LICENSE") } finally { $archive.Dispose() }');
    const invalid = inspect();
    assert.notEqual(invalid.status,0);
    assert.match(invalid.stderr,/Missing, duplicate or unsafe ZIP entry/);
    console.log('M11 synthetic PowerShell parse and ZIP comparison passed, unsafe member rejected');
}

function syntheticBinary(v) {
    const result = Buffer.alloc(512);
    result.write('MZ');
    result.writeUInt32LE(128,60);
    result.writeUInt32LE(0x4550,128);
    result.writeUInt16LE(0x8664,132);
    result.writeUInt16LE(0x20b,152);
    result.writeUInt16LE(2,220);
    result.write('PlaytimeAtlas '+v+'\n',300);
    return result;
}
function packageControls() {
    const base = fs.mkdtempSync(path.join(outside(os.tmpdir()),'m11-controls-'));
    const stage = path.join(outside(base),'stage');
    fs.mkdirSync(stage);
    const items = {
        [product]:syntheticBinary(version),
        'QUICKSTART.md':'synthetic guide '+version,
        LICENSE:'synthetic license',
        'THIRD-PARTY-NOTICES.txt':'Synthetic SQLCipher ZETETIC LLC SQLite LibTomCrypt OpenSSL Apache License '+
            'Rust Standard Library Permission is hereby granted Unicode'
    };
    const expected = Object.fromEntries(Object.entries(items).map(([k,v])=>[k,hash(v)]));
    const snapshot = {rows:Object.entries(expected).map(([k,v])=>v+'  '+k+'\n').join('')};
    const write = (name,data)=>fs.writeFileSync(path.join(stage,name),data);
    const verify = updates=>audit(stage,{...expected,...updates});
    try {
        receipt(base,'test',{complete:false});
        assert.throws(()=>receipt(base,'test'),/incomplete or obsolete/);
        receipt(base,'stage',{complete:true,build:'sample',hash:expected[product]});
        const staged = receipt(base,'stage');
        receipt(base,'package',{...staged,zip:hash('archive')});
        assert.deepEqual(receipt(base,'package'),{...staged,kind:'package',zip:hash('archive')});
        assert.equal(receipt(base,'stage').kind,'stage');
        fs.copyFileSync(path.join(base,'m11-stage.json'),path.join(base,'m11-package.json'));
        assert.throws(()=>receipt(base,'package'),/incomplete or obsolete/);
        console.log('M11 stage to package receipt verified, mislabeled receipt rejected');
        assert.throws(()=>outside(stage,true),/existing output/);
        for (const [name,value] of Object.entries(items)) write(name,value);
        verify();
        verifyCopy(stage,snapshot);

        const old = syntheticBinary('1.1.0');
        write(product,old);
        assert.throws(()=>verifyCopy(stage,snapshot),/unexpected or modified frozen input/);
        assert.throws(()=>verify({[product]:hash(old)}),/incorrect binary version/);
        write(product,items[product]);
        assert.throws(()=>verify({[product]:hash('wrong')}),/unexpected file contents/);
        write('QUICKSTART.md','old guide 1.1.0');
        assert.throws(()=>verify(),/unexpected file contents QUICKSTART/);
        fs.unlinkSync(path.join(stage,'QUICKSTART.md'));
        assert.throws(()=>verifyCopy(stage,snapshot),/missing frozen input/);
        assert.throws(()=>verify(),/unexpected or missing/);
        write('QUICKSTART.md',items['QUICKSTART.md']);
        write('extra.txt','unexpected');
        assert.throws(()=>verifyCopy(stage,snapshot),/unexpected or modified frozen input/);
        assert.throws(()=>verify(),/unexpected or missing/);
        fs.unlinkSync(path.join(stage,'extra.txt'));
        const key = 'THIRD-PARTY-NOTICES.txt';
        const draft = items[key]+' TODO';
        write(key,draft);
        assert.throws(()=>verify({[key]:hash(draft)}),/placeholder or private/);
        write(key,items[key]);
        verify();
        verifyCopy(stage,snapshot);
        console.log('M11J1 frozen copy checked, modification, removal and insertion rejected');
        console.log('M11 synthetic stage members=4 negatives=6 (old EXE, digest, old guide, removed, added, placeholder)');
        if (process.platform==='win32') zipControls(base);
        else console.log('PowerShell ZIP controls not run on this platform');
    } finally {
        // Only remove our own fixed test files. No traversal or recursive cleanup.
        outside(base);
        outside(stage);
        for (const name of [...Object.keys(items),'extra.txt']) fs.rmSync(path.join(stage,name),{force:true});
        fs.rmdirSync(stage);
        for (const name of ['m11-test.json','m11-stage.json','m11-package.json',
            'SteamPlaytimeAtlas-v'+version+'-windows-x64.zip']) {
            fs.rmSync(path.join(base,name),{force:true});
        }
        fs.rmdirSync(base);
    }
}
testControls();
j1Controls();
packageControls();
