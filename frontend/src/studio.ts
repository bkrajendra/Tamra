// The realistic look of the board in 3D: its materials, lights, ground and the steps after drawing.
import {
  ACESFilmicToneMapping,
  AgXToneMapping,
  BackSide,
  BoxGeometry,
  type BufferGeometry,
  Box3,
  BufferAttribute,
  CanvasTexture,
  Color,
  DepthTexture,
  DirectionalLight,
  DoubleSide,
  FloatType,
  HalfFloatType,
  LinearFilter,
  LinearMipmapLinearFilter,
  type Material,
  type Matrix4,
  Mesh,
  MeshBasicMaterial,
  MeshStandardMaterial,
  NearestFilter,
  NeutralToneMapping,
  NoToneMapping,
  type Object3D,
  ObjectSpaceNormalMap,
  OrthographicCamera,
  PCFShadowMap,
  type PerspectiveCamera,
  PlaneGeometry,
  PMREMGenerator,
  RawShaderMaterial,
  RepeatWrapping,
  RGBAFormat,
  Scene as World,
  SphereGeometry,
  Sphere,
  SRGBColorSpace,
  type Texture,
  Vector2,
  Vector3,
  type WebGLRenderer,
  WebGLRenderTarget,
} from 'three';
import { Reflector } from 'three/addons/objects/Reflector.js';
import { FullScreenQuad } from 'three/addons/postprocessing/Pass.js';
import { MASKS, type Kind, type Seen, type Tone } from './look';

/** KiCad's files are in metres. */
const MM = 0.001;

export interface Studio {
  show: (model: Object3D) => void;
  dress: (look: Seen) => void;
  size: (width: number, height: number, ratio: number) => void;
  render: (camera: PerspectiveCamera) => void;
  /** Gives the model its own materials back. */
  remove: () => void;
}

/* Materials */

/**
 * The colours that KiCad's library gives to metal. Its files do not say what is metal, so only these
 * are taken for it.
 */
const METALS = [
  { file: [0.645, 0.638, 0.572], color: '#d9d7d0', roughness: 0.28 },
  { file: [0.709, 0.504, 0.21], color: '#e8c06a', roughness: 0.24 },
];

const near = (a: Color, [r, g, b]: number[]) =>
  Math.abs(a.r - r!) < 0.01 && Math.abs(a.g - g!) < 0.01 && Math.abs(a.b - b!) < 0.01;

/** The solder mask in the colour of the file. KiCad's numbers are meant for the screen, not as amounts of light. */
function maskOf(file: Color): Color {
  const { r, g, b } = file;
  const pick = (id: string) => new Color(MASKS.find((m) => m.id === id)!.color!);
  if (Math.max(r, g, b) < 0.06) return pick('black');
  // KiCad's green, also the one it takes where the design names no colour, is nearly black.
  if (g > r * 1.5 && g > b * 1.2) return pick('green');
  return new Color().setRGB(r, g, b, SRGBColorSpace);
}

/** How much the surroundings light things and are mirrored. All materials share it. */
const levels = { ambient: { value: 1 }, reflections: { value: 1 } };

function material(given: ConstructorParameters<typeof MeshStandardMaterial>[0]): MeshStandardMaterial {
  const made = new MeshStandardMaterial({ side: DoubleSide, ...given });
  made.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, levels);
    shader.fragmentShader = shader.fragmentShader
      .replace('void main() {', 'uniform float ambient;\nuniform float reflections;\nvoid main() {')
      .replace(
        '#include <lights_fragment_maps>',
        `#include <lights_fragment_maps>
        #if defined( RE_IndirectDiffuse )
          irradiance *= ambient;
        #endif
        #if defined( RE_IndirectSpecular )
          radiance *= reflections;
        #endif`,
      );
  };
  made.customProgramCacheKey = () => 'studio';
  return made;
}

/** A picture that is painted here, since the program brings no files for it. */
function painted(width: number, height: number, paint: (on: CanvasRenderingContext2D) => void): CanvasTexture {
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  paint(canvas.getContext('2d')!);
  const texture = new CanvasTexture(canvas);
  texture.wrapS = texture.wrapT = RepeatWrapping;
  texture.colorSpace = SRGBColorSpace;
  texture.anisotropy = 8;
  return texture;
}

const grey = (light: number, alpha: number) => `rgb(${light} ${light} ${light} / ${alpha})`;

/** The side of a board: glass cloth in resin, one layer over the other. */
const edgePicture = () =>
  painted(512, 128, (on) => {
    on.fillStyle = '#c8b27c';
    on.fillRect(0, 0, 512, 128);
    const plies = 8;
    for (let ply = 0; ply < plies; ply++) {
      const y = (ply * 128) / plies;
      on.fillStyle = 'rgb(116 92 48 / 55%)';
      on.fillRect(0, y, 512, 3);
      on.fillStyle = 'rgb(238 224 176 / 50%)';
      on.fillRect(0, y + 6, 512, 5);
    }
    // Torn glass, along the layers.
    for (let i = 0; i < 1400; i++) {
      on.fillStyle = grey(Math.random() < 0.5 ? 60 : 255, 0.1);
      on.fillRect(Math.random() * 512, Math.random() * 128, 4 + Math.random() * 26, 1);
    }
  });

/** Its face, where nothing covers it: the weave shows through the resin. */
const facePicture = () =>
  painted(128, 128, (on) => {
    on.fillStyle = '#b5a468';
    on.fillRect(0, 0, 128, 128);
    for (let x = 0; x < 4; x++) {
      for (let y = 0; y < 4; y++) {
        on.fillStyle = (x + y) % 2 ? 'rgb(226 214 160 / 18%)' : 'rgb(110 92 44 / 14%)';
        on.fillRect(x * 32 + 2, y * 32 + 2, 28, 28);
      }
    }
  });

/** Puts the sides of the board apart from its faces, and tells where each picture goes. */
function prepareBoard(geometry: BufferGeometry) {
  if (geometry.groups.length > 0) return;
  const at = geometry.getAttribute('position');
  const normal = geometry.getAttribute('normal');
  geometry.computeBoundingBox();
  const { min, max } = geometry.boundingBox!;
  const uv = new Float32Array(at.count * 2);
  const isSide = (i: number) => Math.abs(normal.getY(i)) < 0.5;
  for (let i = 0; i < at.count; i++) {
    const [x, y, z] = [at.getX(i), at.getY(i), at.getZ(i)];
    const along = Math.abs(normal.getX(i)) > Math.abs(normal.getZ(i)) ? z : x;
    uv[2 * i] = isSide(i) ? along / (12 * MM) : x / MM;
    uv[2 * i + 1] = isSide(i) ? (y - min.y) / (max.y - min.y || 1) : z / MM;
  }
  geometry.setAttribute('uv', new BufferAttribute(uv, 2));
  const index = geometry.index;
  const count = index?.count ?? at.count;
  const faces: number[] = [];
  const sides: number[] = [];
  for (let i = 0; i < count; i += 3) {
    const corners = [i, i + 1, i + 2].map((c) => index?.getX(c) ?? c);
    (isSide(corners[0]!) ? sides : faces).push(...corners);
  }
  geometry.setIndex([...[faces, sides].flat()]);
  geometry.addGroup(0, faces.length, 0);
  geometry.addGroup(faces.length, sides.length, 1);
}

/* The relief of the solder mask, which lies over the copper like a blanket */

const FULL_SCREEN = `
  precision highp float;
  attribute vec3 position;
  attribute vec2 uv;
  varying vec2 vUv;
  void main() { vUv = uv; gl_Position = vec4(position.xy, 0.0, 1.0); }`;

const RELIEF = `
  precision highp float;
  uniform sampler2D copper;
  uniform vec2 reach;
  uniform vec2 slope;
  uniform float up;
  varying vec2 vUv;
  void main() {
    vec2 rise = vec2(0.0);
    float all = 0.0;
    for (int x = -3; x <= 3; x++) for (int y = -3; y <= 3; y++) {
      vec2 at = vec2(float(x), float(y)) / 1.5;
      float weight = exp(-0.5 * dot(at, at));
      rise += at * weight * texture2D(copper, vUv + at * reach).r;
      all += weight;
    }
    rise = rise / all * slope;
    gl_FragColor = vec4(normalize(vec3(-rise.x, up, -rise.y)) * 0.5 + 0.5, 1.0);
  }`;

/** How thick the copper is, how wide its shoulders are below the mask, and the finest detail that is kept. */
const COPPER_MM = 0.035;
const SHOULDER_MM = 0.05;
const FINEST_MM = 0.015;

/** Draws the copper below `mask` from outside, and makes the slopes of the mask from it. */
function reliefOf(renderer: WebGLRenderer, model: Object3D, mask: Mesh<BufferGeometry>): Texture | null {
  mask.geometry.computeBoundingBox();
  const { min, max } = mask.geometry.boundingBox!;
  const [width, depth] = [max.x - min.x, max.z - min.z];
  const board = new Box3();
  const copper = new World();
  const white = new MeshBasicMaterial({ color: '#ffffff', side: DoubleSide });
  for (const part of model.children) {
    if (!(part instanceof Mesh)) continue;
    if (part.name === 'board') board.expandByObject(part);
    if (part.name === 'copper') copper.add(new Mesh(part.geometry, white));
  }
  // One sheet for both sides would need two pictures.
  if (board.isEmpty() || max.y - min.y > 0.2 * MM || width <= 0 || depth <= 0) return null;
  const up = min.y > (board.min.y + board.max.y) / 2 ? 1 : -1;
  const gap = up > 0 ? min.y - board.max.y : board.min.y - max.y;
  if (gap <= 0) return null;

  const most = Math.min(4096, renderer.capabilities.maxTextureSize);
  const scale = Math.min(most / Math.max(width, depth), 1 / (FINEST_MM * MM));
  const [w, h] = [Math.max(1, Math.round(width * scale)), Math.max(1, Math.round(depth * scale))];

  const eye = new OrthographicCamera(-width / 2, width / 2, depth / 2, -depth / 2, 0, gap);
  eye.position.set((min.x + max.x) / 2, up > 0 ? max.y : min.y, (min.z + max.z) / 2);
  eye.up.set(0, 0, -1);
  eye.lookAt(eye.position.x, eye.position.y - up, eye.position.z);
  const seen = new WebGLRenderTarget(w, h, { samples: 4, minFilter: LinearFilter });
  const made = new WebGLRenderTarget(w, h, {
    depthBuffer: false,
    generateMipmaps: true,
    minFilter: LinearMipmapLinearFilter,
    anisotropy: renderer.capabilities.getMaxAnisotropy(),
  });
  const reach = Math.max(SHOULDER_MM * MM, 1 / scale);
  const shader = new RawShaderMaterial({
    vertexShader: FULL_SCREEN,
    fragmentShader: RELIEF,
    uniforms: {
      copper: { value: seen.texture },
      reach: { value: new Vector2(reach / width, reach / depth) },
      // From the picture's directions to those of the board.
      slope: { value: new Vector2(up, -1).multiplyScalar((COPPER_MM * MM) / reach) },
      up: { value: up },
    },
  });
  const quad = new FullScreenQuad(shader);
  renderer.setRenderTarget(seen);
  renderer.clear();
  renderer.render(copper, eye);
  renderer.setRenderTarget(made);
  quad.render(renderer);
  renderer.setRenderTarget(null);
  for (const thing of [seen, shader, quad, white]) thing.dispose();

  const at = mask.geometry.getAttribute('position');
  const uv = new Float32Array(at.count * 2);
  for (let i = 0; i < at.count; i++) {
    uv[2 * i] = up > 0 ? (at.getX(i) - min.x) / width : (max.x - at.getX(i)) / width;
    uv[2 * i + 1] = (max.z - at.getZ(i)) / depth;
  }
  mask.geometry.setAttribute('uv', new BufferAttribute(uv, 2));
  // Freeing the texture alone would leave its target.
  made.texture.addEventListener('dispose', () => made.dispose());
  return made.texture;
}

/* Surroundings */

/** A dim room with soft boxes, which shine on the board and are mirrored in it. */
function surroundingsOf(renderer: WebGLRenderer): WebGLRenderTarget {
  const room = new World();
  const things: { dispose: () => void }[] = [];
  const add = (geometry: BufferGeometry, color: Color, inside = false) => {
    const paint = new MeshBasicMaterial({ color, side: inside ? BackSide : DoubleSide });
    const mesh = new Mesh(geometry, paint);
    room.add(mesh);
    things.push(geometry, paint);
    return mesh;
  };
  const light = (power: number, color = '#ffffff') => new Color(color).multiplyScalar(power);
  const walls = new SphereGeometry(10, 32, 16);
  add(walls, light(0.3, '#dfe6f2'), true);
  add(new BoxGeometry(7, 0.1, 4), light(5)).position.set(-1, 7, -3);
  add(new BoxGeometry(0.1, 5, 6), light(3, '#fff1de')).position.set(-7.5, 3, 1);
  add(new BoxGeometry(0.1, 4, 3), light(3.4, '#e3edff')).position.set(7.5, 2.5, -2);
  add(new BoxGeometry(6, 1.2, 0.1), light(2.4)).position.set(1, 3, 8);
  add(new BoxGeometry(8, 0.1, 8), light(0.7)).position.set(0, -7, 0);
  const maker = new PMREMGenerator(renderer);
  const made = maker.fromScene(room, 0.03);
  maker.dispose();
  for (const thing of things) thing.dispose();
  return made;
}

/** Mirrors softly, and most right below the board. */
const GROUND = {
  name: 'Ground',
  uniforms: { color: { value: null }, tDiffuse: { value: null }, textureMatrix: { value: null }, strength: { value: 0 } },
  vertexShader: `
    uniform mat4 textureMatrix;
    varying vec4 vUv;
    void main() {
      vUv = textureMatrix * vec4(position, 1.0);
      gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
    }`,
  fragmentShader: `
    uniform sampler2D tDiffuse;
    uniform float strength;
    varying vec4 vUv;
    void main() {
      vec2 at = vUv.xy / vUv.w;
      vec4 sum = vec4(0.0);
      for (int i = 0; i < 16; i++) {
        float turn = float(i) * 2.39996;
        float far = sqrt((float(i) + 0.5) / 16.0) * 0.012;
        sum += textureLod(tDiffuse, at + far * vec2(cos(turn), sin(turn)), 2.5);
      }
      gl_FragColor = sum / 16.0 * strength;
    }`,
};

/** Spreads what lies above the ground, for a shadow without edges. */
const SPREAD = `
  precision highp float;
  uniform sampler2D from;
  uniform vec2 step;
  varying vec2 vUv;
  void main() {
    float sum = 0.0;
    float all = 0.0;
    for (int i = -12; i <= 12; i++) {
      float weight = exp(-0.02 * float(i * i));
      sum += weight * texture2D(from, vUv + float(i) * step).a;
      all += weight;
    }
    gl_FragColor = vec4(0.0, 0.0, 0.0, sum / all);
  }`;

/** How far the ground's shadow is drawn, and how wide its edge is, as parts of the board's radius. */
const SHADOW_REACH = 1.8;
const SHADOW_EDGES = [0.012, 0.004];
const SHADOW_PIXELS = 512;

/* After drawing */

const SPACE = `
  precision highp float;
  uniform sampler2D depths;
  uniform mat4 lens;
  uniform vec2 range;
  varying vec2 vUv;
  float awayAt(vec2 uv) {
    float d = texture2D(depths, uv).x;
    return range.x * range.y / (range.y - d * (range.y - range.x));
  }
  vec3 placeAt(vec2 uv) {
    float away = awayAt(uv);
    return vec3((uv * 2.0 - 1.0) * away / vec2(lens[0][0], lens[1][1]), -away);
  }`;

/** How much of the light around does not reach a place, because something close by is in its way. */
const OCCLUSION = `${SPACE}
  uniform vec2 pixel;
  uniform float radius;
  const int SAMPLES = 24;
  vec3 slopeAt(vec3 here, vec2 step) {
    vec3 after = placeAt(vUv + step) - here;
    vec3 before = here - placeAt(vUv - step);
    return abs(after.z) < abs(before.z) ? after : before;
  }
  void main() {
    if (texture2D(depths, vUv).x >= 1.0) { gl_FragColor = vec4(1.0); return; }
    vec3 here = placeAt(vUv);
    vec3 normal = normalize(cross(slopeAt(here, vec2(pixel.x, 0.0)), slopeAt(here, vec2(0.0, pixel.y))));
    vec2 reach = min(radius * vec2(lens[0][0], lens[1][1]) * 0.5 / -here.z, vec2(0.2));
    float start = 6.2832 * fract(52.9829 * fract(dot(gl_FragCoord.xy, vec2(0.06711, 0.00584))));
    float hidden = 0.0;
    for (int i = 0; i < SAMPLES; i++) {
      float turn = start + float(i) * 2.39996;
      float far = (float(i) + 0.5) / float(SAMPLES);
      vec3 to = (placeAt(vUv + reach * far * vec2(cos(turn), sin(turn))) - here) / radius;
      float square = dot(to, to);
      float fade = max(1.0 - square, 0.0);
      hidden += fade * fade * max(dot(to, normal) - 0.02, 0.0) / (square + 0.01);
    }
    gl_FragColor = vec4(clamp(1.0 - 1.1 * hidden / float(SAMPLES), 0.0, 1.0));
  }`;

const SMOOTH = `${SPACE}
  uniform sampler2D shade;
  uniform vec2 step;
  uniform float radius;
  void main() {
    float here = awayAt(vUv);
    float sum = 0.0;
    float all = 0.0;
    for (int i = -4; i <= 4; i++) {
      vec2 at = vUv + float(i) * step;
      float weight = exp(-0.08 * float(i * i)) * max(0.0, 1.0 - abs(awayAt(at) - here) / (0.3 * radius));
      sum += weight * texture2D(shade, at).x;
      all += weight;
    }
    gl_FragColor = vec4(all > 0.0 ? sum / all : texture2D(shade, vUv).x);
  }`;

/** Brings the light into the range of the screen. What is behind the board keeps the colour that was chosen. */
const DEVELOP = `
  precision highp float;
  uniform sampler2D drawn;
  uniform sampler2D shade;
  uniform float shaded;
  uniform vec3 background;
  uniform vec2 edge;
  uniform float aspect;
  #include <tonemapping_pars_fragment>
  #include <colorspace_pars_fragment>
  varying vec2 vUv;
  void main() {
    vec4 all = texture2D(drawn, vUv);
    vec3 light = all.rgb / max(all.a, 0.0001) * mix(1.0, texture2D(shade, vUv).x, shaded);
    vec3 color = sRGBTransferOETF(vec4(TONE(light), 1.0)).rgb;
    float away = length((vUv - vec2(0.5, 0.55)) * vec2(min(aspect, 1.6), 1.0));
    vec3 behind = background * mix(edge.x, edge.y, smoothstep(0.0, 0.95, away));
    float grain = fract(52.9829 * fract(dot(gl_FragCoord.xy, vec2(0.06711, 0.00584)))) - 0.5;
    gl_FragColor = vec4(mix(behind, color, clamp(all.a, 0.0, 1.0)) + grain / 255.0, 1.0);
  }`;

const TONE_MAPPINGS: Record<Tone, { is: number; name: string }> = {
  neutral: { is: NeutralToneMapping, name: 'NeutralToneMapping' },
  film: { is: ACESFilmicToneMapping, name: 'ACESFilmicToneMapping' },
  soft: { is: AgXToneMapping, name: 'AgXToneMapping' },
  none: { is: NoToneMapping, name: 'LinearToneMapping' },
};

/** How far things shade each other. Most parts are a few millimetres high. */
const SHADE_MM = 2.5;

export function openStudio(renderer: WebGLRenderer, world: World): Studio {
  const before = {
    environment: world.environment,
    intensity: world.environmentIntensity,
    background: world.background,
    clear: renderer.getClearColor(new Color()),
    alpha: renderer.getClearAlpha(),
  };
  const surroundings = surroundingsOf(renderer);
  world.environment = surroundings.texture;
  world.environmentIntensity = 1;
  world.background = null;
  renderer.setClearColor('#000000', 0);
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = PCFShadowMap;
  renderer.shadowMap.autoUpdate = false;

  const lamp = new DirectionalLight('#fff6ea');
  lamp.castShadow = true;
  lamp.shadow.mapSize.setScalar(Math.min(4096, renderer.capabilities.maxTextureSize));
  lamp.shadow.radius = 5;
  world.add(lamp, lamp.target);

  const sheet = new PlaneGeometry(1, 1);
  const cast = [0, 1].map(() => new WebGLRenderTarget(SHADOW_PIXELS, SHADOW_PIXELS)) as [WebGLRenderTarget, WebGLRenderTarget];
  const shadow = new Mesh(sheet, new MeshBasicMaterial({ color: '#000000', map: cast[0].texture, transparent: true, depthWrite: false }));
  shadow.rotation.x = -Math.PI / 2;
  shadow.renderOrder = -2;
  const mirror = new Reflector(sheet, { shader: GROUND, multisample: 4 });
  const mirrored = mirror.getRenderTarget();
  mirrored.texture.generateMipmaps = true;
  mirrored.texture.minFilter = LinearMipmapLinearFilter;
  const mirrorPaint = mirror.material as RawShaderMaterial;
  mirrorPaint.transparent = true;
  mirrorPaint.premultipliedAlpha = true;
  mirrorPaint.depthWrite = false;
  mirror.rotation.x = -Math.PI / 2;
  mirror.renderOrder = -1;
  world.add(shadow, mirror);

  const drawn = new WebGLRenderTarget(1, 1, { type: HalfFloatType, format: RGBAFormat, samples: 4 });
  drawn.depthTexture = new DepthTexture(1, 1, FloatType);
  const from = { value: null as Texture | null };
  const shades = [0, 1].map(
    () => new WebGLRenderTarget(1, 1, { depthBuffer: false, minFilter: NearestFilter, magFilter: LinearFilter }),
  ) as [WebGLRenderTarget, WebGLRenderTarget];
  const space = {
    depths: { value: drawn.depthTexture },
    lens: { value: null as Matrix4 | null },
    range: { value: new Vector2() },
    radius: { value: SHADE_MM * MM },
  };
  const pixel = { value: new Vector2() };
  const step = { value: new Vector2() };
  const shade = { value: null as Texture | null };
  const developing = {
    drawn: { value: drawn.texture },
    shade: { value: shades[0].texture },
    shaded: { value: 1 },
    background: { value: new Vector3() },
    edge: { value: new Vector2() },
    aspect: { value: 1 },
    toneMappingExposure: { value: 1 },
  };
  const after = (fragmentShader: string, uniforms: Record<string, { value: unknown }>, defines = {}) =>
    new FullScreenQuad(
      new RawShaderMaterial({ vertexShader: FULL_SCREEN, fragmentShader, uniforms, defines, depthTest: false, depthWrite: false }),
    );
  const occlude = after(OCCLUSION, { ...space, pixel });
  const smooth = after(SMOOTH, { ...space, shade, step });
  const spread = after(SPREAD, { from, step });
  const develop = after(DEVELOP, developing, { TONE: TONE_MAPPINGS.neutral.name });

  const edgeMap = edgePicture();
  const faceMap = facePicture();
  let model: Object3D | null = null;
  let look: Seen | null = null;
  const around = new Sphere();
  let own = new Map<Mesh, { file: Material | Material[]; made: MeshStandardMaterial[] }>();
  let reliefs = new Map<MeshStandardMaterial, Texture>();
  /** The lamp is on the side of the board that is looked at. */
  let above = true;

  const placeLamp = () => {
    const { center, radius } = around;
    lamp.position.set(-0.55, above ? 1 : -1, 0.5).setLength(radius * 3).add(center);
    lamp.target.position.copy(center);
    renderer.shadowMap.needsUpdate = true;
  };

  /** Looks at the model from above, and spreads what is seen. */
  let castFor = '';
  const castShadow = () => {
    if (!model) return;
    const hidden = model.children.map((mesh) => (mesh.visible ? 1 : 0)).join('');
    if (hidden === castFor) return;
    castFor = hidden;
    const { center, radius } = around;
    const reach = radius * SHADOW_REACH;
    const eye = new OrthographicCamera(-reach, reach, reach, -reach, 0, radius * 4);
    eye.position.copy(center).y += radius * 2;
    eye.up.set(0, 0, -1);
    eye.lookAt(center);
    const black = new MeshBasicMaterial({ color: '#000000', side: DoubleSide });
    const parts = new World();
    for (const mesh of model.children) {
      if (mesh.visible && mesh instanceof Mesh) parts.add(new Mesh(mesh.geometry, black));
    }
    renderer.setRenderTarget(cast[0]);
    renderer.clear();
    renderer.render(parts, eye);
    for (const edge of SHADOW_EDGES) {
      for (const [at, to, x, y] of [
        [0, 1, 1, 0],
        [1, 0, 0, 1],
      ] as const) {
        from.value = cast[at].texture;
        step.value.set(x, y).multiplyScalar(edge / (2 * SHADOW_REACH));
        renderer.setRenderTarget(cast[to]);
        renderer.clear();
        spread.render(renderer);
      }
    }
    renderer.setRenderTarget(null);
    black.dispose();
  };

  const materialsFor = (mesh: Mesh<BufferGeometry, Material | Material[]>): MeshStandardMaterial[] => {
    const file = [mesh.material].flat()[0] as MeshStandardMaterial;
    const color = file.color.clone();
    switch (mesh.name as Kind) {
      case 'board':
        prepareBoard(mesh.geometry);
        return [material({ map: faceMap, roughness: 0.75 }), material({ map: edgeMap, roughness: 0.85 })];
      case 'copper':
        return [material({ metalness: 1, roughness: color.r === color.b ? 0.3 : 0.5 })];
      case 'soldermask': {
        const made = material({ transparent: true, opacity: 0.92, roughness: 0.38 });
        const relief = reliefOf(renderer, model!, mesh);
        if (relief) reliefs.set(made, relief);
        made.normalMapType = ObjectSpaceNormalMap;
        return [made];
      }
      case 'silkscreen':
        return [material({ color, transparent: true, opacity: 0.96, roughness: 0.7 })];
      default: {
        const metal = METALS.find((m) => near(color, m.file));
        if (metal) return [material({ color: metal.color, metalness: 1, roughness: metal.roughness })];
        return [material({ color, transparent: file.transparent, opacity: file.opacity, map: file.map, metalness: file.metalness, roughness: Math.min(file.roughness, 0.5) })];
      }
    }
  };

  const undress = () => {
    for (const [mesh, { file, made }] of own) {
      mesh.material = file;
      for (const each of made) each.dispose();
    }
    for (const relief of reliefs.values()) relief.dispose();
    own = new Map();
    reliefs = new Map();
  };

  const dress = (next: Seen) => {
    look = next;
    levels.ambient.value = next.ambient / 100;
    levels.reflections.value = next.reflections / 100;
    lamp.intensity = (next.direct / 100) * 2.6;
    const named = MASKS.find((m) => m.id === next.mask)?.color;
    const tin = /hal|hasl|tin|silver/i.test(next.finish ?? '');
    for (const [mesh, { file, made }] of own) {
      const kind = mesh.name as Kind;
      mesh.visible = !next.hidden.has(kind);
      mesh.castShadow = kind !== 'soldermask' && kind !== 'silkscreen';
      mesh.receiveShadow = next.partShadows;
      const first = made[0]!;
      const { color } = [file].flat()[0] as MeshStandardMaterial;
      if (kind === 'soldermask') {
        first.color.copy(named ? new Color(named) : maskOf((mesh.userData.color as Color | undefined) ?? color));
        // Little shows through a dark one, which would look brown.
        first.opacity = first.color.getHSL({ h: 0, s: 0, l: 0 }, SRGBColorSpace).l < 0.12 ? 0.97 : 0.92;
        const relief = (next.texture && reliefs.get(first)) || null;
        if (first.normalMap !== relief) first.needsUpdate = true;
        first.normalMap = relief;
      } else if (kind === 'copper') {
        // Pads are the grey ones. Tracks and vias are copper, which is dull below the mask.
        if (color.r === color.b) first.color.set(tin ? '#dcdcda' : '#e6c270');
        else first.color.set(next.hidden.has('soldermask') ? '#c87f50' : '#7a4a2e');
      } else if (kind === 'board') {
        made.forEach((each, i) => {
          const map = next.texture ? (i === 0 ? faceMap : edgeMap) : null;
          if (each.map !== map) each.needsUpdate = true;
          each.map = map;
          each.color.set(map ? '#ffffff' : '#bfab72');
        });
      }
    }
    shadow.visible = next.groundShadow;
    shadow.material.opacity = 0.3 + 0.35 * (1 - new Color(next.background).getHSL({ h: 0, s: 0, l: 0 }).l);
    castShadow();
    mirror.visible = next.groundReflection && next.reflections > 0;
    mirrorPaint.uniforms.strength!.value = Math.min(1, (next.reflections / 100) * 0.4);
    const { r, g, b } = new Color(next.background).convertLinearToSRGB();
    developing.background.value.set(r, g, b);
    const bright = (r + g + b) / 3;
    developing.edge.value.set(1 + 0.45 * (1 - bright) ** 2, 0.5 + 0.38 * bright);
    developing.shaded.value = next.occlusion ? 1 : 0;
    developing.toneMappingExposure.value = next.exposure / 100;
    const paint = develop.material as RawShaderMaterial;
    const { name } = TONE_MAPPINGS[next.tone];
    if (paint.defines!.TONE !== name) {
      paint.defines!.TONE = name;
      paint.needsUpdate = true;
    }
    renderer.shadowMap.needsUpdate = true;
  };

  return {
    show: (next) => {
      undress();
      model = next;
      const bounds = new Box3().setFromObject(next);
      bounds.getBoundingSphere(around);
      const { radius, center } = around;
      for (const mesh of next.children) {
        if (!(mesh instanceof Mesh)) continue;
        // Without normals, as in the sample, each face has its own.
        if (!mesh.geometry.getAttribute('normal')) {
          const flat = mesh.geometry.index ? mesh.geometry.toNonIndexed() : mesh.geometry;
          flat.computeVertexNormals();
          if (flat !== mesh.geometry) mesh.geometry.dispose();
          mesh.geometry = flat;
        }
        own.set(mesh, { file: mesh.material, made: [] });
      }
      for (const [mesh, held] of own) {
        held.made = materialsFor(mesh);
        mesh.material = held.made.length > 1 ? held.made : held.made[0]!;
      }
      const ground = bounds.min.y - radius * 0.004;
      castFor = '';
      // The shadow falls a little away from the lamp.
      shadow.position.set(center.x + radius * 0.05, ground, center.z - radius * 0.03);
      shadow.scale.setScalar(radius * 2 * SHADOW_REACH);
      mirror.position.set(center.x, ground, center.z);
      mirror.scale.setScalar(radius * 12);
      mirror.position.y += radius * 0.0005;
      const { camera, mapSize } = lamp.shadow;
      const half = radius * 1.35;
      Object.assign(camera, { left: -half, right: half, top: half, bottom: -half, near: radius, far: radius * 6 });
      camera.updateProjectionMatrix();
      lamp.shadow.normalBias = ((2 * half) / mapSize.x) * 1.5;
      placeLamp();
      if (look) dress(look);
    },
    dress,
    size: (width, height, ratio) => {
      const [w, h] = [Math.max(1, Math.round(width * ratio)), Math.max(1, Math.round(height * ratio))];
      drawn.setSize(w, h);
      for (const each of shades) each.setSize(w, h);
      mirrored.setSize(Math.ceil(w / 2), Math.ceil(h / 2));
      pixel.value.set(1 / w, 1 / h);
      developing.aspect.value = w / h;
    },
    render: (camera) => {
      const now = camera.position.y >= around.center.y;
      if (now !== above) {
        above = now;
        placeLamp();
      }
      renderer.setRenderTarget(drawn);
      renderer.clear();
      renderer.render(world, camera);
      if (look?.occlusion) {
        space.lens.value = camera.projectionMatrix;
        space.range.value.set(camera.near, camera.far);
        renderer.setRenderTarget(shades[0]);
        occlude.render(renderer);
        for (const [from, to, x, y] of [
          [0, 1, 1, 0],
          [1, 0, 0, 1],
        ] as const) {
          shade.value = shades[from].texture;
          step.value.set(x * pixel.value.x, y * pixel.value.y);
          renderer.setRenderTarget(shades[to]);
          smooth.render(renderer);
        }
      }
      renderer.setRenderTarget(null);
      develop.render(renderer);
    },
    remove: () => {
      undress();
      world.remove(lamp, lamp.target, shadow, mirror);
      world.environment = before.environment;
      world.environmentIntensity = before.intensity;
      world.background = before.background;
      renderer.setClearColor(before.clear, before.alpha);
      renderer.shadowMap.enabled = false;
      drawn.depthTexture?.dispose();
      for (const quad of [occlude, smooth, spread, develop]) {
        quad.material.dispose();
        quad.dispose();
      }
      const things = [surroundings, sheet, shadow.material, mirror, drawn, ...shades, ...cast, edgeMap, faceMap, lamp];
      for (const thing of things) thing.dispose();
    },
  };
}
