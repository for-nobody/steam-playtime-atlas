/*
 * Run from the project root with: node path/to/m8-preview-check.cjs
 * Or pass the project root as the first argument. No installs, files written or network.
 * A future synthetic integration test can import { checkObserved } to check its own
 * measured numeric summaries. Running this script alone never verifies the M8 service.
 */
'use strict';
const path = require('node:path');
const assert = require('node:assert/strict');

// Hand-calculated controls for the M7 V01 fixture ONLY. Supply full UTC+10 period
// evidence and fixed S329 liveness in a test host. Never assume either in production.
// Values below are minutes except for the count. null means unknown, even at V0.
function expected(session, game, global, day, week, pending) {
    return Object.freeze({
        sessionSec: session === null ? null : session * 60,
        gameSec: game * 60, globalSec: global * 60, daySec: day * 60,
        weekSec: week * 60, pending, provisionalSec: 45 * 60
    });
}
const controls = Object.freeze({
    base:    expected(null, 16410, 53025, 210, 1740, 1),
    v1:      expected(465,  16875, 53280, 465, 1995, 0),
    v2:      expected(495,  16905, 53310, 495, 2025, 0),
    undo:    expected(465,  16875, 53280, 465, 1995, 0),
    changed: expected(null, 16410, 53085, 270, 1800, 1),
    renewed: expected(465,  16875, 53280, 465, 1995, 0)
});

function checkObserved(name, values) {
    if (!Object.hasOwn(controls, name)) throw new Error('Unknown control');
    const reference = controls[name];
    if (!values || Object.keys(values).length !== Object.keys(reference).length)
        throw new Error('Wrong summary shape');
    for (const key of Object.keys(reference)) {
        if (!Object.hasOwn(values, key) || !Object.is(values[key], reference[key]))
            throw new Error('Mismatch in ' + name + ' / ' + key);
    }
}
module.exports = {checkObserved};

function run(root) {
    const {query, dayAt} = require(path.join(root, 'src/report/analytics.js'));
    const fixture = require(path.join(root, 'docs/design/M7/fixtures/V01-sessions.json'));
    assert.equal(fixture.id, 'V01');
    assert.equal(fixture.sessions.length, 329);
    const gameKeys = ['A','B','C'];
    const us = value => BigInt(Date.parse(value)) * 1000n;
    const seconds = n => {
        assert.equal(n % 1000000n, 0n);
        const v = Number(n / 1000000n);
        assert(Number.isSafeInteger(v));
        return v;
    };
    const local = time => '2032-03-26T' + time + ':00+10:00';
    const d = dayAt(us(local('00:00')), 600);
    const point = v => ({utc:String(us(v)), offset:600});
    // Minimal data projection for Stats.query, not an HTML document or a writer.
    function project(row) {
        const game = gameKeys.indexOf(row.game);
        assert(game >= 0);
        const v = row.versions?.at(-1) ?? row.open;
        const known = v.state === 'formal';
        const live = v.state === 'provisional';
        assert(known || live || v.state === 'missing_end');
        const start = point(v.start);
        const end = known ? point(v.end) : null;
        const span = known || live ? [start.utc, point(v.end ?? v.confirmed_until).utc] : null;
        const value = {start, end, excluded:false};
        return {game, counted:known, state:known ? 'Formal' : live ? 'Provisional' : 'MissingEnd',
            span, periods:span ? [[...span, 600]] : [], open:live ? value : null,
            versions:live ? [] : [value]};
    }
    const target = fixture.sessions.findIndex(s => s.id === 'S321');
    const live = fixture.sessions.findIndex(s => s.id === 'S329');
    assert(target >= 0 && live >= 0);
    assert.equal(fixture.sessions[target].game, 'B');
    assert.equal(fixture.sessions[target].versions[0].start, local('15:15'));
    assert.equal(fixture.sessions[target].versions[0].end, null);

    function delta(row) {return row.span ? seconds(BigInt(row.span[1]) - BigInt(row.span[0])) : null;}
    function measure(name, rows) {
        const data = {version:'1', games:gameKeys.map(name => ({name,excluded:false})),
            sessions:rows.map(project), cutoff:String(us(fixture.cutoff_local)), offset:600};
        const all = query(data);
        const result = {
            sessionSec:delta(data.sessions[target]), gameSec:seconds(all.byGame[1]),
            globalSec:seconds(all.total), daySec:seconds(query(data,{from:d,to:d}).total),
            weekSec:seconds(query(data,{from:d-4,to:d+2}).total),
            pending:data.sessions.filter(s => s.state === 'MissingEnd').length,
            provisionalSec:delta(data.sessions[live])
        };
        checkObserved(name, result);
        return result;
    }
    function setEnd(rows, time) {
        const last = rows[target].versions.at(-1);
        rows[target].versions.push({...last, v:last.v+1, state:'formal', end:local(time)});
    }
    const rows = structuredClone(fixture.sessions);
    const base = measure('base', rows);
    setEnd(rows,'23:00');
    const first = measure('v1', rows);
    setEnd(rows,'23:30');
    measure('v2', rows);
    const versions = rows[target].versions;
    versions.push({...versions.at(-2), v:3});
    measure('undo', rows);
    const other = structuredClone(fixture.sessions);
    other.push({game:'A', versions:[{v:0,state:'formal',start:local('21:00'),end:local('22:00')}]});
    const changed = measure('changed', other);
    setEnd(other,'23:00');
    const renewed = measure('renewed', other);
    const diff = (a,b) => [b.gameSec-a.gameSec,b.globalSec-a.globalSec,b.pending-a.pending];
    assert.deepEqual(diff(base,first), [27900,15300,-1]);
    assert.deepEqual(diff(changed,renewed), [27900,11700,-1]);

    // Ensure a stale delta, an unknown turned into zero and a missing result all fail.
    assert.throws(() => checkObserved('renewed', {...renewed,globalSec:changed.globalSec+15300}), /globalSec/);
    assert.throws(() => checkObserved('base', {...base,sessionSec:0}), /sessionSec/);
    assert.throws(() => checkObserved('undo', {}), /shape/);
    console.log('V01 numeric check only: 6 snapshots matched, 3 negative controls rejected.');
    console.log('S321 23:00: B +465 min, global +255 min, pending -1.');
    console.log('After A 21:00-22:00: B +465 min, global +195 min, pending -1.');
    console.log('M8 authentication, storage, concurrency, publication and UI have NOT been tested.');
}
if (require.main === module) {
    try {run(path.resolve(process.argv[2] ?? '.'));}
    catch (err) {
        console.error('Check failed: ' + (err.code === 'MODULE_NOT_FOUND' ? 'verify project root and M7 files' :
            err.code === 'ERR_ASSERTION' ? 'fixture or arithmetic mismatch' :
            /^Mismatch in [a-z0-9]+ \/ [a-zA-Z]+$/.test(err.message) ? err.message : 'invalid input or module'));
        process.exitCode = 1;
    }
}
