// SPDX-License-Identifier: GPL-3.0-or-later
// Starts a Tamra and follows its conversations, for the tests beside this file.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';

export async function start(built, project, env, more = []) {
  const tamra = spawn(built, ['serve', project, ...more], { env, stdio: ['ignore', 'ignore', 'pipe'] });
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
export async function follow({ origin, cookie, log }, id, after, wanted) {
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

export const is = (type) => (event) => event.type === type;
export const texts = (events) => events.filter(is('text')).map((e) => e.data.text).join('');
export const last = (events) => events.at(-1).sequence;

export async function check(title, attempt) {
  const started = Date.now();
  await attempt();
  console.log(`${title}: ok, ${((Date.now() - started) / 1000).toFixed(1)} s`);
}
