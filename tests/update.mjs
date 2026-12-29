// SPDX-License-Identifier: GPL-3.0-or-later
// Tries out that Tamra updates itself, and that it goes back when the new version does not start:
//   node tests/update.mjs <a tamra of a debug build>
// The release is made here, signed as minisign does it, and served from this computer.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';

const built = resolve(process.argv[2]);
const windows = process.platform === 'win32';
const program = windows ? 'tamra.exe' : 'tamra';
const platform = { win32: 'windows-x64', darwin: 'macos-universal', linux: `linux-${process.arch}` }[process.platform];
const project = resolve(import.meta.dirname, 'fixtures/mixer');
const version = execFileSync(built, ['--version'], { encoding: 'utf8' }).trim().split(' ')[1];
const work = realpathSync(mkdtempSync(join(tmpdir(), 'tamra-update-test-')));

const { publicKey, privateKey } = generateKeyPairSync('ed25519');
const id = randomBytes(8);
const key = Buffer.concat([Buffer.from('Ed'), id, publicKey.export({ type: 'spki', format: 'der' }).subarray(-32)]);
function signatureOf(text) {
  const made = sign(null, createHash('blake2b512').update(text).digest(), privateKey);
  const comment = 'a test';
  const all = sign(null, Buffer.concat([made, Buffer.from(comment)]), privateKey);
  const first = Buffer.concat([Buffer.from('ED'), id, made]).toString('base64');
  return `untrusted comment: x\n${first}\ntrusted comment: ${comment}\n${all.toString('base64')}\n`;
}

const name = `tamra-v${version}-${platform}.${windows ? 'zip' : 'tar.gz'}`;
const tar = windows ? join(process.env.SystemRoot, 'System32', 'tar.exe') : 'tar';
/** A release of a program that comes as `whole`, such as an app for macOS, with the program at `inner`. */
function release(whole, inner) {
  const folder = mkdtempSync(join(work, 'release-'));
  mkdirSync(dirname(join(folder, 'new', inner)), { recursive: true });
  copyFileSync(built, join(folder, 'new', inner));
  execFileSync(tar, [windows ? '-acf' : '-czf', join(folder, name), '-C', folder, `new/${whole}`]);
  const archive = readFileSync(join(folder, name));
  const sha256 = createHash('sha256').update(archive).digest('hex');
  return { whole, inner, archive, list: JSON.stringify({ version, files: { [platform]: { name, sha256 } } }) };
}
const alone = release(program, program);
const app = release('Tamra.app', 'Tamra.app/Contents/MacOS/tamra');
let served;
const server = createServer((request, response) => {
  const file = served[request.url];
  response.writeHead(file ? 200 : 404).end(file);
});
await new Promise((done) => server.listen(0, '127.0.0.1', done));

/** Starts a Tamra that finds this release. */
async function start({ from = alone, change = {}, broken = false }) {
  const { inner, archive, list } = from;
  served = {
    '/latest/download/latest.json': list,
    '/latest/download/latest.json.minisig': signatureOf(list),
    [`/download/v${version}/${name}`]: archive,
    ...change,
  };
  const home = mkdtempSync(join(work, 'home-'));
  const folder = mkdtempSync(join(work, 'app-'));
  const own = join(folder, inner);
  const wreck = join(home, 'break');
  mkdirSync(dirname(own), { recursive: true });
  copyFileSync(built, own);
  if (broken) writeFileSync(wreck, '');
  const env = {
    ...process.env,
    HOME: home,
    USERPROFILE: home,
    LOCALAPPDATA: home,
    NO_PROXY: '127.0.0.1',
    no_proxy: '127.0.0.1',
    TAMRA_TEST_KEY: key.toString('base64'),
    TAMRA_TEST_RELEASES: `http://127.0.0.1:${server.address().port}`,
    // So that what is running counts as older than what it is updated to.
    TAMRA_TEST_VERSION: '0.0.1',
    TAMRA_TEST_BREAK: wreck,
  };
  const tamra = spawn(own, ['serve', project], { env, stdio: ['ignore', 'ignore', 'pipe'] });
  const ended = new Promise((done) => tamra.on('exit', done));
  let log = '';
  const { origin, port, searchParams } = await new Promise((done, failed) => {
    tamra.stderr.on('data', (text) => {
      log += text;
      const address = /http:\S+token=\S+/.exec(log);
      if (address) done(new URL(address[0]));
    });
    tamra.on('exit', () => failed(new Error(log)));
  });
  const headers = { cookie: `tamra_${port}=${searchParams.get('token')}`, connection: 'close' };
  const ask = (what) => fetch(`${origin}/api/v1/${what}`, { method: 'POST', headers });
  /** What a page is told first. */
  const now = async () => {
    const response = await fetch(`${origin}/api/v1/updates`, { headers });
    let text = '';
    for await (const part of response.body) {
      text += Buffer.from(part).toString();
      if (text.includes('\n\n')) break;
    }
    return JSON.parse(text.slice(text.indexOf('{'), text.indexOf('\n\n')));
  };
  const stop = async () => {
    await ask('quit').catch(() => {});
    tamra.kill();
  };
  return { ask, now, stop, ended, folder, wreck, log: () => log };
}

async function attempt(title, how, expected) {
  const { ask, now, stop, ended, folder, wreck, log } = await start(how);
  const { whole } = how.from ?? alone;
  try {
    assert.equal((await ask('update')).status, 202);
    const started = Date.now();
    for (;;) {
      const view = await now().catch(() => null);
      const state = view && { ...view.update, project: view.open?.project.name };
      if (state && !['unknown', 'available', 'working'].includes(state.state)) {
        assert.equal(state.state, expected.state, JSON.stringify(state));
        assert.match(state.message ?? '', expected.message ?? /^$/);
        assert.equal(state.project, 'mixer');
        break;
      }
      assert.ok(Date.now() - started < 60_000, `no end: ${JSON.stringify(state)}\n${log()}`);
      await pause(200);
    }
    assert.equal(existsSync(wreck), false, 'the broken one was not started');
    if (expected.restarted) await ended;
    assert.equal(existsSync(join(folder, `.${whole}.old`)), expected.state === 'updated');
    console.log(`${title}: ok, ${((Date.now() - started) / 1000).toFixed(1)} s`);
  } finally {
    await stop();
  }
}

/** Each start looks for a new version, also one that only shows the Tamra that is running. */
async function looks() {
  const { ask, now, stop, log } = await start({});
  const offers = async (wanted) => {
    const since = Date.now();
    for (;;) {
      const { update } = await now();
      if (update.state === 'available' && update.version === wanted) return;
      assert.ok(Date.now() - since < 20_000, `not offered: ${wanted}, but ${JSON.stringify(update)}\n${log()}`);
      await pause(100);
    }
  };
  try {
    await offers(version);
    const list = alone.list.replace(version, '99.0.0');
    served = { '/latest/download/latest.json': list, '/latest/download/latest.json.minisig': signatureOf(list) };
    assert.equal((await ask('started')).status, 202);
    await offers('99.0.0');
    console.log('looks at each start: ok');
  } finally {
    await stop();
  }
}

try {
  await looks();
  await attempt('updates and goes on', {}, { state: 'updated', restarted: true });
  await attempt('goes back when the new one does not start', { broken: true }, { state: 'failed', message: /did not start/, restarted: true });
  if (!windows) {
    await attempt('updates a whole app', { from: app }, { state: 'updated', restarted: true });
    await attempt('puts a whole app back', { from: app, broken: true }, { state: 'failed', message: /did not start/, restarted: true });
  }
  const other = { [`/download/v${version}/${name}`]: Buffer.concat([alone.archive, Buffer.from('x')]) };
  await attempt('refuses another archive', { change: other }, { state: 'failed', message: /checksum/ });
  const list2 = { '/latest/download/latest.json': alone.list.replace(version, '99.0.0') };
  await attempt('refuses a changed list', { change: list2 }, { state: 'failed', message: /not signed/ });
} finally {
  server.close();
  await pause(1000);
  rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
}
