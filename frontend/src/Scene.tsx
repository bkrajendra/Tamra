import { useEffect, useRef, useState } from 'react';
import {
  type BufferGeometry,
  Box3,
  Color,
  DirectionalLight,
  Group,
  type Material,
  Mesh,
  MeshStandardMaterial,
  type Object3D,
  PerspectiveCamera,
  PMREMGenerator,
  Scene as World,
  Sphere,
  Vector3,
  WebGLRenderer,
} from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import { GLTFLoader, type GLTFParser } from 'three/addons/loaders/GLTFLoader.js';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';
import { sceneUrl } from './api';

/** From where the board is seen. The file has the board's front up, along y. */
const SIDES = {
  Tilted: new Vector3(0, 1, 0.9),
  Front: new Vector3(0, 1, 0.0001),
  Back: new Vector3(0, -1, 0.0001),
} as const;

/** What can be hidden, by the end of KiCad's name for its mesh. All else is parts. */
const KINDS = [
  { id: 'parts', label: 'Parts', ends: [] },
  { id: 'silkscreen', label: 'Silkscreen', ends: ['_silkscreen'] },
  { id: 'soldermask', label: 'Solder mask', ends: ['_soldermask'] },
  { id: 'copper', label: 'Copper', ends: ['_copper', '_pad', '_via'] },
  { id: 'board', label: 'Board', ends: ['_PCB'] },
] as const;

type Kind = (typeof KINDS)[number]['id'];

function kindOf(name: string): Kind {
  return KINDS.find(({ ends }) => ends.some((end) => name.endsWith(end)))?.id ?? 'parts';
}

/** The name of the mesh in the file. The loader gives the object its node's name. */
function namesOf(parser: GLTFParser, part: Object3D): string {
  const index = parser.associations.get(part)?.meshes;
  return (index !== undefined && (parser.json as { meshes: { name?: string }[] }).meshes[index]?.name) || '';
}

interface Stage {
  hide: (kinds: ReadonlySet<string>) => void;
  show: (model: Object3D) => void;
  look: (side: keyof typeof SIDES) => void;
  remove: () => void;
}

/**
 * Joins everything of one kind and material into one mesh. KiCad writes tens of thousands of small pieces,
 * and each would be drawn on its own.
 */
function joined(model: Object3D, parser: GLTFParser): Group {
  const plain = new MeshStandardMaterial({ color: '#b0b0b0', roughness: 0.7 });
  const pieces = new Map<string, { kind: Kind; material: Material; geometries: BufferGeometry[] }>();
  model.updateMatrixWorld(true);
  model.traverse((part) => {
    if (!(part instanceof Mesh)) return;
    // Parts of the same kind can share one geometry, and each stands somewhere else.
    const geometry: BufferGeometry = part.geometry.clone().applyMatrix4(part.matrixWorld);
    const own: Material = [part.material].flat()[0];
    // What has no material in the file gets one from GLTFLoader, which would be all metal.
    const material = parser.associations.get(own)?.materials === undefined ? plain : own;
    const kind = kindOf(namesOf(parser, part));
    // Only geometries with the same attributes can be joined.
    const layout = Object.entries(geometry.attributes)
      .map(([name, { array, itemSize, normalized }]) => [name, array.constructor.name, itemSize, normalized].join(' '))
      .sort();
    const key = [kind, material.uuid, geometry.index !== null, ...layout].join();
    const same = pieces.get(key);
    if (same) same.geometries.push(geometry);
    else pieces.set(key, { kind, material, geometries: [geometry] });
  });
  const group = new Group();
  for (const { kind, material, geometries } of pieces.values()) {
    // The bodies of parts say nothing about metal, which by the file format's rules means all metal.
    if (material instanceof MeshStandardMaterial && material.metalness === 1 && material.roughness === 1) {
      material.metalness = 0;
      material.roughness = 0.6;
    }
    const mesh = new Mesh(mergeGeometries(geometries), material);
    mesh.name = kind;
    group.add(mesh);
    for (const geometry of geometries) geometry.dispose();
  }
  return group;
}

function free(model: Object3D) {
  model.traverse((part) => {
    if (!(part instanceof Mesh)) return;
    part.geometry.dispose();
    for (const material of [part.material].flat()) material.dispose();
  });
}

/** Draws into `frame`, only when something changed. */
function stage(frame: HTMLElement): Stage {
  const renderer = new WebGLRenderer({ antialias: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
  frame.append(renderer.domElement);
  const world = new World();
  world.background = new Color('#d9dde3');
  const light = new PMREMGenerator(renderer);
  const room = new RoomEnvironment();
  const surroundings = light.fromScene(room, 0.04);
  world.environment = surroundings.texture;
  world.environmentIntensity = 0.45;
  room.dispose();
  light.dispose();
  const camera = new PerspectiveCamera(35, 1, 0.001, 10);
  const lamp = new DirectionalLight('#ffffff', 1.5);
  lamp.position.set(0.4, 0.6, 1);
  camera.add(lamp);
  world.add(camera);
  const controls = new OrbitControls(camera, renderer.domElement);

  let asked = 0;
  const draw = () => {
    asked ||= requestAnimationFrame(() => {
      asked = 0;
      renderer.render(world, camera);
    });
  };
  controls.addEventListener('change', draw);
  const sizes = new ResizeObserver(() => {
    const { clientWidth: width, clientHeight: height } = frame;
    if (width === 0 || height === 0) return;
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
    renderer.setSize(width, height);
    draw();
  });
  sizes.observe(frame);

  let model: Object3D | null = null;
  let hidden: ReadonlySet<string> = new Set();
  const hide = (kinds: ReadonlySet<string>) => {
    hidden = kinds;
    for (const mesh of model?.children ?? []) mesh.visible = !hidden.has(mesh.name);
    draw();
  };
  const around = new Sphere();
  const look = (side: keyof typeof SIDES) => {
    const { radius, center } = around;
    if (radius <= 0) return;
    const half = (camera.fov / 360) * Math.PI;
    const narrow = Math.min(half, Math.atan(Math.tan(half) * camera.aspect));
    controls.target.copy(center);
    camera.position.copy(SIDES[side]).setLength((radius / Math.sin(narrow)) * 0.95).add(center);
    controls.minDistance = radius / 50;
    controls.maxDistance = radius * 10;
    controls.update();
    draw();
  };
  return {
    look,
    hide,
    show: (next) => {
      const first = model === null;
      if (model) {
        world.remove(model);
        free(model);
      }
      model = next;
      world.add(next);
      new Box3().setFromObject(next).getBoundingSphere(around);
      camera.near = around.radius / 200;
      camera.far = around.radius * 20;
      camera.updateProjectionMatrix();
      // An update leaves the camera where the person put it.
      if (first) look('Tilted');
      hide(hidden);
    },
    remove: () => {
      cancelAnimationFrame(asked);
      sizes.disconnect();
      controls.dispose();
      if (model) free(model);
      surroundings.dispose();
      renderer.dispose();
      renderer.domElement.remove();
    },
  };
}

/** The board in 3D, to turn with the pointer. */
export default function Scene({ asset }: { asset: string }) {
  const frame = useRef<HTMLDivElement>(null);
  const [on, setOn] = useState<Stage | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [reading, setReading] = useState(true);
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const toggle = (id: string) => {
    const next = new Set(hidden);
    if (!next.delete(id)) next.add(id);
    setHidden(next);
    on?.hide(next);
  };
  useEffect(() => {
    if (!frame.current) return;
    let made: Stage;
    try {
      made = stage(frame.current);
    } catch {
      setProblem('This browser cannot show 3D: WebGL is off or missing.');
      return;
    }
    setOn(made);
    return () => {
      setOn(null);
      made.remove();
    };
  }, []);
  useEffect(() => {
    if (!on) return;
    let done = false;
    new GLTFLoader().loadAsync(sceneUrl(asset)).then(
      ({ scene, parser }) => {
        if (done) return free(scene);
        on.show(joined(scene, parser));
        setProblem(null);
        setReading(false);
      },
      () => {
        if (done) return;
        setProblem('The 3D file could not be read.');
        setReading(false);
      },
    );
    return () => {
      done = true;
    };
  }, [on, asset]);
  return (
    <div className="scene">
      <div ref={frame} className="stage" role="img" aria-label="Board in 3D" />
      {(problem ?? (reading ? 'Reading the 3D file…' : null)) && (
        <p className="message" role={problem ? 'alert' : 'status'}>
          {problem ?? 'Reading the 3D file…'}
        </p>
      )}
      <div className="zoom kinds" role="group" aria-label="Show">
        {KINDS.map(({ id, label }) => (
          <button key={id} type="button" aria-pressed={!hidden.has(id)} onClick={() => toggle(id)}>
            {label}
          </button>
        ))}
      </div>
      <div className="zoom" role="group" aria-label="Look from">
        {(Object.keys(SIDES) as (keyof typeof SIDES)[]).map((side) => (
          <button key={side} type="button" onClick={() => on?.look(side)}>
            {side}
          </button>
        ))}
      </div>
    </div>
  );
}
