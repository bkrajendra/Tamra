import { useEffect, useImperativeHandle, useRef, useState, type Ref } from 'react';
import {
  AxesHelper,
  type BufferGeometry,
  Box3,
  Color,
  DirectionalLight,
  Group,
  type Material,
  Mesh,
  MeshStandardMaterial,
  MOUSE,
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
import type { Controls, Side, Tool } from './controls';
import { KINDS, MASKS, type Kind, type Seen } from './look';
import type { Studio } from './studio';

/** From where the board is seen. The file has the board's front up, along y. */
const FROM: Record<Side, Vector3> = {
  Tilted: new Vector3(0, 1, 0.9),
  Front: new Vector3(0, 1, 0.0001),
  Back: new Vector3(0, -1, 0.0001),
};

function kindOf(name: string): Kind {
  return KINDS.find(({ ends }) => ends.some((end) => name.endsWith(end)))?.id ?? 'parts';
}

/** The name of the mesh in the file. The loader gives the object its node's name. */
function namesOf(parser: GLTFParser, part: Object3D): string {
  const index = parser.associations.get(part)?.meshes;
  return (index !== undefined && (parser.json as { meshes: { name?: string }[] }).meshes[index]?.name) || '';
}

interface Stage {
  dress: (look: Seen) => void;
  show: (model: Object3D) => void;
  look: (side: Side) => void;
  /** What dragging does. */
  hold: (tool: Tool) => void;
  zoom: (factor: number) => void;
  picture: () => Promise<Blob | null>;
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
  const light = new PMREMGenerator(renderer);
  const room = new RoomEnvironment();
  const surroundings = light.fromScene(room, 0.04);
  world.environment = surroundings.texture;
  room.dispose();
  light.dispose();
  const camera = new PerspectiveCamera(35, 1, 0.001, 10);
  const lamp = new DirectionalLight('#ffffff');
  lamp.position.set(0.4, 0.6, 1);
  camera.add(lamp);
  world.add(camera);
  const controls = new OrbitControls(camera, renderer.domElement);

  /** Draws the realistic look. It is only read when it is wanted. */
  let studio: Studio | null = null;
  let opening = false;
  let gone = false;

  let asked = 0;
  const around = new Sphere();
  const render = () => {
    // As far away as can be, because the layers of a board are a few hundredths of a millimetre apart.
    const nearest = camera.position.distanceTo(around.center) - around.radius * 1.5;
    camera.near = Math.max(around.radius / 200, nearest, 0.00001);
    camera.updateProjectionMatrix();
    if (studio) studio.render(camera);
    else renderer.render(world, camera);
  };
  const draw = () => {
    asked ||= requestAnimationFrame(() => {
      asked = 0;
      render();
    });
  };
  controls.addEventListener('change', draw);
  const sizes = new ResizeObserver(() => {
    const { clientWidth: width, clientHeight: height } = frame;
    if (width === 0 || height === 0) return;
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
    renderer.setSize(width, height);
    studio?.size(width, height, renderer.getPixelRatio());
    draw();
  });
  sizes.observe(frame);

  let model: Object3D | null = null;
  let axes: AxesHelper | null = null;
  let dressed: Seen | null = null;
  const leave = () => {
    if (!studio) return;
    studio.remove();
    studio = null;
    lamp.visible = true;
  };
  const enter = async () => {
    if (studio || opening) return;
    opening = true;
    try {
      const { openStudio } = await import('./studio');
      // Meanwhile the person may have left, or chosen again.
      if (gone || dressed?.quality !== 'realistic') return;
      lamp.visible = false;
      studio = openStudio(renderer, world);
      studio.size(frame.clientWidth, frame.clientHeight, renderer.getPixelRatio());
      if (model) studio.show(model);
      studio.dress(dressed);
      draw();
    } finally {
      opening = false;
    }
  };
  const dress = (look: Seen) => {
    dressed = look;
    if (axes) axes.visible = look.axes;
    if (look.quality === 'realistic') void enter();
    else leave();
    if (studio) {
      studio.dress(look);
      draw();
      return;
    }
    const mask = MASKS.find((m) => m.id === look.mask)?.color;
    for (const mesh of model?.children ?? []) {
      mesh.visible = !look.hidden.has(mesh.name as Kind);
      if (mesh.name !== 'soldermask' || !(mesh instanceof Mesh)) continue;
      const { color } = mesh.material as MeshStandardMaterial;
      // The colour in the file is kept for when it is wanted again.
      mesh.userData.color ??= color.clone();
      color.copy(mask ? new Color(mask) : (mesh.userData.color as Color));
    }
    world.background = new Color(look.background);
    world.environmentIntensity = (look.light / 100) * 0.65;
    lamp.intensity = (look.light / 100) * 2.1;
    draw();
  };
  const dropAxes = () => {
    if (!axes) return;
    world.remove(axes);
    axes.dispose();
    axes = null;
  };
  const look = (side: Side) => {
    const { radius, center } = around;
    if (radius <= 0) return;
    const half = (camera.fov / 360) * Math.PI;
    const narrow = Math.min(half, Math.atan(Math.tan(half) * camera.aspect));
    controls.target.copy(center);
    camera.position.copy(FROM[side]).setLength((radius / Math.sin(narrow)) * 0.95).add(center);
    controls.minDistance = radius / 50;
    controls.maxDistance = radius * 10;
    controls.update();
    draw();
  };
  return {
    look,
    dress,
    hold: (tool) => {
      // The other one stays on the right button.
      const [LEFT, RIGHT] = tool === 'pan' ? [MOUSE.PAN, MOUSE.ROTATE] : [MOUSE.ROTATE, MOUSE.PAN];
      controls.mouseButtons = { LEFT, MIDDLE: MOUSE.DOLLY, RIGHT };
    },
    zoom: (factor) => {
      const from = camera.position.clone().sub(controls.target);
      const length = Math.min(controls.maxDistance, Math.max(controls.minDistance, from.length() / factor));
      camera.position.copy(controls.target).add(from.setLength(length));
      controls.update();
      draw();
    },
    picture: () => {
      // What was drawn last is gone by now, so it is drawn again and read at once.
      render();
      return new Promise((done) => renderer.domElement.toBlob(done));
    },
    show: (next) => {
      const first = model === null;
      if (model) {
        world.remove(model);
        free(model);
      }
      model = next;
      world.add(next);
      const bounds = new Box3().setFromObject(next);
      bounds.getBoundingSphere(around);
      camera.far = around.radius * 20;
      studio?.show(next);
      // An update leaves the camera where the person put it.
      if (first) look('Tilted');
      dropAxes();
      axes = new AxesHelper(around.radius / 2);
      // The file has y up and the board's lower edge towards +z. KiCad's 3D view has z up and y away.
      axes.rotation.x = -Math.PI / 2;
      axes.position.set(bounds.min.x, bounds.min.y, bounds.max.z);
      world.add(axes);
      if (dressed) dress(dressed);
    },
    remove: () => {
      gone = true;
      cancelAnimationFrame(asked);
      leave();
      sizes.disconnect();
      controls.dispose();
      if (model) free(model);
      dropAxes();
      surroundings.dispose();
      renderer.dispose();
      renderer.domElement.remove();
    },
  };
}

interface Props {
  asset: string;
  look: Seen;
  tool: Tool;
  controls: Ref<Controls>;
  /** The board is there, or a problem is told in its place. */
  onSettled: () => void;
}

/** The board in 3D, to turn with the pointer. */
export default function Scene({ asset, look, tool, controls, onSettled }: Props) {
  const frame = useRef<HTMLDivElement>(null);
  const [on, setOn] = useState<Stage | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useImperativeHandle(
    controls,
    () => ({
      zoom: (factor) => on?.zoom(factor),
      fit: () => on?.look('Tilted'),
      look: (side) => on?.look(side),
      picture: () => on?.picture() ?? Promise.resolve(null),
    }),
    [on],
  );
  useEffect(() => {
    if (!frame.current) return;
    let made: Stage;
    try {
      made = stage(frame.current);
    } catch {
      setProblem('This browser cannot show 3D: WebGL is off or missing.');
      onSettled();
      return;
    }
    setOn(made);
    return () => {
      setOn(null);
      made.remove();
    };
  }, []);
  useEffect(() => on?.dress(look), [on, look]);
  useEffect(() => on?.hold(tool), [on, tool]);
  useEffect(() => {
    if (!on) return;
    let done = false;
    new GLTFLoader().loadAsync(sceneUrl(asset)).then(
      ({ scene, parser }) => {
        if (done) return free(scene);
        on.show(joined(scene, parser));
        setProblem(null);
        onSettled();
      },
      () => {
        if (done) return;
        setProblem('The 3D file could not be read.');
        onSettled();
      },
    );
    return () => {
      done = true;
    };
  }, [on, asset]);
  return (
    <div className="scene">
      <div ref={frame} className="scene-view" role="img" aria-label="Board in 3D" />
      {problem && (
        <p className="message" role="alert">
          <span className="card">{problem}</span>
        </p>
      )}
    </div>
  );
}
