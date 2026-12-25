// SPDX-License-Identifier: GPL-3.0-or-later
// Records the sample board that Tamra shows without KiCad, from a Tamra that has it open:
//   tamra serve <copy of KiCad's demos/pic_programmer>
//   npm install --prefix <folder> @gltf-transform/core@4 @gltf-transform/functions@4 meshoptimizer
//   node scripts/sample.mjs <the address that Tamra printed> <folder>
import { mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join as path } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { gzipSync } from 'node:zlib';

const [address, folder] = process.argv.slice(2);
const need = createRequire(path(folder, 'x.js'));
const { WebIO } = need('@gltf-transform/core');
const { joinPrimitives, prune, simplify, transformPrimitive, weld } = need('@gltf-transform/functions');
const { MeshoptSimplifier } = need('meshoptimizer');

const OUT = new URL('../frontend/public/sample/', import.meta.url).pathname;
const KEPT_TRIANGLES = 0.15;
const { origin, port, searchParams } = new URL(address);
const headers = { cookie: `tamra_${port}=${searchParams.get('token')}` };

async function ask(what, method = 'GET') {
  const response = await fetch(`${origin}/api/v1/${what}`, { method, headers });
  // 409: it is running already.
  if (!response.ok && response.status !== 409) throw new Error(`${what}: ${response.status}`);
  return Buffer.from(await response.arrayBuffer());
}
const project = async () => JSON.parse(await ask('project'));
async function until(done) {
  for (;;) {
    const now = await project();
    if (done(now)) return now;
    await pause(500);
  }
}

/** Joins what the viewer shows alike, and leaves out most triangles. KiCad writes thousands of small pieces. */
async function lighter(glb) {
  const io = new WebIO();
  const model = await io.readBinary(glb);
  const ends = ['_PCB', '_copper', '_pad', '_via', '_soldermask', '_silkscreen'];
  const alike = new Map();
  for (const node of model.getRoot().listNodes()) {
    const mesh = node.getMesh();
    if (!mesh) continue;
    const name = ends.find((end) => mesh.getName().endsWith(end)) ?? 'parts';
    for (const piece of mesh.listPrimitives()) {
      const material = piece.getMaterial();
      const key = [name, material && model.getRoot().listMaterials().indexOf(material)].join();
      const own = piece.clone();
      // Without normals the viewer shades each face by itself, and corners join up far better.
      for (const kind of own.listSemantics()) if (kind !== 'POSITION') own.setAttribute(kind, null);
      own.setAttribute('POSITION', own.getAttribute('POSITION').clone());
      transformPrimitive(own, node.getWorldMatrix());
      if (!alike.has(key)) alike.set(key, { name, pieces: [] });
      alike.get(key).pieces.push(own);
    }
  }
  const scene = model.getRoot().getDefaultScene() ?? model.getRoot().listScenes()[0];
  for (const child of scene.listChildren()) scene.removeChild(child);
  for (const { name, pieces } of alike.values()) {
    const mesh = model.createMesh(name).addPrimitive(joinPrimitives(pieces));
    scene.addChild(model.createNode(name).setMesh(mesh));
  }
  await model.transform(
    prune(),
    // To steps of 8 µm, which pack far better.
    (rounded) => {
      for (const accessor of rounded.getRoot().listAccessors()) {
        const array = accessor.getArray();
        if (array instanceof Float32Array) accessor.setArray(array.map((v) => Math.round(v * 2 ** 17) / 2 ** 17));
      }
    },
    weld(),
    simplify({ simplifier: MeshoptSimplifier, ratio: KEPT_TRIANGLES, error: 0.002 }),
    prune(),
  );
  return Buffer.from(await io.writeBinary(model));
}

mkdirSync(OUT, { recursive: true });
for (const file of readdirSync(OUT)) if (file !== 'README.md') rmSync(path(OUT, file));
const written = new Map();
/** Keeps a file, and gives the address that the page reads it at. The server sends it still packed. */
async function keep(from, id, extension, change = (data) => data) {
  const name = `${id}.${extension}`;
  if (!written.has(name)) {
    written.set(name, true);
    writeFileSync(path(OUT, `${name}.gz`), gzipSync(await change(await ask(`${from}/${id}`)), { level: 9 }));
  }
  return `/sample/${name}`;
}

await until((p) => p.schematic.status.state === 'ready' && p.board.status.state === 'ready');
for (const work of ['checks/schematic', 'checks/board', 'scene']) await ask(work, 'POST');
const view = await until((p) => p.scene.shown && !p.scene.making && p.schematic.check.state === 'done' && p.board.check.state === 'done');
for (const section of [view.schematic, view.board]) {
  for (const item of section.items) {
    if (item.asset) item.asset = await keep('assets', item.asset, 'svg');
  }
  section.details = await keep('details', section.details, 'json');
  section.check.findings = await keep('details', section.check.findings, 'json');
}
view.scene.shown.asset = await keep('scene', view.scene.shown.asset, 'glb', lighter);
// So that the page offers nothing that needs KiCad.
view.exporter = { state: 'searching' };
writeFileSync(path(OUT, 'project.json'), `${JSON.stringify(view, null, 1)}\n`);
