// M11 source inventory, local receipts and distribution verification.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const {createHash,randomUUID} = require('node:crypto');
const {validate,generate} = require('./m11-notices.cjs');
const root = fs.realpathSync(path.join(__dirname,'..'));
const version = '1.1.1';
const product = 'PlaytimeAtlas.exe';
const zipName = 'SteamPlaytimeAtlas-v'+version+'-windows-x64.zip';
const guide = 'docs/design/M11/QUICKSTART.md';
const notes = 'docs/design/M11/RELEASE_NOTES.md';
const batch = 'docs/design/M11/BATCH_CONFIRMATION.md';
const manifest = 'docs/design/M11/CANDIDATE_INPUTS_J1.sha256';
const priorManifest = 'docs/design/M11/CANDIDATE_INPUTS.sha256';
// This exception belongs only to the reviewed, uncommitted J1 increment.
// A normal build still requires committed sources and a clean input set.
const j1Base = '28da88d2800616033902121877905de6c60aaf07';
const priorHash = '982abb00a2fa5f7008547e9858fcdc9247020ad1294adfa7ed093b24ddb9821f';
const additions = [batch,'scripts/m11-j1.cjs','tests/report/m11-batch.cjs','tests/support/m11_batch.rs'];
const names = [product,'LICENSE','QUICKSTART.md','THIRD-PARTY-NOTICES.txt'];
const read = name => fs.readFileSync(path.resolve(root,name));
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const sha = file => hash(read(file));
function check(ok,why) { if (!ok) throw new Error(why); }
function regular(file) {
    const stat = fs.lstatSync(file);
    check(stat.isFile() && stat.size>0,'expected nonempty regular file');
    return file;
}
function within(parent,child) {
    const rel = path.relative(parent,child);
    return !path.isAbsolute(rel) && rel!=='..' && !rel.startsWith('..'+path.sep);
}
function outside(name,create=false) {
    check(name && path.isAbsolute(name) && (process.platform!=='win32' || /^[A-Za-z]:[\\/]/.test(name)),
        'absolute external local directory required');
    const dir = path.resolve(name);
    const existing = create ? path.dirname(dir) : dir;
    check(path.relative(fs.realpathSync.native(existing),existing)==='' &&
        fs.lstatSync(existing).isDirectory() && !within(root,dir) && !within(dir,root),
        'use a separate local directory without links');
    if (create) {
        check(!fs.existsSync(dir),'refusing an existing output directory');
        fs.mkdirSync(dir);
    }
    return dir;
}
function replace(file,bytes) {
    const tmp = file+'.'+randomUUID()+'.tmp';
    fs.writeFileSync(tmp,bytes,{flag:'wx'});
    fs.renameSync(tmp,file);
}
function receipt(dir,kind,value) {
    const file = path.join(dir,'m11-'+kind+'.json');
    if (value!==undefined) {
        // A sealed package carries data from its staging receipt. The new
        // envelope must own its kind, even when the payload includes one.
        replace(file,JSON.stringify({...value,version,kind},null,2)+'\n');
        return;
    }
    const data = JSON.parse(read(regular(file)));
    check(data.version===version && data.kind===kind && data.complete===true,'incomplete or obsolete '+kind+' receipt');
    return data;
}
function inventory() {
    // Include untracked input files. Progress notes, the generated inventory
    // itself and M11A-K card locations intentionally do not feed their own hash.
    const files = ['Cargo.toml','Cargo.lock','LICENSE',guide,notes,batch,
        'docs/design/M11/welcome.json','docs/design/M10/cases.json'];
    for (const entry of ['build.rs','rust-toolchain','rust-toolchain.toml']) {
        if (fs.existsSync(path.join(root,entry))) files.push(entry);
    }
    function visit(dir) {
        const folder = path.join(root,dir);
        check(fs.lstatSync(folder).isDirectory(),'input directory is missing or linked');
        for (const item of fs.readdirSync(folder,{withFileTypes:true})) {
            const file = dir+'/'+item.name;
            if (item.isDirectory()) visit(file);
            else {
                check(item.isFile(),'linked input');
                files.push(file);
            }
        }
    }
    for (const dir of ['.cargo','src','tests','scripts','docs/design/M7/fixtures']) visit(dir);
    files.sort();
    const seen = new Set();
    const rows = files.map(file=>{
        const key = file.toLowerCase();
        const abs = path.join(root,file);
        check(!seen.has(key) && !/[\r\n:\\]|[. ](?:\/|$)/.test(file) &&
            path.relative(fs.realpathSync.native(abs),abs)==='' && fs.lstatSync(abs).isFile(),'ambiguous input path');
        seen.add(key);
        return sha(abs)+'  '+file+'\n';
    }).join('');
    return {files,rows,sum:hash(rows)};
}
function sameInputs(initial) {
    const end = inventory();
    check(end.sum===initial.sum,'source inventory changed during this step');
}
function rowsMap(rows) {
    const list = new Map();
    for (const row of rows.trimEnd().split('\n')) {
        const entry = row.match(/^([0-9a-f]{64})  (.+)$/);
        check(entry && !list.has(entry[2]) && !/[\\:]/.test(entry[2]) &&
            entry[2].split('/').every(s=>s && s!=='.' && s!=='..'),'invalid or duplicate input');
        list.set(entry[2],entry[1]);
    }
    return list;
}
function j1Changes(inputs) {
    const prior = read(regular(path.join(root,priorManifest)));
    check(hash(prior)===priorHash,'original candidate inventory changed');
    const before = rowsMap(prior.toString());
    const after = rowsMap(inputs.rows);
    check(before.size===220 && after.size===before.size+additions.length &&
        additions.every(name=>after.has(name) && !before.has(name)),'unexpected J1 inputs');
    const changed = [];
    for (const [name,digest] of before) {
        check(after.has(name),'missing original input '+name);
        if (after.get(name)===digest) continue;
        check([guide,notes,'src/messages.json','scripts/m11-artifacts.cjs','scripts/m11-controls.cjs',
            'scripts/m11-release.cjs'].includes(name) ||
            /^src\/report\/(?:app\.js|review\.js|style\.css|server\/editor\.(?:css|js))$/.test(name) ||
            /^tests\/report\/(?:browser|editor|m10|startup|m11-smoke)\.cjs$/.test(name) ||
            /^tests\/support\/(?:m10|m10_startup|m11_smoke)\.rs$/.test(name),
            'outside reviewed J1 scope '+name);
        changed.push(name);
    }
    for (const name of [guide,notes,'src/messages.json','src/report/review.js','tests/report/m11-smoke.cjs',
        'tests/support/m11_smoke.rs']) check(changed.includes(name),'missing J1 change '+name);
    return {priorHash,changed,added:additions};
}
function head(run) {
    return run('git.exe',['--no-optional-locks','rev-parse','--verify','HEAD'],'source commit',true).trim();
}
function j1Origin(run,inputs) {
    const base = head(run);
    check(base===j1Base,'local J1 source requires the original reviewed base');
    run('git.exe',['--no-optional-locks','diff','--cached','--quiet','--no-ext-diff','HEAD','--'],
        'empty staging area',true);
    return {kind:'local-j1',base,inputs:inputs.sum,...j1Changes(inputs)};
}
function verifyCopy(dir,inputs) {
    const expected = rowsMap(inputs.rows);
    const folders = new Set();
    for (const file of expected.keys()) {
        for (let parent=path.posix.dirname(file);parent!=='.';parent=path.posix.dirname(parent)) folders.add(parent);
    }
    function visit(parent,prefix) {
        for (const item of fs.readdirSync(parent,{withFileTypes:true})) {
            const name = prefix+item.name;
            const file = path.join(parent,item.name);
            if (item.isDirectory() && folders.has(name)) visit(file,name+'/');
            else {
                check(item.isFile() && expected.has(name) && sha(file)===expected.get(name),
                    'unexpected or modified frozen input');
                expected.delete(name);
            }
        }
    }
    visit(outside(dir),'');
    check(expected.size===0,'missing frozen input');
}
function freeze(run,inputs,target) {
    const origin = j1Origin(run,inputs);
    const dir = path.join(path.dirname(target),'j1-source-'+inputs.sum.slice(0,20));
    if (!fs.existsSync(dir)) {
        outside(dir,true);
        for (const name of inputs.files) {
            const dest = path.join(dir,name);
            fs.mkdirSync(path.dirname(dest),{recursive:true});
            fs.copyFileSync(path.join(root,name),dest,fs.constants.COPYFILE_EXCL);
        }
    }
    verifyCopy(dir,inputs);
    sameInputs(inputs);
    const file = path.join(root,manifest);
    if (!fs.existsSync(file)) fs.writeFileSync(file,inputs.rows,{flag:'wx'});
    check(read(regular(file)).equals(Buffer.from(inputs.rows)),'J1 inventory differs from the recorded input list');
    console.log('local J1 base='+origin.base+' added='+origin.added.join(',')+' changed='+origin.changed.join(','));
    return {origin,dir};
}
function verifySource(run,inputs,source) {
    check(read(regular(path.join(root,manifest))).equals(Buffer.from(inputs.rows)),'J1 candidate inventory mismatch');
    if (source?.origin?.kind==='local-j1') {
        check(JSON.stringify(j1Origin(run,inputs))===JSON.stringify(source.origin),'J1 origin changed');
        verifyCopy(source.dir,inputs);
    } else {
        check(source?.kind==='committed' && source.commit===head(run),'unverified source or commit changed');
        const paths = [...inputs.files,manifest];
        const tracked = new Set(run('git.exe',['--no-optional-locks','ls-files','-z'],'tracked inputs',true).split('\0'));
        check(paths.every(file=>tracked.has(file)),'release input is untracked');
        run('git.exe',['--no-optional-locks','diff','--quiet','--no-ext-diff','HEAD','--',...paths],
            'fixed release inputs',true);
    }
}
function validateVersion(toml,lock) {
    const entry = 'name = "steam-playtime-atlas"\nversion = "'+version+'"\n';
    check(toml.startsWith('[package]\n'+entry) && lock.includes('[[package]]\n'+entry),
        'wrong Cargo or lockfile version');
    check(/^license = "MIT"$/m.test(toml) && /^publish = false$/m.test(toml) &&
        toml.includes('"bundled-sqlcipher-vendored-openssl"'),'review package settings');
}
function validateDocs() {
    const start = read(guide).toString();
    const updates = read(notes).toString();
    check(start.includes(version) && updates.includes(version) && updates.includes('1.0.0'),'guide or release versions');
    for (const language of ['简体中文','繁體中文','English','日本語']) {
        const section = start.split(/^## /m).slice(1).find(x=>x.startsWith(language));
        for (const item of [product,'Dashboard.html','playtime.db','playtime.key']) {
            check(section?.includes(item),'missing '+language+' guide entry '+item);
        }
    }
    for (const flag of ['once','report','tray','verify','dashboard','help','version']) {
        check(start.includes('--'+flag),'missing guide option --'+flag);
    }
    check(!/\b(?:TODO|TBD|PLACEHOLDER|FIXME)\b|[a-z]:[\\/]Users[\\/]/i.test(start+'\n'+updates),
        'unfinished or private release text');
}
function validateBinary(bytes) {
    check(bytes.length>=64 && bytes.subarray(0,2).toString()==='MZ' &&
        bytes.includes(Buffer.from('PlaytimeAtlas '+version+'\n')),'incorrect binary version');
    const pe = bytes.readUInt32LE(0x3c);
    check(pe>=64 && pe+94<=bytes.length && bytes.readUInt32LE(pe)===0x4550 &&
        bytes.readUInt16LE(pe+4)===0x8664 && bytes.readUInt16LE(pe+24)===0x20b &&
        bytes.readUInt16LE(pe+92)===2,'expected a Windows x64 GUI executable');
    const env = process.env;
    const paths = [root,env.USERPROFILE,env.CARGO_HOME,env.CARGO_TARGET_DIR,env.LOCALAPPDATA,env.TEMP]
        .filter(Boolean).map(s=>s.toLowerCase().replaceAll('\\','/'));
    for (const source of [bytes.toString('utf8'),bytes.toString('utf16le'),bytes.subarray(1).toString('utf16le')]) {
        const text = source.toLowerCase().replaceAll('\\','/');
        check(!paths.some(p=>text.includes(p)) && !/[a-z]:\/(?:users\/|[^\x00\r\n]{0,300}\.pdb)/.test(text),
            'absolute private path in executable');
    }
}
function checkIdentity(data,inputs,fingerprint) {
    check(data.inputs===inputs.sum && data.hash===fingerprint && /^[a-f0-9]{64}$/.test(fingerprint),
        'stale input or executable receipt');
}
function audit(dir,expected) {
    const entries = fs.readdirSync(outside(dir));
    check(entries.length===names.length && names.every(name=>entries.includes(name)),'unexpected or missing package entry');
    for (const name of names) {
        const value = read(regular(path.join(dir,name)));
        check(hash(value)===expected[name],'unexpected file contents '+name);
        if (name===product) validateBinary(value);
        if (name==='THIRD-PARTY-NOTICES.txt') validate(value.toString());
    }
}
function packageStep(mode,args,run) {
    const target = outside(process.env.CARGO_TARGET_DIR);
    const exe = regular(path.join(target,'release',product));
    const inputs = inventory();
    const build = receipt(target,'build');
    checkIdentity(build,inputs,sha(exe));
    verifySource(run,inputs,build.source);
    validateDocs();
    const staging = mode==='stage';
    const step = staging ? {out:args[0],notice:args[2],hash:args[1].toLowerCase()} :
        receipt(target,mode==='seal' ? 'stage' : 'package');
    check(step.hash===build.hash && (staging || step.build===build.id),'expected audited build hash');
    check(path.isAbsolute(step.notice) && !within(root,step.notice) && !within(target,step.out) &&
        !within(step.out,target),'overlapping build or packaging locations');
    outside(path.dirname(step.notice));
    if (staging) {
        receipt(target,'stage',{complete:false});
        receipt(target,'package',{complete:false});
    }
    if (mode==='seal') check(step.out===args[0],'staging directory mismatch');
    const origins = [exe,path.join(root,'LICENSE'),path.join(root,guide),regular(step.notice)];
    const digests = () => Object.fromEntries(names.map((name,i)=>[name,sha(origins[i])]));
    const expected = digests();
    check(expected[product]===build.hash,'executable changed before staging');
    validate(read(step.notice).toString());
    if (staging) check(hash(generate(run,version))===expected['THIRD-PARTY-NOTICES.txt'],
        'reviewed notices do not match the locked Windows dependencies and toolchain');
    if (!staging) check(names.every(n=>expected[n]===step.files[n]),'approved inputs changed after staging');
    const dir = outside(step.out,staging);
    const stage = path.join(dir,'stage');
    const data = {...step,complete:true,build:build.id,files:expected};
    if (staging) {
        fs.mkdirSync(stage);
        names.forEach((n,i)=>fs.copyFileSync(origins[i],path.join(stage,n),fs.constants.COPYFILE_EXCL));
        audit(stage,expected);
        sameInputs(inputs);
        verifySource(run,inputs,build.source);
        receipt(target,'stage',data);
        console.log('M11 stage members=4 verified');
        return;
    }
    const unpacked = path.join(dir,'unpacked');
    const zip = regular(path.join(dir,zipName));
    const checksum = regular(path.join(dir,'SHA256SUMS.txt'));
    const zipHash = sha(zip);
    check(read(checksum).equals(Buffer.from(zipHash+'  '+zipName+'\r\n','ascii')),'incorrect checksum file');
    if (mode==='audit') check(zipHash===step.zip && sha(checksum)===step.checksum,'package changed since sealing');
    audit(stage,expected);
    audit(unpacked,expected);
    const verified = run('powershell.exe',['-NoProfile','-NonInteractive','-File',
        path.join(__dirname,'package-m11.ps1'),'-Inspect','-OutDir',dir],'ZIP read-back');
    check(verified.includes('M11 ZIP members=4 byte_comparison=ok'),'ZIP review did not complete');
    check(run(path.join(unpacked,product),['--version'],'unpacked version',true).trim()==='PlaytimeAtlas '+version,
        'unexpected unpacked version');
    sameInputs(inputs);
    verifySource(run,inputs,build.source);
    const after = digests();
    check(names.every(n=>expected[n]===after[n]) && zipHash===sha(zip),'distribution inputs changed');
    if (mode==='seal') {
        receipt(target,'package',{...data,zip:zipHash,checksum:sha(checksum)});
        const saved = receipt(target,'package');
        check(saved.build===build.id && saved.zip===zipHash && saved.checksum===sha(checksum),
            'sealed package receipt did not round-trip');
    }
    for (const [i,n] of names.entries()) console.log(n+' bytes='+fs.statSync(origins[i]).size+' sha256='+expected[n]);
    console.log(zipName+' bytes='+fs.statSync(zip).size+' sha256='+zipHash);
    console.log('SHA256SUMS.txt bytes='+fs.statSync(checksum).size+' sha256='+sha(checksum));
}

module.exports = {version,root,product,read,hash,sha,check,regular,outside,within,replace,receipt,
    head,j1Changes,freeze,verifySource,verifyCopy,
    inventory,sameInputs,validateVersion,validateDocs,validateBinary,checkIdentity,audit,packageStep};
