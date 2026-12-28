// SPDX-License-Identifier: GPL-3.0-or-later
// Tries out conversations with an agent, from the API to the agent's program and back:
//   node tests/agent.mjs <a tamra of a debug build>
// The agent is the fake one that is part of a debug build. What it does is said in the prompts.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';

const built = resolve(process.argv[2]);
const work = realpathSync(mkdtempSync(join(tmpdir(), 'tamra-agent-test-')));
const home = join(work, 'home');
const [project, other] = ['one', 'two'].map((name) => {
  cpSync(resolve(import.meta.dirname, 'fixtures/mixer'), join(work, name), { recursive: true });
  return join(work, name);
});
const env = {
  ...process.env,
  HOME: home,
  USERPROFILE: home,
  LOCALAPPDATA: home,
  TAMRA_TEST_AGENT: '1',
};

async function start() {
  const tamra = spawn(built, ['serve', project], { env, stdio: ['ignore', 'ignore', 'pipe'] });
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
  const cookie = `tamra_${port}=${searchParams.get('token')}`;
  const ask = async (method, what, body) => {
    const response = await fetch(`${origin}/api/v1/${what}`, {
      method,
      headers: { cookie, connection: 'close', 'content-type': 'application/json' },
      body: body && JSON.stringify(body),
    });
    const text = await response.text();
    return { status: response.status, body: text && JSON.parse(text) };
  };
  return { tamra, ended, origin, cookie, ask, log: () => log };
}

/** Follows a conversation until an event that `wanted` accepts, and gives all events up to there. */
async function follow({ origin, cookie, log }, id, after, wanted) {
  const stop = new AbortController();
  const timer = setTimeout(() => stop.abort(new Error(`it did not happen\n${log()}`)), 40_000);
  const seen = [];
  try {
    const response = await fetch(`${origin}/api/v1/agent/conversations/${id}/events?after=${after}`, { headers: { cookie }, signal: stop.signal });
    assert.equal(response.status, 200);
    let text = '';
    const decoder = new TextDecoder();
    for await (const part of response.body) {
      text += decoder.decode(part, { stream: true });
      const events = text.split('\n\n');
      text = events.pop();
      for (const event of events.filter((e) => e.startsWith('data:'))) {
        seen.push(JSON.parse(event.slice(5)));
        if (wanted(seen.at(-1))) return seen;
      }
    }
    throw new Error('the events ended');
  } catch (error) {
    error.message += `\n${JSON.stringify(seen.slice(-5))}`;
    throw error;
  } finally {
    clearTimeout(timer);
    stop.abort();
  }
}

const is = (type) => (event) => event.type === type;
const texts = (events) => events.filter(is('text')).map((e) => e.data.text).join('');
const last = (events) => events.at(-1).sequence;
let prompts = 0;
const prompt = (app, id, text) => app.ask('POST', `agent/conversations/${id}/prompts`, { id: `p${++prompts}`, text });
const create = async (app, access) => {
  const made = await app.ask('POST', 'agent/conversations', { provider: 'fake', access });
  assert.equal(made.status, 201, JSON.stringify(made));
  return made.body.id;
};
function runs(process_) {
  try {
    process.kill(process_, 0);
    return true;
  } catch {
    return false;
  }
}
async function untilGone(process_, limit) {
  for (const started = Date.now(); runs(process_); await pause(100)) {
    assert.ok(Date.now() - started < limit, `${process_} was left behind`);
  }
}
async function check(title, attempt) {
  const started = Date.now();
  await attempt();
  console.log(`${title}: ok, ${((Date.now() - started) / 1000).toFixed(1)} s`);
}

let app = await start();
try {
  const written = join(project, 'agent.txt');
  const sheet = readFileSync(join(project, 'mixer.kicad_sch'), 'utf8');
  let id;
  let at = 0;

  await check('answers, and asks before it writes', async () => {
    assert.deepEqual((await app.ask('GET', 'agent/providers')).body.map((p) => [p.id, p.state]), [['fake', 'ready']]);
    assert.equal((await fetch(`${app.origin}/api/v1/agent/providers`)).status, 401);
    id = await create(app);
    assert.equal((await prompt(app, id, 'hello list design write newer bye')).status, 202);
    const seen = await follow(app, id, 0, is('approval-wanted'));
    assert.deepEqual(seen[0].data.text, 'hello list design write newer bye');
    assert.equal(texts(seen), 'First: hello');
    const finished = seen.filter(is('tool-finished')).map((e) => e.data.ok);
    assert.deepEqual(finished, [true, false], 'reading runs, and a KiCad file is not written as text');
    assert.equal(existsSync(written), false);
    at = last(seen);
    // A page that is loaded again gets the same, and the request still waits.
    assert.deepEqual(await follow(app, id, 0, (e) => e.sequence === at), seen);
    const [view] = (await app.ask('GET', 'agent/conversations')).body;
    assert.deepEqual([view.id, view.state, view.title], [id, 'waiting', 'hello list design write newer bye']);

    const { request } = seen.at(-1).data;
    const approve = () => app.ask('POST', `agent/conversations/${id}/approvals/${request}`, { allow: true });
    assert.equal((await approve()).status, 204);
    assert.equal((await approve()).body.code, 'approval-expired');
    const rest = await follow(app, id, at, is('turn-finished'));
    assert.equal(rest.at(-1).data.result, 'done');
    assert.equal(texts(rest), 'bye');
    assert.equal(readFileSync(written, 'utf8'), 'written');
    assert.equal(readFileSync(join(project, 'mixer.kicad_sch'), 'utf8'), sheet);
    at = last(rest);
    rmSync(written);
  });

  await check('is not cut short, and stops when asked', async () => {
    await prompt(app, id, 'slow');
    at = last(await follow(app, id, at, is('text')));
    for (const [what, body] of [['open', { path: other }], ['close'], ['quit'], [`agent/conversations/${id}/prompts`, { id: 'x', text: 'x' }]]) {
      const refused = await app.ask('POST', what, body);
      assert.deepEqual([refused.status, refused.body.code], [409, 'turn-running'], what);
    }
    assert.equal((await app.ask('POST', 'update')).status, 422);
    assert.equal((await app.ask('POST', `agent/conversations/${id}/interrupt`)).status, 202);
    const rest = await follow(app, id, at, is('turn-finished'));
    assert.equal(rest.at(-1).data.result, 'interrupted');
    at = last(rest);
  });

  await check('only looks when it may only look', async () => {
    const looking = await create(app, 'look');
    await prompt(app, looking, 'list write');
    const seen = await follow(app, looking, 0, is('turn-finished'));
    assert.deepEqual(seen.filter(is('tool-finished')).map((e) => e.data.ok), [true, false]);
    assert.equal(seen.some(is('approval-wanted')), false);
    assert.equal(existsSync(written), false);
    // The first conversation had to make room.
    at = last(await follow(app, id, at, is('ended')));
    assert.equal((await app.ask('DELETE', `agent/conversations/${looking}`)).status, 204);
    assert.equal((await app.ask('GET', 'agent/conversations')).body.length, 1);
  });

  for (const [word, reason] of [['crash', /fell over/], ['broken', /no message/], ['long', /too long/]]) {
    await check(`survives: ${word}`, async () => {
      await prompt(app, id, word);
      const seen = await follow(app, id, at, is('ended'));
      const finished = seen.find(is('turn-finished'));
      assert.equal(finished.data.result, 'failed');
      assert.match(finished.data.reason, reason);
      at = last(seen);
    });
  }

  await check('goes on in a new program', async () => {
    await prompt(app, id, 'there');
    const seen = await follow(app, id, at, is('turn-finished'));
    assert.equal(texts(seen), 'Again: there');
    at = last(seen);
  });

  await check('leaves no program behind', async () => {
    await prompt(app, id, 'deaf');
    const seen = await follow(app, id, at, (e) => /started \d+/.test(e.data?.text));
    const left = Number(/started (\d+)/.exec(seen.at(-1).data.text)[1]);
    assert.ok(runs(left));
    assert.equal((await app.ask('POST', 'open?stop=true', { path: other })).status, 204);
    await untilGone(left, 2000);
    assert.deepEqual((await app.ask('GET', 'agent/conversations')).body, [], 'it belongs to the other project');
    const refused = await app.ask('POST', `agent/conversations/${id}/prompts`, { id: 'y', text: 'y' });
    assert.deepEqual([refused.status, refused.body.code], [409, 'other-project']);
    assert.equal((await app.ask('POST', 'open', { path: project })).status, 204);
    at = last(await follow(app, id, last(seen), is('ended')));
  });

  await check('is there again after Tamra was killed during a turn', async () => {
    await prompt(app, id, 'slow');
    await follow(app, id, at, is('text'));
    app.tamra.kill('SIGKILL');
    await app.ended;
    app = await start();
    const seen = await follow(app, id, at, is('ended'));
    const finished = seen.find(is('turn-finished'));
    assert.deepEqual([finished.data.result, finished.data.reason], ['failed', 'Tamra ended during this turn.']);
    await prompt(app, id, 'back');
    assert.equal(texts(await follow(app, id, last(seen), is('turn-finished'))), 'Again: back');
  });

  await check('ends with Tamra', async () => {
    const before = last(await follow(app, id, 0, (e) => e.type === 'turn-finished' && e.data.result === 'done' && e.sequence > at));
    await prompt(app, id, 'deaf');
    const seen = await follow(app, id, before, (e) => /started \d+/.test(e.data?.text));
    const left = Number(/started (\d+)/.exec(seen.at(-1).data.text)[1]);
    assert.equal((await app.ask('POST', 'quit?stop=true')).status, 202);
    await app.ended;
    await untilGone(left, 2000);
  });

  assert.deepEqual(readdirSync(project).sort(), readdirSync(resolve(import.meta.dirname, 'fixtures/mixer')).sort(), 'Tamra adds nothing to a project');
} catch (error) {
  console.error(app.log());
  throw error;
} finally {
  app.tamra.kill();
  await app.ended;
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
