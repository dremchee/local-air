'use strict';
// Run with node --test scripts/checks/check-controls.cjs. No dashboard runtime,
// configuration, credentials or hardware are needed. All mailboxes are temporary.
const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { tmpdir } = require('node:os');
const { join, resolve } = require('node:path');
const { execFileSync } = require('node:child_process');
const { EventEmitter } = require('node:events');
const https = require('node:https');
const net = require('node:net');
const { setImmediate: drain } = require('node:timers/promises');

const dashboard = resolve(__dirname, '../../../dashboard');
const root = fs.mkdtempSync(join(tmpdir(), 'cgs1-commands-'));
const compiled = join(root, 'build');
after(() => fs.rmSync(root, { recursive: true, force: true }));
before(() => {
    // Use the dashboard's installed compiler, options and current sources.
    // Never rebuild services/dist or start homeassistant.ts.
    execFileSync(process.execPath, [
        'node_modules/typescript/bin/tsc', '-p', 'services', '--outDir', compiled,
    ], { cwd: dashboard, stdio: 'inherit' });
});

const engine = 'switch.haval_f7_engine';
const security = 'lock.haval_f7_security';
const floors = [0, 1, 2].map(n => ['Room ' + n, 'climate.fixture_' + n]);
const cases = [
    ['start', engine, 'engine', 'off', 'on', 'switch/turn_on'],
    ['stop', engine, 'engine', 'on', 'off', 'switch/turn_off'],
    ['arm', security, 'security', 'unlocked', 'locked', 'lock/lock'],
    ['disarm', security, 'security', 'locked', 'unlocked', 'lock/unlock'],
].map(([action, id, key, initial, applied, service]) => ({
    channel: 'vehicle', message: { action }, id, initial, applied, service,
    field: data => data[key], payload: { entity_id: id },
}));
for (const [index, [, id]] of floors.entries()) {
    for (const [action, initial, applied, key, service, arg] of [
        ['temperature', 25, 26, 'target', 'climate/set_temperature', 'temperature'],
        ['mode', 'off', 'heat', 'mode', 'climate/set_hvac_mode', 'hvac_mode'],
    ]) {
        cases.push({
            channel: 'floors', id, initial, applied, service,
            message: { index, action, mode: 'off', target: 25, value: applied },
            field: data => data.rows[index][key], payload: { entity_id: id, [arg]: applied },
        });
    }
}

async function fixture(t, item, fault) {
    const { channel, id, initial, applied, message } = item;
    const dir = fs.mkdtempSync(join(root, 'case-'));
    const output = join(dir, channel + '.json');
    const request = join(dir, channel + '-request.json');
    const read = () => JSON.parse(fs.readFileSync(output, 'utf8'));
    const write = (nonce, age = 0) => fs.writeFileSync(request,
        JSON.stringify({ ...message, at: Date.now() - age, nonce }), { flag: 'wx' });
    const clock = t.mock.timers;
    clock.enable({ apis: ['Date', 'setInterval', 'setTimeout'], now: 1_800_000_000_000 });
    const tick = async ms => { clock.tick(ms); await drain(); };

    const posts = [];
    let aborts = 0;
    let attempts = 0;
    let online = true;
    let value = initial;
    const preflight = fault === 'cancel' || fault === 'expired-during-read';
    let release;
    const forbidden = () => { attempts++; throw Error('unexpected network access'); };
    t.mock.method(net.Socket.prototype, 'connect', forbidden);
    t.mock.method(https, 'get', forbidden);
    t.mock.method(https, 'request', (opts, callback) => {
        const req = new EventEmitter();
        req.abort = () => { aborts++; req.emit('close'); };
        req.end = body => {
            posts.push([opts.hostname, opts.method, opts.path, JSON.parse(body)]);
            // A timeout cannot tell us whether the service took effect.
            if (fault !== 'lost-before-commit') value = applied;
            online = false;
            if (fault === 'reset') {
                req.emit('error', Error('connection reset'));
                req.emit('close');
            } else if (fault === 'lost-read') {
                callback(Object.assign(new EventEmitter(), { statusCode: 200, resume() {} }));
                req.emit('close');
            }
            // Otherwise no headers or events arrive before the send deadline.
        };
        return req;
    });
    const controls = require(join(compiled, 'ha-controls.js'));
    async function getState(entity_id) {
        if (!online) throw Error('offline');
        if (entity_id === id && preflight && !release && fs.existsSync(output)
            && read().result === 'waiting') {
            await new Promise(resolve => { release = resolve; });
        }
        const target = entity_id === id;
        const temperature = target && message.action === 'temperature' ? value : 25;
        const state = target && message.action !== 'temperature' ? value
            : entity_id === security ? 'locked' : 'off';
        return { entity_id, state, attributes: {
            temperature, min_temp: 5, max_temp: 40, target_temp_step: 1, hvac_modes: ['off', 'heat'],
        } };
    }
    const start = () => controls.start(dir,
        controls.transport('fixture.invalid', 'test', {}, getState), floors);
    let stop = start();
    t.after(() => { stop(); assert.equal(attempts, 0); });
    await drain();
    const nonce = read().nonce;
    assert.equal(item.field(read()), initial);

    // Reject expired and future requests without spending a valid nonce.
    for (const age of [11_000, -2000]) {
        write(nonce, age);
        await tick(400);
        assert.equal(fs.existsSync(request), false);
        assert.equal(read().nonce, nonce);
        assert.equal(posts.length, 0);
    }
    write(nonce);
    await tick(400);
    const next = read().nonce;
    assert.notEqual(next, nonce);
    assert.equal(read().reply, nonce);
    if (preflight) {
        assert.equal(read().result, 'waiting');
        if (fault === 'cancel') stop();
        else await tick(10_001);
        release();
        await drain();
        assert.equal(posts.length, 0);
        if (fault !== 'cancel') {
            assert.equal(read().result, 'changed');
            stop();
        }
    } else {
        const expected = [['fixture.invalid', 'POST', '/api/services/' + item.service, item.payload]];
        assert.deepEqual(posts, expected);
        if (fault === 'lost-read') await tick(2000);
        if (fault.startsWith('lost-') && fault !== 'lost-read') {
            assert.equal(read().result, 'waiting');
            await tick(11999);
            assert.equal(aborts, 0);
            write(nonce); // A second delivery while still waiting for the first.
            await tick(1);
            assert.equal(aborts, 1);
            await tick(400);
            assert.equal(fs.existsSync(request), false);
            assert.deepEqual(posts, expected);
        }
        assert.equal(read().result, 'uncertain');
        assert.equal(read().nonce, next);
        assert.equal(read().reply, nonce);
        assert.ok(!item.field(read()));
        online = true;
        await tick(16_000);
        assert.equal(item.field(read()), value);
        assert.equal(read().result, 'uncertain');
        assert.equal(read().nonce, next);
        assert.deepEqual(posts, expected);

        // Make the action eligible again. Even then the consumed message must
        // not trigger a retry, independent of the current sensor value.
        value = initial;
        await tick(16_000);
        assert.equal(item.field(read()), initial);
        write(nonce);
        await tick(400);
        assert.equal(fs.existsSync(request), false);
        assert.equal(read().nonce, next);
        assert.deepEqual(posts, expected);
        stop();
    }

    // A mailbox left by the old instance must not be sent after restart.
    write(next);
    stop = start();
    await tick(16_000);
    assert.equal(fs.existsSync(request), false);
    assert.notEqual(read().nonce, next);
    assert.equal(read().reply, undefined);
    assert.equal(item.field(read()), initial);
    assert.equal(posts.length, preflight ? 0 : 1);
}

for (const item of cases) {
    for (const fault of ['lost-after-commit', 'lost-before-commit', 'reset', 'lost-read', 'cancel', 'expired-during-read']) {
        test([item.id, item.message.action, fault].join(' '), t => fixture(t, item, fault));
    }
}
