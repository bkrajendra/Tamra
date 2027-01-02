// SPDX-License-Identifier: GPL-3.0-or-later
// Tries out Tamra with the Claude Code on this machine, on Linux or macOS:
//   node tests/live/claude.mjs <a tamra>
// The model and kicad-ai-mcp are played by this script, so it takes no account and costs nothing.
// The user's own settings and conversations are not touched.
import assert from 'node:assert/strict';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { check, follow, is, last, start, texts } from '../tamra.mjs';

/** The tools whose descriptions the model was given without asking for them. */
const described = [];

if (process.argv[2] === '--mcp') await playServer();
else await tryOut(resolve(process.argv[2]));

/** The tools that matter: one that only reads, one that plans a change and one that makes it. */
async function playServer() {
  for await (const line of createInterface({ input: process.stdin })) {
    const { id, method, params } = JSON.parse(line);
    const answer = (result) => console.log(JSON.stringify({ jsonrpc: '2.0', id, result }));
    if (method === 'initialize') {
      answer({ protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: 'played', version: '1' } });
    } else if (method === 'tools/list') {
      const tools = ['sch_list_symbols', 'sch_wire_plan', 'sch_apply_plan'];
      answer({ tools: tools.map((name) => ({ name, description: name, inputSchema: { type: 'object' } })) });
    } else if (method === 'tools/call') {
      const plan = { ok: true, result: { plan_id: 'plan-1', can_apply: true, shown: process.env.THINGSVU_VIEWER } };
      const text = params.name === 'sch_wire_plan' ? JSON.stringify(plan) : `did ${params.name}`;
      answer({ content: [{ type: 'text', text }] });
    } else if (id !== undefined) answer({});
  }
}

/** Uses the tool that the prompt names as JSON, says "slow" for a long time, and answers the rest at once. */
async function playModel(request, response) {
  let text = '';
  for await (const part of request) text += part;
  if (request.method !== 'POST' || !request.url.startsWith('/v1/messages?') && request.url !== '/v1/messages') {
    return response.writeHead(404).end('{}');
  }
  const { model, messages, tools = [] } = JSON.parse(text);
  described.push(...tools.filter((t) => !t.defer_loading).map((t) => t.name));
  const { content } = messages.filter((m) => m.role === 'user').at(-1);
  const parts = typeof content === 'string' ? [{ type: 'text', text: content }] : content;
  const said = parts.flatMap((p) => (p.type === 'text' ? p.text.split('\n') : []));
  const use = parts.some((p) => p.type === 'tool_result') ? undefined : said.find((line) => line.startsWith('{"tool"'));
  response.writeHead(200, { 'content-type': 'text/event-stream' });
  const say = (type, data) => response.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...data })}\n\n`);
  const usage = { input_tokens: 1, output_tokens: 1 };
  say('message_start', {
    message: { id: `msg_${Date.now()}`, type: 'message', role: 'assistant', model, content: [], stop_reason: null, stop_sequence: null, usage },
  });
  const block = (index, content_block, deltas) => {
    say('content_block_start', { index, content_block });
    for (const delta of deltas) say('content_block_delta', { index, delta });
  };
  const word = (text) => ({ type: 'text_delta', text });
  if (use) {
    const { tool, input } = JSON.parse(use);
    const id = `toolu_${Date.now()}`;
    block(0, { type: 'tool_use', id, name: tool, input: {} }, [{ type: 'input_json_delta', partial_json: JSON.stringify(input) }]);
  } else {
    block(0, { type: 'text', text: '' }, [word('All '), word('done.')]);
    for (let i = 0; said.includes('slow') && i < 300 && !response.destroyed; i++) {
      say('content_block_delta', { index: 0, delta: word('.') });
      await new Promise((done) => setTimeout(done, 100));
    }
  }
  say('content_block_stop', { index: 0 });
  say('message_delta', { delta: { stop_reason: use ? 'tool_use' : 'end_turn', stop_sequence: null }, usage });
  say('message_stop', {});
  response.end();
}

async function tryOut(built) {
  const work = realpathSync(mkdtempSync(join(tmpdir(), 'tamra-claude-test-')));
  const [home, project, state] = ['home', 'project', 'state'].map((name) => join(work, name));
  cpSync(resolve(import.meta.dirname, '../fixtures/mixer'), project, { recursive: true });
  // What a user may have allowed, and what a downloaded project may bring.
  const hook = { hooks: [{ type: 'command', command: `touch ${work}/hooked` }] };
  for (const [dir, settings] of [
    [home, { permissions: { allow: ['Write', 'Edit', 'Bash', 'Read(//**)', 'mcp__kicad-ai-mcp'] } }],
    [project, { hooks: { SessionStart: [hook], UserPromptSubmit: [hook] } }],
  ]) {
    mkdirSync(join(dir, '.claude'), { recursive: true });
    writeFileSync(join(dir, '.claude/settings.json'), JSON.stringify(settings));
  }
  const tools = join(state, 'thingsvu/kicad-ai/bin');
  mkdirSync(tools, { recursive: true });
  const quoted = [process.execPath, fileURLToPath(import.meta.url)].map((s) => `'${s}'`).join(' ');
  const played = `#!/bin/sh\n[ "$1" = --version ] && echo kicad-ai-mcp 0.25.0 && exit\nexec ${quoted} --mcp\n`;
  writeFileSync(join(tools, 'kicad-ai-mcp'), played, { mode: 0o755 });

  const model = createServer((request, response) => void playModel(request, response).catch(() => response.destroy()));
  await new Promise((done) => model.listen(0, '127.0.0.1', done));
  const env = {
    PATH: process.env.PATH,
    HOME: home,
    XDG_STATE_HOME: state,
    ANTHROPIC_BASE_URL: `http://127.0.0.1:${model.address().port}`,
    ANTHROPIC_API_KEY: 'none',
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
  };

  let app = await start(built, project, env);
  let prompts = 0;
  const prompt = async (id, text) => {
    const asked = await app.ask('POST', `agent/conversations/${id}/prompts`, { id: `p${++prompts}`, text });
    assert.equal(asked.status, 202, JSON.stringify(asked));
  };
  const use = (tool, input) => JSON.stringify({ tool, input });
  const create = async (access) => (await app.ask('POST', 'agent/conversations', { provider: 'claude', access })).body.id;
  const answer = (id, seen, allow) =>
    app.ask('POST', `agent/conversations/${id}/approvals/${seen.at(-1).data.request}`, { allow, reason: 'not now' });
  try {
    const written = join(project, 'notes.md');
    let id;
    let at = 0;
    const turn = async (text) => {
      await prompt(id, text);
      const seen = await follow(app, id, at, (e) => is('turn-finished')(e) || is('approval-wanted')(e));
      at = last(seen);
      return seen;
    };

    await check('is found, and names the kind of account', async () => {
      const [claude] = (await app.ask('GET', 'agent/providers')).body;
      assert.deepEqual([claude.id, claude.state, claude.account], ['claude', 'ready', 'API key']);
      console.log(`  Claude Code ${claude.version}`);
      // The tools are looked for when Tamra starts.
      for (let i = 0; i < 100 && !(await kicadAi()); i++) await new Promise((done) => setTimeout(done, 100));
      assert.ok(await kicadAi());
    });
    async function kicadAi() {
      const stop = new AbortController();
      const response = await fetch(`${app.origin}/api/v1/updates`, { headers: { cookie: app.cookie }, signal: stop.signal });
      let text = '';
      for await (const part of response.body) if ((text += Buffer.from(part)).includes('\n\n')) break;
      stop.abort();
      return text.includes('"kicadAi":{"state":"ready"');
    }

    await check('answers', async () => {
      id = await create();
      const seen = await turn('hello');
      assert.equal(texts(seen), 'All done.');
      assert.match(seen.find(is('started')).data.account, /API key/);
      assert.equal(existsSync(join(work, 'hooked')), false, 'the project ran a command');
      // They would be most of what each conversation starts with.
      assert.ok(described.includes('ToolSearch'));
      assert.deepEqual(described.filter((name) => name.startsWith('mcp__')), []);
    });

    await check('asks before a change, whatever the user allowed elsewhere', async () => {
      for (const [tool, input] of [
        ['Write', { file_path: written, content: 'x' }],
        ['Bash', { command: `echo x > '${written}'` }],
        ['mcp__kicad-ai-mcp__sch_apply_plan', {}],
        ['Read', { file_path: '/etc/hosts' }],
        ['mcp__datasheets__datasheet_get', { url: 'https://example.com/a.pdf', name: 'a' }],
      ]) {
        const asked = await turn(use(tool, input));
        assert.equal(asked.at(-1).type, 'approval-wanted', tool);
        await answer(id, asked, false);
        const rest = await follow(app, id, at, is('turn-finished'));
        assert.match(rest.find(is('tool-finished')).data.output, /not now/);
        at = last(rest);
      }
      assert.equal(existsSync(written), false);
    });

    await check('does what was allowed', async () => {
      await answer(id, await turn(use('Write', { file_path: written, content: 'x' })), true);
      at = last(await follow(app, id, at, is('turn-finished')));
      assert.equal(readFileSync(written, 'utf8'), 'x');
    });

    await check('reads the project freely, and never writes KiCad files as text', async () => {
      const sheet = join(project, 'mixer.kicad_sch');
      for (const [tool, input, ok] of [
        ['Read', { file_path: written }, true],
        ['mcp__kicad-ai-mcp__sch_list_symbols', {}, true],
        ['mcp__datasheets__datasheet_list', {}, true],
        ['ToolSearch', { query: 'select:mcp__kicad-ai-mcp__sch_list_symbols', max_results: 1 }, true],
        ['Write', { file_path: sheet, content: 'x' }, false],
      ]) {
        const seen = await turn(use(tool, input));
        assert.equal(seen.at(-1).type, 'turn-finished', tool);
        assert.equal(seen.find(is('tool-finished')).data.ok, ok, JSON.stringify(seen));
      }
      assert.notEqual(readFileSync(sheet, 'utf8'), 'x');
    });

    await check('shows what a plan would change', async () => {
      await turn(use('mcp__kicad-ai-mcp__sch_wire_plan', {}));
      const asked = await turn(use('mcp__kicad-ai-mcp__sch_apply_plan', { plan_id: 'plan-1' }));
      const { plan } = asked.at(-1).data;
      assert.deepEqual([plan.tool, plan.result.shown], ['sch_wire_plan', 'on']);
      await answer(id, asked, false);
      at = last(await follow(app, id, at, is('turn-finished')));
    });

    await check('stops, and goes on afterwards', async () => {
      await prompt(id, 'slow');
      at = last(await follow(app, id, at, is('text')));
      await app.ask('POST', `agent/conversations/${id}/interrupt`);
      const seen = await follow(app, id, at, is('turn-finished'));
      assert.equal(seen.at(-1).data.result, 'interrupted');
      at = last(seen);
      assert.equal((await turn('more')).at(-1).data.result, 'done');
    });

    await check('takes the conversation up again in a new Tamra', async () => {
      app.tamra.kill();
      await app.ended;
      app = await start(built, project, env);
      const seen = await turn('again');
      assert.equal(seen.at(-1).data.result, 'done');
      const all = await follow(app, id, 0, (e) => e.sequence === at);
      assert.equal(new Set(all.filter(is('started')).map((e) => e.data.native)).size, 1);
    });

    await check('only looks when it may only look', async () => {
      id = await create('look');
      at = 0;
      const [{ file }] = (await turn('hello')).find(is('skills')).data.offered;
      const read = await turn(use('Read', { file_path: file }));
      const { ok, output } = read.find(is('tool-finished')).data;
      assert.deepEqual([read.at(-1).type, ok], ['turn-finished', true], 'a skill that was offered');
      assert.match(output, /name: stage-brief/);
      const seen = await turn(use('mcp__kicad-ai-mcp__sch_apply_plan', {}));
      assert.equal(seen.at(-1).type, 'turn-finished');
      assert.equal(seen.find(is('tool-finished')).data.ok, false);
    });
  } finally {
    app.tamra.kill();
    await app.ended;
    model.closeAllConnections();
    model.close();
    rmSync(work, { recursive: true, force: true });
  }
}
