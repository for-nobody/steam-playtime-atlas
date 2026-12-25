// Rebuild notices from the Windows dependency graph and the installed Rust distribution.
// All paths and Cargo metadata stay local. This module is called by m11-release.cjs.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {createHash} = require('node:crypto');
const {gunzipSync} = require('node:zlib');
const target = 'x86_64-pc-windows-msvc';
const hash = value => createHash('sha256').update(value).digest('hex');
const read = file => new TextDecoder('utf8', {fatal:true}).decode(fs.readFileSync(file));

// Read only regular members, in memory. Compare each license with the locked
// .crate, so a locally edited source cache cannot silently change the notices.
function archive(pkg, lock) {
    const folder = path.dirname(pkg.manifest_path);
    const name = pkg.name + '-' + pkg.version;
    assert.equal(path.basename(folder), name);
    const file = path.join(process.env.CARGO_HOME, 'registry', 'cache',
        path.basename(path.dirname(folder)), name+'.crate');
    const bytes = fs.readFileSync(file);
    const entry = lock.split('[[package]]').find(p => p.startsWith(
        '\nname = "'+pkg.name+'"\nversion = "'+pkg.version+'"\n'));
    assert(entry?.includes('checksum = "'+hash(bytes)+'"'), 'locked package mismatch '+name);
    const tar = gunzipSync(bytes);
    const files = new Map();
    let longName;
    for (let pos=0; pos+512<=tar.length && tar[pos];) {
        const field = (start,len) => tar.toString('utf8',pos+start,pos+start+len).split('\0')[0];
        const id = longName || field(0,100);
        const size = parseInt(field(124,12),8);
        assert(Number.isSafeInteger(size) && size>=0 && pos+512+size<=tar.length, 'incorrect crate header');
        longName = tar[pos+156]===76 ? field(512,size) : undefined; // GNU LongLink
        if (id.startsWith(name+'/') && [0,48].includes(tar[pos+156])) {
            files.set(id.slice(name.length+1), tar.subarray(pos+512,pos+512+size));
        }
        pos += 512 + Math.ceil(size/512)*512;
    }
    return {
        names:[...files.keys()],
        text(key) {
            const data = files.get(key);
            assert(data?.length && data.equals(fs.readFileSync(path.join(folder,key))),
                'unverified license input '+name+'/'+key);
            return new TextDecoder('utf8',{fatal:true}).decode(data);
        }
    };
}

function standardLibrary(run) {
    const root = run('rustc.exe',['--print','sysroot'],'Rust sysroot',true).trim();
    const source = process.env.ATLAS_M11_RUST_SYSROOT || root;
    // A stripped portable compiler may use documentation from the matching full install.
    const lib = path.join('lib','rustlib',target,'lib');
    const libs = fs.readdirSync(path.join(root,lib)).filter(f=>/^libstd-.*\.rlib$/.test(f));
    assert.equal(libs.length,1,'expected one Rust standard library');
    for (const item of [path.join('bin','rustc.exe'),path.join(lib,libs[0])]) {
        assert(fs.readFileSync(path.join(root,item)).equals(fs.readFileSync(path.join(source,item))),
            'Rust documentation does not match this compiler');
    }
    const doc = read(path.join(source,'share','doc','rust','COPYRIGHT-library.html'));
    assert(doc.includes('Copyright notices for The Rust Standard Library'));
    const decode = s => s.replace(/&#(\d+);/g,(_,n)=>String.fromCodePoint(Number(n)))
        .replaceAll('&lt;','<').replaceAll('&gt;','>').replaceAll('&quot;','"').replaceAll('&amp;','&');
    const body = doc.split(/<\/?body>/i)[1];
    const original = [...body.matchAll(/<pre>([\s\S]*?)<\/pre>/g)].map(m=>decode(m[1]).trim());
    const plain = body.split(/(<pre>[\s\S]*?<\/pre>)/g).map(piece=>piece.startsWith('<pre>')
        ? '\n'+decode(piece.slice(5,-6)).trim()+'\n'
        : decode(piece.replace(/<[^>]*>/g,'')).split('\n').map(s=>s.trim()).filter(Boolean).join('\n')
    ).join('\n');
    assert(original.length>0 && original.every(s=>s && plain.includes(s)), 'lost Rust notice text');
    console.log('Rust COPYRIGHT-library.html sha256='+hash(doc)+' preformatted_blocks='+original.length);
    return plain;
}

function generate(run,version) {
    const args = ['--locked','--offline'];
    const tree = run('cargo.exe',['tree',...args,'--target',target,'-e','normal,build',
        '--prefix','none','--format','{p}'],'Windows package tree',true);
    const metadata = JSON.parse(run('cargo.exe',['metadata',...args,'--filter-platform',target,
        '--format-version','1'],'Windows package metadata',true));
    const lock = read(path.join(__dirname,'../Cargo.lock')).replaceAll('\r','');
    const used = new Set(tree.trim().split('\n').slice(1).map(row=>row.split(' (')[0]));
    const pkgs = metadata.packages.filter(p=>used.has(p.name+' v'+p.version));
    assert(pkgs.length===used.size && pkgs.length>0 && pkgs.every(p=>p.source?.startsWith('registry+')),
        'dependency tree and metadata disagree');
    const parts = [
        'Steam Playtime Atlas '+version+'\nThird-party notices for Windows x64',
        'This inventory includes runtime components, build dependencies and procedural macros. '+
        'The Rust standard library notices also cover its upstream sources.\n'+
        'For crates offering a choice between MIT and another license, the MIT terms are included below.'
    ];
    let count = 0;
    for (const pkg of pkgs) {
        const name = pkg.name+' '+pkg.version;
        const src = archive(pkg,lock);
        const append = (title,file,body=src.text(file)) => {
            parts.push('--- '+title+' / '+file+' ---\n\n'+body.trim());
            count++;
        };
        const mit = src.names.filter(x=>/^LICENSE(?:-MIT)?$/i.test(x));
        assert.equal(mit.length,1,'review license files for '+name);
        assert(/\bMIT\b/.test(pkg.license) && /permission is hereby granted/i.test(src.text(mit[0])),
            'review MIT license for '+name);
        append(name,mit[0]);
        for (const file of src.names.filter(x=>/^NOTICE(?:\.\w+)?$/i.test(x))) append(name,file);
        if (pkg.name==='sqlcipher-src') {
            const versions = pkg.version.match(/\+sqlcipher-([\d.]+)-sqlite-([\d.]+)-libtomcrypt-([\d.]+)$/);
            assert(versions,'review native SQLCipher versions');
            append('SQLCipher '+versions[1],'sqlcipher/LICENSE-sqlcipher');
            const sqlite = src.text('sqlcipher/sqlite3.h');
            const blessing = sqlite.match(/The author disclaims copyright[\s\S]*?more than you give\./);
            assert(blessing && sqlite.includes('"'+versions[2]+'"'),'review SQLite notice');
            append('SQLite '+versions[2],'sqlcipher/sqlite3.h',blessing[0].replace(/^\*\*\s?/gm,''));
            append('LibTomCrypt '+versions[3],'sqlcipher/LICENSE-libtomcrypt');
        } else if (pkg.name==='unicode-ident') {
            append(name,'LICENSE-UNICODE');
        } else {
            assert(/^(?:MIT|MIT(?: OR |\/)Apache-2\.0|(?:Apache-2\.0|Unlicense) OR MIT)$/.test(pkg.license),
                'unreviewed license for '+name);
            if (pkg.name==='openssl-src') {
                const values = src.text('openssl/VERSION.dat');
                const v = ['MAJOR','MINOR','PATCH'].map(k=>values.match(new RegExp('^'+k+'=([0-9]+)','m'))[1]).join('.');
                assert.equal(v,pkg.version.split('+')[1]);
                append('OpenSSL '+v,'openssl/LICENSE.txt');
                for (const file of src.names.filter(x=>/^openssl\/NOTICE(?:\.\w+)?$/i.test(x))) append('OpenSSL',file);
            }
        }
    }
    parts.push(run('rustc.exe',['--version'],'Rust version',true).trim(),standardLibrary(run));
    const result = parts.join('\n\n').trim()+'\n';
    validate(result);
    console.log('Notices verified packages='+pkgs.length+' local_texts='+count+' sha256='+hash(result));
    return result;
}

function validate(terms) {
    assert(!/\b(TODO|FIXME|PLACEHOLDER|TBD)\b|[a-z]:[\\/]Users[\\/]/i.test(terms),'placeholder or private path in notices');
    for (const pattern of [/SQLCipher/i,/ZETETIC LLC/i,/SQLite/,/LibTomCrypt/,/OpenSSL/,
        /Apache License/,/Rust Standard Library/,/Permission is hereby granted/i,/Unicode/]) {
        assert(pattern.test(terms),'third-party notices incomplete');
    }
}
module.exports = {generate,validate};
