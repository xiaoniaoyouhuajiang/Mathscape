/**
 * Controlled lightweight Three.js 3D subspace & projection renderer
 * (Proposal 1 Slice 2b, T2a).
 *
 * Strictly loaded via dynamic `import("./scene-vector3d")` so `three` lives in
 * an isolated async chunk and never increases Desktop cold-start parse cost or
 * touches `dist-inkpad`.
 *
 * Uses true right-handed Z-up math coordinates (`camera.up.set(0, 0, 1)`) so
 * `[x, y, z]` coordinates from SageMath map 1:1 with textbook conventions.
 * Gracefully falls back to an interactive software 2.5D isometric SVG renderer
 * if WebGL is unavailable.
 */
import katex from "katex";
import {
  AmbientLight,
  BufferGeometry,
  Color,
  ConeGeometry,
  CylinderGeometry,
  DirectionalLight,
  DoubleSide,
  EdgesGeometry,
  Float32BufferAttribute,
  GridHelper,
  Group,
  Line,
  LineBasicMaterial,
  LineDashedMaterial,
  LineSegments,
  Mesh,
  MeshBasicMaterial,
  MeshStandardMaterial,
  PerspectiveCamera,
  PlaneGeometry,
  Quaternion,
  Scene,
  SphereGeometry,
  Vector3,
  WebGLRenderer,
} from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";

import { t } from "../i18n";
import type { HighlightTone } from "./scene-card";
import {
  addVec3,
  computeSceneRadius,
  evaluateVec3,
  normalizeVec3,
  normVec3,
  planeBasis3d,
  sampleVectorTrail,
  type Vec3,
  type VectorSpace3dBody,
} from "./scene-3d-math";

export interface Vector3dViewportHandle {
  updateParams: (values: Readonly<Record<string, number>>) => void;
  resetCamera: () => void;
  dispose: () => void;
}

interface LabelItem {
  el: HTMLElement;
  anchor: Vector3;
}

interface Palette {
  isLight: boolean;
  gridMajor: number;
  gridMinor: number;
  axis: number;
  tones: Record<HighlightTone, number>;
}

function readThemePalette(): Palette {
  const theme = document.documentElement.getAttribute("data-theme") ?? "obsidian";
  const isLight = theme === "parchment";
  return {
    isLight,
    gridMajor: isLight ? 0xb5aa96 : 0x3b4458,
    gridMinor: isLight ? 0xd9d0be : 0x242b38,
    axis: isLight ? 0x6b6254 : 0x7c8aa3,
    tones: isLight
      ? {
          primary: 0x2563eb,
          secondary: 0x0284c7,
          result: 0x15803d,
          warn: 0xd97706,
          mute: 0x78716c,
        }
      : {
          primary: 0x60a5fa,
          secondary: 0x38bdf8,
          result: 0x4ade80,
          warn: 0xf59e0b,
          mute: 0x94a3b8,
        },
  };
}

function renderKatexLabel(tex: string): string {
  return katex.renderToString(tex, {
    displayMode: false,
    throwOnError: false,
    trust: false,
    strict: "ignore",
  });
}

function makeLabelEl(tex: string, tone: HighlightTone | "axis", extraClass = ""): HTMLElement {
  const el = document.createElement("div");
  el.className = `sandbox-3d-label tone-${tone}${extraClass ? ` ${extraClass}` : ""}`;
  el.innerHTML = renderKatexLabel(tex);
  return el;
}

/**
 * Mounts an interactive controlled 3D subspace viewer inside `host`.
 */
export function mountVectorSpace3dViewport(
  host: HTMLElement,
  body: VectorSpace3dBody,
  initialParams: Readonly<Record<string, number>>,
): Vector3dViewportHandle {
  try {
    return mountThreeViewport(host, body, initialParams);
  } catch {
    return mountSvgFallbackViewport(host, body, initialParams);
  }
}

function mountThreeViewport(
  host: HTMLElement,
  body: VectorSpace3dBody,
  initialParams: Readonly<Record<string, number>>,
): Vector3dViewportHandle {
  host.replaceChildren();
  let palette = readThemePalette();
  let currentParams: Record<string, number> = { ...initialParams };

  const canvasWrap = document.createElement("div");
  canvasWrap.className = "sandbox-3d-canvas-wrap";
  const labelLayer = document.createElement("div");
  labelLayer.className = "sandbox-3d-label-layer";
  host.append(canvasWrap, labelLayer);

  const renderer = new WebGLRenderer({ antialias: true, alpha: true, powerPreference: "high-performance" });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.setClearColor(0x000000, 0);
  canvasWrap.append(renderer.domElement);

  const scene = new Scene();
  const radius = computeSceneRadius(body, currentParams);

  const camera = new PerspectiveCamera(42, 16 / 10, 0.05, Math.max(80, radius * 18));
  camera.up.set(0, 0, 1);

  const defaultCamPos: Vec3 = body.camera?.position ?? [radius * 1.45, radius * 1.35, radius * 1.15];
  const defaultTarget: Vec3 = body.camera?.target ?? [0, 0, 0];

  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = 0.08;
  controls.enablePan = false;
  controls.minDistance = Math.max(0.8, radius * 0.35);
  controls.maxDistance = radius * 6;

  const setDefaultCamera = () => {
    camera.position.set(defaultCamPos[0], defaultCamPos[1], defaultCamPos[2]);
    controls.target.set(defaultTarget[0], defaultTarget[1], defaultTarget[2]);
    controls.update();
  };
  setDefaultCamera();

  renderer.domElement.addEventListener("dblclick", setDefaultCamera);

  // Soft studio lighting for crisp 3D depth without visual clutter.
  const ambient = new AmbientLight(0xffffff, 0.85);
  const keyLight = new DirectionalLight(0xffffff, 0.65);
  keyLight.position.set(radius * 2, radius * 1.5, radius * 3);
  scene.add(ambient, keyLight);

  // Static backdrop group (grid + axes + hyperplanes) and dynamic group (vectors + trails + points).
  const staticGroup = new Group();
  const dynamicGroup = new Group();
  scene.add(staticGroup, dynamicGroup);

  const staticLabels: LabelItem[] = [];
  const dynamicLabels: LabelItem[] = [];

  const disposeGroup = (group: Group) => {
    while (group.children.length > 0) {
      const child = group.children.pop()!;
      child.traverse((obj) => {
        if ("geometry" in obj && obj.geometry instanceof BufferGeometry) {
          obj.geometry.dispose();
        }
        if ("material" in obj && obj.material) {
          const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
          for (const m of mats) {
            if (typeof m.dispose === "function") m.dispose();
          }
        }
      });
    }
  };

  const clearLabels = (items: LabelItem[]) => {
    for (const item of items) item.el.remove();
    items.length = 0;
  };

  const buildStatic = () => {
    disposeGroup(staticGroup);
    clearLabels(staticLabels);

    const gridSize = Math.ceil(radius * 2);
    const gridDivs = Math.min(20, Math.max(6, gridSize * 2));
    const grid = new GridHelper(gridSize, gridDivs, palette.gridMajor, palette.gridMinor);
    // Rotate from XZ (Three Y-up default) onto XY (math Z-up).
    grid.rotation.x = Math.PI / 2;
    const gridMats = Array.isArray(grid.material) ? grid.material : [grid.material];
    for (const m of gridMats) {
      m.transparent = true;
      m.opacity = palette.isLight ? 0.55 : 0.4;
    }
    staticGroup.add(grid);

    // Coordinate axes
    const axisLen = radius * 1.15;
    const axisLabels = body.axis_labels ?? ["x", "y", "z"];
    const axisDirs: Vec3[] = [
      [axisLen, 0, 0],
      [0, axisLen, 0],
      [0, 0, axisLen],
    ];
    for (let i = 0; i < 3; i += 1) {
      const d = axisDirs[i];
      const geom = new BufferGeometry();
      geom.setAttribute(
        "position",
        new Float32BufferAttribute([-d[0] * 0.2, -d[1] * 0.2, -d[2] * 0.2, d[0], d[1], d[2]], 3),
      );
      const mat = new LineBasicMaterial({ color: palette.axis, transparent: true, opacity: 0.7 });
      staticGroup.add(new Line(geom, mat));

      const lbl = makeLabelEl(axisLabels[i], "axis");
      labelLayer.append(lbl);
      staticLabels.push({ el: lbl, anchor: new Vector3(d[0] * 1.07, d[1] * 1.07, d[2] * 1.07) });
    }

    // Translucent hyperplanes
    const zUp = new Vector3(0, 0, 1);
    for (const plane of body.planes ?? []) {
      const n = normalizeVec3(plane.normal);
      const extent = plane.extent ?? Math.max(2.5, radius * 1.3);
      const tone = plane.tone ?? "secondary";
      const color = palette.tones[tone];

      const planeGeom = new PlaneGeometry(extent * 2, extent * 2);
      const planeMat = new MeshBasicMaterial({
        color,
        transparent: true,
        opacity: palette.isLight ? 0.16 : 0.18,
        side: DoubleSide,
        depthWrite: false,
      });
      const mesh = new Mesh(planeGeom, planeMat);
      const q = new Quaternion().setFromUnitVectors(zUp, new Vector3(n[0], n[1], n[2]));
      mesh.quaternion.copy(q);
      const pt = plane.point ?? [0, 0, 0];
      mesh.position.set(pt[0], pt[1], pt[2]);

      const edgeGeom = new EdgesGeometry(planeGeom);
      const edgeMat = new LineBasicMaterial({ color, transparent: true, opacity: 0.55 });
      const border = new LineSegments(edgeGeom, edgeMat);
      mesh.add(border);
      staticGroup.add(mesh);

      // Place plane label near one corner of the hyperplane.
      const basis = planeBasis3d(plane.normal);
      const corner = new Vector3(
        pt[0] + (basis.u[0] + basis.w[0]) * extent * 0.78,
        pt[1] + (basis.u[1] + basis.w[1]) * extent * 0.78,
        pt[2] + (basis.u[2] + basis.w[2]) * extent * 0.78,
      );
      const lbl = makeLabelEl(plane.label, tone, "is-plane");
      labelLayer.append(lbl);
      staticLabels.push({ el: lbl, anchor: corner });
    }
  };

  const addArrowMesh = (
    origin: Vec3,
    dir: Vec3,
    color: number,
    dashed: boolean,
  ) => {
    const len = normVec3(dir);
    if (len < 1e-5) return;
    const tip = addVec3(origin, dir);

    if (dashed) {
      const geom = new BufferGeometry();
      geom.setAttribute(
        "position",
        new Float32BufferAttribute([origin[0], origin[1], origin[2], tip[0], tip[1], tip[2]], 3),
      );
      const mat = new LineDashedMaterial({
        color,
        dashSize: Math.max(0.08, radius * 0.04),
        gapSize: Math.max(0.05, radius * 0.025),
        transparent: true,
        opacity: 0.8,
      });
      const line = new Line(geom, mat);
      line.computeLineDistances();
      dynamicGroup.add(line);

      const dotGeom = new SphereGeometry(Math.max(0.035, radius * 0.018), 14, 14);
      const dotMat = new MeshBasicMaterial({ color });
      const dot = new Mesh(dotGeom, dotMat);
      dot.position.set(tip[0], tip[1], tip[2]);
      dynamicGroup.add(dot);
      return;
    }

    const headLen = Math.min(len * 0.28, Math.max(0.14, radius * 0.085));
    const headRadius = headLen * 0.36;
    const shaftRadius = headRadius * 0.34;
    const shaftLen = Math.max(0.001, len - headLen);

    const arrow = new Group();
    const mat = new MeshStandardMaterial({ color, roughness: 0.38, metalness: 0.1 });

    const shaft = new Mesh(new CylinderGeometry(shaftRadius, shaftRadius, shaftLen, 12), mat);
    shaft.position.y = shaftLen / 2;
    const head = new Mesh(new ConeGeometry(headRadius, headLen, 16), mat);
    head.position.y = shaftLen + headLen / 2;
    arrow.add(shaft, head);

    const yAxis = new Vector3(0, 1, 0);
    const unitDir = new Vector3(dir[0] / len, dir[1] / len, dir[2] / len);
    arrow.quaternion.setFromUnitVectors(yAxis, unitDir);
    arrow.position.set(origin[0], origin[1], origin[2]);
    dynamicGroup.add(arrow);
  };

  const buildDynamic = () => {
    disposeGroup(dynamicGroup);
    clearLabels(dynamicLabels);

    for (const vec of body.vectors) {
      const tone = vec.tone ?? "primary";
      const color = palette.tones[tone];
      const origin = evaluateVec3(vec.origin ?? [0, 0, 0], vec.origin_terms, currentParams);
      const dir = evaluateVec3(vec.base, vec.terms, currentParams);
      const tip = addVec3(origin, dir);

      // Optional 1D trajectory trail
      const trail = sampleVectorTrail(vec, body.params, currentParams);
      if (trail) {
        const tGeom = new BufferGeometry();
        tGeom.setAttribute(
          "position",
          new Float32BufferAttribute(
            [trail[0][0], trail[0][1], trail[0][2], trail[1][0], trail[1][1], trail[1][2]],
            3,
          ),
        );
        const tMat = new LineDashedMaterial({
          color,
          dashSize: Math.max(0.07, radius * 0.03),
          gapSize: Math.max(0.05, radius * 0.02),
          transparent: true,
          opacity: 0.6,
        });
        const tLine = new Line(tGeom, tMat);
        tLine.computeLineDistances();
        dynamicGroup.add(tLine);
      }

      addArrowMesh(origin, dir, color, Boolean(vec.dashed));

      const lbl = makeLabelEl(vec.label, tone);
      labelLayer.append(lbl);
      const dirNorm = Math.max(normVec3(dir), 0.1);
      const nudge = Math.max(0.12, radius * 0.06);
      dynamicLabels.push({
        el: lbl,
        anchor: new Vector3(
          tip[0] + (dir[0] / dirNorm) * nudge,
          tip[1] + (dir[1] / dirNorm) * nudge,
          tip[2] + (dir[2] / dirNorm) * nudge,
        ),
      });
    }

    for (const pt of body.points ?? []) {
      const tone = pt.tone ?? "result";
      const color = palette.tones[tone];
      const pos = evaluateVec3(pt.position, pt.terms, currentParams);
      const sphere = new Mesh(
        new SphereGeometry(Math.max(0.05, radius * 0.025), 16, 16),
        new MeshStandardMaterial({ color, roughness: 0.3 }),
      );
      sphere.position.set(pos[0], pos[1], pos[2]);
      dynamicGroup.add(sphere);

      if (pt.label.trim()) {
        const lbl = makeLabelEl(pt.label, tone);
        labelLayer.append(lbl);
        dynamicLabels.push({
          el: lbl,
          anchor: new Vector3(pos[0], pos[1], pos[2] + Math.max(0.12, radius * 0.06)),
        });
      }
    }
  };

  buildStatic();
  buildDynamic();

  const updateSize = () => {
    const w = Math.max(220, canvasWrap.clientWidth || host.clientWidth || 380);
    const h = Math.max(200, canvasWrap.clientHeight || host.clientHeight || 280);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    renderer.setSize(w, h, false);
  };
  updateSize();

  const resizeObserver =
    typeof ResizeObserver !== "undefined" ? new ResizeObserver(updateSize) : null;
  resizeObserver?.observe(canvasWrap);

  const themeObserver =
    typeof MutationObserver !== "undefined"
      ? new MutationObserver(() => {
          palette = readThemePalette();
          buildStatic();
          buildDynamic();
        })
      : null;
  themeObserver?.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-theme"],
  });

  const scratch = new Vector3();
  let rafId = 0;
  let disposed = false;

  const projectLabels = () => {
    const w = canvasWrap.clientWidth || 380;
    const h = canvasWrap.clientHeight || 280;
    const all = [...staticLabels, ...dynamicLabels];
    for (const item of all) {
      scratch.copy(item.anchor).project(camera);
      const behind = scratch.z > 1 || scratch.z < -1;
      item.el.hidden = behind;
      if (!behind) {
        const px = (scratch.x * 0.5 + 0.5) * w;
        const py = (-scratch.y * 0.5 + 0.5) * h;
        item.el.style.transform = `translate(-50%, -50%) translate(${px.toFixed(1)}px, ${py.toFixed(1)}px)`;
      }
    }
  };

  const animate = () => {
    if (disposed) return;
    if (!host.isConnected) {
      dispose();
      return;
    }
    rafId = requestAnimationFrame(animate);
    controls.update();
    renderer.render(scene, camera);
    projectLabels();
  };
  rafId = requestAnimationFrame(animate);

  const dispose = () => {
    if (disposed) return;
    disposed = true;
    cancelAnimationFrame(rafId);
    resizeObserver?.disconnect();
    themeObserver?.disconnect();
    renderer.domElement.removeEventListener("dblclick", setDefaultCamera);
    controls.dispose();
    disposeGroup(staticGroup);
    disposeGroup(dynamicGroup);
    clearLabels(staticLabels);
    clearLabels(dynamicLabels);
    renderer.dispose();
  };

  return {
    updateParams(values) {
      currentParams = { ...values };
      buildDynamic();
    },
    resetCamera: setDefaultCamera,
    dispose,
  };
}

/**
 * Software 2.5D orthographic/isometric SVG fallback used when WebGL is
 * unavailable (headless environments or software-only WebViews).
 */
function mountSvgFallbackViewport(
  host: HTMLElement,
  body: VectorSpace3dBody,
  initialParams: Readonly<Record<string, number>>,
): Vector3dViewportHandle {
  host.replaceChildren();
  let currentParams: Record<string, number> = { ...initialParams };
  let yaw = 0.72;
  let pitch = 0.46;

  const note = document.createElement("div");
  note.className = "sandbox-3d-fallback-badge";
  note.textContent = t("sandbox.scene.3d.webglFallback");

  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "sandbox-3d-svg-fallback");
  svg.setAttribute("viewBox", "-160 -120 320 240");
  host.append(svg, note);

  const radius = computeSceneRadius(body, currentParams);
  const scale = 95 / radius;

  const project = (p: Vec3): [number, number] => {
    const cosY = Math.cos(yaw);
    const sinY = Math.sin(yaw);
    const cosP = Math.cos(pitch);
    const sinP = Math.sin(pitch);
    const x1 = p[0] * cosY - p[1] * sinY;
    const y1 = p[0] * sinY + p[1] * cosY;
    const z1 = p[2];
    const sx = x1 * scale;
    const sy = -(z1 * cosP - y1 * sinP) * scale;
    return [sx, sy];
  };

  const renderSvg = () => {
    while (svg.firstChild) svg.removeChild(svg.firstChild);
    const ns = "http://www.w3.org/2000/svg";
    const mk = (tag: string, attrs: Record<string, string>) => {
      const node = document.createElementNS(ns, tag);
      for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
      return node;
    };

    // Axes
    const aLen = radius * 1.05;
    for (const dir of [
      [aLen, 0, 0],
      [0, aLen, 0],
      [0, 0, aLen],
    ] as Vec3[]) {
      const [x1, y1] = project([0, 0, 0]);
      const [x2, y2] = project(dir);
      svg.append(
        mk("line", {
          x1: x1.toFixed(1),
          y1: y1.toFixed(1),
          x2: x2.toFixed(1),
          y2: y2.toFixed(1),
          stroke: "currentColor",
          "stroke-opacity": "0.35",
          "stroke-width": "1",
        }),
      );
    }

    // Planes
    for (const plane of body.planes ?? []) {
      const ext = (plane.extent ?? radius) * 0.85;
      const pt = plane.point ?? [0, 0, 0];
      const { u, w } = planeBasis3d(plane.normal);
      const corners: Vec3[] = [
        [pt[0] + (u[0] + w[0]) * ext, pt[1] + (u[1] + w[1]) * ext, pt[2] + (u[2] + w[2]) * ext],
        [pt[0] + (u[0] - w[0]) * ext, pt[1] + (u[1] - w[1]) * ext, pt[2] + (u[2] - w[2]) * ext],
        [pt[0] + (-u[0] - w[0]) * ext, pt[1] + (-u[1] - w[1]) * ext, pt[2] + (-u[2] - w[2]) * ext],
        [pt[0] + (-u[0] + w[0]) * ext, pt[1] + (-u[1] + w[1]) * ext, pt[2] + (-u[2] + w[2]) * ext],
      ];
      const pts = corners.map((c) => project(c).map((v) => v.toFixed(1)).join(",")).join(" ");
      svg.append(
        mk("polygon", {
          points: pts,
          fill: "var(--ms-accent)",
          "fill-opacity": "0.14",
          stroke: "var(--ms-accent)",
          "stroke-opacity": "0.45",
          "stroke-width": "1",
        }),
      );
    }

    // Vectors
    const toneColor: Record<HighlightTone, string> = {
      primary: "var(--ms-accent)",
      secondary: "#38bdf8",
      result: "#22c55e",
      warn: "var(--ms-warning)",
      mute: "var(--ms-text-muted)",
    };
    for (const vec of body.vectors) {
      const origin = evaluateVec3(vec.origin ?? [0, 0, 0], vec.origin_terms, currentParams);
      const tip = addVec3(origin, evaluateVec3(vec.base, vec.terms, currentParams));
      const [x1, y1] = project(origin);
      const [x2, y2] = project(tip);
      const color = toneColor[vec.tone ?? "primary"];
      svg.append(
        mk("line", {
          x1: x1.toFixed(1),
          y1: y1.toFixed(1),
          x2: x2.toFixed(1),
          y2: y2.toFixed(1),
          stroke: color,
          "stroke-width": vec.dashed ? "1.5" : "2.4",
          ...(vec.dashed ? { "stroke-dasharray": "4 3" } : {}),
        }),
      );
      svg.append(mk("circle", { cx: x2.toFixed(1), cy: y2.toFixed(1), r: "3.5", fill: color }));
    }
  };

  let dragging = false;
  let lastX = 0;
  let lastY = 0;
  const onDown = (e: PointerEvent) => {
    dragging = true;
    lastX = e.clientX;
    lastY = e.clientY;
  };
  const onMove = (e: PointerEvent) => {
    if (!dragging) return;
    yaw += (e.clientX - lastX) * 0.01;
    pitch = Math.max(-1.2, Math.min(1.2, pitch + (e.clientY - lastY) * 0.01));
    lastX = e.clientX;
    lastY = e.clientY;
    renderSvg();
  };
  const onUp = () => {
    dragging = false;
  };
  svg.addEventListener("pointerdown", onDown);
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);

  renderSvg();

  return {
    updateParams(values) {
      currentParams = { ...values };
      renderSvg();
    },
    resetCamera() {
      yaw = 0.72;
      pitch = 0.46;
      renderSvg();
    },
    dispose() {
      svg.removeEventListener("pointerdown", onDown);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    },
  };
}
