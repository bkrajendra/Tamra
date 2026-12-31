// SPDX-License-Identifier: GPL-3.0-or-later
// Tries out what Tamra says about a change, with a real KiCad and the test's own assistant:
//   node tests/live/compare.mjs <a tamra> <kicad-cli> <KiCad's demos folder>
// It works on a copy of the demo pic_programmer. Add --keep to leave Tamra running and look at it.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { check, follow, is, last, start } from '../tamra.mjs';

const [tamra, cli, demos] = process.argv.slice(2, 5).map((path) => resolve(path));
const work = mkdtempSync(join(tmpdir(), 'tamra-compare-'));
const project = join(work, 'pic_programmer');
cpSync(join(demos, 'pic_programmer'), project, { recursive: true });
// The demo's sheets may be older than what KiCad writes now.
for (const sheet of ['pic_programmer', 'pic_sockets']) execFileSync(cli, ['sch', 'upgrade', join(project, `${sheet}.kicad_sch`)]);
const app = await start(tamra, project, { ...process.env, HOME: work, XDG_STATE_HOME: join(work, 'state'), TAMRA_TEST_AGENT: '1' }, ['--kicad-cli', cli]);

/** Has a turn make `edits`, `[file, from, to]`, and gives what Tamra says about them. */
async function turn(edits) {
  const { id } = (await app.ask('POST', 'agent/conversations', { provider: 'fake', access: 'ask' })).body;
  await app.ask('POST', `agent/conversations/${id}/prompts`, { id: 'p', text: 'note note' });
  let told = [];
  for (const round of [0, 1]) {
    told = told.concat(await follow(app, id, told.length ? last(told) : 0, is('approval-wanted')));
    // Between the two questions, as the assistant's own tools would do it.
    if (round === 1) {
      for (const [file, from, to] of edits) {
        const path = join(project, file);
        const text = readFileSync(path, 'utf8');
        assert(text.includes(from), `${file} has no ${from}`);
        writeFileSync(path, text.replaceAll(from, to));
      }
    }
    await app.ask('POST', `agent/conversations/${id}/approvals/${told.at(-1).data.request}`, { allow: true });
  }
  told = told.concat(await follow(app, id, last(told), is('changed')));
  const entry = told.at(-1).data.entry;
  const started = Date.now();
  const { status, body } = await app.ask('GET', `agent/history/${entry}/changes`);
  assert.equal(status, 200, JSON.stringify(body));
  console.log(`  entry ${entry}, compared in ${Date.now() - started} ms`);
  return { entry, ...body };
}

await check('finds swapped nets, a value, a moved part and a rule', async () => {
  const found = await turn([
    ['pic_programmer.kicad_sch', '(label "PC-DATA-IN"', '(label "SWAP"'],
    ['pic_programmer.kicad_sch', '(label "PC-DATA-OUT"', '(label "PC-DATA-IN"'],
    ['pic_programmer.kicad_sch', '(label "SWAP"', '(label "PC-DATA-OUT"'],
    ['pic_programmer.kicad_sch', '(property "Value" "22K"', '(property "Value" "33K"'],
    ['pic_programmer.kicad_pcb', '(at 84.582 90.17)', '(at 87.582 94.17)'],
    ['pic_programmer.kicad_pro', '"min_track_width": 0.25', '"min_track_width": 0.2'],
  ]);
  console.log(JSON.stringify(found, null, 1));
  assert.deepEqual(found.problems, []);
  assert(found.schematic.connections.pins.length > 0);
  assert(found.schematic.parts.every((p) => p.changes.every((c) => c.before === '22K' && c.after === '33K')));
  assert.deepEqual(found.board.moved.map((m) => [m.reference, m.distanceMm]), [['C2', 5]]);
  assert.deepEqual(found.settings.map((s) => s.property), ['board.design_settings.rules.min_track_width']);
  const started = Date.now();
  const { before, after } = (await app.ask('GET', `agent/history/${found.entry}/drawings`)).body;
  console.log(`  drawn in ${Date.now() - started} ms`);
  const drawn = (p) => Object.fromEntries([...p.schematic.items, ...p.board.items].map((i) => [i.id, i.asset]));
  const [old, now] = [drawn(before), drawn(after)];
  const different = Object.keys(now).filter((name) => old[name] !== now[name]);
  console.log('  drawn differently:', different.length, 'of', Object.keys(now).length);
  // The other sheet is the same. The holes of C2 are drawn on every layer.
  assert.equal(after.schematic.items.filter((s) => different.includes(s.id)).length, 1);
  assert(different.includes('F.Cu'));
  const picture = await fetch(`${app.origin}/api/v1/agent/history/${found.entry}/assets/${now['F.Cu']}`, { headers: { cookie: app.cookie } });
  assert.match(await picture.text(), /<svg/);
});

if (process.argv.includes('--keep')) {
  console.log(/http:\S+token=\S+/.exec(app.log())[0]);
} else {
  app.tamra.kill();
  await app.ended;
  rmSync(work, { recursive: true });
}
