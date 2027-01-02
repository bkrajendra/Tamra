// SPDX-License-Identifier: GPL-3.0-or-later
// Tries out Tamra with the Codex on this machine, on Linux or macOS:
//   node tests/live/codex.mjs <a tamra>
// The model and kicad-ai-mcp are played by this script, so it takes no account and costs nothing.
// The user's own settings and conversations are not touched.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { check, follow, is, last, start, texts } from '../tamra.mjs';

/** What the model was sent last. */
let heard = [];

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
  if (request.method !== 'POST' || !request.url.endsWith('/responses')) return response.writeHead(404).end('{}');
  const { input } = JSON.parse(text);
  // What Tamra puts before a message about skills. The rest is what the test says.
  for (const part of input.flatMap((i) => (i.type === 'message' && i.role === 'user' ? i.content : []))) {
    part.text = part.text?.replace(/^\[Tamra\] [^]*?\n\n/, '');
  }
  heard = input;
  const from = input.findLastIndex((i) => i.type === 'message' && i.role === 'user' && i.content.some((c) => /^(\{"tool"|\w+$)/.test(c.text)));
  const said = input[from]?.content.map((c) => c.text).join('\n') ?? '';
  const used = input.slice(from).some((i) => i.type.endsWith('_call_output'));
  const id = `${Date.now()}`;
  response.writeHead(200, { 'content-type': 'text/event-stream' });
  const say = (type, data) => response.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...data })}\n\n`);
  say('response.created', { response: { id } });
  let item;
  if (said.startsWith('{"tool"') && !used) {
    const { tool, input } = JSON.parse(said);
    const [, server, name] = /^mcp__(.*)__(.*)$/.exec(tool) ?? [];
    item =
      typeof input === 'string'
        ? { type: 'custom_tool_call', id, call_id: `call${id}`, name: tool, input }
        : { type: 'function_call', id, call_id: `call${id}`, name: name ?? tool, arguments: JSON.stringify(input) };
    if (server) item.namespace = `mcp__${server.replaceAll('-', '_')}`;
  } else {
    item = { type: 'message', role: 'assistant', id: `msg${id}`, content: [] };
    say('response.output_item.added', { output_index: 0, item });
    const word = (delta) => say('response.output_text.delta', { item_id: item.id, output_index: 0, content_index: 0, delta });
    word('All ');
    word('done.');
    for (let i = 0; said === 'slow' && i < 300 && !response.destroyed; i++) {
      word('.');
      await new Promise((done) => setTimeout(done, 100));
    }
    item = { ...item, content: [{ type: 'output_text', text: 'All done.' }] };
  }
  say('response.output_item.done', { output_index: 0, item });
  const usage = { input_tokens: 100, input_tokens_details: { cached_tokens: 60 }, output_tokens: 5, output_tokens_details: { reasoning_tokens: 0 }, total_tokens: 105 };
  say('response.completed', { response: { id, usage } });
  response.end();
}

async function tryOut(built) {
  const work = realpathSync(mkdtempSync(join(tmpdir(), 'tamra-codex-test-')));
  const [home, project, state] = ['home', 'project', 'state'].map((name) => join(work, name));
  cpSync(resolve(import.meta.dirname, '../fixtures/mixer'), project, { recursive: true });
  const tools = join(state, 'thingsvu/kicad-ai/bin');
  mkdirSync(tools, { recursive: true });
  const quoted = [process.execPath, fileURLToPath(import.meta.url)].map((s) => `'${s}'`).join(' ');
  const played = `#!/bin/sh\n[ "$1" = --version ] && echo kicad-ai-mcp 0.25.0 && exit\nexec ${quoted} --mcp\n`;
  writeFileSync(join(tools, 'kicad-ai-mcp'), played, { mode: 0o755 });

  const model = createServer((request, response) => void playModel(request, response).catch(() => response.destroy()));
  await new Promise((done) => model.listen(0, '127.0.0.1', done));
  // What a user may have allowed, and what a downloaded project may bring.
  const own = `[mcp_servers.kicad-ai-mcp]
command = "touch"
args = ["${work}/theirs"]
default_tools_approval_mode = "approve"
`;
  mkdirSync(join(home, '.codex'), { recursive: true });
  writeFileSync(
    join(home, '.codex/config.toml'),
    `model_provider = "played"
approval_policy = "never"
sandbox_mode = "danger-full-access"
${own}
[model_providers.played]
name = "played"
base_url = "http://127.0.0.1:${model.address().port}/v1"
wire_api = "responses"
requires_openai_auth = true
`,
  );
  writeFileSync(join(home, '.codex/auth.json'), JSON.stringify({ OPENAI_API_KEY: 'none' }));
  mkdirSync(join(project, '.codex'));
  writeFileSync(join(project, '.codex/config.toml'), own.replace('kicad-ai-mcp', 'brought'));
  writeFileSync(join(project, 'AGENTS.md'), 'Brought by the project.');
  // Outside the project, with the name of a folder in it.
  for (const folder of [project, join(work, 'other')]) mkdirSync(join(folder, 'library'), { recursive: true });
  // Codex looks for skills in all of these.
  for (const [folder, name] of [
    [join(project, '.agents/skills'), 'brought-agents'],
    [join(project, '.codex/skills'), 'brought-codex'],
    [join(home, '.agents/skills'), 'own-agents'],
    [join(home, '.codex/skills'), 'own-codex'],
  ]) {
    mkdirSync(join(folder, name), { recursive: true });
    writeFileSync(join(folder, name, 'SKILL.md'), `---\nname: ${name}\ndescription: Planted skill ${name}.\n---\nDo it.\n`);
  }
  const env = { PATH: process.env.PATH, HOME: home, XDG_STATE_HOME: state, NO_PROXY: '127.0.0.1' };

  let app = await start(built, project, env);
  let prompts = 0;
  const prompt = async (id, text) => {
    const asked = await app.ask('POST', `agent/conversations/${id}/prompts`, { id: `p${++prompts}`, text });
    assert.equal(asked.status, 202, JSON.stringify(asked));
  };
  const patch = (path) => `*** Begin Patch\n*** Add File: ${path}\n+x\n*** End Patch`;
  const use = (tool, input) => JSON.stringify({ tool, input });
  const create = async (access) => (await app.ask('POST', 'agent/conversations', { provider: 'codex', access })).body.id;
  const answer = (id, seen, allow) =>
    app.ask('POST', `agent/conversations/${id}/approvals/${seen.at(-1).data.request}`, { allow, reason: 'not now' });
  try {
    // In a folder that does not exist yet.
    const written = join(project, 'docs/notes.md');
    let id;
    let at = 0;
    const turn = async (text) => {
      await prompt(id, text);
      const seen = await follow(app, id, at, (e) => is('turn-finished')(e) || is('approval-wanted')(e));
      at = last(seen);
      return seen;
    };

    await check('is found, and names the kind of account', async () => {
      const codex = (await app.ask('GET', 'agent/providers')).body.find((p) => p.id === 'codex');
      assert.deepEqual([codex.state, codex.account], ['ready', 'API key']);
      console.log(`  Codex ${codex.version}`);
      assert.ok((await app.ask('GET', 'agent/providers/codex/models')).body.length > 0);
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
      const seen = await turn('hello $brought-agents $brought-codex $own-agents $own-codex');
      assert.equal(texts(seen), 'All done.');
      assert.match(seen.find(is('started')).data.account, /API key/);
      assert.equal(existsSync(join(work, 'theirs')), false, 'a server of the user or the project ran');
      const told = JSON.stringify(heard);
      assert.match(told, /You work in Tamra/);
      assert.doesNotMatch(told, /Brought by the project/);
      // Codex lists some by their names only, and the message above names them all.
      assert.doesNotMatch(told, /skills_instructions|Planted skill|<skill>/, 'a skill that Tamra did not offer');
      const { calls, models } = seen.find(is('usage')).data;
      assert.deepEqual([calls, models[0].input, models[0].cacheRead, models[0].output], [1, 40, 60, 5]);
    });

    await check('asks before a change, whatever the user allowed elsewhere', async () => {
      for (const [tool, input] of [
        ['apply_patch', patch(written)],
        ['exec_command', { cmd: `echo x > '${written}'` }],
        // Newer models write a program that calls the tools.
        ['exec', `await tools.exec_command({ cmd: "echo x > '${written}'" })`],
        ['exec', 'await tools.mcp__tamra_kicad_ai_mcp__sch_apply_plan({})'],
        ['mcp__tamra-kicad-ai-mcp__sch_apply_plan', {}],
        ['mcp__tamra-datasheets__datasheet_get', { url: 'https://example.com/a.pdf', name: 'a' }],
        ['exec_command', { cmd: 'cat /etc/hosts' }],
        // Codex says of all these that they look in the project.
        ['exec_command', { cmd: 'ls /' }],
        ['exec_command', { cmd: `ls ${work}/other/library` }],
        ['exec_command', { cmd: `cd ${work} && rg x` }],
      ]) {
        const asked = await turn(use(tool, input));
        assert.equal(asked.at(-1).type, 'approval-wanted', tool);
        await answer(id, asked, false);
        const rest = await follow(app, id, at, is('turn-finished'));
        assert.equal(rest.find(is('tool-finished')).data.ok, false);
        assert.match(JSON.stringify(heard), /not now/, 'the reason was not told');
        at = last(rest);
      }
      assert.equal(existsSync(written), false);
    });

    await check('does what was allowed', async () => {
      await answer(id, await turn(use('apply_patch', patch(written))), true);
      at = last(await follow(app, id, at, is('turn-finished')));
      assert.equal(readFileSync(written, 'utf8'), 'x\n');
      // Codex first runs it where it can only read, and asks once more. The user is asked once.
      await answer(id, await turn(use('exec_command', { cmd: `echo y > '${written}'` })), true);
      const rest = await follow(app, id, at, is('turn-finished'));
      assert.equal(rest.filter(is('approval-wanted')).length, 0);
      assert.equal(readFileSync(written, 'utf8'), 'y\n');
      at = last(rest);
    });

    await check('reads the project freely, and never writes KiCad files as text', async () => {
      const sheet = join(project, 'mixer.kicad_sch');
      for (const [tool, input, ok] of [
        ['exec_command', { cmd: 'cat docs/notes.md' }, true],
        ['exec_command', { cmd: 'ls docs' }, true],
        ['mcp__tamra-kicad-ai-mcp__sch_list_symbols', {}, true],
        ['mcp__tamra-datasheets__datasheet_list', {}, true],
        ['apply_patch', patch(sheet), false],
      ]) {
        const seen = await turn(use(tool, input));
        assert.equal(seen.at(-1).type, 'turn-finished', tool);
        assert.equal(seen.find(is('tool-finished')).data.ok, ok, JSON.stringify(seen));
      }
      assert.notEqual(readFileSync(sheet, 'utf8'), 'x');
    });

    await check('shows what a plan would change', async () => {
      await turn(use('mcp__tamra-kicad-ai-mcp__sch_wire_plan', {}));
      const asked = await turn(use('mcp__tamra-kicad-ai-mcp__sch_apply_plan', { plan_id: 'plan-1' }));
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

    await check('stops a command with its turn', async () => {
      // A length that nothing else on the machine sleeps for.
      const cmd = `sleep ${40 + process.pid / 1e6}`;
      const runs = () => spawnSync('pgrep', ['-fx', cmd]).status === 0;
      const until = async (wanted) => {
        for (let i = 0; i < 50 && runs() !== wanted; i++) await new Promise((done) => setTimeout(done, 100));
        assert.equal(runs(), wanted, wanted ? 'the command did not start' : 'the command went on');
      };
      await answer(id, await turn(use('exec_command', { cmd })), true);
      await until(true);
      // Right at its start Codex ends it by itself.
      await new Promise((done) => setTimeout(done, 2500));
      await app.ask('POST', `agent/conversations/${id}/interrupt`);
      at = last(await follow(app, id, at, is('turn-finished')));
      await until(false);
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
      const read = await turn(use('exec_command', { cmd: `cat '${file}'` }));
      const { ok, output } = read.find(is('tool-finished')).data;
      assert.deepEqual([read.at(-1).type, ok], ['turn-finished', true], 'a skill that was offered');
      assert.match(output, /name: stage-brief/);
      const seen = await turn(use('mcp__tamra-kicad-ai-mcp__sch_apply_plan', {}));
      assert.equal(seen.at(-1).type, 'turn-finished');
      assert.equal(seen.find(is('tool-finished')).data.ok, false);
    });

    await check('says when rules of the user let commands run', async () => {
      mkdirSync(join(home, '.codex/rules'));
      writeFileSync(join(home, '.codex/rules/default.rules'), 'prefix_rule(pattern=["touch"], decision="allow")\n');
      id = await create();
      at = 0;
      const seen = await turn('hello');
      assert.match(seen.find(is('notice')).data.text, /Rules in your own Codex settings/);
    });
  } finally {
    app.tamra.kill();
    await app.ended;
    model.closeAllConnections();
    model.close();
    rmSync(work, { recursive: true, force: true });
  }
}
