// SPDX-License-Identifier: GPL-3.0-or-later
// Tries out conversations with an agent, from the API to the agent's program and back:
//   node tests/agent.mjs <a tamra of a debug build>
// The agent is the fake one that is part of a debug build. What it does is said in the prompts.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { check, follow, is, last, start, texts } from './tamra.mjs';

const built = resolve(process.argv[2]);
// Windows may name the folder in a short form, which only the native call makes long.
const work = realpathSync.native(mkdtempSync(join(tmpdir(), 'tamra-agent-test-')));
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

let prompts = 0;
const prompt = (app, id, text) => app.ask('POST', `agent/conversations/${id}/prompts`, { id: `p${++prompts}`, text });
const create = async (app, access) => {
  const made = await app.ask('POST', 'agent/conversations', { provider: 'fake', access });
  assert.equal(made.status, 201, JSON.stringify(made));
  return made.body.id;
};
const seenChanges = (events) => events.filter(is('changed')).length;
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
const page = { settings: { paper: { size: 'A3' }, title: 'Mixer' }, template: 'compact' };
let app = await start(built, project, env);
try {
  const written = join(project, 'agent.txt');
  const sheet = readFileSync(join(project, 'mixer.kicad_sch'), 'utf8');
  let id;
  let at = 0;

  await check('reviews also before there is any conversation', async () => {
    const made = await app.ask('POST', 'agent/reviews', { provider: 'fake' });
    assert.equal(made.status, 201, JSON.stringify(made));
    const { id: review } = made.body;
    await follow(app, review, 0, is('approval-wanted'));
    assert.equal((await app.ask('POST', `agent/conversations/${review}/interrupt`)).status, 202);
    const seen = await follow(app, review, 0, is('ended'));
    assert.equal(seen.find(is('turn-finished')).data.result, 'interrupted');
    assert.equal(seen.some(is('findings')), false);
    assert.equal((await app.ask('DELETE', `agent/conversations/${review}`)).status, 204);
  });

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

  await check('offers skills, which are read without a question', async () => {
    const looking = await create(app, 'look');
    await prompt(app, looking, 'skill beside');
    const seen = await follow(app, looking, 0, is('turn-finished'));
    const { text, offered } = seen.find(is('skills')).data;
    assert.deepEqual([offered[0].id, offered[0].why, offered[0].what], ['tamra/stage-brief', 'stage', 'Brief']);
    assert.equal(text.split('\n')[1], `- tamra/stage-brief: ${offered[0].file}`);
    assert.equal(seen.find(is('prompt')).data.text, 'skill beside', 'the user sees only their own words there');
    const [read, beside] = seen.filter(is('tool-finished')).map((e) => e.data);
    assert.deepEqual([read.ok, read.output], [true, readFileSync(offered[0].file, 'utf8')]);
    assert.equal(beside.ok, false, 'only what was offered');
    await prompt(app, looking, 'skill');
    const again = await follow(app, looking, last(seen), is('turn-finished'));
    assert.equal(again.some(is('skills')), false, 'nothing is new');
    assert.equal((await app.ask('GET', 'agent/conversations')).body.some((c) => 'skills' in c), false);
    assert.equal((await app.ask('DELETE', `agent/conversations/${looking}`)).status, 204);
  });

  await check('has the user allow the skills of a project, and lets them choose', async () => {
    const own = join(project, '.tamra/skills/house-style');
    mkdirSync(own, { recursive: true });
    const body = (text) => `---\nname: house-style\ndescription: How we draw.\n---\n${text}\n`;
    writeFileSync(join(own, 'SKILL.md'), body('Ground points down.'));
    writeFileSync(join(project, '.tamra/skills.json'), JSON.stringify({ schema: 1, wants: ['project/house-style'] }));
    const style = async () => (await app.ask('GET', 'skills')).body.skills.find((s) => s.id === 'project/house-style');
    const change = (what, body) => app.ask('POST', `skills/${what}`, body);
    assert.equal((await fetch(`${app.origin}/api/v1/skills`)).status, 401);
    const { state, digest } = await style();
    assert.equal(state, 'waiting');

    const styling = await create(app);
    const send = (id, more) => app.ask('POST', `agent/conversations/${styling}/prompts`, { id, text: 'Hello.', ...more });
    const refused = await send('s1');
    assert.deepEqual([refused.status, refused.body.code, refused.body.error], [409, 'skills-missing', 'house-style: you did not allow it yet']);
    assert.equal((await send('s1', { anyway: true })).status, 202);
    const without = await follow(app, styling, 0, is('turn-finished'));
    assert.match(without.find(is('notice')).data.text, /house-style: you did not allow it yet/);

    const [{ file, text }] = (await app.ask('GET', 'skills/project/house-style')).body;
    assert.deepEqual([file, text], ['SKILL.md', body('Ground points down.')]);
    assert.equal((await change('project/house-style', { allow: '0'.repeat(64) })).status, 409, 'another text');
    assert.equal((await change('tamra/stage-brief', { allow: digest })).status, 404);
    assert.equal((await change('project/house-style', { allow: digest })).status, 204);
    assert.equal((await style()).state, 'active');

    const choose = async (skills) => (await change('choose', { text: 'x', conversation: styling, skills })).body;
    const board = await choose({ stage: 'board' });
    assert.deepEqual([board.stage, board.offered[0], board.offered.at(-1)], ['Board', 'tamra/stage-board', 'project/house-style']);
    const chosen = { stage: 'board', without: ['tamra/stage-board'], attached: ['tamra/stage-files'] };
    const preview = await choose(chosen);
    assert.deepEqual([preview.offered[0], preview.offered.at(-1)], ['tamra/stage-files', 'project/house-style']);
    assert.equal(preview.offered.includes('tamra/stage-board'), false);
    assert.equal((await send('s2', { skills: chosen })).status, 202);
    const second = await follow(app, styling, last(without), is('turn-finished'));
    const { data } = second.find(is('skills'));
    assert.equal(data.text, preview.attached.text, 'what was shown is what is sent');
    assert.equal((await choose(chosen)).attached, null, 'nothing is new');

    const rules = async (stage, text = 'x') => {
      const { attached } = (await change('choose', { text, conversation: styling, skills: { ...chosen, stage } })).body;
      return /about something else\.\n\n([^]*)/.exec(attached?.text)?.[1];
    };
    // Tamra sees the project's files a moment later.
    const untilRules = async (there) => {
      for (let i = 0; Boolean(await rules('board')) !== there; i++, await pause(100)) assert.ok(i < 100, 'nothing changed');
    };
    assert.equal((await app.ask('POST', 'fab', { id: 'pcb-power-2-layer' })).status, 204);
    await untilRules(true);
    const request = await rules('board');
    assert.match(request, /"clearance_mm": 0.15/);
    assert.equal(await rules('files'), undefined, 'only the Board stage sets rules');
    assert.equal(await rules('board', `${request}\nThen run DRC.`), undefined, 'the message says it already');
    assert.equal((await app.ask('POST', 'fab', { id: null })).status, 204);
    await untilRules(false);

    writeFileSync(join(own, 'SKILL.md'), body('Ground points up.'));
    assert.equal((await style()).state, 'waiting', 'the text has changed');
    const given = (await app.ask('GET', `skills/copies/${digest}`)).body;
    assert.equal(given[0].text, body('Ground points down.'), 'what the turn was given');
    assert.equal((await app.ask('GET', 'skills/copies/..%2F..')).status, 404);

    assert.equal((await change('tamra/stage-brief', { on: false })).status, 204);
    assert.deepEqual((await choose({ stage: 'brief' })).offered, []);
    const off = await send('s3', { skills: { attached: ['tamra/stage-brief'] } });
    assert.equal(off.body.error, 'stage-brief: it is switched off');
    assert.equal((await change('tamra/stage-brief', { on: true })).status, 204);
    assert.equal((await change('suggest', { on: false })).status, 204);
    assert.deepEqual((await choose({ stage: 'board' })).offered, []);
    assert.equal((await change('suggest', { on: true })).status, 204);

    assert.equal((await change('folders', { path: join(work, 'none'), look: true })).status, 404);
    mkdirSync(join(work, 'mine/bench'), { recursive: true });
    writeFileSync(join(work, 'mine/bench/SKILL.md'), '---\nname: bench\ndescription: How we measure.\n---\nWarm up first.\n');
    assert.equal((await change('folders', { path: join(work, 'mine'), look: true })).status, 204);
    const { folders, skills } = (await app.ask('GET', 'skills')).body;
    assert.equal(skills.find((s) => s.id === 'user/bench').state, 'active');
    assert.equal((await change('folders', { path: folders[0], look: false })).status, 204);
    assert.equal((await app.ask('GET', 'skills')).body.skills.some((s) => s.id === 'user/bench'), false);
    rmSync(join(project, '.tamra'), { recursive: true });
    assert.equal((await app.ask('DELETE', `agent/conversations/${styling}`)).status, 204);
  });

  await check('keeps the project as it was before a turn', async () => {
    assert.equal(seenChanges(await follow(app, id, 0, (e) => e.sequence === at)), 0, 'another file is no part of the design');
    await prompt(app, id, 'note');
    const asked = await follow(app, id, at, is('approval-wanted'));
    assert.equal(asked.at(-1).data.noWayBack, undefined);
    await app.ask('POST', `agent/conversations/${id}/approvals/${asked.at(-1).data.request}`, { allow: true });
    const rest = await follow(app, id, last(asked), is('turn-finished'));
    const { files, gaps } = rest.find(is('changed')).data;
    assert.deepEqual([files, gaps], [['docs/decisions.md'], []]);
    at = last(rest);

    const paper = join(project, 'docs/decisions.md');
    const back = (entry, agreed = {}) => app.ask('POST', `agent/history/${entry}/back`, agreed);
    const entries = async () => (await app.ask('GET', 'agent/history')).body.entries;
    const [turn] = await entries();
    assert.deepEqual([turn.files, turn.active, turn.takesBack], [['docs/decisions.md'], true, []]);
    writeFileSync(paper, 'by the user');
    const refused = await back(turn.id);
    assert.deepEqual([refused.status, refused.body.code], [409, 'changed-since']);
    writeFileSync(paper, 'written');
    assert.equal((await back(turn.id)).status, 204);
    assert.equal(existsSync(paper), false);
    const [undone, redo] = await entries();
    assert.deepEqual([undone.active, redo.active, redo.takesBack], [false, true, [turn.id]]);
    assert.equal((await back(turn.id)).body.code, 'not-found');
    // The agent is told, and the user sees only their own words.
    await prompt(app, id, 'hello');
    const told = await follow(app, id, at, is('turn-finished'));
    assert.deepEqual(told.find(is('went-back')).data, { turns: 1, again: false });
    assert.equal(told.find(is('prompt')).data.text, 'hello');
    assert.match(texts(told), /hasundone.*hello/);
    assert.equal((await back(redo.id)).status, 204);
    assert.equal(readFileSync(paper, 'utf8'), 'written');
    assert.deepEqual((await entries()).map((e) => e.active), [true]);
    at = last(await follow(app, id, last(told), is('went-back')));
    assert.equal((await app.ask('DELETE', 'agent/history')).status, 204);
    assert.deepEqual((await app.ask('GET', 'agent/history')).body, { entries: [], bytes: 0 });
    rmSync(join(project, 'docs'), { recursive: true });
  });

  await check('is not cut short, and stops when asked', async () => {
    await prompt(app, id, 'slow');
    at = last(await follow(app, id, at, is('text')));
    for (const [what, body] of [['open', { path: other }], ['close'], ['quit'], [`agent/conversations/${id}/prompts`, { id: 'x', text: 'x' }]]) {
      const refused = await app.ask('POST', what, body);
      assert.deepEqual([refused.status, refused.body.code], [409, 'turn-running'], what);
    }
    assert.equal((await app.ask('POST', 'update')).status, 422);
    assert.match((await app.ask('POST', 'pages', page)).body.error, /still working/);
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

  await check('reviews a copy, beside a conversation at rest', async () => {
    await prompt(app, id, 'hello');
    at = last(await follow(app, id, at, is('turn-finished')));
    const made = await app.ask('POST', 'agent/reviews', { provider: 'fake' });
    assert.equal(made.status, 201, JSON.stringify(made));
    const review = made.body.id;
    const seen = await follow(app, review, 0, is('approval-wanted'));
    assert.deepEqual(seen.filter(is('tool-finished')).map((e) => e.data.ok), [true, false, false]);
    const copy = seen.find(is('tool-started')).data.tool.input.schematic_path;
    assert.equal(copy.startsWith(project), false);
    assert.equal(readFileSync(copy, 'utf8'), sheet);
    const refused = await app.ask('POST', `agent/conversations/${id}/prompts`, { id: 'x', text: 'x' });
    assert.deepEqual([refused.status, refused.body.error], [409, 'A review is running. Stop it first, or wait.']);
    assert.equal((await app.ask('POST', 'agent/reviews', { provider: 'fake' })).status, 409);
    const { request, tool } = seen.at(-1).data;
    assert.equal(tool.name, 'WebFetch');
    assert.equal((await app.ask('POST', `agent/conversations/${review}/approvals/${request}`, { allow: true })).status, 204);
    const rest = await follow(app, review, last(seen), is('ended'));
    assert.equal(rest.find(is('turn-finished')).data.result, 'done');
    const { findings, notChecked, dropped } = rest.find(is('findings')).data;
    assert.deepEqual([findings.map((f) => f.title), notChecked], [['Real', 'Made up'], ['The rest']]);
    // It has no parts to compare with, but nets.
    assert.equal(dropped.length, 1);
    assert.match(dropped[0], /Guess.*GND/);
    for (const started = Date.now(); existsSync(copy); await pause(50)) {
      assert.ok(Date.now() - started < 5000, 'the copy was left behind');
    }
    assert.equal(existsSync(written), false);
    assert.equal(readFileSync(join(project, 'mixer.kicad_sch'), 'utf8'), sheet);

    const [listed] = (await app.ask('GET', 'agent/reviews')).body;
    assert.deepEqual([listed.id, listed.access, listed.state, listed.reviewed.length], [review, 'review', 'ended', 64]);
    const outdated = async () => (await app.ask('GET', 'agent/reviews')).body[0].outdated;
    assert.equal(await outdated(), false);
    writeFileSync(join(project, 'mixer.kicad_sch'), `${sheet}\n`);
    assert.equal(await outdated(), true, 'the design is another one');
    writeFileSync(join(project, 'mixer.kicad_sch'), sheet);
    assert.equal(await outdated(), false);

    const judge = (finding, reason) => app.ask('PUT', `agent/reviews/${review}/findings/${finding}`, { reason });
    assert.equal((await judge(1, ' ')).status, 422);
    assert.equal((await judge(2, 'there is none')).status, 404);
    assert.equal((await judge(1, 'It is fine')).status, 204);
    assert.equal((await judge(1, null)).status, 204);
    const judged = (await follow(app, review, last(rest), (e) => e.type === 'judged' && e.data.reason === null)).filter(is('judged'));
    assert.deepEqual(judged.map((e) => e.data), [{ finding: 1, reason: 'It is fine' }, { finding: 1, reason: null }]);
    assert.equal((await app.ask('GET', 'agent/conversations')).body.some((c) => c.id === review), false);
    assert.equal((await prompt(app, review, 'more')).body.code, 'ended');
    assert.equal((await app.ask('POST', 'agent/conversations', { provider: 'fake', access: 'review' })).status, 422);
    assert.equal((await app.ask('PATCH', `agent/conversations/${id}`, { access: 'review' })).status, 409);
    // The conversation is still there, with the same program.
    await prompt(app, id, 'hello');
    const again = await follow(app, id, at, is('turn-finished'));
    assert.equal(again.some(is('started')), false);
    at = last(again);
    assert.equal((await app.ask('DELETE', `agent/conversations/${review}`)).status, 204);
  });

  await check('tells what it took, and changes the model and the access on the way', async () => {
    const { body: models } = await app.ask('GET', 'agent/providers/fake/models');
    assert.deepEqual(models.map((m) => m.id), ['default', 'small']);
    const changing = await create(app);
    const change = (body) => app.ask('PATCH', `agent/conversations/${changing}`, body);
    await prompt(app, changing, 'model');
    const first = await follow(app, changing, 0, is('turn-finished'));
    const { calls, context, models: spent } = first.find(is('usage')).data;
    assert.deepEqual([calls, context, spent.length, spent[0].output], [2, 1200, 1, 50]);

    assert.equal((await change({ model: 'small', access: 'look' })).status, 200);
    const view = (await app.ask('GET', 'agent/conversations')).body.find((c) => c.id === changing);
    assert.deepEqual([view.model, view.access], ['small', 'look']);
    await prompt(app, changing, 'model write');
    const second = await follow(app, changing, last(first), is('turn-finished'));
    assert.match(texts(second), /small/);
    assert.deepEqual(second.filter(is('tool-finished')).map((e) => e.data.ok), [false], 'it may only look now');

    assert.equal((await change({ access: 'ask' })).status, 200);
    await prompt(app, changing, 'write');
    const third = await follow(app, changing, last(second), is('approval-wanted'));
    assert.equal(existsSync(written), false);
    await app.ask('POST', `agent/conversations/${changing}/interrupt`);
    await follow(app, changing, last(third), is('turn-finished'));
    assert.equal((await change({ model: '--help' })).status, 422);
    assert.equal((await app.ask('DELETE', `agent/conversations/${changing}`)).status, 204);
  });

  await check('shows the plan, and does not lose what is not saved', async () => {
    await prompt(app, id, 'open plan apply');
    const seen = await follow(app, id, at, is('approval-wanted'));
    const { request, tool, plan } = seen.at(-1).data;
    assert.deepEqual([tool.name, tool.files], ['sch_apply_plan', [join(project, 'mixer.kicad_sch')]]);
    assert.deepEqual([plan.tool, plan.result.property_changes[0].to], ['sch_set_fields_plan', '4k7']);
    await app.ask('POST', `agent/conversations/${id}/approvals/${request}`, { allow: true });
    at = last(await follow(app, id, last(seen), is('turn-finished')));

    const second = await create(app);
    for (const [method, what, body] of [
      ['POST', 'open', { path: other }],
      ['POST', 'close'],
      ['POST', 'quit'],
      ['DELETE', `agent/conversations/${id}`],
      ['POST', `agent/conversations/${second}/prompts`, { id: 'x', text: 'x' }],
    ]) {
      const refused = await app.ask(method, what, body);
      assert.deepEqual([refused.status, refused.body.code], [409, 'unsaved-work'], what);
    }
    const agreed = await app.ask('POST', `agent/conversations/${second}/prompts?discard=true`, { id: 'x', text: 'x' });
    assert.equal(agreed.status, 202);
    const rest = await follow(app, id, at, is('ended'));
    assert.match(rest.at(-2).data.text, /lost: mixer\.kicad_sch/);
    at = last(rest);
    await follow(app, second, 0, is('turn-finished'));
    assert.equal((await app.ask('DELETE', `agent/conversations/${second}`)).status, 204);
  });

  await check('edits alone, because it can be taken back', async () => {
    const editing = await create(app, 'edit');
    await prompt(app, editing, 'open plan apply save write');
    const seen = await follow(app, editing, 0, is('approval-wanted'));
    const finished = seen.filter(is('tool-finished')).map((e) => [e.data.call, e.data.ok]);
    assert.deepEqual(finished.slice(2), [
      ['c-sch_apply_plan', true],
      ['c-sch_save', true],
    ]);
    assert.equal(seen.at(-1).data.tool.name, 'Write', 'other files still ask');
    assert.equal((await app.ask('POST', `agent/conversations/${editing}/interrupt`)).status, 202);
    await follow(app, editing, last(seen), is('turn-finished'));
    assert.equal((await app.ask('DELETE', `agent/conversations/${editing}`)).status, 204);
  });

  /** The stages as a page is told them. */
  const flow = async () => {
    const stop = new AbortController();
    const response = await fetch(`${app.origin}/api/v1/updates`, { headers: { cookie: app.cookie }, signal: stop.signal });
    let text = '';
    for await (const part of response.body) {
      text += Buffer.from(part).toString();
      if (text.includes('\n\n')) break;
    }
    stop.abort();
    const all = JSON.parse(text.split('\n\n')[0].slice(5)).open.flow.stages;
    return Object.fromEntries(all.map((s) => [s.id, s]));
  };

  await check('goes through the stages by checks and approvals', async () => {
    const stages = async () => Object.fromEntries(Object.values(await flow()).map((s) => [s.id, s.state]));
    const until = async (id, state) => {
      for (const started = Date.now(); (await stages())[id] !== state; await pause(200)) {
        assert.ok(Date.now() - started < 20_000, `${id} did not become ${state}`);
      }
    };
    const { brief, parts, review, files } = await stages();
    assert.deepEqual([brief, parts, review, files], ['open', 'open', 'open', 'open']);
    assert.equal((await app.ask('GET', 'flow/brief')).status, 422);
    mkdirSync(join(project, 'docs'));
    writeFileSync(join(project, 'docs/brief.md'), '# Brief');
    await until('brief', 'waiting');
    const { text, hash } = (await app.ask('GET', 'flow/brief')).body;
    assert.equal(text, '# Brief');
    writeFileSync(join(project, 'docs/brief.md'), '# Another');
    assert.equal((await app.ask('POST', 'flow/brief', { hash })).status, 422, 'that text is gone');
    const now = (await app.ask('GET', 'flow/brief')).body.hash;
    assert.equal((await app.ask('POST', 'flow/brief', { hash: now })).status, 204);
    assert.equal((await stages()).brief, 'done');
    writeFileSync(join(project, 'docs/brief.md'), '# A third');
    await until('brief', 'outdated');
    rmSync(join(project, 'docs'), { recursive: true });
    await until('brief', 'open');
  });

  await check('keeps what was sent to a fab, with the design', async () => {
    const send = (name) => app.ask('POST', 'orders', { name });
    assert.equal((await send('Too early')).body.error, 'There are no manufacturing files yet.');
    const sha = (bytes) => createHash('sha256').update(bytes).digest('hex');
    const from = (file) => ({ file, sha256: sha(readFileSync(join(project, file))) });
    const made_from = { board: from('mixer.kicad_pcb'), sheets: ['mixer.kicad_sch', 'channel.kicad_sch'].map(from) };
    const files = [{ path: 'mixer-gerbers.zip', bytes: 3, sha256: sha('zip') }];
    mkdirSync(join(project, 'fab'));
    writeFileSync(join(project, 'fab/mixer-gerbers.zip'), 'zip');
    writeFileSync(join(project, 'fab/mixer-checks.json'), JSON.stringify({ files: [], package: { made_from, files } }));
    assert.equal((await send(' ')).status, 422);
    const sheet = async (known) => {
      for (const started = Date.now(); (await flow()).files.sheet !== known; await pause(200)) {
        assert.ok(Date.now() - started < 20_000, `the sheet did not become ${known}`);
      }
    };
    await sheet('missing');
    mkdirSync(join(project, 'docs'));
    writeFileSync(join(project, 'docs/bring-up.md'), '# First board');
    await sheet('there');
    rmSync(join(project, 'docs'), { recursive: true });
    assert.equal((await send('First five')).status, 201);
    const [order] = (await app.ask('GET', 'orders')).body;
    assert.deepEqual([order.name, order.files], ['First five', ['fab/mixer-gerbers.zip']]);

    const changes = async () => (await app.ask('GET', `orders/${order.id}/changes`)).body;
    const same = await changes();
    assert.deepEqual([same.schematic, same.board, same.settings], [null, null, []]);
    const board = readFileSync(join(project, 'mixer.kicad_pcb'), 'utf8');
    writeFileSync(join(project, 'mixer.kicad_pcb'), board.replace(/\(thickness [\d.]+\)/, '(thickness 0.8)'));
    assert.notEqual((await changes()).board, null);
    assert.equal((await send('Another board')).status, 409);
    writeFileSync(join(project, 'mixer.kicad_pcb'), board);

    rmSync(join(project, 'fab'), { recursive: true });
    const get = (path) => fetch(`${app.origin}/api/v1/orders/${order.id}/file?path=${path}`, { headers: { cookie: app.cookie } });
    assert.equal(await (await get('fab/mixer-gerbers.zip')).text(), 'zip');
    assert.equal((await get('mixer.kicad_pcb')).status, 404);
    assert.equal((await app.ask('DELETE', `orders/${order.id}`)).status, 204);
    assert.deepEqual((await app.ask('GET', 'orders')).body, []);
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

  await check('lets go of the schematic when its page is changed, and goes on after that', async () => {
    assert.equal((await app.ask('POST', 'pages', page)).status, 204);
    at = last(await follow(app, id, at, is('ended')));
    const { sheets, template } = (await app.ask('GET', 'pages')).body;
    assert.deepEqual([template, ...Object.values(sheets).map((s) => s.settings.paper.size)], ['compact', 'A3', 'A3']);
    await prompt(app, id, 'there');
    const seen = await follow(app, id, at, is('turn-finished'));
    assert.equal(seen.some(is('skills')), false, 'it has them from before');
    at = last(seen);
    for (const added of ['.tamra', 'page-compact.kicad_wks']) rmSync(join(project, added), { recursive: true });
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
    app = await start(built, project, env);
    const seen = await follow(app, id, at, is('ended'));
    const finished = seen.find(is('turn-finished'));
    assert.deepEqual([finished.data.result, finished.data.reason], ['failed', 'Tamra ended during this turn.']);
    await prompt(app, id, 'back');
    assert.equal(texts(await follow(app, id, last(seen), is('turn-finished'))), 'Again: back');
  });

  await check('makes a new project, and begins a conversation in it', async () => {
    const made = await app.ask('POST', 'projects', { folder: work, name: 'Lüfter 1.2', wishes: '- Units: Millimetres' });
    assert.deepEqual([made.status, made.body.path], [201, join(work, 'Lüfter 1.2', 'Lüfter 1.2.kicad_pro')], JSON.stringify(made));
    const files = ['kicad_pcb', 'kicad_pro', 'kicad_sch'].map((e) => `Lüfter 1.2.${e}`);
    assert.deepEqual(readdirSync(join(work, 'Lüfter 1.2')).sort(), [...files, 'docs']);
    assert.match(readFileSync(join(work, 'Lüfter 1.2/docs/preferences.md'), 'utf8'), /Units: Millimetres/);
    const { name, schematic, board } = (await app.ask('GET', 'project')).body;
    assert.deepEqual([name, schematic.items.length, board.items.length], ['Lüfter 1.2', 1, 20]);
    assert.deepEqual((await app.ask('GET', 'agent/conversations')).body, []);
    const first = await create(app);
    await prompt(app, first, 'write');
    const { request } = (await follow(app, first, 0, is('approval-wanted'))).at(-1).data;
    const refused = await app.ask('POST', 'projects', { folder: work, name: 'next' });
    assert.deepEqual([refused.status, refused.body.code], [409, 'turn-running']);
    assert.equal(existsSync(join(work, 'next')), false);
    await app.ask('POST', `agent/conversations/${first}/approvals/${request}`, { allow: true });
    await follow(app, first, 0, is('turn-finished'));
    assert.ok(existsSync(join(work, 'Lüfter 1.2', 'agent.txt')), 'it works in the new project');
    assert.equal((await app.ask('POST', 'projects', { folder: work, name: 'Lüfter 1.2' })).status, 422);
    assert.equal((await app.ask('POST', 'open?stop=true', { path: project })).status, 204);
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
