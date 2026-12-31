// SPDX-License-Identifier: GPL-3.0-or-later
// Tries out whether KiCad's DRC finds a board that breaks the limits of the chosen fab:
//   node tests/live/fab.mjs <a tamra> <kicad-cli> [<a command that starts kicad-ai-mcp>…]
// With kicad-ai-mcp it also carries out the plan that Tamra has the assistant make. Else the test
// writes the rules by itself. Add --keep before the command to leave Tamra running and look at it.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { check, start } from '../tamra.mjs';

const [tamra, cli, ...rest] = process.argv.slice(2);
const keep = rest[0] === '--keep';
const mcp = keep ? rest.slice(1) : rest;
const work = mkdtempSync(join(tmpdir(), 'tamra-fab-'));
const env = { ...process.env, HOME: work, LOCALAPPDATA: work };

let count = 0;
const id = () => `(uuid "00000000-0000-0000-0000-${String(++count).padStart(12, '0')}")`;
const track = (y, width, net, x = 5) => `(segment (start ${x} ${y}) (end ${x + 6} ${y}) (width ${width}) (layer "F.Cu") (net "${net}") ${id()})`;
const via = (x, y, size, drill, net) => `(via (at ${x} ${y}) (size ${size}) (drill ${drill}) (layers "F.Cu" "B.Cu") (net "${net}") ${id()})`;
const part = (x, y, pad) => `(footprint "test:part" (layer "F.Cu") ${id()} (at ${x} ${y}) ${pad} )`;
const hole = (x, y, size, drill, net) =>
  part(x, y, `(pad "1" thru_hole circle (at 0 0) (size ${size} ${size}) (drill ${drill}) (layers "*.Cu" "*.Mask") (net "${net}") ${id()})`);
const smd = (x, y, net) => part(x, y, `(pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu" "F.Mask") (net "${net}") ${id()})`);

/** One fault for each limit of JLCPCB with 2 layers that DRC can check, and what DRC calls it. */
const FAULTS = {
  track_width: track(3, 0.095, 'thin'),
  'clearance, between tracks': track(8, 0.2, 'a') + track(8.295, 0.2, 'b'),
  via_diameter: via(20, 3, 0.24, 0.15, 'c'),
  'annular_width, of a via': via(20, 6, 0.26, 0.17, 'd'),
  drill_out_of_range: via(20, 9, 0.5, 0.12, 'e'),
  hole_to_hole: via(20, 12, 0.35, 0.2, 'f') + via(20.38, 12, 0.35, 0.2, 'f'),
  copper_edge_clearance: track(0.15 + 0.1, 0.2, 'g', 25),
  'hole_clearance, of a via': via(28, 6, 0.31, 0.2, 'h') + track(6 + 0.1 + 0.18 + 0.1, 0.2, 'i', 25),
  'annular_width, of a pad': hole(8, 15, 1.34, 1, 'j'),
  // With a ring that is too small, or the track would be too close to the pad first.
  'hole_clearance, of a pad': hole(28, 15, 1.3, 1, 'k') + track(15 + 0.5 + 0.26 + 0.1, 0.2, 'l', 25),
  'clearance, between SMD pads': smd(8, 25, 'm') + smd(8.62, 25, 'n'),
};
const outline = `(gr_rect (start 0 0) (end 60 40) (stroke (width 0.1) (type default)) (fill no) (layer "Edge.Cuts") ${id()})`;

const first = await starting();
const dir = join(work, 'board');
const board = join(dir, 'board.kicad_pcb');
const empty = readFileSync(board, 'utf8').replace(/\(embedded_fonts no\)\s*\)\s*$/, '');
const draw = (what) => writeFileSync(board, `${empty}${outline}\n${what}\n)`);

/** A Tamra needs a project to start with, which then makes the one for this test. */
async function starting() {
  writeFileSync(join(work, 'first.kicad_pro'), '{}');
  writeFileSync(join(work, 'first.kicad_sch'), '(kicad_sch (version 20250114) (generator "test") (uuid "10000000-0000-0000-0000-000000000000") (paper "A4"))');
  const started = await start(resolve(tamra), work, env, ['--kicad-cli', resolve(cli)]);
  const made = await started.ask('POST', 'projects', { folder: work, name: 'board', fab: 'jlcpcb-2-layer' });
  assert.equal(made.status, 201, JSON.stringify(made));
  return started;
}

const wait = (ms) => new Promise((done) => setTimeout(done, ms));

/** Runs DRC on the board as it is now, and gives the stage and the findings. */
async function drc() {
  await wait(2500);
  assert.equal((await first.ask('POST', 'checks/board')).status, 202);
  for (let i = 0; i < 100; i++) {
    await wait(300);
    const { check: now } = (await first.ask('GET', 'project')).body.board;
    assert.notEqual(now.state, 'failed', now.message);
    if (now.state === 'done' && now.current) {
      const { findings } = (await first.ask('GET', `details/${now.findings}`)).body;
      return { stage: await stage(), findings };
    }
  }
  throw new Error('DRC did not end');
}

async function stage() {
  const response = await fetch(`${first.origin}/api/v1/updates`, { headers: { cookie: first.cookie } });
  let text = '';
  for await (const part of response.body) {
    text += new TextDecoder().decode(part);
    if (text.includes('\n\n')) break;
  }
  const all = JSON.stringify(JSON.parse(text.split('\n\n')[0].slice(5)));
  return JSON.parse(all, (key, value) => (key === 'stages' ? Object.fromEntries(value.map((s) => [s.id, s])) : value)).open.flow.stages.board;
}

/** Has the real tools do what the assistant is asked for. */
async function plan(args) {
  const server = spawn(mcp[0], mcp.slice(1), { stdio: ['pipe', 'pipe', 'inherit'] });
  const waiting = new Map();
  let text = '';
  server.stdout.on('data', (part) => {
    const lines = (text += part).split('\n');
    text = lines.pop();
    for (const answer of lines.filter(Boolean).map((l) => JSON.parse(l))) waiting.get(answer.id)?.(answer);
  });
  let next = 0;
  const ask = (method, params) =>
    new Promise((done) => {
      waiting.set(++next, done);
      server.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id: next, method, params })}\n`);
    });
  const call = async (name, input) => {
    const { result, error } = await ask('tools/call', { name, arguments: input });
    assert(!error && !result.isError, `${name}: ${JSON.stringify(error ?? result)}`);
    return result.structuredContent ?? JSON.parse(result.content[0].text);
  };
  const find = (value, key) => {
    if (value === null || typeof value !== 'object') return undefined;
    return typeof value[key] === 'string' ? value[key] : Object.values(value).map((v) => find(v, key)).find(Boolean);
  };
  try {
    await ask('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'test', version: '1' } });
    server.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' })}\n`);
    const opened = await call('pcb_open', { pcb_path: board, provider: 'file' });
    const session = find(opened, 'session_id') ?? find(opened, 'session');
    const planned = await call('pcb_rules_plan', { session, ...args });
    await call('pcb_apply_plan', { session, plan_id: find(planned, 'plan_id'), confirm: true, idempotency_key: 'fab-rules-1' });
  } finally {
    server.kill();
  }
}

function write({ minimums = {}, severities = {}, custom_rules: custom = [] }) {
  const file = join(dir, 'board.kicad_pro');
  const project = JSON.parse(readFileSync(file, 'utf8'));
  const names = { clearance_mm: 'min_clearance', track_width_mm: 'min_track_width' };
  const rules = Object.fromEntries(Object.entries(minimums).map(([name, value]) => [names[name], value]));
  project.board = { design_settings: { rules, rule_severities: severities } };
  writeFileSync(file, JSON.stringify(project));
  const text = custom.map((r) => `(rule "${r.name}" (condition "${r.condition}") (constraint ${r.constraints[0].kind} (min ${r.constraints[0].min}mm)) (severity ${r.severity}))`);
  writeFileSync(join(dir, 'board.kicad_dru'), `(version 1)\n${text.join('\n')}\n`);
}

try {
  let args;
  await check('a clean board is not done while its rules are looser than the fab', async () => {
    draw(hole(20, 20, 2, 1, 'x') + hole(30, 20, 2, 1, 'y'));
    const { stage: board, findings } = await drc();
    assert.deepEqual(findings.filter((f) => f.severity === 'error'), []);
    assert.equal(board.state, 'bad', JSON.stringify(board));
    args = JSON.parse(/```json\n([^]*?)\n```/.exec(board.fab.ask)[1]);
    console.log(JSON.stringify(args));
  });

  await check(`the rules are set ${mcp.length ? 'by kicad-ai-mcp' : 'by the test'}`, async () => {
    if (mcp.length) await plan(args);
    else write(args);
    const { stage: board } = await drc();
    assert.deepEqual([board.state, board.fab.looser], ['done', []], JSON.stringify(board));
    console.log(board.why);
  });

  await check('DRC finds each limit that is broken', async () => {
    // KiCad's own minimums are stricter than some limits. The fab's have to be enough alone.
    const file = join(dir, 'board.kicad_pro');
    const project = JSON.parse(readFileSync(file, 'utf8'));
    Object.assign(project.board.design_settings.rules, {
      min_track_width: 0.1, min_clearance: 0.1, min_via_diameter: 0.25, min_via_annular_width: 0.05,
      min_through_hole_diameter: 0.15, min_hole_to_hole: 0.2, min_copper_edge_clearance: 0.2, min_hole_clearance: 0.2,
    });
    // So is its net class, which would find these faults by itself.
    project.net_settings = {
      classes: [{ name: 'Default', clearance: 0.05, track_width: 0.1, via_diameter: 0.25, via_drill: 0.15, priority: 2147483647 }],
      meta: { version: 5 },
    };
    writeFileSync(file, JSON.stringify(project));
    const missed = [];
    for (const [name, fault] of Object.entries(FAULTS)) {
      draw(fault + hole(50, 30, 2, 1, 'z'));
      const { stage: board, findings } = await drc();
      const found = findings.filter((f) => f.severity === 'error').map((f) => f.rule);
      if (!found.includes(name.split(',')[0]) || board.state !== 'bad') missed.push([name, found]);
      assert.deepEqual(board.fab.looser, []);
    }
    assert.deepEqual(missed, []);
  });
  if (keep) {
    console.log(`${first.origin}/?token=${first.cookie.split('=')[1]}`);
    await new Promise(() => {});
  }
} catch (error) {
  console.error(first.log());
  throw error;
} finally {
  first.tamra.kill();
  if (!keep) rmSync(work, { recursive: true, force: true });
}
