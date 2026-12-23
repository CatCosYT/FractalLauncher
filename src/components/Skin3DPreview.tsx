import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import {
	Aperture, Bone, Bookmark, Box, Camera, Check, Crosshair, FileJson, Footprints,
	Gauge, Hand, Layers, LayoutGrid, Maximize2, Minimize2, Pause, Play, RefreshCw,
	RotateCcw, Save, Shield, Shuffle, SlidersHorizontal, Sparkles, Sun, Trash2, Upload,
	Wind, X, Zap, ArrowUp, ChevronsDown, Music, Waves
} from "lucide-react";
import { useI18n } from "../i18n";
import "../styles/skin3d.css";

type BoneId = "head" | "torso" | "armL" | "armR" | "legL" | "legR";
type AnimId = "idle" | "walk" | "run" | "sneak" | "jump" | "swim" | "wave" | "dance" | "pose";
type ThemeId = "neon" | "studio" | "sunset" | "void";
type QualityId = "eco" | "balanced" | "ultra";
type Vec3 = [number, number, number];
type Pose = Record<BoneId, Vec3>;

interface StudioState {
	anim: AnimId; speed: number; amplitude: number; paused: boolean; pose: Pose;
	selected: BoneId | null; autoOrbit: boolean; orbitSpeed: number; distance: number;
	elevation: number; fov: number; theme: ThemeId; keyLight: number; rimLight: number;
	lightAngle: number; exposure: number; glow: number; fog: number; particles: number;
	rays: number; grid: boolean; wireframe: boolean; overlays: boolean; cape: boolean; quality: QualityId;
}
interface PoseSlot { id: string; name: string; createdAt: number; state: StudioState; camAz: number; }
interface BoneRig { pivot: THREE.Group; meshes: THREE.Mesh[]; mats: THREE.MeshStandardMaterial[]; }
interface CharRig {
	group: THREE.Group; bones: Record<BoneId, BoneRig>; meshes: THREE.Mesh[];
	overlayMeshes: THREE.Mesh[]; capePivot: THREE.Group | null; capeMeshes: THREE.Mesh[];
	mats: THREE.MeshStandardMaterial[]; texture: THREE.Texture; capeTexture: THREE.Texture | null;
}
interface World {
	renderer: THREE.WebGLRenderer; scene: THREE.Scene; camera: THREE.PerspectiveCamera;
	controls: OrbitControls; root: THREE.Group; char: CharRig | null; rootY: number;
	lights: { key: THREE.DirectionalLight; rim: THREE.DirectionalLight; fill: THREE.PointLight; hemi: THREE.HemisphereLight };
	backdropMat: THREE.MeshBasicMaterial; pedMat: THREE.MeshStandardMaterial; edgeMat: THREE.LineBasicMaterial;
	gridMesh: THREE.Mesh; pool: THREE.Mesh; shadow: THREE.Mesh; rings: THREE.LineLoop[]; ringMats: THREE.LineBasicMaterial[];
	sprites: THREE.Sprite[]; rayGroup: THREE.Group; rayMats: THREE.MeshBasicMaterial[];
	points: THREE.Points; pointMat: THREE.PointsMaterial; pointPos: Float32Array; pointBase: Float32Array; pointSeed: Float32Array;
	ray: THREE.Raycaster; drag: { bone: BoneId; x: number; y: number; pointerId: number } | null;
	down: { x: number; y: number; bone: BoneId | null } | null; hover: BoneId | null;
	animT: number; raf: number; disposed: boolean;
	vel: Record<BoneId, SpringVel>;
	rootSpring: { y: { v: number }; x: { v: number }; rx: { v: number }; rz: { v: number }; c: { v: number }; cape: { v: number } };
	rootX: number; rootRX: number; rootRZ: number; crouch: number; capeAngle: number;
	rate: number; timeScale: number;
	emote: { idx: number; start: number; total: number } | null; nextEmote: number; lastEmote: number;
	last: { theme: ThemeId | ""; quality: QualityId | ""; wire: boolean; overlays: boolean; cape: boolean; grid: boolean; fov: number; particles: number };
}

const LS_STATE = "fl_skin3d_studio_v4";
const LS_SLOTS = "fl_skin3d_slots_v4";
const MAX_PARTICLES = 600;
const RAD = Math.PI / 180;
const DEG = 180 / Math.PI;
const DEFAULT_CAM_AZ = 56;
const OFFICIAL_STEVE_URL = "https://assets.mcasset.cloud/1.21.4/assets/minecraft/textures/entity/player/wide/steve.png";
const OFFICIAL_ALEX_URL = "https://assets.mcasset.cloud/1.21.4/assets/minecraft/textures/entity/player/slim/alex.png";

const BONES: { id: BoneId; labelKey: string }[] = [
	{ id: "head", labelKey: "skin.bone.head" }, { id: "torso", labelKey: "skin.bone.torso" },
	{ id: "armL", labelKey: "skin.bone.armL" }, { id: "armR", labelKey: "skin.bone.armR" },
	{ id: "legL", labelKey: "skin.bone.legL" }, { id: "legR", labelKey: "skin.bone.legR" }
];
const BONE_IDS = BONES.map(b => b.id);
const RANDOM_RANGE: Record<BoneId, [Vec3, Vec3]> = {
	head: [[-0.9, -1.2, -0.5], [0.9, 1.2, 0.5]],
	torso: [[-0.5, -0.8, -0.35], [0.6, 0.8, 0.35]],
	armR: [[-2.4, -1.0, -2.6], [1.4, 1.0, 0.4]],
	armL: [[-2.4, -1.0, -0.4], [1.4, 1.0, 2.6]],
	legR: [[-1.1, -0.6, -0.5], [1.1, 0.6, 0.5]],
	legL: [[-1.1, -0.6, -0.5], [1.1, 0.6, 0.5]]
};

const THEMES: Record<ThemeId, {
	labelKey: string; key: string; rim: string; fill: string; hemi: string;
	fog: string; a: string; b: string; top: string; bottom: string; floor: string;
}> = {
	neon: { labelKey: "skin.theme.neon", key: "#ffd9b0", rim: "#3d7bff", fill: "#ff2e4e", hemi: "#33406e", fog: "#070a15", a: "#2e7cf6", b: "#ff2e4e", top: "#16204a", bottom: "#04060e", floor: "#111a38" },
	studio: { labelKey: "skin.theme.studio", key: "#ffffff", rim: "#9fb4ff", fill: "#ffd9b0", hemi: "#3a4160", fog: "#0a0d18", a: "#8fa8ff", b: "#ffd9b0", top: "#1c2444", bottom: "#06080f", floor: "#171d33" },
	sunset: { labelKey: "skin.theme.sunset", key: "#ffb46b", rim: "#b04dff", fill: "#ff5e3a", hemi: "#4a2f55", fog: "#120a18", a: "#ff8a3d", b: "#b04dff", top: "#331541", bottom: "#0a0510", floor: "#20122f" },
	void: { labelKey: "skin.theme.void", key: "#dff0ff", rim: "#38d9f0", fill: "#3fd695", hemi: "#1b2a3a", fog: "#04060c", a: "#38d9f0", b: "#3fd695", top: "#0b1a2b", bottom: "#020409", floor: "#08131f" }
};
const QUALITY_DPR: Record<QualityId, number> = { eco: 1, balanced: 1.5, ultra: 2 };

function zeroPose(): Pose {
	return { head: [0, 0, 0], torso: [0, 0, 0], armL: [0, 0, 0], armR: [0, 0, 0], legL: [0, 0, 0], legR: [0, 0, 0] };
}
function clonePose(p: Pose): Pose {
	const out = zeroPose();
	BONE_IDS.forEach(b => { out[b] = [...p[b]] as Vec3; });
	return out;
}
function wrapRad(r: number): number {
	let a = r;
	while (a > Math.PI) a -= Math.PI * 2;
	while (a < -Math.PI) a += Math.PI * 2;
	return a;
}
function wrapDeg(d: number): number {
	let a = d;
	while (a > 180) a -= 360;
	while (a < -180) a += 360;
	return a;
}
function shortest(target: number, cur: number): number {
	let d = (target - cur) % (Math.PI * 2);
	if (d > Math.PI) d -= Math.PI * 2;
	if (d < -Math.PI) d += Math.PI * 2;
	return d;
}
function toDeg(p: Pose): Pose {
	const out = zeroPose();
	BONE_IDS.forEach(b => { out[b] = p[b].map(r => wrapDeg(Math.round(r * DEG))) as Vec3; });
	return out;
}
function fromDeg(p: any): Pose {
	const out = zeroPose();
	BONE_IDS.forEach(b => {
		const src = p?.[b];
		out[b] = [0, 1, 2].map(i => wrapRad((Number(src?.[i]) || 0) * RAD)) as Vec3;
	});
	return out;
}
function sanitizePose(p: any): Pose {
	const out = zeroPose();
	BONE_IDS.forEach(b => {
		const src = p?.[b];
		out[b] = [0, 1, 2].map(i => wrapDeg(Math.round(Number(src?.[i]) || 0))) as Vec3;
	});
	return out;
}

const DEFAULT_STATE: StudioState = {
	anim: "idle", speed: 1, amplitude: 0.75, paused: false, pose: zeroPose(), selected: "head",
	autoOrbit: false, orbitSpeed: 0.7, distance: 54, elevation: 12, fov: 38,
	theme: "neon", keyLight: 1, rimLight: 1, lightAngle: 35, exposure: 1.15,
	glow: 1, fog: 0.35, particles: 220, rays: 0.6, grid: true,
	wireframe: false, overlays: true, cape: true, quality: "balanced"
};
function sanitizeState(raw: any): StudioState {
	const d = DEFAULT_STATE;
	const n = (v: any, def: number, min: number, max: number) => {
		const x = Number(v);
		return Number.isFinite(x) ? Math.min(max, Math.max(min, x)) : def;
	};
	const pick = <T extends string>(v: any, list: readonly T[], def: T): T => (list.includes(v) ? (v as T) : def);
	return {
		anim: pick(raw?.anim, ["idle", "walk", "run", "sneak", "jump", "swim", "wave", "dance", "pose"] as const, d.anim),
		speed: n(raw?.speed, d.speed, 0.1, 3),
		amplitude: n(raw?.amplitude, d.amplitude, 0.1, 1.6),
		paused: Boolean(raw?.paused),
		pose: sanitizePose(raw?.pose),
		selected: BONE_IDS.includes(raw?.selected) ? raw.selected : d.selected,
		autoOrbit: raw?.autoOrbit === true,
		orbitSpeed: n(raw?.orbitSpeed, d.orbitSpeed, 0, 3),
		distance: n(raw?.distance, d.distance, 26, 130),
		elevation: n(raw?.elevation, d.elevation, -5, 78),
		fov: n(raw?.fov, d.fov, 20, 70),
		theme: pick(raw?.theme, ["neon", "studio", "sunset", "void"] as const, d.theme),
		keyLight: n(raw?.keyLight, d.keyLight, 0, 2.5),
		rimLight: n(raw?.rimLight, d.rimLight, 0, 2.5),
		lightAngle: n(raw?.lightAngle, d.lightAngle, 0, 360),
		exposure: n(raw?.exposure, d.exposure, 0.4, 2),
		glow: n(raw?.glow, d.glow, 0, 2),
		fog: n(raw?.fog, d.fog, 0, 1),
		particles: Math.round(n(raw?.particles, d.particles, 0, MAX_PARTICLES)),
		rays: n(raw?.rays, d.rays, 0, 1.5),
		grid: raw?.grid !== false,
		wireframe: Boolean(raw?.wireframe),
		overlays: raw?.overlays !== false,
		cape: raw?.cape !== false,
		quality: pick(raw?.quality, ["eco", "balanced", "ultra"] as const, d.quality)
	};
}
function readPersisted(): { state: StudioState; camAz: number } | null {
	try {
		const raw = JSON.parse(localStorage.getItem(LS_STATE) || "null");
		if (!raw) return null;
		const az = Number(raw.camAz);
		return { state: sanitizeState(raw.state), camAz: Number.isFinite(az) ? az : DEFAULT_CAM_AZ };
	} catch { return null; }
}
function readSlots(): PoseSlot[] {
	try {
		const raw = JSON.parse(localStorage.getItem(LS_SLOTS) || "[]");
		if (!Array.isArray(raw)) return [];
		return raw.slice(0, 12).map((s: any) => ({
			id: String(s?.id ?? Math.random()), name: String(s?.name ?? "Pose"),
			createdAt: Number(s?.createdAt) || Date.now(), state: sanitizeState(s?.state),
			camAz: Number(s?.camAz) || DEFAULT_CAM_AZ
		}));
	} catch { return []; }
}
function writeSlots(list: PoseSlot[]) {
	try { localStorage.setItem(LS_SLOTS, JSON.stringify(list)); } catch {}
}

function buildBoxGeo(w: number, h: number, d: number, u: number, v: number, tw: number, th: number, cx: number, cy: number, cz: number, inflate = 0): THREE.BufferGeometry {
	const g = new THREE.BoxGeometry(w + inflate * 2, h + inflate * 2, d + inflate * 2);
	const s = tw / 64;
	const rects: [number, number, number, number, boolean][] = [
		[u + d + w, v + d, d, h, false], [u, v + d, d, h, false],
		[u + d, v, w, d, false], [u + d + w, v, w, d, true],
		[u + d, v + d, w, h, false], [u + 2 * d + w, v + d, w, h, false]
	];
	const uv = g.attributes.uv as THREE.BufferAttribute;
	rects.forEach(([rx, ry, rw, rh, flip], i) => {
		const u0 = (rx * s) / tw, u1 = ((rx + rw) * s) / tw;
		const vT = 1 - (ry * s) / th, vB = 1 - ((ry + rh) * s) / th;
		uv.setXY(i * 4 + 0, u0, flip ? vB : vT);
		uv.setXY(i * 4 + 1, u1, flip ? vB : vT);
		uv.setXY(i * 4 + 2, u0, flip ? vT : vB);
		uv.setXY(i * 4 + 3, u1, flip ? vT : vB);
	});
	uv.needsUpdate = true;
	g.translate(cx, cy, cz);
	return g;
}

function buildCapeGeo(tw: number, th: number): THREE.BufferGeometry {
	const g = new THREE.BoxGeometry(10, 16, 1);
	const s = tw * 17 === th * 22 ? tw / 22 : tw / 64;
	const rects: [number, number, number, number, boolean][] = [
		[0, 1, 1, 16, false],
		[11, 1, 1, 16, false],
		[1, 0, 10, 1, false],
		[11, 0, 10, 1, true],
		[12, 1, 10, 16, false],
		[1, 1, 10, 16, false]
	];
	const uv = g.attributes.uv as THREE.BufferAttribute;
	rects.forEach(([rx, ry, rw, rh, flip], i) => {
		const u0 = (rx * s) / tw, u1 = ((rx + rw) * s) / tw;
		const vT = 1 - (ry * s) / th, vB = 1 - ((ry + rh) * s) / th;
		uv.setXY(i * 4 + 0, u0, flip ? vB : vT);
		uv.setXY(i * 4 + 1, u1, flip ? vB : vT);
		uv.setXY(i * 4 + 2, u0, flip ? vT : vB);
		uv.setXY(i * 4 + 3, u1, flip ? vT : vB);
	});
	uv.needsUpdate = true;
	g.translate(0, -8, -0.5);
	return g;
}

function radialTexture(inner: string, outer: string): THREE.Texture {
	const c = document.createElement("canvas");
	c.width = c.height = 128;
	const x = c.getContext("2d")!;
	const g = x.createRadialGradient(64, 64, 2, 64, 64, 64);
	g.addColorStop(0, inner); g.addColorStop(1, outer);
	x.fillStyle = g; x.fillRect(0, 0, 128, 128);
	const t = new THREE.CanvasTexture(c);
	t.colorSpace = THREE.SRGBColorSpace;
	return t;
}
function skyTexture(theme: typeof THEMES[ThemeId]): THREE.Texture {
	const c = document.createElement("canvas");
	c.width = 8; c.height = 256;
	const x = c.getContext("2d")!;
	const top = new THREE.Color(theme.top);
	const bottom = new THREE.Color(theme.bottom);
	const acc = new THREE.Color(theme.a);
	const mid = top.clone().lerp(bottom, 0.55);
	const horizon = bottom.clone().lerp(acc, 0.3);
	const g = x.createLinearGradient(0, 0, 0, 256);
	g.addColorStop(0, top.getStyle());
	g.addColorStop(0.45, mid.getStyle());
	g.addColorStop(0.74, horizon.getStyle());
	g.addColorStop(1, bottom.getStyle());
	x.fillStyle = g; x.fillRect(0, 0, 8, 256);
	const t = new THREE.CanvasTexture(c);
	t.colorSpace = THREE.SRGBColorSpace;
	return t;
}
function gridTexture(): THREE.Texture {
	const c = document.createElement("canvas");
	c.width = c.height = 512;
	const x = c.getContext("2d")!;
	x.translate(256, 256);
	for (let r = 26; r <= 250; r += 26) {
		x.beginPath();
		for (let i = 0; i < 6; i++) {
			const a = (-90 + i * 60) * RAD;
			const px = r * Math.cos(a), py = r * Math.sin(a);
			if (i === 0) x.moveTo(px, py); else x.lineTo(px, py);
		}
		x.closePath();
		x.strokeStyle = `rgba(255,255,255,${Math.max(0.08, 0.55 - r / 620)})`;
		x.lineWidth = r % 52 === 0 ? 2 : 1;
		x.stroke();
	}
	x.strokeStyle = "rgba(255,255,255,0.16)";
	x.lineWidth = 1;
	for (let i = 0; i < 6; i++) {
		const a = (-90 + i * 60) * RAD;
		x.beginPath(); x.moveTo(0, 0); x.lineTo(250 * Math.cos(a), 250 * Math.sin(a)); x.stroke();
	}
	x.setTransform(1, 0, 0, 1, 0, 0);
	const fade = x.createRadialGradient(256, 256, 16, 256, 256, 250);
	fade.addColorStop(0, "rgba(0,0,0,1)");
	fade.addColorStop(0.5, "rgba(0,0,0,0.7)");
	fade.addColorStop(1, "rgba(0,0,0,0)");
	x.globalCompositeOperation = "destination-in";
	x.fillStyle = fade; x.fillRect(0, 0, 512, 512);
	const t = new THREE.CanvasTexture(c);
	t.colorSpace = THREE.SRGBColorSpace;
	return t;
}
function rayTexture(): THREE.Texture {
	const c = document.createElement("canvas");
	c.width = 64; c.height = 256;
	const x = c.getContext("2d")!;
	const v = x.createLinearGradient(0, 0, 0, 256);
	v.addColorStop(0, "rgba(255,255,255,0.95)");
	v.addColorStop(0.55, "rgba(255,255,255,0.35)");
	v.addColorStop(1, "rgba(255,255,255,0)");
	x.fillStyle = v; x.fillRect(0, 0, 64, 256);
	const h = x.createLinearGradient(0, 0, 64, 0);
	h.addColorStop(0, "rgba(0,0,0,0)");
	h.addColorStop(0.5, "rgba(0,0,0,1)");
	h.addColorStop(1, "rgba(0,0,0,0)");
	x.globalCompositeOperation = "destination-in";
	x.fillStyle = h; x.fillRect(0, 0, 64, 256);
	const t = new THREE.CanvasTexture(c);
	t.colorSpace = THREE.SRGBColorSpace;
	return t;
}
function hexPoints(r: number): THREE.Vector3[] {
	const pts: THREE.Vector3[] = [];
	for (let i = 0; i < 6; i++) {
		const a = (-90 + i * 60) * RAD;
		pts.push(new THREE.Vector3(r * Math.cos(a), 0, r * Math.sin(a)));
	}
	return pts;
}

function buildCharacter(tex: THREE.Texture, slim: boolean, capeTex: THREE.Texture | null): CharRig {
	const img = tex.image as { width: number; height: number };
	const tw = img.width, th = img.height;
	const legacy = th * 2 === tw;
	const armW = slim ? 3 : 4;
	const armCx = -(armW / 2 - 1);
	const group = new THREE.Group();
	const meshes: THREE.Mesh[] = [];
	const overlayMeshes: THREE.Mesh[] = [];
	const capeMeshes: THREE.Mesh[] = [];
	const mats: THREE.MeshStandardMaterial[] = [];
	const mkMat = (overlay: boolean, mirror = false) => {
		const m = new THREE.MeshStandardMaterial({
			map: tex, transparent: overlay, alphaTest: overlay ? 0.5 : 0.05,
			side: overlay || mirror ? THREE.DoubleSide : THREE.FrontSide,
			roughness: 0.82, metalness: 0.06, emissiveIntensity: 0
		});
		mats.push(m);
		return m;
	};
	interface Spec { w: number; h: number; d: number; u: number; v: number; cx: number; cy: number; cz: number; inflate?: number; overlay?: boolean }
	const mkBone = (id: BoneId, parent: THREE.Object3D, pos: Vec3, specs: Spec[], mirror = false): BoneRig => {
		const pivot = new THREE.Group();
		pivot.position.set(pos[0], pos[1], pos[2]);
		const bMeshes: THREE.Mesh[] = [];
		const bMats: THREE.MeshStandardMaterial[] = [];
		specs.forEach(sp => {
			const geo = buildBoxGeo(sp.w, sp.h, sp.d, sp.u, sp.v, tw, th, sp.cx, sp.cy, sp.cz, sp.inflate || 0);
			const mat = mkMat(Boolean(sp.overlay), mirror);
			const mesh = new THREE.Mesh(geo, mat);
			if (mirror) mesh.scale.x = -1;
			mesh.userData.boneId = id;
			pivot.add(mesh);
			bMeshes.push(mesh); bMats.push(mat); meshes.push(mesh);
			if (sp.overlay) overlayMeshes.push(mesh);
		});
		parent.add(pivot);
		return { pivot, meshes: bMeshes, mats: bMats };
	};
	const torso = mkBone("torso", group, [0, 12, 0], [
		{ w: 8, h: 12, d: 4, u: 16, v: 16, cx: 0, cy: 6, cz: 0 },
		...(legacy ? [] : [{ w: 8, h: 12, d: 4, u: 16, v: 32, cx: 0, cy: 6, cz: 0, inflate: 0.25, overlay: true }])
	]);
	const head = mkBone("head", torso.pivot, [0, 12, 0], [
		{ w: 8, h: 8, d: 8, u: 0, v: 0, cx: 0, cy: 4, cz: 0 },
		{ w: 8, h: 8, d: 8, u: 32, v: 0, cx: 0, cy: 4, cz: 0, inflate: 0.5, overlay: true }
	]);
	const armR = mkBone("armR", torso.pivot, [-5, 10, 0], [
		{ w: armW, h: 12, d: 4, u: 40, v: 16, cx: armCx, cy: -4, cz: 0 },
		...(legacy ? [] : [{ w: armW, h: 12, d: 4, u: 40, v: 32, cx: armCx, cy: -4, cz: 0, inflate: 0.25, overlay: true }])
	]);
	const armL = legacy
		? mkBone("armL", torso.pivot, [5, 10, 0], [{ w: armW, h: 12, d: 4, u: 40, v: 16, cx: armCx, cy: -4, cz: 0 }], true)
		: mkBone("armL", torso.pivot, [5, 10, 0], [
			{ w: armW, h: 12, d: 4, u: 32, v: 48, cx: -armCx, cy: -4, cz: 0 },
			{ w: armW, h: 12, d: 4, u: 48, v: 48, cx: -armCx, cy: -4, cz: 0, inflate: 0.25, overlay: true }
		]);
	const legR = mkBone("legR", group, [-2, 12, 0], [
		{ w: 4, h: 12, d: 4, u: 0, v: 16, cx: 0, cy: -6, cz: 0 },
		...(legacy ? [] : [{ w: 4, h: 12, d: 4, u: 0, v: 32, cx: 0, cy: -6, cz: 0, inflate: 0.25, overlay: true }])
	]);
	const legL = legacy
		? mkBone("legL", group, [2, 12, 0], [{ w: 4, h: 12, d: 4, u: 0, v: 16, cx: 0, cy: -6, cz: 0 }], true)
		: mkBone("legL", group, [2, 12, 0], [
			{ w: 4, h: 12, d: 4, u: 16, v: 48, cx: 0, cy: -6, cz: 0 },
			{ w: 4, h: 12, d: 4, u: 0, v: 48, cx: 0, cy: -6, cz: 0, inflate: 0.25, overlay: true }
		]);

	let capePivot: THREE.Group | null = null;
	if (capeTex?.image) {
		const cImg = capeTex.image as { width: number; height: number };
		capePivot = new THREE.Group();
		capePivot.position.set(0, 12, -2);
		const capeMat = new THREE.MeshStandardMaterial({
			map: capeTex, transparent: true, alphaTest: 0.5,
			side: THREE.DoubleSide, roughness: 0.82, metalness: 0.06, emissiveIntensity: 0
		});
		mats.push(capeMat);
		const capeMesh = new THREE.Mesh(buildCapeGeo(cImg.width, cImg.height), capeMat);
		capePivot.add(capeMesh);
		capeMeshes.push(capeMesh);
		torso.pivot.add(capePivot);
	}

	return {
		group, bones: { head, torso, armL, armR, legL, legR },
		meshes, overlayMeshes, capePivot, capeMeshes, mats, texture: tex, capeTexture: capeTex
	};
}

function disposeChar(char: CharRig) {
	char.group.traverse(o => {
		const m = o as THREE.Mesh;
		if (m.geometry) m.geometry.dispose();
	});
	char.mats.forEach(m => m.dispose());
	char.texture.dispose();
	char.capeTexture?.dispose();
}

const TAU = Math.PI * 2;
const clamp01 = (x: number) => Math.min(1, Math.max(0, x));
const sstep = (a: number, b: number, x: number) => { const t = clamp01((x - a) / (b - a)); return t * t * (3 - 2 * t); };

interface SpringVel { x: { v: number }; y: { v: number }; z: { v: number } }
function zeroVel(): Record<BoneId, SpringVel> {
	const o = {} as Record<BoneId, SpringVel>;
	BONE_IDS.forEach(b => { o[b] = { x: { v: 0 }, y: { v: 0 }, z: { v: 0 } }; });
	return o;
}
function damp(cur: number, target: number, vel: { v: number }, smoothTime: number, dt: number): number {
	const om = 2 / Math.max(0.0001, smoothTime);
	const x = om * dt;
	const e = 1 / (1 + x + 0.48 * x * x + 0.235 * x * x * x);
	const ch = cur - target;
	const tmp = (vel.v + om * ch) * dt;
	vel.v = (vel.v - om * tmp) * e;
	return target + (ch + tmp) * e;
}
const dampAngle = (cur: number, target: number, vel: { v: number }, st: number, dt: number) =>
	damp(cur, cur + shortest(target, cur), vel, st, dt);

const SPRING_TIME: Record<BoneId, number> = { head: 0.09, torso: 0.13, armR: 0.15, armL: 0.15, legR: 0.1, legL: 0.1 };
const ANIM_RATE: Record<AnimId, number> = { idle: 1, walk: 3.6, run: 5.8, wave: 3, pose: 0, sneak: 2.1, jump: 2.6, swim: 3.4, dance: 4.4 };

interface EmoteDef { pose: Pose; attack: number; hold: number; release: number; wiggle?: (p: Pose, t: number, w: number) => void }
const EMOTE_DEFS: EmoteDef[] = [
	{ pose: { ...zeroPose(), armR: [-1.25, 0.35, 0.95], armL: [-1.25, -0.35, -0.95], head: [0.12, 0, 0] }, attack: 0.7, hold: 2.4, release: 0.9 },
	{ pose: { ...zeroPose(), armR: [-0.2, 0, -2.35], head: [0, 0, 0.12] }, attack: 0.5, hold: 1.7, release: 0.7,
		wiggle: (p, t, w) => { p.armR[2] += Math.sin(t * 7) * 0.28 * w; } },
	{ pose: { ...zeroPose(), armR: [-0.5, 0, -0.55], armL: [-0.5, 0, 0.55] }, attack: 0.6, hold: 2.2, release: 0.8 },
	{ pose: { ...zeroPose(), head: [0, 0.7, 0], torso: [0, 0.15, 0] }, attack: 0.5, hold: 1.6, release: 0.7,
		wiggle: (p, t, w) => { p.head[1] += Math.sin(t * 1.2) * 0.1 * w; } },
	{ pose: { ...zeroPose(), head: [0, -0.7, 0], torso: [0, -0.15, 0] }, attack: 0.5, hold: 1.6, release: 0.7,
		wiggle: (p, t, w) => { p.head[1] -= Math.sin(t * 1.2) * 0.1 * w; } },
	{ pose: { ...zeroPose(), armR: [-0.3, 0, -2.6], armL: [-0.3, 0, 2.6], head: [-0.25, 0, 0] }, attack: 1, hold: 1.8, release: 1 },
	{ pose: { ...zeroPose(), head: [0, 0, 0.35], armR: [0, 0, -0.1], armL: [0, 0, 0.1] }, attack: 0.6, hold: 1.8, release: 0.8 },
	{ pose: { ...zeroPose(), armR: [-0.15, 0, -0.95], armL: [-0.15, 0, 0.95], head: [0, 0, 0.14], torso: [0.05, 0, 0] }, attack: 0.4, hold: 1.2, release: 0.6,
		wiggle: (p, t, w) => { p.armR[2] -= Math.sin(t * 3) * 0.06 * w; p.armL[2] += Math.sin(t * 3) * 0.06 * w; } },
	{ pose: { ...zeroPose(), armR: [-2.55, 0.35, -0.55], head: [0.1, 0.15, 0.12] }, attack: 0.6, hold: 1.6, release: 0.7,
		wiggle: (p, t, w) => { p.armR[2] += Math.sin(t * 9) * 0.1 * w; p.armR[0] += Math.sin(t * 9 + 1) * 0.06 * w; } }
];

interface AnimFrame { pose: Pose; bob: number; sway: number; lean: number; roll: number; crouch: number; cape: number }

function animTargets(anim: AnimId, t: number, amp: number): AnimFrame {
	const A = amp;
	const s = Math.sin(t);
	const c = Math.cos(t);
	const c2 = Math.cos(t * 2);

	const gait = (phase: number, secondary = 0) =>
		Math.sin(phase) + secondary * Math.sin(phase * 2);

	if (anim === "walk") {
		const stride = 0.48 * A;
		const step = gait(t, 0.075);
		const opposite = gait(t + Math.PI, 0.075);
		return {
			pose: {
				legR: [step * stride, 0, 0.015],
				legL: [opposite * stride, 0, -0.015],
				armR: [-gait(t + Math.PI, 0.035) * stride * 0.72, 0, -0.035],
				armL: [-gait(t, 0.035) * stride * 0.72, 0, 0.035],
				torso: [0.035 + 0.012 * c2, -s * 0.045 * A, c * 0.012 * A],
				head: [-0.025, s * 0.025 * A, -c * 0.008 * A]
			},
			bob: (0.5 + 0.5 * c2) * 0.48 * A,
			sway: s * 0.12 * A,
			lean: 0, roll: 0, crouch: 0,
			cape: 0.24 + Math.abs(s) * 0.14 * A
		};
	}

	if (anim === "run") {
		const stride = 0.78 * A;
		const step = gait(t, 0.13);
		const opposite = gait(t + Math.PI, 0.13);
		const flight = Math.max(0, c2);
		return {
			pose: {
				legR: [step * stride, 0, 0.035],
				legL: [opposite * stride, 0, -0.035],
				armR: [-gait(t + Math.PI, 0.08) * stride * 0.78 - 0.28, 0, -0.11],
				armL: [-gait(t, 0.08) * stride * 0.78 - 0.28, 0, 0.11],
				torso: [0.2 + 0.025 * c2, -s * 0.075 * A, c * 0.018 * A],
				head: [-0.13, s * 0.035 * A, -c * 0.012 * A]
			},
			bob: (0.25 + flight * 0.75) * 1.05 * A,
			sway: s * 0.2 * A,
			lean: 0.025 * A, roll: 0, crouch: 0,
			cape: 0.52 + Math.sin(t * 2) * 0.12 * A
		};
	}

	if (anim === "sneak") {
		const step = Math.sin(t) * 0.15 * A;
		return {
			pose: {
				legR: [-0.12 + step, 0, 0.025],
				legL: [-0.12 - step, 0, -0.025],
				armR: [-0.24 + Math.sin(t + 0.4) * 0.035, 0, -0.045],
				armL: [-0.24 - Math.sin(t + 0.4) * 0.035, 0, 0.045],
				torso: [0.34, Math.sin(t) * 0.025, 0],
				head: [-0.29, -Math.sin(t) * 0.018, 0]
			},
			bob: (0.5 + 0.5 * c2) * 0.16 * A,
			sway: s * 0.07 * A, lean: 0, roll: 0, crouch: 2.7,
			cape: 0.14
		};
	}

	if (anim === "jump") {
		const u = ((t % TAU) + TAU) % TAU / TAU;
		const anticipation = sstep(0.02, 0.18, u) * (1 - sstep(0.18, 0.29, u));
		const flight = sstep(0.31, 0.39, u) * (1 - sstep(0.66, 0.75, u));
		const landing = sstep(0.68, 0.76, u) * (1 - sstep(0.77, 0.94, u));
		const arc = flight * Math.sin(Math.PI * clamp01((u - 0.34) / 0.34));
		return {
			pose: {
				armR: [0.55 * anticipation - 1.75 * flight + 0.35 * landing, 0, -0.16 - 0.35 * flight],
				armL: [0.55 * anticipation - 1.75 * flight + 0.35 * landing, 0, 0.16 + 0.35 * flight],
				legR: [0.1 * anticipation - 0.42 * flight + 0.13 * landing, 0, 0.035],
				legL: [-0.1 * anticipation + 0.28 * flight + 0.13 * landing, 0, -0.035],
				torso: [0.2 * anticipation + 0.08 * flight + 0.14 * landing, 0, 0],
				head: [-0.16 * anticipation - 0.1 * flight - 0.07 * landing, 0, 0]
			},
			bob: arc * 7.2 * A,
			sway: 0, lean: 0.025 * flight, roll: 0,
			crouch: 2.4 * anticipation + 1.2 * landing,
			cape: 0.22 + arc * 0.52 * A
		};
	}

	if (anim === "swim") {
		const stroke = Math.sin(t * 1.7);
		return {
			pose: {
				armR: [stroke * 1.35 - 0.48, 0, -0.22],
				armL: [-stroke * 1.35 - 0.48, 0, 0.22],
				legR: [Math.sin(t * 2.2) * 0.32 * A, 0, 0.025],
				legL: [-Math.sin(t * 2.2) * 0.32 * A, 0, -0.025],
				torso: [0.04, 0, Math.sin(t * 0.8) * 0.07 * A],
				head: [-0.78, 0, -Math.sin(t * 0.8) * 0.045]
			},
			bob: 7.5 + Math.sin(t * 0.8) * 0.45,
			sway: Math.sin(t * 0.45) * 0.22,
			lean: 1.12, roll: Math.sin(t * 0.8) * 0.025, crouch: 0,
			cape: 0.16 + Math.sin(t * 1.7) * 0.08
		};
	}

	if (anim === "dance") {
		const sway = Math.sin(t * 0.85);
		const liftR = Math.max(0, Math.sin(t * 1.7));
		const liftL = Math.max(0, -Math.sin(t * 1.7));
		return {
			pose: {
				armR: [-1.05 - liftR * 0.65, 0, -0.25 - liftR * 0.42],
				armL: [-1.05 - liftL * 0.65, 0, 0.25 + liftL * 0.42],
				legR: [Math.sin(t * 1.7) * 0.12, 0, 0.07],
				legL: [-Math.sin(t * 1.7) * 0.12, 0, -0.07],
				torso: [0.035, sway * 0.19 * A, Math.sin(t * 1.7) * 0.09 * A],
				head: [0.05 * Math.sin(t * 1.7), sway * 0.1, Math.sin(t * 1.7) * 0.06]
			},
			bob: (0.5 + 0.5 * Math.cos(t * 3.4)) * 0.8 * A,
			sway: sway * 0.65 * A, lean: 0, roll: Math.sin(t * 1.7) * 0.035, crouch: 0,
			cape: 0.14 + Math.abs(Math.sin(t * 1.7)) * 0.16 * A
		};
	}

	if (anim === "wave") {
		const wave = Math.sin(t * 2.15);
		return {
			pose: {
				armR: [-0.18 + Math.sin(t * 2.15 + 0.4) * 0.06, 0.08, -2.12 + wave * 0.27],
				armL: [0.025, 0, 0.08],
				head: [0.015, -0.08 + wave * 0.018, 0.055],
				torso: [0.015, -0.045, 0.02],
				legR: [0.015, 0, 0.025], legL: [-0.015, 0, -0.025]
			},
			bob: Math.sin(t * 0.75) * 0.12,
			sway: 0.12, lean: 0, roll: 0.01, crouch: 0,
			cape: 0.1
		};
	}

	const breath = Math.sin(t * 0.72);
	const weight = Math.sin(t * 0.19);
	const micro = Math.sin(t * 0.43 + 1.2);
	return {
		pose: {
			head: [0.012 + breath * 0.009, micro * 0.035 + weight * 0.018, weight * 0.012],
			torso: [0.012 + breath * 0.014, weight * 0.018, -weight * 0.022],
			armR: [breath * 0.012, 0, -0.045 - breath * 0.012 - weight * 0.008],
			armL: [breath * 0.012, 0, 0.045 + breath * 0.012 - weight * 0.008],
			legR: [weight * 0.018, 0, 0.018 + weight * 0.012],
			legL: [-weight * 0.018, 0, -0.018 + weight * 0.012]
		},
		bob: breath * 0.11,
		sway: weight * 0.16, lean: 0, roll: -weight * 0.006, crouch: 0,
		cape: 0.08 + breath * 0.02
	};
}

function Ctl(props: {
	label: string; value: number; min: number; max: number; step: number;
	unit?: string; digits?: number; disabled?: boolean; onChange: (v: number) => void;
}) {
	const clamped = Math.min(props.max, Math.max(props.min, props.value));
	const pct = ((clamped - props.min) / (props.max - props.min)) * 100;
	const digits = props.digits ?? (Number.isInteger(props.step) ? 0 : 2);
	return (
		<label className={`s3d-ctl ${props.disabled ? "disabled" : ""}`}>
			<span className="s3d-ctl-head">
				<span>{props.label}</span>
				<b>{clamped.toFixed(digits)}{props.unit || ""}</b>
			</span>
			<input
				className="s3d-range" type="range"
				min={props.min} max={props.max} step={props.step} value={clamped}
				disabled={props.disabled}
				style={{ ["--p" as any]: `${pct}%` }}
				onChange={e => props.onChange(Number(e.target.value))}
			/>
		</label>
	);
}
function Toggle({ icon, label, on, onClick }: { icon: ReactNode; label: string; on: boolean; onClick: () => void }) {
	return (
		<button type="button" className={`s3d-toggle ${on ? "on" : ""}`} onClick={onClick} title={label} aria-pressed={on}>
			{icon}<span>{label}</span><i />
		</button>
	);
}
function Sec({ icon, title, right, children }: { icon: ReactNode; title: string; right?: ReactNode; children: ReactNode }) {
	return (
		<section className="s3d-section">
			<div className="s3d-sec-title-row">
				<div className="s3d-sec-title">{icon}{title}</div>
				{right}
			</div>
			{children}
		</section>
	);
}

export default function Skin3DPreview({ skinUrl, capeUrl, model = "classic", username, onNotify }: {
	skinUrl?: string; capeUrl?: string; model?: "classic" | "slim"; username?: string; onNotify?: (msg: string) => void;
}) {
	const { t, locale } = useI18n();
	const shellRef = useRef<HTMLDivElement | null>(null);
	const stageRef = useRef<HTMLDivElement | null>(null);
	const importRef = useRef<HTMLInputElement | null>(null);
	const worldRef = useRef<World | null>(null);
	const loaderRef = useRef<THREE.TextureLoader | null>(null);
	const camAzRef = useRef(DEFAULT_CAM_AZ);
	const lastCamSync = useRef(0);
	const lastPoseSync = useRef(0);
	const nameTagRef = useRef<HTMLDivElement | null>(null);
	const [boot] = useState(() => readPersisted());
	const [state, setState] = useState<StudioState>(() => boot?.state ?? DEFAULT_STATE);
	const stateRef = useRef(state);
	stateRef.current = state;
	const poseRad = useRef<Pose>(fromDeg(state.pose));
	if (boot) camAzRef.current = boot.camAz;
	const [slots, setSlots] = useState<PoseSlot[]>(() => readSlots());
	const [slotName, setSlotName] = useState("");
	const [failed, setFailed] = useState(false);
	const [restartKey, setRestartKey] = useState(0);
	const [skinLoading, setSkinLoading] = useState(true);
	const [full, setFull] = useState(false);
	const [layout, setLayout] = useState<"wide" | "narrow">("wide");
	const [, setFps] = useState(60);
	const patch = useCallback((p: Partial<StudioState>) => setState(s => ({ ...s, ...p })), []);
	const persistNow = useCallback(() => {
		try { localStorage.setItem(LS_STATE, JSON.stringify({ state: stateRef.current, camAz: camAzRef.current })); } catch {}
	}, []);

	useEffect(() => {
		const timer = window.setTimeout(persistNow, 350);
		return () => window.clearTimeout(timer);
	}, [state, persistNow]);

	useEffect(() => {
		if (!full) return;
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); setFull(false); }
		};
		window.addEventListener("keydown", onKey, true);
		return () => window.removeEventListener("keydown", onKey, true);
	}, [full]);

	useEffect(() => {
		const el = shellRef.current;
		if (!el) return;
		const ro = new ResizeObserver(entries => {
			const w = entries[0]?.contentRect.width ?? el.clientWidth;
			setLayout(w >= 720 ? "wide" : "narrow");
		});
		ro.observe(el);
		return () => ro.disconnect();
	}, []);

	useEffect(() => {
		const stage = stageRef.current;
		if (!stage) return;
		const stageEl = stage;
		let renderer: THREE.WebGLRenderer;
		try {
			renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, preserveDrawingBuffer: true, powerPreference: "high-performance" });
		} catch {
			setFailed(true);
			return;
		}
		const init = stateRef.current;
		renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, QUALITY_DPR[init.quality]));
		renderer.setClearColor(0x000000, 0);
		renderer.toneMapping = THREE.ACESFilmicToneMapping;
		renderer.toneMappingExposure = init.exposure;
		renderer.outputColorSpace = THREE.SRGBColorSpace;
		renderer.domElement.className = "s3d-canvas";
		stage.appendChild(renderer.domElement);

		const scene = new THREE.Scene();
		scene.fog = new THREE.FogExp2(0x070a15, init.fog * 0.016);
		const camera = new THREE.PerspectiveCamera(init.fov, 1, 0.1, 600);
		const target = new THREE.Vector3(0, 18, 0);
		const placeCamera = (dist: number, elev: number, azDeg: number) => {
			const polar = (90 - elev) * RAD;
			const az = azDeg * RAD;
			camera.position.set(
				target.x + dist * Math.sin(polar) * Math.cos(az),
				target.y + dist * Math.cos(polar),
				target.z + dist * Math.sin(polar) * Math.sin(az)
			);
		};
		placeCamera(init.distance, init.elevation, camAzRef.current);
		const controls = new OrbitControls(camera, renderer.domElement);
		controls.target.copy(target);
		controls.enableDamping = true;
		controls.dampingFactor = 0.075;
		controls.enablePan = false;
		controls.minDistance = 26;
		controls.maxDistance = 130;
		controls.minPolarAngle = 0.12;
		controls.maxPolarAngle = Math.PI * 0.53;
		controls.rotateSpeed = 0.85;
		controls.zoomSpeed = 0.9;
		controls.autoRotateSpeed = 1;
		controls.update();

		const hemi = new THREE.HemisphereLight(0x33406e, 0x0a0c16, 0.9);
		const key = new THREE.DirectionalLight(0xffd9b0, 2.4);
		const rim = new THREE.DirectionalLight(0x3d7bff, 2.8);
		const fill = new THREE.PointLight(0xff2e4e, 55, 160, 1.8);
		scene.add(hemi, key, rim, fill);

		const backdropMat = new THREE.MeshBasicMaterial({ map: skyTexture(THEMES[init.theme]), side: THREE.BackSide, fog: false, depthWrite: false });
		const backdrop = new THREE.Mesh(new THREE.SphereGeometry(260, 32, 20), backdropMat);
		scene.add(backdrop);

		const pedGeo = new THREE.CylinderGeometry(15.5, 16.5, 2.2, 6);
		const pedMat = new THREE.MeshStandardMaterial({ color: 0x111a38, metalness: 0.62, roughness: 0.34, emissive: new THREE.Color(THEMES[init.theme].a), emissiveIntensity: 0.08 });
		const pedestal = new THREE.Mesh(pedGeo, pedMat);
		pedestal.position.y = -1.1;
		pedestal.rotation.y = Math.PI / 6;
		scene.add(pedestal);
		const edgeMat = new THREE.LineBasicMaterial({ color: 0x2e7cf6, transparent: true, opacity: 0.85 });
		const edges = new THREE.LineSegments(new THREE.EdgesGeometry(pedGeo), edgeMat);
		edges.position.copy(pedestal.position);
		edges.rotation.copy(pedestal.rotation);
		scene.add(edges);

		const ringMats: THREE.LineBasicMaterial[] = [];
		const rings: THREE.LineLoop[] = [];
		[21, 28].forEach((r, i) => {
			const m = new THREE.LineBasicMaterial({ color: i === 0 ? 0x2e7cf6 : 0xff2e4e, transparent: true, opacity: 0.35 });
			const loop = new THREE.LineLoop(new THREE.BufferGeometry().setFromPoints(hexPoints(r)), m);
			loop.position.y = 0.12 + i * 0.06;
			scene.add(loop);
			rings.push(loop); ringMats.push(m);
		});

		const gridTex = gridTexture();
		const gridMesh = new THREE.Mesh(
			new THREE.CircleGeometry(74, 72),
			new THREE.MeshBasicMaterial({ map: gridTex, transparent: true, opacity: 0.55, depthWrite: false, blending: THREE.AdditiveBlending, color: new THREE.Color(THEMES[init.theme].a) })
		);
		gridMesh.rotation.x = -Math.PI / 2;
		gridMesh.position.y = 0.02;
		scene.add(gridMesh);

		const glowTex = radialTexture("rgba(255,255,255,0.9)", "rgba(255,255,255,0)");
		const pool = new THREE.Mesh(
			new THREE.PlaneGeometry(48, 48),
			new THREE.MeshBasicMaterial({ map: glowTex, color: new THREE.Color(THEMES[init.theme].a), transparent: true, opacity: 0.28, blending: THREE.AdditiveBlending, depthWrite: false })
		);
		pool.rotation.x = -Math.PI / 2;
		pool.position.y = 0.05;
		scene.add(pool);

		const sprites: THREE.Sprite[] = [];
		[{ pos: [-20, 30, -20], scale: 38, color: 0x2e7cf6 }, { pos: [20, 12, -16], scale: 26, color: 0xff2e4e }].forEach(cfg => {
			const sp = new THREE.Sprite(new THREE.SpriteMaterial({ map: glowTex, color: cfg.color, transparent: true, opacity: 0.3, blending: THREE.AdditiveBlending, depthWrite: false, fog: false }));
			sp.position.set(cfg.pos[0], cfg.pos[1], cfg.pos[2]);
			sp.scale.set(cfg.scale, cfg.scale, 1);
			scene.add(sp);
			sprites.push(sp);
		});

		const shadowTex = radialTexture("rgba(0,0,0,0.85)", "rgba(0,0,0,0)");
		const shadow = new THREE.Mesh(
			new THREE.PlaneGeometry(1, 1),
			new THREE.MeshBasicMaterial({ map: shadowTex, transparent: true, opacity: 0.5, depthWrite: false })
		);
		shadow.rotation.x = -Math.PI / 2;
		shadow.position.y = 0.08;
		shadow.scale.set(18, 18, 1);
		scene.add(shadow);

		const rayTex = rayTexture();
		const rayGeo = new THREE.PlaneGeometry(16, 96);
		const rayGroup = new THREE.Group();
		const rayMats: THREE.MeshBasicMaterial[] = [];
		for (let i = 0; i < 5; i++) {
			const m = new THREE.MeshBasicMaterial({ map: rayTex, transparent: true, opacity: 0.1, depthWrite: false, side: THREE.DoubleSide, blending: THREE.AdditiveBlending, fog: false, color: new THREE.Color(i % 2 ? THEMES[init.theme].b : THEMES[init.theme].a) });
			const mesh = new THREE.Mesh(rayGeo, m);
			mesh.position.set(0, 42, 0);
			mesh.rotation.set(0.22, (i / 5) * Math.PI * 2, 0.16);
			rayGroup.add(mesh);
			rayMats.push(m);
		}
		rayGroup.rotation.z = 0.18;
		scene.add(rayGroup);

		const dotTex = radialTexture("rgba(255,255,255,1)", "rgba(255,255,255,0)");
		const pointBase = new Float32Array(MAX_PARTICLES * 3);
		const pointPos = new Float32Array(MAX_PARTICLES * 3);
		const pointSeed = new Float32Array(MAX_PARTICLES);
		for (let i = 0; i < MAX_PARTICLES; i++) {
			const a = Math.random() * Math.PI * 2;
			const r = 10 + Math.random() * 46;
			const x = Math.cos(a) * r, z = Math.sin(a) * r, y = Math.random() * 72;
			pointBase[i * 3] = x; pointBase[i * 3 + 1] = y; pointBase[i * 3 + 2] = z;
			pointPos[i * 3] = x; pointPos[i * 3 + 1] = y; pointPos[i * 3 + 2] = z;
			pointSeed[i] = Math.random();
		}
		const pointGeo = new THREE.BufferGeometry();
		pointGeo.setAttribute("position", new THREE.BufferAttribute(pointPos, 3));
		pointGeo.setDrawRange(0, init.particles);
		const pointMat = new THREE.PointsMaterial({ size: 0.85, map: dotTex, transparent: true, opacity: 0.7, depthWrite: false, blending: THREE.AdditiveBlending, sizeAttenuation: true, color: new THREE.Color(THEMES[init.theme].a) });
		const points = new THREE.Points(pointGeo, pointMat);
		points.frustumCulled = false;
		scene.add(points);

		const root = new THREE.Group();
		scene.add(root);

		const world: World = {
			renderer, scene, camera, controls, root, char: null, rootY: 0,
			lights: { key, rim, fill, hemi },
			backdropMat, pedMat, edgeMat, gridMesh, pool, shadow, rings, ringMats, sprites,
			rayGroup, rayMats, points, pointMat, pointPos, pointBase, pointSeed,
			ray: new THREE.Raycaster(), drag: null, down: null, hover: null,
			animT: 0, raf: 0, disposed: false,
			vel: zeroVel(),
			rootSpring: { y: { v: 0 }, x: { v: 0 }, rx: { v: 0 }, rz: { v: 0 }, c: { v: 0 }, cape: { v: 0 } },
			rootX: 0, rootRX: 0, rootRZ: 0, crouch: 0, capeAngle: 0.08,
			rate: ANIM_RATE[init.anim] ?? 1, timeScale: init.paused ? 0 : 1,
			emote: null, nextEmote: 9, lastEmote: -1,
			last: { theme: "", quality: init.quality, wire: init.wireframe, overlays: init.overlays, cape: init.cape, grid: init.grid, fov: init.fov, particles: init.particles }
		};
		worldRef.current = world;

		const applyTheme = (id: ThemeId) => {
			const th = THEMES[id];
			key.color.set(th.key); rim.color.set(th.rim); fill.color.set(th.fill); hemi.color.set(th.hemi);
			(scene.fog as THREE.FogExp2).color.set(th.fog);
			pedMat.color.set(th.floor); pedMat.emissive.set(th.a);
			edgeMat.color.set(th.a);
			ringMats[0].color.set(th.a); ringMats[1].color.set(th.b);
			(pool.material as THREE.MeshBasicMaterial).color.set(th.a);
			(gridMesh.material as THREE.MeshBasicMaterial).color.set(th.a);
			sprites[0].material.color.set(th.a);
			sprites[1].material.color.set(th.b);
			rayMats.forEach((m, i) => m.color.set(i % 2 ? th.b : th.a));
			pointMat.color.set(th.a);
			const next = skyTexture(th);
			const old = backdropMat.map;
			backdropMat.map = next;
			backdropMat.needsUpdate = true;
			old?.dispose();
			if (world.char) world.char.mats.forEach(m => m.emissive.set(th.a));
		};
		applyTheme(init.theme);
		world.last.theme = init.theme;

		const ambientMode = () => {
			const attr = document.querySelector(".app-shell")?.getAttribute("data-anim");
			return attr === "off" ? "off" : attr === "minimal" ? "minimal" : "full";
		};
		const resize = () => {
			const w = stage.clientWidth, h = stage.clientHeight;
			if (w < 2 || h < 2) return;
			renderer.setSize(w, h, false);
			camera.aspect = w / h;
			camera.updateProjectionMatrix();
		};
		const ro = new ResizeObserver(resize);
		ro.observe(stage);
		resize();

		const canvas = renderer.domElement;
		const ndc = new THREE.Vector2();
		const tagV = new THREE.Vector3();
		const boneAt = (e: { clientX: number; clientY: number }): BoneId | null => {
			if (!world.char) return null;
			const rect = canvas.getBoundingClientRect();
			if (!rect.width || !rect.height) return null;
			ndc.set(((e.clientX - rect.left) / rect.width) * 2 - 1, -((e.clientY - rect.top) / rect.height) * 2 + 1);
			world.ray.setFromCamera(ndc, camera);
			const hits = world.ray.intersectObjects(world.char.meshes, false);
			return hits.length ? (hits[0].object.userData.boneId as BoneId) : null;
		};
		const syncPose = (force = false) => {
			const now = performance.now();
			if (!force && now - lastPoseSync.current < 90) return;
			lastPoseSync.current = now;
			setState(s => ({ ...s, pose: toDeg(poseRad.current) }));
		};
		const onDown = (e: PointerEvent) => {
			if (e.button !== 0) return;
			const bone = stateRef.current.anim === "pose" ? boneAt(e) : null;
			world.down = { x: e.clientX, y: e.clientY, bone };
			if (stateRef.current.anim !== "pose" || !bone) return;
			controls.enabled = false;
			world.drag = { bone, x: e.clientX, y: e.clientY, pointerId: e.pointerId };
			setState(s => ({ ...s, selected: bone }));
			try { canvas.setPointerCapture(e.pointerId); } catch {}
			canvas.style.cursor = "grabbing";
			e.preventDefault();
			e.stopPropagation();
		};
		const onMove = (e: PointerEvent) => {
			if (world.drag) {
				const dx = e.clientX - world.drag.x, dy = e.clientY - world.drag.y;
				world.drag.x = e.clientX; world.drag.y = e.clientY;
				const bone = world.drag.bone;
				const p = poseRad.current[bone];
				const k = 0.011;
				if (e.shiftKey) {
					if (bone === "head" || bone === "torso") p[2] += dx * k; else p[1] += dx * k;
				} else {
					p[0] += dy * k;
					if (bone === "head" || bone === "torso") p[1] += dx * k; else p[2] += dx * k;
				}
				p[0] = wrapRad(p[0]); p[1] = wrapRad(p[1]); p[2] = wrapRad(p[2]);
				world.char?.bones[bone].pivot.rotation.set(p[0], p[1], p[2]);
				syncPose();
				return;
			}
			if (stateRef.current.anim === "pose") {
				const bone = boneAt(e);
				if (bone !== world.hover) world.hover = bone;
				canvas.style.cursor = bone ? "grab" : "default";
			} else if (world.hover !== null) {
				world.hover = null;
				canvas.style.cursor = "default";
			}
		};
		const onUp = (e: PointerEvent) => {
			const down = world.down;
			world.down = null;
			if (world.drag) {
				try { canvas.releasePointerCapture(world.drag.pointerId); } catch {}
				world.drag = null;
				controls.enabled = true;
				canvas.style.cursor = "default";
				syncPose(true);
				e.preventDefault();
				return;
			}
			if (down && down.bone === null && Math.hypot(e.clientX - down.x, e.clientY - down.y) < 5) {
				setState(s => ({ ...s, selected: null }));
			}
		};
		const onDbl = (e: MouseEvent) => {
			if (stateRef.current.anim !== "pose") return;
			const bone = boneAt(e);
			if (!bone) return;
			poseRad.current[bone] = [0, 0, 0];
			syncPose(true);
		};
		const onCtx = (e: Event) => e.preventDefault();
		const onLost = (e: Event) => { e.preventDefault(); setFailed(true); };
		const syncCam = (force = false) => {
			const now = performance.now();
			if (!force && now - lastCamSync.current < 140) return;
			lastCamSync.current = now;
			const off = camera.position.clone().sub(controls.target);
			const dist = off.length();
			const elev = Math.asin(THREE.MathUtils.clamp(off.y / (dist || 1), -1, 1)) * DEG;
			camAzRef.current = Math.atan2(off.z, off.x) * DEG;
			setState(s => {
				if (Math.abs(s.distance - dist) < 0.35 && Math.abs(s.elevation - elev) < 0.35) return s;
				return { ...s, distance: Math.round(dist * 10) / 10, elevation: Math.round(elev * 10) / 10 };
			});
		};
		const onControlsEnd = () => { syncCam(true); persistNow(); };
		canvas.addEventListener("pointerdown", onDown, true);
		canvas.addEventListener("pointermove", onMove);
		canvas.addEventListener("pointerup", onUp);
		canvas.addEventListener("pointercancel", onUp);
		canvas.addEventListener("dblclick", onDbl);
		canvas.addEventListener("contextmenu", onCtx);
		canvas.addEventListener("webglcontextlost", onLost);
		controls.addEventListener("end", onControlsEnd);

		let running = false;
		let visible = true;
		let onScreen = true;
		let prev = performance.now();
		let fpsEma = 60;
		let fpsPush = 0;
		const rateVel = { v: 0 }, tsVel = { v: 0 };
		const stop = () => { if (running) { cancelAnimationFrame(world.raf); running = false; } };
		const start = () => {
			if (running || world.disposed || !visible || !onScreen) return;
			running = true;
			prev = performance.now();
			world.raf = requestAnimationFrame(loop);
		};
		function loop(now: number) {
			if (world.disposed) { running = false; return; }
			world.raf = requestAnimationFrame(loop);
			const dt = Math.max(0.001, Math.min(0.05, (now - prev) / 1000));
			prev = now;
			const s = stateRef.current;
			const amb = ambientMode();
			const ambientOn = amb === "full";
			const tm = now / 1000;
			if (s.theme !== world.last.theme) { applyTheme(s.theme); world.last.theme = s.theme; }
			if (s.quality !== world.last.quality) {
				renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, QUALITY_DPR[s.quality]));
				resize();
				world.last.quality = s.quality;
			}
			if (s.fov !== world.last.fov) {
				camera.fov = s.fov;
				camera.updateProjectionMatrix();
				world.last.fov = s.fov;
			}
			const az = s.lightAngle * RAD;
			key.position.set(Math.cos(az) * 40, 48, Math.sin(az) * 40);
			rim.position.set(Math.cos(az + 2.6) * 46, 28, Math.sin(az + 2.6) * 46);
			fill.position.set(Math.cos(az + 4.1) * 28, 10, Math.sin(az + 4.1) * 28);
			key.intensity = 2.4 * s.keyLight;
			rim.intensity = 2.8 * s.rimLight;
			fill.intensity = 52 * s.keyLight;
			hemi.intensity = 0.85 * Math.max(0.25, s.keyLight);
			renderer.toneMappingExposure = s.exposure;
			(scene.fog as THREE.FogExp2).density = s.fog * 0.016;
			controls.autoRotate = s.autoOrbit && ambientOn;
			controls.autoRotateSpeed = s.orbitSpeed * 1.7;
			controls.update();
			if (controls.autoRotate || world.drag === null) syncCam();
			const g = s.glow;
			sprites.forEach((sp, i) => {
				sp.material.opacity = 0.3 * g;
				const base = i === 0 ? 38 : 26;
				const sc = ambientOn ? base * (1 + 0.05 * Math.sin(tm * 0.8 + i * 2)) : base;
				sp.scale.set(sc, sc, 1);
			});
			(pool.material as THREE.MeshBasicMaterial).opacity = 0.28 * g;
			ringMats.forEach(m => { m.opacity = 0.35 * Math.min(g, 1.4); });
			edgeMat.opacity = 0.85 * Math.min(g, 1.2);
			pedMat.emissiveIntensity = 0.08 * g;
			if (ambientOn) {
				rings[0].rotation.y += dt * 0.15;
				rings[1].rotation.y -= dt * 0.1;
				rayGroup.rotation.y += dt * 0.045;
				backdrop.rotation.y += dt * 0.006;
			}
			rayGroup.visible = s.rays > 0.01;
			rayMats.forEach((m, i) => { m.opacity = s.rays * (i % 2 ? 0.075 : 0.11) * (0.7 + g * 0.4); });
			if (s.grid !== world.last.grid) { gridMesh.visible = s.grid; world.last.grid = s.grid; }
			(gridMesh.material as THREE.MeshBasicMaterial).opacity = 0.55 * Math.min(1.2, 0.4 + g);
			const count = Math.max(0, Math.min(MAX_PARTICLES, Math.round(s.particles)));
			if (count !== world.last.particles) { pointGeo.setDrawRange(0, count); world.last.particles = count; }
			points.visible = count > 0;
			pointMat.opacity = 0.7 * Math.min(1.3, 0.35 + g);
			if (count > 0 && amb !== "off") {
				const rate = amb === "minimal" ? 0.4 : 1;
				for (let i = 0; i < count; i++) {
					const i3 = i * 3;
					const sd = pointSeed[i];
					pointPos[i3 + 1] += dt * (1.6 + sd * 4.2) * rate;
					if (pointPos[i3 + 1] > 74) pointPos[i3 + 1] = -2;
					pointPos[i3] = pointBase[i3] + Math.sin(tm * 0.4 + sd * 6.28) * 1.7;
					pointPos[i3 + 2] = pointBase[i3 + 2] + Math.cos(tm * 0.33 + sd * 6.28) * 1.7;
				}
				(pointGeo.attributes.position as THREE.BufferAttribute).needsUpdate = true;
			}
			const char = world.char;
			if (char) {
				if (s.wireframe !== world.last.wire) {
					char.mats.forEach(m => { m.wireframe = s.wireframe; });
					world.last.wire = s.wireframe;
				}
				if (s.overlays !== world.last.overlays) {
					char.overlayMeshes.forEach(m => { m.visible = s.overlays; });
					world.last.overlays = s.overlays;
				}
				if (s.cape !== world.last.cape) {
					char.capeMeshes.forEach(m => { m.visible = s.cape; });
					world.last.cape = s.cape;
				}
				world.rate = damp(world.rate, ANIM_RATE[s.anim] ?? 1, rateVel, 0.25, dt);
				world.timeScale = damp(world.timeScale, s.paused ? 0 : 1, tsVel, 0.22, dt);
				if (s.anim !== "pose") world.animT += dt * world.rate * s.speed * world.timeScale;

				let frame: AnimFrame;
				if (s.anim === "pose") {
					frame = {
						pose: poseRad.current,
						bob: 0, sway: 0, lean: 0, roll: 0, crouch: 0,
						cape: 0.12 + Math.max(0, poseRad.current.torso[0]) * 0.35
					};
				} else {
					frame = animTargets(s.anim, world.animT, s.amplitude);
					if (s.anim === "idle") {
						const at = world.animT;
						if (!world.emote && at >= world.nextEmote) {
							let idx = Math.floor(Math.random() * EMOTE_DEFS.length);
							if (idx === world.lastEmote) idx = (idx + 1) % EMOTE_DEFS.length;
							const d = EMOTE_DEFS[idx];
							world.emote = { idx, start: at, total: d.attack + d.hold + d.release };
							world.lastEmote = idx;
						}
						if (world.emote) {
							const d = EMOTE_DEFS[world.emote.idx];
							const age = at - world.emote.start;
							if (age >= world.emote.total) {
								world.emote = null;
								world.nextEmote = at + 9 + Math.random() * 7;
							} else {
								const env = 0.42 * sstep(0, d.attack, age) * (1 - sstep(d.attack + d.hold, world.emote.total, age));
								const blended = zeroPose();
								BONE_IDS.forEach(b => {
									blended[b] = [0, 1, 2].map(i => frame.pose[b][i] + (d.pose[b][i] - frame.pose[b][i]) * env) as Vec3;
								});
								d.wiggle?.(blended, at, env);
								frame = { ...frame, pose: blended };
							}
						}
					} else if (world.emote) {
						world.emote = null;
						world.nextEmote = world.animT + 2.5;
					}
					if (s.anim === "idle" || s.anim === "wave") {
						const camAz = Math.atan2(camera.position.z - controls.target.z, camera.position.x - controls.target.x);
						const yaw = wrapRad(Math.PI / 2 - camAz);
						frame.pose.head[1] += THREE.MathUtils.clamp(yaw, -0.45, 0.45) * 0.18 * (1 - sstep(0.6, 1.5, Math.abs(yaw)));
					}
				}
				const dragging = world.drag?.bone ?? null;
				BONE_IDS.forEach(b => {
					const r = char.bones[b].pivot.rotation;
					const p = frame.pose[b];
					const v = world.vel[b];
					const st = SPRING_TIME[b];
					if (s.anim === "pose" && b === dragging) {
						r.set(p[0], p[1], p[2]);
						v.x.v = 0; v.y.v = 0; v.z.v = 0;
						return;
					}
					r.x = wrapRad(dampAngle(r.x, p[0], v.x, st, dt));
					r.y = wrapRad(dampAngle(r.y, p[1], v.y, st, dt));
					r.z = wrapRad(dampAngle(r.z, p[2], v.z, st, dt));
				});
				world.rootY = damp(world.rootY, frame.bob, world.rootSpring.y, s.anim === "jump" ? 0.09 : 0.13, dt);
				world.rootX = damp(world.rootX, frame.sway, world.rootSpring.x, 0.18, dt);
				world.rootRX = damp(world.rootRX, frame.lean, world.rootSpring.rx, 0.32, dt);
				world.rootRZ = damp(world.rootRZ, frame.roll, world.rootSpring.rz, 0.25, dt);
				world.crouch = damp(world.crouch, frame.crouch, world.rootSpring.c, 0.16, dt);
				world.capeAngle = damp(world.capeAngle, frame.cape, world.rootSpring.cape, 0.14, dt);
				char.bones.torso.pivot.position.y = 12 - world.crouch;
				if (char.capePivot) {
					char.capePivot.rotation.x = world.capeAngle;
				}
				const pulse = ambientOn ? 0.07 * Math.sin(tm * 5) : 0;
				BONE_IDS.forEach(b => {
					const tgt = b === s.selected ? 0.24 + pulse : b === world.hover ? 0.12 : 0;
					char.bones[b].mats.forEach(m => {
						m.emissiveIntensity += (tgt - m.emissiveIntensity) * (1 - Math.exp(-dt * 12));
					});
				});
			}
			world.root.position.set(world.rootX, world.rootY, 0);
			world.root.rotation.x = world.rootRX;
			world.root.rotation.z = world.rootRZ;
			const shScale = 18 / (1 + Math.max(0, world.rootY) * 0.05);
			shadow.scale.set(shScale, shScale, 1);
			shadow.position.x = world.rootX * 0.8;
			(shadow.material as THREE.MeshBasicMaterial).opacity = 0.5 / (1 + Math.max(0, world.rootY) * 0.09);
			const tag = nameTagRef.current;
			if (tag) {
				if (char) {
					char.bones.head.pivot.getWorldPosition(tagV);
					tagV.y += 12;
					const dist = camera.position.distanceTo(tagV);
					tagV.project(camera);
					const w = stageEl.clientWidth, h = stageEl.clientHeight;
					const x = (tagV.x * 0.5 + 0.5) * w;
					const y = (-tagV.y * 0.5 + 0.5) * h;
					const sc = Math.min(1.5, Math.max(0.55, 60 / Math.max(1, dist)));
					tag.style.opacity = tagV.z < 1 ? "1" : "0";
					tag.style.transform = `translate(${x}px, ${y}px) translate(-50%, -100%) scale(${sc})`;
				} else {
					tag.style.opacity = "0";
				}
			}
			renderer.render(scene, camera);
			fpsEma = fpsEma * 0.9 + (1 / dt) * 0.1;
			if (now - fpsPush > 600) { fpsPush = now; setFps(Math.round(fpsEma)); }
		}
		const onVisibility = () => {
			visible = !document.hidden;
			if (visible) start(); else stop();
		};
		const io = new IntersectionObserver(entries => {
			onScreen = entries.some(e => e.isIntersecting);
			if (onScreen) start(); else stop();
		}, { threshold: 0.01 });
		io.observe(stage);
		document.addEventListener("visibilitychange", onVisibility);
		const onUnload = () => persistNow();
		window.addEventListener("beforeunload", onUnload);
		start();

		return () => {
			persistNow();
			world.disposed = true;
			stop();
			ro.disconnect();
			io.disconnect();
			canvas.removeEventListener("pointerdown", onDown, true);
			canvas.removeEventListener("pointermove", onMove);
			canvas.removeEventListener("pointerup", onUp);
			canvas.removeEventListener("pointercancel", onUp);
			canvas.removeEventListener("dblclick", onDbl);
			canvas.removeEventListener("contextmenu", onCtx);
			canvas.removeEventListener("webglcontextlost", onLost);
			controls.removeEventListener("end", onControlsEnd);
			document.removeEventListener("visibilitychange", onVisibility);
			window.removeEventListener("beforeunload", onUnload);
			controls.dispose();
			if (world.char) disposeChar(world.char);
			scene.traverse(o => {
				const m = o as THREE.Mesh;
				if (m.geometry) m.geometry.dispose();
				const mat = (m as any).material as THREE.Material | THREE.Material[] | undefined;
				if (Array.isArray(mat)) mat.forEach(x => x.dispose());
				else if (mat) mat.dispose();
			});
			backdropMat.map?.dispose();
			gridTex.dispose(); rayTex.dispose(); dotTex.dispose(); glowTex.dispose(); shadowTex.dispose();
			renderer.forceContextLoss();
			renderer.dispose();
			canvas.width = 0; canvas.height = 0;
			canvas.remove();
			world.char = null;
			loaderRef.current = null;
			worldRef.current = null;
		};
	}, [restartKey, persistNow]);

	useEffect(() => {
		const world = worldRef.current;
		if (!world || failed) return;
		let cancelled = false;
		setSkinLoading(true);
		const prepTex = (t: THREE.Texture) => {
			t.colorSpace = THREE.SRGBColorSpace;
			t.magFilter = THREE.NearestFilter;
			t.minFilter = THREE.NearestFilter;
			t.generateMipmaps = false;
			t.needsUpdate = true;
			return t;
		};
		const install = (tex: THREE.Texture, capeTex: THREE.Texture | null) => {
			if (cancelled || world.disposed) {
				tex.dispose();
				capeTex?.dispose();
				return;
			}
			prepTex(tex);
			if (capeTex) prepTex(capeTex);
			if (world.char) {
				world.root.remove(world.char.group);
				disposeChar(world.char);
			}
			const s = stateRef.current;
			const char = buildCharacter(tex, model === "slim", capeTex);
			BONE_IDS.forEach(b => { const v = world.vel[b]; v.x.v = 0; v.y.v = 0; v.z.v = 0; });
			const accent = THEMES[s.theme].a;
			char.mats.forEach(m => { m.wireframe = s.wireframe; m.emissive.set(accent); m.emissiveIntensity = 0; });
			char.overlayMeshes.forEach(m => { m.visible = s.overlays; });
			char.capeMeshes.forEach(m => { m.visible = s.cape; });
			world.last.wire = s.wireframe;
			world.last.overlays = s.overlays;
			world.last.cape = s.cape;
			world.root.add(char.group);
			world.char = char;
			setSkinLoading(false);
		};
		const fallbackUrl = model === "slim" ? OFFICIAL_ALEX_URL : OFFICIAL_STEVE_URL;
		const url = skinUrl || fallbackUrl;
		if (!loaderRef.current) loaderRef.current = new THREE.TextureLoader();
		loaderRef.current.setCrossOrigin("anonymous");
		(async () => {
			let tex: THREE.Texture;
			try {
				tex = await loaderRef.current!.loadAsync(url);
			} catch {
				try {
					tex = await loaderRef.current!.loadAsync(fallbackUrl);
				} catch {
					if (!cancelled) setSkinLoading(false);
					return;
				}
			}
			let capeTex: THREE.Texture | null = null;
			if (capeUrl) {
				try { capeTex = await loaderRef.current!.loadAsync(capeUrl); } catch { capeTex = null; }
			}
			install(tex, capeTex);
		})();
		return () => { cancelled = true; };
	}, [skinUrl, capeUrl, model, failed, restartKey]);

	const applyCamera = (distance: number, elevation: number, azDeg?: number) => {
		const w = worldRef.current;
		if (!w) return;
		const off = w.camera.position.clone().sub(w.controls.target);
		const az = azDeg !== undefined ? azDeg * RAD : Math.atan2(off.z, off.x);
		const polar = (90 - elevation) * RAD;
		w.camera.position.set(
			w.controls.target.x + distance * Math.sin(polar) * Math.cos(az),
			w.controls.target.y + distance * Math.cos(polar),
			w.controls.target.z + distance * Math.sin(polar) * Math.sin(az)
		);
		w.controls.update();
		camAzRef.current = az * DEG;
	};
	const setDistance = (d: number) => { patch({ distance: d }); applyCamera(d, stateRef.current.elevation); };
	const setElevation = (e: number) => { patch({ elevation: e }); applyCamera(stateRef.current.distance, e); };
	const capturePose = () => {
		const w = worldRef.current;
		if (!w?.char) return;
		BONE_IDS.forEach(b => {
			const r = w.char!.bones[b].pivot.rotation;
			poseRad.current[b] = [wrapRad(r.x), wrapRad(r.y), wrapRad(r.z)];
		});
		setState(s => ({ ...s, pose: toDeg(poseRad.current) }));
	};
	const switchAnim = (a: AnimId) => {
		if (a === "pose") capturePose();
		patch({ anim: a });
	};
	const setBoneAxis = (bone: BoneId, axis: 0 | 1 | 2, deg: number) => {
		poseRad.current[bone][axis] = wrapRad(deg * RAD);
		setState(s => {
			const pose = clonePose(s.pose);
			pose[bone][axis] = wrapDeg(deg);
			return { ...s, pose };
		});
	};
	const resetPose = () => {
		poseRad.current = zeroPose();
		setState(s => ({ ...s, pose: zeroPose() }));
	};
	const randomizePose = () => {
		const p = zeroPose();
		BONE_IDS.forEach(b => {
			const [mn, mx] = RANDOM_RANGE[b];
			p[b] = [0, 1, 2].map(i => wrapRad(mn[i] + Math.random() * (mx[i] - mn[i]))) as Vec3;
		});
		poseRad.current = p;
		setState(s => ({ ...s, anim: "pose", pose: toDeg(p) }));
	};
	const resetCamera = () => {
		patch({ distance: DEFAULT_STATE.distance, elevation: DEFAULT_STATE.elevation, fov: DEFAULT_STATE.fov });
		applyCamera(DEFAULT_STATE.distance, DEFAULT_STATE.elevation, DEFAULT_CAM_AZ);
		const w = worldRef.current;
		if (w) { w.controls.target.set(0, 18, 0); w.controls.update(); }
		persistNow();
	};
	const resetStudio = () => {
		poseRad.current = zeroPose();
		setState({ ...DEFAULT_STATE, pose: zeroPose() });
		applyCamera(DEFAULT_STATE.distance, DEFAULT_STATE.elevation, DEFAULT_CAM_AZ);
		onNotify?.(t("skin.studioReset"));
	};
	const exportPng = () => {
		const w = worldRef.current;
		if (!w) return;
		w.renderer.render(w.scene, w.camera);
		const a = document.createElement("a");
		a.href = w.renderer.domElement.toDataURL("image/png");
		a.download = `fractal-skin-${(username || "player").replace(/[^\w-]+/g, "_")}.png`;
		a.click();
		onNotify?.(t("skin.shotSaved"));
	};
	const exportJson = () => {
		const data = { app: "fractal-launcher", type: "skin-studio", version: 4, model, username: username || null, state: stateRef.current, camAz: camAzRef.current };
		const blob = new Blob([JSON.stringify(data, null, 2)], { type: "application/json" });
		const a = document.createElement("a");
		a.href = URL.createObjectURL(blob);
		a.download = "fractal-skin-studio.json";
		a.click();
		window.setTimeout(() => URL.revokeObjectURL(a.href), 2000);
		onNotify?.(t("skin.exported"));
	};
	const importJson = async (file: File) => {
		try {
			const parsed = JSON.parse(await file.text());
			if (parsed?.type !== "skin-studio") throw new Error("bad type");
			const next = sanitizeState(parsed.state);
			poseRad.current = fromDeg(next.pose);
			setState(next);
			const az = Number(parsed.camAz);
			applyCamera(next.distance, next.elevation, Number.isFinite(az) ? az : DEFAULT_CAM_AZ);
			onNotify?.(t("skin.imported"));
		} catch {
			onNotify?.(t("skin.importFailed"));
		}
	};
	const saveSlot = () => {
		const name = slotName.trim() || t("skin.posePlaceholder", { n: slots.length + 1 });
		const slot: PoseSlot = {
			id: `pose-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
			name, createdAt: Date.now(), state: { ...stateRef.current, pose: toDeg(poseRad.current) }, camAz: camAzRef.current
		};
		const next = [slot, ...slots].slice(0, 12);
		setSlots(next);
		writeSlots(next);
		setSlotName("");
	};
	const applySlot = (sl: PoseSlot) => {
		const next = sanitizeState(sl.state);
		poseRad.current = fromDeg(next.pose);
		setState(next);
		applyCamera(next.distance, next.elevation, sl.camAz);
	};
	const deleteSlot = (id: string) => {
		const next = slots.filter(s => s.id !== id);
		setSlots(next);
		writeSlots(next);
	};

	const ANIMS: { id: AnimId; icon: any; labelKey: string }[] = [
		{ id: "idle", icon: Wind, labelKey: "skin.anim.idle" },
		{ id: "walk", icon: Footprints, labelKey: "skin.anim.walk" },
		{ id: "run", icon: Zap, labelKey: "skin.anim.run" },
		{ id: "sneak", icon: ChevronsDown, labelKey: "skin.anim.sneak" },
		{ id: "jump", icon: ArrowUp, labelKey: "skin.anim.jump" },
		{ id: "swim", icon: Waves, labelKey: "skin.anim.swim" },
		{ id: "wave", icon: Hand, labelKey: "skin.anim.wave" },
		{ id: "dance", icon: Music, labelKey: "skin.anim.dance" },
		{ id: "pose", icon: Bone, labelKey: "skin.anim.pose" }
	];
	const animMeta = ANIMS.find(a => a.id === state.anim) || ANIMS[0];
	const selectedLabel = state.selected ? t(BONES.find(b => b.id === state.selected)!.labelKey) : "";
	const qualityLabel = t(`skin.quality.${state.quality}`).toUpperCase();

	if (failed) {
		return (
			<div className="s3d-shell" data-theme={state.theme} data-layout={layout} ref={shellRef}>
				<div className="s3d-fallback">
					<img src={skinUrl || (model === "slim" ? OFFICIAL_ALEX_URL : OFFICIAL_STEVE_URL)} alt={t("accounts.skin.title")} />
					<b>{t("skin.fallback.title")}</b>
					<span>{t("skin.fallback.text")}</span>
					<button type="button" className="s3d-retry" onClick={() => { setFailed(false); setRestartKey(k => k + 1); }}>
						<RefreshCw size={14} />{t("skin.fallback.retry")}
					</button>
				</div>
			</div>
		);
	}

	return (
		<div className={`s3d-shell ${full ? "is-full" : ""}`} data-theme={state.theme} data-layout={layout} ref={shellRef}>
			{full && <div className="s3d-full-scrim" onClick={() => setFull(false)} />}
			<div className="s3d-stage" ref={stageRef}>
				<div className="s3d-hud">
					<span className="s3d-badge">{skinLoading ? t("skin.loading") : t(animMeta.labelKey).toUpperCase()}</span>
				</div>
				<div className="s3d-nametag" ref={nameTagRef}>
					{username || (model === "slim" ? "Alex" : "Steve")}
				</div>
				<div className="s3d-stage-tools">
					<button type="button" className="s3d-stage-btn" title={t("skin.screenshot")} onClick={exportPng}><Camera size={15} /></button>
					<button type="button" className="s3d-stage-btn" title={full ? t("skin.collapse") : t("skin.expand")} onClick={() => setFull(v => !v)}>
						{full ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
					</button>
				</div>
				{skinLoading && <div className="s3d-loading"><div className="s3d-spinner" /><span>{t("skin.loadingHint")}</span></div>}
				<div className="s3d-hints">
					<span>{t("skin.hint.orbit")}</span>
					<span>{t("skin.hint.zoom")}</span>
					{state.anim === "pose" && <span className="hot">{t("skin.hint.pose")}</span>}
				</div>
				<div className="s3d-caption">
					<span><b>{username || (model === "slim" ? "Alex" : "Steve")}</b>{" · "}{model === "slim" ? "Slim (Alex)" : "Classic (Steve)"}</span>
					<span className="s3d-caption-sel">{state.anim === "pose" && selectedLabel ? selectedLabel : t("skin.stage")}</span>
				</div>
			</div>
			<div className="s3d-panel">
				<div className="s3d-actions">
					<button type="button" className="s3d-act-btn" title={t("skin.resetPose")} onClick={resetPose}><RotateCcw size={15} /></button>
					<button type="button" className="s3d-act-btn" title={t("skin.randomPose")} onClick={randomizePose}><Shuffle size={15} /></button>
					<button type="button" className="s3d-act-btn" title={t("skin.resetCamera")} onClick={resetCamera}><Crosshair size={15} /></button>
					<button type="button" className="s3d-act-btn" title={t("skin.exportJson")} onClick={exportJson}><FileJson size={15} /></button>
					<button type="button" className="s3d-act-btn" title={t("skin.importJson")} onClick={() => importRef.current?.click()}><Upload size={15} /></button>
					<button type="button" className="s3d-act-btn danger" title={t("skin.resetStudio")} onClick={resetStudio}><RefreshCw size={15} /></button>
					<input ref={importRef} type="file" accept="application/json,.json" style={{ display: "none" }}
						onChange={e => { const f = e.target.files?.[0]; if (f) void importJson(f); e.target.value = ""; }} />
				</div>
				<div className="s3d-modes">
					{ANIMS.map(a => (
						<button key={a.id} type="button" className={`s3d-mode-btn ${state.anim === a.id ? "active" : ""}`} onClick={() => switchAnim(a.id)} title={t(a.labelKey)}>
							<a.icon size={15} /><span>{t(a.labelKey)}</span>
						</button>
					))}
				</div>
				<div className="s3d-transport">
					<button type="button" className={`s3d-play ${state.paused ? "paused" : ""}`} disabled={state.anim === "pose"}
						onClick={() => patch({ paused: !state.paused })} title={state.paused ? t("skin.play") : t("skin.pause")}>
						{state.paused ? <Play size={15} /> : <Pause size={15} />}
					</button>
					<div className="s3d-transport-sliders">
						<Ctl label={t("skin.speed")} value={state.speed} min={0.1} max={3} step={0.05} unit="×" disabled={state.anim === "pose"} onChange={v => patch({ speed: v })} />
						<Ctl label={t("skin.amplitude")} value={state.amplitude} min={0.1} max={1.6} step={0.05} disabled={state.anim === "pose" || state.anim === "idle" || state.anim === "wave"} onChange={v => patch({ amplitude: v })} />
					</div>
				</div>
				<div className="s3d-panel-scroll">
					<Sec icon={<SlidersHorizontal size={13} />} title={t("skin.body")}
						right={state.selected ? (
							<button type="button" className="s3d-deselect" onClick={() => patch({ selected: null })} title={t("skin.deselectTitle")}>
								<X size={11} />{t("skin.deselect")}
							</button>
						) : undefined}>
						<div className="s3d-bones">
							{BONES.map(b => (
								<button key={b.id} type="button" className={`s3d-bone-chip ${state.selected === b.id ? "active" : ""}`}
									onClick={() => patch({ selected: state.selected === b.id ? null : b.id })}>
									{t(b.labelKey)}
								</button>
							))}
						</div>
						{state.anim === "pose" ? (
							state.selected ? (
								<>
									<Ctl label={t("skin.axisX", { bone: selectedLabel })} value={state.pose[state.selected][0]} min={-180} max={180} step={1} unit="°" onChange={v => setBoneAxis(state.selected!, 0, v)} />
									<Ctl label={t("skin.rotateY")} value={state.pose[state.selected][1]} min={-180} max={180} step={1} unit="°" onChange={v => setBoneAxis(state.selected!, 1, v)} />
									<Ctl label={t("skin.swingZ")} value={state.pose[state.selected][2]} min={-180} max={180} step={1} unit="°" onChange={v => setBoneAxis(state.selected!, 2, v)} />
								</>
							) : (
								<div className="s3d-note">{t("skin.noBone")}</div>
							)
						) : (
							<div className="s3d-note">
								{t("skin.animDriven") + " "}
								<button type="button" className="s3d-inline-link" onClick={() => switchAnim("pose")}>{t("skin.freezePose")}</button>
							</div>
						)}
						<div className="s3d-toggles">
							<Toggle icon={<Box size={12} />} label={t("skin.wireframe")} on={state.wireframe} onClick={() => patch({ wireframe: !state.wireframe })} />
							<Toggle icon={<Layers size={12} />} label={t("skin.overlays")} on={state.overlays} onClick={() => patch({ overlays: !state.overlays })} />
							{capeUrl && <Toggle icon={<Shield size={12} />} label={t("skin.cape")} on={state.cape} onClick={() => patch({ cape: !state.cape })} />}
						</div>
					</Sec>
					<Sec icon={<Aperture size={13} />} title={t("skin.camera")}>
						<div className="s3d-toggles">
							<Toggle icon={<RefreshCw size={12} />} label={t("skin.autoOrbit")} on={state.autoOrbit} onClick={() => patch({ autoOrbit: !state.autoOrbit })} />
							<Toggle icon={<LayoutGrid size={12} />} label={t("skin.grid")} on={state.grid} onClick={() => patch({ grid: !state.grid })} />
						</div>
						<Ctl label={t("skin.orbitSpeed")} value={state.orbitSpeed} min={0} max={3} step={0.05} unit="×" disabled={!state.autoOrbit} onChange={v => patch({ orbitSpeed: v })} />
						<Ctl label={t("skin.distance")} value={state.distance} min={26} max={130} step={1} onChange={setDistance} />
						<Ctl label={t("skin.elevation")} value={state.elevation} min={-5} max={78} step={1} unit="°" onChange={setElevation} />
						<Ctl label={t("skin.fov")} value={state.fov} min={20} max={70} step={1} unit="°" onChange={v => patch({ fov: v })} />
					</Sec>
					<Sec icon={<Sun size={13} />} title={t("skin.light")}>
						<label className="s3d-ctl">
							<span className="s3d-ctl-head"><span>{t("skin.lightRig")}</span></span>
							<select className="s3d-select" value={state.theme} onChange={e => patch({ theme: e.target.value as ThemeId })}>
								{(Object.keys(THEMES) as ThemeId[]).map(id => <option key={id} value={id}>{t(THEMES[id].labelKey)}</option>)}
							</select>
						</label>
						<Ctl label={t("skin.keyLight")} value={state.keyLight} min={0} max={2.5} step={0.05} unit="×" onChange={v => patch({ keyLight: v })} />
						<Ctl label={t("skin.rimLight")} value={state.rimLight} min={0} max={2.5} step={0.05} unit="×" onChange={v => patch({ rimLight: v })} />
						<Ctl label={t("skin.lightAngle")} value={state.lightAngle} min={0} max={360} step={1} unit="°" onChange={v => patch({ lightAngle: v })} />
						<Ctl label={t("skin.exposure")} value={state.exposure} min={0.4} max={2} step={0.05} unit="×" onChange={v => patch({ exposure: v })} />
					</Sec>
					<Sec icon={<Sparkles size={13} />} title={t("skin.atmosphere")}>
						<Ctl label={t("skin.glow")} value={state.glow} min={0} max={2} step={0.05} unit="×" onChange={v => patch({ glow: v })} />
						<Ctl label={t("skin.fog")} value={state.fog} min={0} max={1} step={0.02} onChange={v => patch({ fog: v })} />
						<Ctl label={t("skin.particles")} value={state.particles} min={0} max={MAX_PARTICLES} step={10} onChange={v => patch({ particles: Math.round(v) })} />
						<Ctl label={t("skin.rays")} value={state.rays} min={0} max={1.5} step={0.05} unit="×" onChange={v => patch({ rays: v })} />
						<label className="s3d-ctl">
							<span className="s3d-ctl-head"><span>{t("skin.quality")}</span><b>{qualityLabel}</b></span>
							<div className="s3d-seg">
								{(["eco", "balanced", "ultra"] as QualityId[]).map(q => (
									<button key={q} type="button" className={state.quality === q ? "active" : ""} onClick={() => patch({ quality: q })}>{t(`skin.quality.${q}`)}</button>
								))}
							</div>
						</label>
					</Sec>
					<Sec icon={<Bookmark size={13} />} title={t("skin.poses")}>
						<div className="s3d-slot-save">
							<input className="s3d-slot-input" value={slotName} maxLength={40} onChange={e => setSlotName(e.target.value)}
								onKeyDown={e => { if (e.key === "Enter") saveSlot(); }} placeholder={t("skin.posePlaceholder", { n: slots.length + 1 })} />
							<button type="button" className="s3d-slot-save-btn" onClick={saveSlot} title={t("skin.savePose")}><Save size={14} /></button>
						</div>
						{slots.length ? (
							<div className="s3d-slot-list">
								{slots.map(sl => (
									<div className="s3d-slot-row" key={sl.id}>
										<div className="s3d-slot-info">
											<b>{sl.name}</b>
											<span>{new Date(sl.createdAt).toLocaleDateString(locale)} · {sl.state.anim}</span>
										</div>
										<div className="s3d-slot-btns">
											<button type="button" className="s3d-slot-btn" title={t("skin.apply")} onClick={() => applySlot(sl)}><Check size={13} /></button>
											<button type="button" className="s3d-slot-btn danger" title={t("skin.delete")} onClick={() => deleteSlot(sl.id)}><Trash2 size={13} /></button>
										</div>
									</div>
								))}
							</div>
						) : (
							<div className="s3d-note">{t("skin.noPoses")}</div>
						)}
						<div className="s3d-autosave-note"><Check size={11} />{t("skin.autosave")}</div>
					</Sec>
					<div className="s3d-foot"><Gauge size={12} /><span>{t("skin.loop", { n: QUALITY_DPR[state.quality] })}</span></div>
				</div>
			</div>
		</div>
	);
}