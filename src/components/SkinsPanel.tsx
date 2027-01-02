import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
	Check, ChevronDown, ChevronUp, Download, MoveHorizontal, Pencil, Plus,
	RefreshCw, Save, Search, Sparkles, Trash2, Upload, X
} from "lucide-react";
import { useI18n } from "../i18n";
import type { AccountsState, UnifiedSkinInfo } from "../vite-env";

const Skin3DPreview = lazy(() => import("./Skin3DPreview"));

const MC = "https://assets.mcasset.cloud/1.21.4/assets/minecraft/textures/entity/player";
const DEFAULT_SKINS: SkinItem[] = [
	{ id: "def-steve", name: "Steve", model: "classic", url: `${MC}/wide/steve.png`, source: "default" },
	{ id: "def-alex", name: "Alex", model: "slim", url: `${MC}/slim/alex.png`, source: "default" },
	{ id: "def-ari", name: "Ari", model: "classic", url: `${MC}/wide/ari.png`, source: "default" },
	{ id: "def-efe", name: "Efe", model: "classic", url: `${MC}/wide/efe.png`, source: "default" },
	{ id: "def-kai", name: "Kai", model: "classic", url: `${MC}/wide/kai.png`, source: "default" },
	{ id: "def-makena", name: "Makena", model: "classic", url: `${MC}/wide/makena.png`, source: "default" },
	{ id: "def-noor", name: "Noor", model: "classic", url: `${MC}/wide/noor.png`, source: "default" },
	{ id: "def-sunny", name: "Sunny", model: "classic", url: `${MC}/wide/sunny.png`, source: "default" },
	{ id: "def-zuri", name: "Zuri", model: "classic", url: `${MC}/wide/zuri.png`, source: "default" }
];

type SkinItem = {
	id: string;
	name: string;
	model: "classic" | "slim";
	url: string;
	filePath?: string;
	rawUrl?: string;
	isActive?: boolean;
	source: "file" | "lookup" | "default" | "entry" | "history";
	addedAt?: number;
};

const GALLERY_KEY = "fl_skin_gallery_v2";
const wornKey = (id?: string) => `fl_skin_worn_${id || "default"}`;

function loadGallery(): SkinItem[] {
	try {
		const raw = localStorage.getItem(GALLERY_KEY);
		if (!raw) return [];
		const p = JSON.parse(raw);
		if (!Array.isArray(p)) return [];
		return p
			.filter((x: any) => x && typeof x.id === "string" && typeof x.dataUrl === "string" && x.source !== "entry" && x.source !== "default" && x.source !== "history")
			.map((x: any) => ({
				id: x.id, name: x.name || "Skin", model: x.model === "slim" ? "slim" : "classic",
				url: x.dataUrl, filePath: x.filePath, source: x.source, addedAt: x.addedAt || 0
			}));
	} catch { return []; }
}

function saveGallery(items: SkinItem[]) {
	const list = items
		.filter(x => x.source === "file" || x.source === "lookup")
		.slice(0, 24)
		.map(x => ({ ...x, dataUrl: x.url }));
	for (let limit = list.length; limit >= 0; limit--) {
		try {
			localStorage.setItem(GALLERY_KEY, JSON.stringify(list.slice(0, limit)));
			return;
		} catch {
			if (limit === 0) return;
		}
	}
}

function blobToDataUrl(b: Blob): Promise<string> {
	return new Promise((ok, err) => {
		const fr = new FileReader();
		fr.onload = () => ok(String(fr.result));
		fr.onerror = () => err(new Error("read failed"));
		fr.readAsDataURL(b);
	});
}

type BoneId = "head" | "torso" | "armL" | "armR" | "legL" | "legR";
type Pose = Record<BoneId, [number, number, number]>;
const zeroPose = (): Pose => ({ head: [0, 0, 0], torso: [0, 0, 0], armL: [0, 0, 0], armR: [0, 0, 0], legL: [0, 0, 0], legR: [0, 0, 0] });
const clonePose = (p: Pose): Pose => {
	const o = zeroPose();
	(Object.keys(o) as BoneId[]).forEach(b => { o[b] = [...p[b]] as [number, number, number]; });
	return o;
};
const POSES: Record<string, Pose> = {
	idle: { ...zeroPose(), armR: [0, 0, -0.06], armL: [0, 0, 0.06] },
	cross: { ...zeroPose(), armR: [-1.25, 0.35, 0.95], armL: [-1.25, -0.35, -0.95], head: [0.12, 0, 0] },
	wave: { ...zeroPose(), armR: [-0.2, 0, -2.35], head: [0, 0, 0.12] },
	hips: { ...zeroPose(), armR: [-0.5, 0, -0.55], armL: [-0.5, 0, 0.55] },
	lookL: { ...zeroPose(), head: [0, 0.7, 0], torso: [0, 0.15, 0] },
	lookR: { ...zeroPose(), head: [0, -0.7, 0], torso: [0, -0.15, 0] },
	stretch: { ...zeroPose(), armR: [-0.3, 0, -2.6], armL: [-0.3, 0, 2.6], head: [-0.25, 0, 0] },
	tilt: { ...zeroPose(), head: [0, 0, 0.35], armR: [0, 0, -0.1], armL: [0, 0, 0.1] },
	shrug: { ...zeroPose(), armR: [-0.15, 0, -0.95], armL: [-0.15, 0, 0.95], head: [0, 0, 0.14], torso: [0.05, 0, 0] },
	scratch: { ...zeroPose(), armR: [-2.55, 0.35, -0.55], head: [0.1, 0.15, 0.12] }
};
const EMOTES = ["cross", "wave", "hips", "lookL", "lookR", "stretch", "tilt", "shrug", "scratch"];
const poseFor = (id: string) => {
	let h = 0;
	for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
	return EMOTES[h % EMOTES.length];
};

const clamp01 = (x: number) => Math.min(1, Math.max(0, x));
const sstep = (a: number, b: number, x: number) => { const t = clamp01((x - a) / (b - a)); return t * t * (3 - 2 * t); };
const noise1 = (t: number, seed: number) =>
	(Math.sin(t + seed * 12.9) + 0.5 * Math.sin(t * 1.93 + seed * 7.7) + 0.25 * Math.sin(t * 3.71 + seed * 3.3)) / 1.75;
const wrapA = (r: number) => { let a = r; while (a > Math.PI) a -= Math.PI * 2; while (a < -Math.PI) a += Math.PI * 2; return a; };
const damp = (cur: number, target: number, vel: { v: number }, st: number, dt: number) => {
	const om = 2 / Math.max(0.0001, st), x = om * dt;
	const e = 1 / (1 + x + 0.48 * x * x + 0.235 * x * x * x);
	const ch = cur - target, tmp = (vel.v + om * ch) * dt;
	vel.v = (vel.v - om * tmp) * e;
	return target + (ch + tmp) * e;
};
const dampA = (cur: number, target: number, vel: { v: number }, st: number, dt: number) =>
	damp(cur, cur + wrapA(target - cur), vel, st, dt);
const EMOTE_ENV: Record<string, [number, number, number]> = {
	wave: [0.45, 1.6, 0.6], stretch: [0.9, 1.8, 0.9], scratch: [0.6, 1.6, 0.7], shrug: [0.4, 1.2, 0.6]
};

let threePromise: Promise<any> | null = null;
function loadThree() {
	if (!threePromise) {
		threePromise = Promise.all([import("three"), import("three/examples/jsm/controls/OrbitControls.js")])
			.then(([THREE, oc]) => ({ THREE, OrbitControls: oc.OrbitControls }));
	}
	return threePromise;
}

function boxGeo(THREE: any, w: number, h: number, d: number, u: number, v: number, tw: number, th: number, cx: number, cy: number, cz: number, inf = 0) {
	const g = new THREE.BoxGeometry(w + inf * 2, h + inf * 2, d + inf * 2);
	const s = tw / 64;
	const rects: [number, number, number, number, boolean][] = [
		[u + d + w, v + d, d, h, false], [u, v + d, d, h, false],
		[u + d, v, w, d, false], [u + d + w, v, w, d, true],
		[u + d, v + d, w, h, false], [u + 2 * d + w, v + d, w, h, false]
	];
	const uv = g.attributes.uv;
	rects.forEach(([rx, ry, rw, rh, flip], i) => {
		const u0 = (rx * s) / tw, u1 = ((rx + rw) * s) / tw, vT = 1 - (ry * s) / th, vB = 1 - ((ry + rh) * s) / th;
		uv.setXY(i * 4, u0, flip ? vB : vT); uv.setXY(i * 4 + 1, u1, flip ? vB : vT);
		uv.setXY(i * 4 + 2, u0, flip ? vT : vB); uv.setXY(i * 4 + 3, u1, flip ? vT : vB);
	});
	uv.needsUpdate = true;
	g.translate(cx, cy, cz);
	return g;
}

function buildCapeGeo(THREE: any, tw: number, th: number) {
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
	const uv = g.attributes.uv;
	rects.forEach(([rx, ry, rw, rh, flip], i) => {
		const u0 = (rx * s) / tw, u1 = ((rx + rw) * s) / tw, vT = 1 - (ry * s) / th, vB = 1 - ((ry + rh) * s) / th;
		uv.setXY(i * 4, u0, flip ? vB : vT); uv.setXY(i * 4 + 1, u1, flip ? vB : vT);
		uv.setXY(i * 4 + 2, u0, flip ? vT : vB); uv.setXY(i * 4 + 3, u1, flip ? vT : vB);
	});
	uv.needsUpdate = true;
	g.translate(0, -8, -0.5);
	return g;
}

function buildRig(THREE: any, tex: any, slim: boolean, capeTex?: any) {
	const img = tex.image as { width: number; height: number };
	const tw = img.width, th = img.height, legacy = th * 2 === tw;
	const armW = slim ? 3 : 4, armCx = -(armW / 2 - 1);
	const group = new THREE.Group();
	const bones: any = {};
	const mats: any[] = [];
	const meshes: any[] = [];
	const mk = (ov: boolean, mir = false) => {
		const m = new THREE.MeshStandardMaterial({
			map: tex, transparent: ov, alphaTest: ov ? 0.5 : 0.05,
			side: ov || mir ? THREE.DoubleSide : THREE.FrontSide, roughness: 0.85, metalness: 0.04
		});
		mats.push(m);
		return m;
	};
	const part = (id: BoneId, parent: any, pos: [number, number, number], specs: any[], mir = false) => {
		const p = new THREE.Group();
		p.position.set(...pos);
		specs.forEach(sp => {
			const mesh = new THREE.Mesh(boxGeo(THREE, sp.w, sp.h, sp.d, sp.u, sp.v, tw, th, sp.cx, sp.cy, sp.cz, sp.inf || 0), mk(Boolean(sp.ov), mir));
			if (mir) mesh.scale.x = -1;
			p.add(mesh);
			meshes.push(mesh);
		});
		parent.add(p);
		bones[id] = { pivot: p };
		return p;
	};
	const torso = part("torso", group, [0, 12, 0], [
		{ w: 8, h: 12, d: 4, u: 16, v: 16, cx: 0, cy: 6, cz: 0 },
		...(legacy ? [] : [{ w: 8, h: 12, d: 4, u: 16, v: 32, cx: 0, cy: 6, cz: 0, inf: 0.25, ov: true }])
	]);
	part("head", torso, [0, 12, 0], [
		{ w: 8, h: 8, d: 8, u: 0, v: 0, cx: 0, cy: 4, cz: 0 },
		{ w: 8, h: 8, d: 8, u: 32, v: 0, cx: 0, cy: 4, cz: 0, inf: 0.5, ov: true }
	]);
	part("armR", torso, [-5, 10, 0], [
		{ w: armW, h: 12, d: 4, u: 40, v: 16, cx: armCx, cy: -4, cz: 0 },
		...(legacy ? [] : [{ w: armW, h: 12, d: 4, u: 40, v: 32, cx: armCx, cy: -4, cz: 0, inf: 0.25, ov: true }])
	]);
	if (legacy) part("armL", torso, [5, 10, 0], [{ w: armW, h: 12, d: 4, u: 40, v: 16, cx: armCx, cy: -4, cz: 0 }], true);
	else part("armL", torso, [5, 10, 0], [
		{ w: armW, h: 12, d: 4, u: 32, v: 48, cx: -armCx, cy: -4, cz: 0 },
		{ w: armW, h: 12, d: 4, u: 48, v: 48, cx: -armCx, cy: -4, cz: 0, inf: 0.25, ov: true }
	]);
	part("legR", group, [-2, 12, 0], [
		{ w: 4, h: 12, d: 4, u: 0, v: 16, cx: 0, cy: -6, cz: 0 },
		...(legacy ? [] : [{ w: 4, h: 12, d: 4, u: 0, v: 32, cx: 0, cy: -6, cz: 0, inf: 0.25, ov: true }])
	]);
	if (legacy) part("legL", group, [2, 12, 0], [{ w: 4, h: 12, d: 4, u: 0, v: 16, cx: 0, cy: -6, cz: 0 }], true);
	else part("legL", group, [2, 12, 0], [
		{ w: 4, h: 12, d: 4, u: 16, v: 48, cx: 0, cy: -6, cz: 0 },
		{ w: 4, h: 12, d: 4, u: 0, v: 48, cx: 0, cy: -6, cz: 0, inf: 0.25, ov: true }
	]);

	let capePivot: any = null;
	if (capeTex?.image) {
		const cImg = capeTex.image as { width: number; height: number };
		capePivot = new THREE.Group();
		capePivot.position.set(0, 12, -2);
		const capeMat = new THREE.MeshStandardMaterial({
			map: capeTex, transparent: true, alphaTest: 0.5,
			side: THREE.DoubleSide, roughness: 0.85, metalness: 0.04
		});
		mats.push(capeMat);
		const capeMesh = new THREE.Mesh(buildCapeGeo(THREE, cImg.width, cImg.height), capeMat);
		capePivot.add(capeMesh);
		meshes.push(capeMesh);
		torso.add(capePivot);
	}

	return {
		group, bones, capePivot, mats, meshes,
		dispose() { meshes.forEach(m => m.geometry.dispose()); mats.forEach(m => m.dispose()); }
	};
}

const skinFileCache = new Map<string, { filePath: string; dataUrl: string }>();
const skinTexCache = new Map<string, string>();

async function skinTextureUrl(url: string): Promise<string> {
	if (!/^https?:/i.test(url)) return url;
	const hit = skinTexCache.get(url);
	if (hit) return hit;
	try {
		const res = await fetch(url, { mode: "cors" });
		if (!res.ok) throw new Error(String(res.status));
		const du = await blobToDataUrl(await res.blob());
		skinTexCache.set(url, du);
		return du;
	} catch {
		const bridge = (window.launcher as any).fetchSkinPng;
		if (typeof bridge === "function") {
			const r = await bridge({ url });
			skinTexCache.set(url, r.dataUrl);
			skinFileCache.set(url, { filePath: r.filePath, dataUrl: r.dataUrl });
			return r.dataUrl;
		}
		return url;
	}
}
async function loadSkinTex(THREE: any, url: string) {
	const loader = new THREE.TextureLoader();
	loader.setCrossOrigin("anonymous");
	const prep = (t: any) => {
		t.colorSpace = THREE.SRGBColorSpace;
		t.magFilter = THREE.NearestFilter;
		t.minFilter = THREE.NearestFilter;
		t.generateMipmaps = false;
		t.needsUpdate = true;
		return t;
	};
	return prep(await loader.loadAsync(await skinTextureUrl(url)));
}

const thumbCache = new Map<string, string>();
let thumbKit: any = null;
let thumbKitUsers = 0;

function disposeThumbKit() {
	if (!thumbKit) return;
	try {
		thumbKit.renderer.forceContextLoss();
		thumbKit.renderer.dispose();
	} catch {}
	thumbKit = null;
}

async function renderThumb(url: string, model: "classic" | "slim", poseKey: string): Promise<string | null> {
	const key = `${model}|${poseKey}|${url}`;
	const hit = thumbCache.get(key);
	if (hit) return hit;
	const { THREE } = await loadThree();
	if (thumbKitUsers <= 0) return null;
	if (!thumbKit) {
		const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, preserveDrawingBuffer: true });
		renderer.setSize(168, 208);
		renderer.setClearColor(0x000000, 0);
		renderer.outputColorSpace = THREE.SRGBColorSpace;
		const scene = new THREE.Scene();
		scene.add(new THREE.HemisphereLight(0xffffff, 0x2a3050, 1.25));
		const k = new THREE.DirectionalLight(0xffffff, 1.7); k.position.set(24, 42, 36); scene.add(k);
		const r = new THREE.DirectionalLight(0x9fb4ff, 0.7); r.position.set(-30, 20, -24); scene.add(r);
		const camera = new THREE.PerspectiveCamera(30, 168 / 208, 0.1, 300);
		const az = -20 * Math.PI / 180, el = 8 * Math.PI / 180, dist = 62;
		camera.position.set(dist * Math.cos(el) * Math.sin(az), 15 + dist * Math.sin(el), dist * Math.cos(el) * Math.cos(az));
		camera.lookAt(0, 15, 0);
		thumbKit = { THREE, renderer, scene, camera };
	}
	const tex = await loadSkinTex(THREE, url);
	if (!thumbKit) {
		tex.dispose();
		return null;
	}
	const { renderer, scene, camera } = thumbKit;
	const rig = buildRig(THREE, tex, model === "slim");
	const pose = POSES[poseKey] || POSES.idle;
	(Object.keys(rig.bones) as BoneId[]).forEach(b => rig.bones[b].pivot.rotation.set(...pose[b]));
	scene.add(rig.group);
	renderer.render(scene, camera);
	let data: string | null = null;
	try { data = renderer.domElement.toDataURL("image/png"); } catch { data = null; }
	scene.remove(rig.group);
	rig.dispose();
	tex.dispose();
	if (data) thumbCache.set(key, data);
	return data;
}

function Skin2D({ url, model }: { url: string; model: "classic" | "slim" }) {
	const ref = useRef<HTMLCanvasElement | null>(null);
	useEffect(() => {
		const c = ref.current;
		if (!c) return;
		const ctx = c.getContext("2d");
		if (!ctx) return;
		let cancelled = false;
		const img = new window.Image();
		img.onload = () => {
			if (cancelled) return;
			const s = Math.max(1, img.width / 64);
			const modern = img.height >= img.width;
			const armW = model === "slim" ? 3 : 4;
			const k = 4;
			c.width = 16 * k; c.height = 32 * k;
			ctx.imageSmoothingEnabled = false;
			const d = (sx: number, sy: number, sw: number, sh: number, dx: number, dy: number, dw: number, dh: number) =>
				ctx.drawImage(img, sx * s, sy * s, sw * s, sh * s, dx * k, dy * k, dw * k, dh * k);
			d(8, 8, 8, 8, 4, 0, 8, 8); d(40, 8, 8, 8, 4, 0, 8, 8);
			d(20, 20, 8, 12, 4, 8, 8, 12); if (modern) d(20, 36, 8, 12, 4, 8, 8, 12);
			d(44, 20, armW, 12, 4 - armW, 8, armW, 12); if (modern) d(44, 36, armW, 12, 4 - armW, 8, armW, 12);
			if (modern) { d(36, 52, armW, 12, 12, 8, armW, 12); d(52, 52, armW, 12, 12, 8, armW, 12); }
			else d(44, 20, 4, 12, 12, 8, 4, 12);
			d(4, 20, 4, 12, 4, 20, 4, 12);
			if (modern) { d(4, 36, 4, 12, 4, 20, 4, 12); d(20, 52, 4, 12, 8, 20, 4, 12); d(4, 52, 4, 12, 8, 20, 4, 12); }
			else d(4, 20, 4, 12, 8, 20, 4, 12);
		};
		img.src = url;
		return () => { cancelled = true; };
	}, [url, model]);
	return <canvas ref={ref} className="sls-2d" aria-hidden="true" />;
}

function CapeThumb({ url, className = "sls-cape-2d" }: { url: string; className?: string }) {
	const ref = useRef<HTMLCanvasElement | null>(null);
	useEffect(() => {
		const c = ref.current;
		if (!c) return;
		const ctx = c.getContext("2d");
		if (!ctx) return;
		let cancelled = false;
		const img = new window.Image();
		img.crossOrigin = "anonymous";
		img.onload = () => {
			if (cancelled) return;
			const s = img.width * 17 === img.height * 22 ? img.width / 22 : img.width / 64;
			const k = 6;
			c.width = 10 * k;
			c.height = 16 * k;
			ctx.imageSmoothingEnabled = false;
			ctx.clearRect(0, 0, c.width, c.height);
			ctx.drawImage(img, 1 * s, 1 * s, 10 * s, 16 * s, 0, 0, c.width, c.height);
		};
		img.src = url;
		return () => { cancelled = true; };
	}, [url]);
	return <canvas ref={ref} className={className} aria-hidden="true" />;
}

function SkinViewer({ url, capeUrl, model }: { url?: string; capeUrl?: string; model: "classic" | "slim" }) {
	const hostRef = useRef<HTMLDivElement | null>(null);
	const worldRef = useRef<any>(null);
	const [loading, setLoading] = useState(true);

	useEffect(() => {
		let disposed = false, raf = 0;
		const host = hostRef.current;
		if (!host) return;
		(async () => {
			const { THREE, OrbitControls } = await loadThree();
			if (disposed || !hostRef.current) return;
			const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
			renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
			renderer.setClearColor(0x000000, 0);
			renderer.outputColorSpace = THREE.SRGBColorSpace;
			renderer.domElement.className = "sls-viewer-canvas";
			renderer.domElement.style.width = "100%";
			renderer.domElement.style.height = "100%";
			renderer.domElement.style.display = "block";
			host.appendChild(renderer.domElement);
			const scene = new THREE.Scene();
			scene.add(new THREE.HemisphereLight(0xffffff, 0x232a48, 1.2));
			const key = new THREE.DirectionalLight(0xffffff, 1.8); key.position.set(28, 46, 38); scene.add(key);
			const rim = new THREE.DirectionalLight(0x8fa8ff, 0.8); rim.position.set(-32, 22, -26); scene.add(rim);
			const camera = new THREE.PerspectiveCamera(33, 1, 0.1, 400);
			camera.position.set(-11.5, 19, 59);
			const controls = new OrbitControls(camera, renderer.domElement);
			controls.target.set(0, 16.8, 0);
			controls.enablePan = false;
			controls.enableZoom = false;
			controls.enableDamping = true;
			controls.dampingFactor = 0.08;
			controls.minPolarAngle = 0.5;
			controls.maxPolarAngle = 2.0;
			controls.rotateSpeed = 0.9;
			controls.update();
			const resize = () => {
				const w = host.clientWidth, h = host.clientHeight;
				if (w < 2 || h < 2) return;
				renderer.setSize(w, h, false);
				camera.aspect = w / h;
				camera.updateProjectionMatrix();
			};
			const ro = new ResizeObserver(resize);
			ro.observe(host);
			resize();
			const vel: any = {};
			(Object.keys(zeroPose()) as BoneId[]).forEach(b => { vel[b] = { x: { v: 0 }, y: { v: 0 }, z: { v: 0 } }; });
			const world = {
				THREE, renderer, scene, camera, controls, rig: null as any, tex: null as any, capeTex: null as any, ro, vel,
				emote: null as null | { key: string; start: number; total: number },
				nextEmote: 5 + Math.random() * 3, lastEmote: "",
				at: 0, rootY: { v: 0 }, rootX: { v: 0 }
			};
			worldRef.current = world;
			let prev = performance.now();
			const ST: Record<BoneId, number> = { head: 0.1, torso: 0.14, armR: 0.17, armL: 0.17, legR: 0.12, legL: 0.12 };
			const loop = (now: number) => {
				if (disposed) return;
				raf = requestAnimationFrame(loop);
				const dt = Math.max(0.001, Math.min(0.05, (now - prev) / 1000));
				prev = now;
				world.at += dt;
				const at = world.at;
				if (!world.emote && at >= world.nextEmote) {
					let e = EMOTES[Math.floor(Math.random() * EMOTES.length)];
					if (e === world.lastEmote) e = EMOTES[(EMOTES.indexOf(e) + 1) % EMOTES.length];
					const [a, h, r] = EMOTE_ENV[e] || [0.6, 2.2, 0.8];
					world.emote = { key: e, start: at, total: a + h + r };
					world.lastEmote = e;
				}
				const br = Math.sin(at * 1.5);
				const shift = Math.tanh(Math.sin(at * 0.16) * 2.2);
				const n1 = noise1(at * 0.4, 1), n2 = noise1(at * 0.31, 5), n3 = noise1(at * 0.5, 9);
				const tgt = clonePose(POSES.idle);
				tgt.torso[0] += 0.02 + br * 0.024; tgt.torso[1] += n2 * 0.03; tgt.torso[2] += -shift * 0.028;
				tgt.head[0] += br * 0.018 + n1 * 0.03; tgt.head[1] += n2 * 0.16; tgt.head[2] += shift * 0.02;
				tgt.armR[0] += n1 * 0.025 + br * 0.015; tgt.armL[0] += n3 * 0.025 + br * 0.015;
				tgt.armR[2] += -br * 0.018 - shift * 0.015; tgt.armL[2] += br * 0.018 - shift * 0.015;
				tgt.legR[0] += shift * 0.03; tgt.legL[0] += -shift * 0.03;
				tgt.legR[2] += shift * 0.02; tgt.legL[2] += shift * 0.02;
				if (world.emote) {
					const em = world.emote;
					const [a, h] = EMOTE_ENV[em.key] || [0.6, 2.2, 0.8];
					const age = at - em.start;
					if (age >= em.total) { world.emote = null; world.nextEmote = at + 5 + Math.random() * 5; }
					else {
						const env = sstep(0, a, age) * (1 - sstep(a + h, em.total, age));
						const ep = POSES[em.key];
						(Object.keys(tgt) as BoneId[]).forEach(b => {
							tgt[b] = [0, 1, 2].map(i => tgt[b][i] + (ep[b][i] - tgt[b][i]) * env) as [number, number, number];
						});
						if (em.key === "wave") tgt.armR[2] += Math.sin(at * 7) * 0.25 * env;
						if (em.key === "lookL") tgt.head[1] += Math.sin(at * 1.2) * 0.1 * env;
						if (em.key === "lookR") tgt.head[1] -= Math.sin(at * 1.2) * 0.1 * env;
						if (em.key === "shrug") { tgt.armR[2] -= Math.sin(at * 3) * 0.06 * env; tgt.armL[2] += Math.sin(at * 3) * 0.06 * env; }
						if (em.key === "scratch") { tgt.armR[2] += Math.sin(at * 9) * 0.1 * env; tgt.armR[0] += Math.sin(at * 9 + 1) * 0.06 * env; }
					}
				}
				if (world.rig) {
					(Object.keys(world.rig.bones) as BoneId[]).forEach(b => {
						const r = world.rig.bones[b].pivot.rotation;
						const p = tgt[b], v = world.vel[b], st = ST[b];
						r.x = wrapA(dampA(r.x, p[0], v.x, st, dt));
						r.y = wrapA(dampA(r.y, p[1], v.y, st, dt));
						r.z = wrapA(dampA(r.z, p[2], v.z, st, dt));
					});
					if (world.rig.capePivot) {
						world.rig.capePivot.rotation.x = 0.09 + Math.max(0, br) * 0.025 + Math.max(0, -tgt.torso[0]) * 0.25;
					}
					const g = world.rig.group;
					g.position.y = damp(g.position.y, br * 0.12, world.rootY, 0.2, dt);
					g.position.x = damp(g.position.x, shift * 0.22, world.rootX, 0.3, dt);
					g.rotation.z += (-shift * 0.012 - g.rotation.z) * (1 - Math.exp(-dt * 4));
				}
				controls.update();
				renderer.render(scene, camera);
			};
			raf = requestAnimationFrame(loop);
		})();
		return () => {
			disposed = true;
			cancelAnimationFrame(raf);
			const w = worldRef.current;
			if (w) {
				w.ro.disconnect();
				w.controls.dispose();
				if (w.rig) { w.scene.remove(w.rig.group); w.rig.dispose(); }
				w.tex?.dispose();
				w.capeTex?.dispose();
				w.renderer.forceContextLoss();
				w.renderer.dispose();
				w.renderer.domElement.remove();
				worldRef.current = null;
			}
		};
	}, []);

	useEffect(() => {
		let cancelled = false;
		(async () => {
			const { THREE } = await loadThree();
			const w = worldRef.current;
			if (!w || cancelled) return;
			setLoading(true);
			const fallback = model === "slim" ? `${MC}/slim/alex.png` : `${MC}/wide/steve.png`;
			let tex: any;
			try { tex = await loadSkinTex(THREE, url || fallback); }
			catch {
				try { tex = await loadSkinTex(THREE, fallback); }
				catch { if (!cancelled) setLoading(false); return; }
			}
			let capeTex: any = null;
			if (capeUrl) {
				try { capeTex = await loadSkinTex(THREE, capeUrl); } catch { capeTex = null; }
			}
			if (cancelled || !worldRef.current) {
				tex.dispose();
				capeTex?.dispose();
				return;
			}
			if (w.rig) { w.scene.remove(w.rig.group); w.rig.dispose(); }
			w.tex?.dispose();
			w.capeTex?.dispose();
			w.tex = tex;
			w.capeTex = capeTex;
			w.rig = buildRig(THREE, tex, model === "slim", capeTex);
			w.scene.add(w.rig.group);
			setLoading(false);
		})();
		return () => { cancelled = true; };
	}, [url, capeUrl, model]);

	return (
		<div className="sls-viewer" ref={hostRef}>
			{loading && <div className="sls-viewer-loading"><div className="spinner" /></div>}
		</div>
	);
}

function SkinTile({ item, worn, selected, applying, canApply, onPick, onApply, onEdit, onDelete, onDownload }: {
	item: SkinItem; worn: boolean; selected: boolean; applying: boolean; canApply: boolean;
	onPick: () => void; onApply: () => void; onEdit: () => void; onDelete?: () => void; onDownload: () => void;
}) {
	const { t } = useI18n();
	const [thumb, setThumb] = useState<string | null | undefined>(
		() => thumbCache.get(`${item.model}|${poseFor(item.id)}|${item.url}`) ?? undefined
	);
	useEffect(() => {
		let cancelled = false;
		renderThumb(item.url, item.model, poseFor(item.id))
			.then(d => { if (!cancelled) setThumb(d); })
			.catch(() => { if (!cancelled) setThumb(null); });
		return () => { cancelled = true; };
	}, [item.url, item.model, item.id]);
	return (
		<div
			className={`sls-tile ${selected ? "selected" : ""} ${worn ? "worn" : ""}`}
			onClick={onPick} role="button" tabIndex={0}
			onKeyDown={e => e.key === "Enter" && onPick()} title={item.name}
		>
			<div className="sls-tile-media">
				{thumb
					? <img src={thumb} alt={item.name} draggable={false} />
					: thumb === null
						? <Skin2D url={item.url} model={item.model} />
						: <div className="sls-tile-skel" />}
			</div>
			{worn && <span className="sls-tile-check"><Check size={13} strokeWidth={3} /></span>}
			<span className="sls-tile-name">{item.name}</span>
			<div className="sls-tile-actions" onClick={e => e.stopPropagation()}>
				{canApply && (
					<button type="button" className="sls-tile-btn use" title={t("skins.apply")} disabled={applying} onClick={onApply}>
						{applying ? <span className="spinner-sm" /> : <Check size={13} />}
					</button>
				)}
				<button type="button" className="sls-tile-btn" title={t("skins.edit")} onClick={onEdit}><Pencil size={12} /></button>
				<button type="button" className="sls-tile-btn" title={t("skins.downloadPng")} onClick={onDownload}><Download size={13} /></button>
				{onDelete && <button type="button" className="sls-tile-btn danger" title={t("skins.remove")} onClick={onDelete}><Trash2 size={13} /></button>}
			</div>
		</div>
	);
}

export default function SkinsPanel({ accountsState, onSkinChange, onNotify, onError }: {
	accountsState: AccountsState;
	onSkinChange: (s: UnifiedSkinInfo | null) => void;
	onNotify: (m: string) => void;
	onError: (m: string) => void;
}) {
	const { t } = useI18n();
	const active = accountsState.active;
	const online = Boolean(active && active.provider !== "offline");
	const onSkinChangeRef = useRef(onSkinChange);
	onSkinChangeRef.current = onSkinChange;

	const [skin, setSkin] = useState<UnifiedSkinInfo | null>(null);
	const [gallery, setGallery] = useState<SkinItem[]>(() => loadGallery());
	const [selectedId, setSelectedId] = useState<string | null>(null);
	const [wornId, setWornId] = useState<string | null>(null);
	const [applyingId, setApplyingId] = useState<string | null>(null);
	const [query, setQuery] = useState("");
	const [openSecs, setOpenSecs] = useState({ saved: true, history: true, defaults: true });
	const [studioOpen, setStudioOpen] = useState(false);

	const [editOpen, setEditOpen] = useState(false);
	const [editTextureUrl, setEditTextureUrl] = useState("");
	const [editFilePath, setEditFilePath] = useState<string | undefined>(undefined);
	const [editHistoryRawUrl, setEditHistoryRawUrl] = useState<string | undefined>(undefined);
	const [editSourceItem, setEditSourceItem] = useState<SkinItem | null>(null);
	const [editModel, setEditModel] = useState<"classic" | "slim">("classic");
	const [editCapeId, setEditCapeId] = useState<string | null>(null);
	const [editSaving, setEditSaving] = useState(false);

	const seqRef = useRef(0);

	useEffect(() => {
		thumbKitUsers += 1;
		return () => {
			thumbKitUsers = Math.max(0, thumbKitUsers - 1);
			if (thumbKitUsers === 0) disposeThumbKit();
		};
	}, []);

	const refreshSkin = useCallback(async (force = false) => {
		const seq = ++seqRef.current;
		try {
			const info = await window.launcher.getAccountSkin({ accountId: accountsState.activeId, forceRefresh: force });
			if (seq !== seqRef.current) return;
			setSkin(info);
			onSkinChangeRef.current(info);
		} catch {
			if (seq === seqRef.current) setSkin(null);
		}
	}, [accountsState.activeId]);

	useEffect(() => {
		setSelectedId(null);
		setEditOpen(false);
		try { setWornId(localStorage.getItem(wornKey(accountsState.activeId))); } catch { setWornId(null); }
		void refreshSkin();
	}, [accountsState.activeId, refreshSkin]);

	useEffect(() => {
		if (!editOpen && !studioOpen) return;
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") {
				e.preventDefault();
				e.stopPropagation();
				if (editOpen && !editSaving) setEditOpen(false);
				else if (studioOpen) setStudioOpen(false);
			}
		};
		window.addEventListener("keydown", onKey, true);
		return () => window.removeEventListener("keydown", onKey, true);
	}, [editOpen, editSaving, studioOpen]);

	const currentUrl = skin?.skinDataUrl || skin?.skinUrl;
	const entryItem: SkinItem | null = useMemo(() => {
		const url = skin?.skinDataUrl || skin?.skinUrl;
		if (!skin || !url) return null;
		return {
			id: `entry-${accountsState.activeId || "default"}`,
			name: active?.username || skin.username || "Player",
			model: skin.model === "slim" ? "slim" : "classic",
			url, source: "entry"
		};
	}, [skin, active?.username, accountsState.activeId]);

	const historyItems: SkinItem[] = useMemo(() => {
		return (skin?.skinsHistory || [])
			.filter(h => Boolean(h.dataUrl || h.url))
			.map((h, idx) => ({
				id: `hist-${h.id || idx}`,
				name: h.active
					? (active?.username || "Active")
					: `${t("skins.historyItem")} #${idx + 1}`,
				model: h.model === "slim" ? "slim" : "classic",
				url: h.dataUrl || h.url,
				rawUrl: h.url,
				isActive: h.active,
				source: "history" as const
			}));
	}, [skin?.skinsHistory, active?.username, t]);

	const savedItems = useMemo(() => {
		const user = gallery.filter(x => x.source !== "default" && (!entryItem || x.url !== entryItem.url));
		return entryItem ? [entryItem, ...user] : user;
	}, [gallery, entryItem]);

	const isWorn = useCallback((it: SkinItem) => {
		if (it.source === "entry") return true;
		if (it.source === "history") return Boolean(it.isActive);
		return it.id === wornId || (Boolean(currentUrl) && it.url === currentUrl);
	}, [wornId, currentUrl]);

	const selectedItem = useMemo(
		() => [...historyItems, ...savedItems, ...DEFAULT_SKINS].find(x => x.id === selectedId) || null,
		[historyItems, savedItems, selectedId]
	);
	const previewUrl = selectedItem?.url || currentUrl || (skin?.model === "slim" ? DEFAULT_SKINS[1].url : DEFAULT_SKINS[0].url);
	const previewModel = selectedItem?.model || skin?.model || "classic";
	const previewName = active?.username || skin?.username || "Player";

	const capesList = skin?.capes || [];
	const activeCape = capesList.find(c => c.active) || null;
	const previewCapeUrl =
		activeCape?.dataUrl ||
		activeCape?.url ||
		skin?.capeDataUrl ||
		skin?.capeUrl;

	const editCapeObj = capesList.find(c => c.id === editCapeId) || null;
	const editCapeUrl = editCapeObj?.dataUrl || editCapeObj?.url || undefined;

	const q = query.trim().toLowerCase();
	const match = (it: SkinItem) => !q || it.name.toLowerCase().includes(q);
	const visibleHistory = historyItems.filter(match);
	const visibleSaved = savedItems.filter(match);
	const visibleDefaults = DEFAULT_SKINS.filter(match);

	function persistGallery(next: SkinItem[]) { setGallery(next); saveGallery(next); }

	async function resolveUploadSource(url: string, filePath?: string, name = "skin") {
		let fp = filePath;
		let dataUrl: string | undefined = url.startsWith("data:") ? url : undefined;
		if (!fp && !dataUrl) {
			const cached = skinFileCache.get(url);
			if (cached) { fp = cached.filePath; dataUrl = cached.dataUrl; }
			else {
				const bridge = (window.launcher as any).fetchSkinPng;
				if (typeof bridge === "function") {
					const r = await bridge({ url, fileName: `${name}.png` });
					skinFileCache.set(url, { filePath: r.filePath, dataUrl: r.dataUrl });
					fp = r.filePath; dataUrl = r.dataUrl;
				} else {
					const res = await fetch(url, { mode: "cors" });
					if (!res.ok) throw new Error(String(res.status));
					dataUrl = await blobToDataUrl(await res.blob());
				}
			}
		}
		return { filePath: fp, dataUrl };
	}

	async function applyItem(it: SkinItem) {
		if (!active || !online) {
			onError(t("skins.uploadRequiresOnline"));
			return;
		}
		setApplyingId(it.id);
		try {
			let src;
			try {
				src = await resolveUploadSource(it.url, it.filePath, it.name);
			} catch {
				const a = document.createElement("a");
				a.href = it.url; a.download = `${it.name}.png`; a.click();
				onNotify(t("skins.downloadFallbackHint"));
				return;
			}
			const r = await window.launcher.uploadAccountSkin({ accountId: active.id, filePath: src.filePath, dataUrl: src.dataUrl, model: it.model } as any);
			if (r.ok) {
				setWornId(it.id);
				try { localStorage.setItem(wornKey(active.id), it.id); } catch {}
				await refreshSkin(true);
				onNotify(r.message);
			} else {
				onError(r.message);
				if (r.openWebRequired) {
					await window.launcher.openElySkinsPortal(active.provider === "msa" ? "https://www.minecraft.net/profile/skin" : "https://ely.by/skins");
					await refreshSkin(true);
				}
			}
		} catch (e: any) {
			onError(e?.message || t("skins.uploadFailed"));
		} finally {
			setApplyingId(null);
		}
	}

	async function applyHistoryItem(it: SkinItem) {
		if (!active || active.provider !== "msa" || !it.rawUrl) return;
		setApplyingId(it.id);
		try {
			const r = await window.launcher.equipAccountHistorySkin({
				accountId: active.id,
				url: it.rawUrl,
				model: it.model
			});
			if (r.ok) {
				await refreshSkin(true);
				onNotify(r.message);
			} else {
				onError(r.message);
			}
		} catch (e: any) {
			onError(e?.message || t("skins.uploadFailed"));
		} finally {
			setApplyingId(null);
		}
	}

	function openEditModal(target?: SkinItem) {
		const item = target || selectedItem || entryItem;
		setEditSourceItem(item || null);
		setEditTextureUrl(item?.url || previewUrl);
		setEditFilePath(item?.filePath);
		setEditHistoryRawUrl(item?.source === "history" ? item.rawUrl : undefined);
		setEditModel(item?.model || previewModel);
		setEditCapeId(activeCape?.id ?? null);
		setEditOpen(true);
	}

	async function handleReplaceTexture() {
		try {
			const f = await window.launcher.pickSkinFile();
			if (!f) return;
			setEditTextureUrl(f.dataUrl);
			setEditFilePath(f.filePath);
			setEditHistoryRawUrl(undefined);
			const name = f.fileName.replace(/\.png$/i, "");
			const newItem: SkinItem = {
				id: `skin-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
				name, model: editModel, url: f.dataUrl, filePath: f.filePath, source: "file", addedAt: Date.now()
			};
			persistGallery([newItem, ...gallery.filter(x => x.url !== newItem.url)].slice(0, 24));
			setEditSourceItem(newItem);
		} catch (e: any) {
			onError(e?.message || t("skins.pickFailed"));
		}
	}

	async function handleSaveEdit() {
		if (editSaving) return;
		setEditSaving(true);
		try {
			if (editSourceItem && editSourceItem.source === "file") {
				persistGallery(gallery.map(x => x.id === editSourceItem.id ? { ...x, model: editModel, url: editTextureUrl, filePath: editFilePath } : x));
			}

			if (!active || !online) {
				setEditOpen(false);
				onNotify(t("skins.savedLocal"));
				return;
			}

			const currentModel = skin?.model || "classic";
			const skinChanged =
				Boolean(editFilePath) ||
				editTextureUrl !== currentUrl ||
				editModel !== currentModel;

			if (skinChanged) {
				if (editHistoryRawUrl && active.provider === "msa") {
					const r = await window.launcher.equipAccountHistorySkin({
						accountId: active.id,
						url: editHistoryRawUrl,
						model: editModel
					});
					if (!r.ok) {
						onError(r.message);
						return;
					}
				} else {
					const src = await resolveUploadSource(editTextureUrl, editFilePath, editSourceItem?.name || previewName);
					const r = await window.launcher.uploadAccountSkin({
						accountId: active.id,
						filePath: src.filePath,
						dataUrl: src.dataUrl,
						model: editModel
					});
					if (!r.ok) {
						onError(r.message);
						if (r.openWebRequired) {
							await window.launcher.openElySkinsPortal(active.provider === "msa" ? "https://www.minecraft.net/profile/skin" : "https://ely.by/skins");
						}
						return;
					}
				}
			}

			const initialCapeId = activeCape?.id ?? null;
			if (active.provider === "msa" && editCapeId !== initialCapeId) {
				const cr = await window.launcher.setAccountCape({ accountId: active.id, capeId: editCapeId });
				if (!cr.ok) {
					onError(cr.message);
					return;
				}
			}

			await refreshSkin(true);
			setEditOpen(false);
			onNotify(t("skins.savedOnline"));
		} catch (e: any) {
			onError(e?.message || t("skins.uploadFailed"));
		} finally {
			setEditSaving(false);
		}
	}

	async function handleAddSkin() {
		try {
			const f = await window.launcher.pickSkinFile();
			if (!f) return;
			const name = f.fileName.replace(/\.png$/i, "");
			const item: SkinItem = {
				id: `skin-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
				name, model: previewModel, url: f.dataUrl, filePath: f.filePath, source: "file", addedAt: Date.now()
			};
			persistGallery([item, ...gallery.filter(x => x.url !== item.url)].slice(0, 24));
			setSelectedId(item.id);
			setOpenSecs(s => ({ ...s, saved: true }));
			if (online) await applyItem(item);
			else onNotify(t("skins.addedNotify", { name }));
		} catch (e: any) {
			onError(e?.message || t("skins.pickFailed"));
		}
	}

	function removeItem(id: string) {
		persistGallery(gallery.filter(x => x.id !== id));
		if (selectedId === id) setSelectedId(null);
	}
	function downloadItem(it: SkinItem) {
		const a = document.createElement("a");
		a.href = it.url; a.download = `${it.name}.png`; a.click();
	}

	const secHead = (key: "history" | "saved" | "defaults", title: string, count: number) => (
		<button type="button" className="sls-sec-head" onClick={() => setOpenSecs(s => ({ ...s, [key]: !s[key] }))} aria-expanded={openSecs[key]}>
			{openSecs[key] ? <ChevronUp size={15} /> : <ChevronDown size={15} />}
			<span>{title}</span><small>{count}</small>
		</button>
	);

	return (
		<section className="fxs-card sls-card" id="fxs-skin">
			<div className="sls-head">
				<b className="sls-title">{t("skins.title")}</b>
				<div className="sls-head-tools">
					<div className="sls-search">
						<Search size={14} />
						<input value={query} onChange={e => setQuery(e.target.value)} placeholder={t("skins.searchPlaceholder")} />
						{query && <button type="button" className="sls-search-clear" onClick={() => setQuery("")}><X size={13} /></button>}
					</div>
					<button type="button" className="sls-add" onClick={() => void handleAddSkin()}>
						<Plus size={15} />{t("skins.add")}
					</button>
				</div>
			</div>

			<div className="sls-body">
				<div className="sls-left">
					<div className="sls-player-name">{previewName}</div>
					<div className="sls-stage">
						{!editOpen && !studioOpen && (
							<SkinViewer url={previewUrl} capeUrl={previewCapeUrl} model={previewModel} />
						)}
					</div>
					<div className="sls-hint"><MoveHorizontal size={14} /><span>{t("skins.dragHint")}</span></div>
					<div className="sls-left-actions">
						<button type="button" className="sls-edit" onClick={() => openEditModal()}>
							<Pencil size={14} />{t("skins.edit")}
						</button>
						<button type="button" className="ghost-btn sls-studio-btn" title={t("skins.openStudio")} onClick={() => setStudioOpen(true)}>
							<Sparkles size={14} />
						</button>
						{selectedItem && !isWorn(selectedItem) && (
							<button
								type="button" className="sls-use"
								disabled={applyingId === selectedItem.id || !online}
								title={online ? undefined : t("skins.requiresOnline")}
								onClick={() => void (selectedItem.source === "history" ? applyHistoryItem(selectedItem) : applyItem(selectedItem))}
							>
								{applyingId === selectedItem.id ? <span className="spinner-sm" /> : <Check size={14} />}
								{t("skins.use")}
							</button>
						)}
					</div>
					{online && (
						<button type="button" className="sls-reset" onClick={async () => {
							try {
								const r = await window.launcher.resetAccountSkin(active?.id);
								if (r.ok) {
									setWornId(null);
									try { localStorage.removeItem(wornKey(active?.id)); } catch {}
									await refreshSkin(true);
									onNotify(r.message);
								} else if (r.openWebRequired) {
									await window.launcher.openElySkinsPortal(active?.provider === "msa" ? "https://www.minecraft.net/profile/skin" : "https://ely.by/skins");
									await refreshSkin(true);
								}
							} catch (e: any) { onError(e?.message || t("skins.resetFailed")); }
						}}>
							<RefreshCw size={12} />{t("skins.reset")}
						</button>
					)}
				</div>

				<div className="sls-right">
					{(q ? visibleSaved.length > 0 : savedItems.length > 0) && (
						<div className="sls-sec">
							{secHead("saved", t("skins.savedSection"), savedItems.length)}
							{(openSecs.saved || q) && (
								<div className="sls-grid">
									{visibleSaved.map(it => (
										<SkinTile
											key={it.id} item={it} worn={isWorn(it)} selected={selectedId === it.id}
											applying={applyingId === it.id} canApply={online && it.source !== "entry"}
											onPick={() => setSelectedId(it.id)} onApply={() => void applyItem(it)}
											onEdit={() => openEditModal(it)}
											onDelete={it.source === "entry" ? undefined : () => removeItem(it.id)}
											onDownload={() => downloadItem(it)}
										/>
									))}
								</div>
							)}
						</div>
					)}

					{(q ? visibleHistory.length > 0 : historyItems.length > 0) && (
						<div className="sls-sec">
							{secHead("history", t("skins.historySection"), historyItems.length)}
							{(openSecs.history || q) && (
								<div className="sls-grid">
									{visibleHistory.map(it => (
										<SkinTile
											key={it.id} item={it} worn={Boolean(it.isActive)} selected={selectedId === it.id}
											applying={applyingId === it.id} canApply={active?.provider === "msa" && !it.isActive}
											onPick={() => setSelectedId(it.id)}
											onApply={() => void applyHistoryItem(it)}
											onEdit={() => openEditModal(it)}
											onDownload={() => downloadItem(it)}
										/>
									))}
								</div>
							)}
						</div>
					)}

					{visibleDefaults.length > 0 && (
						<div className="sls-sec">
							{secHead("defaults", t("skins.defaultSection"), visibleDefaults.length)}
							{(openSecs.defaults || q) && (
								<div className="sls-grid">
									{visibleDefaults.map(it => (
										<SkinTile
											key={it.id} item={it} worn={isWorn(it)} selected={selectedId === it.id}
											applying={applyingId === it.id} canApply={online}
											onPick={() => setSelectedId(it.id)} onApply={() => void applyItem(it)}
											onEdit={() => openEditModal(it)}
											onDownload={() => downloadItem(it)}
										/>
									))}
								</div>
							)}
						</div>
					)}

					{q && visibleHistory.length === 0 && visibleSaved.length === 0 && visibleDefaults.length === 0 && (
						<div className="sls-empty"><Search size={22} /><span>{t("skins.nothingFound")}</span></div>
					)}
				</div>
			</div>

			{editOpen && createPortal(
				<div className="sls-edit-backdrop" onMouseDown={e => { if (e.target === e.currentTarget && !editSaving) setEditOpen(false); }}>
					<div className="sls-edit-modal" role="dialog" aria-modal="true" aria-label={t("skins.editTitle")} onClick={e => e.stopPropagation()}>
						<div className="sls-edit-head">
							<b>{t("skins.editTitle")}</b>
							<button type="button" className="icon-btn" disabled={editSaving} onClick={() => setEditOpen(false)} title={t("common.close")}>
								<X size={16} />
							</button>
						</div>

						<div className="sls-edit-body">
							<div className="sls-edit-left">
								<div className="sls-edit-stage">
									<SkinViewer url={editTextureUrl} capeUrl={editCapeUrl} model={editModel} />
								</div>
								<div className="sls-hint"><MoveHorizontal size={14} /><span>{t("skins.dragHint")}</span></div>
							</div>

							<div className="sls-edit-right">
								<div className="sls-edit-group">
									<span className="sls-edit-label">{t("skins.texture")}</span>
									<button type="button" className="ghost-btn sls-replace-btn" disabled={editSaving} onClick={() => void handleReplaceTexture()}>
										<Upload size={14} />
										{t("skins.replaceTexture")}
									</button>
								</div>

								<div className="sls-edit-group">
									<span className="sls-edit-label">{t("skins.armStyle")}</span>
									<div className="sls-arm-row">
										<button
											type="button"
											className={`sls-arm-opt ${editModel === "classic" ? "active" : ""}`}
											disabled={editSaving}
											onClick={() => setEditModel("classic")}
										>
											<span className="sls-radio" />
											<span>{t("skins.armWide")}</span>
										</button>
										<button
											type="button"
											className={`sls-arm-opt ${editModel === "slim" ? "active" : ""}`}
											disabled={editSaving}
											onClick={() => setEditModel("slim")}
										>
											<span className="sls-radio" />
											<span>{t("skins.armSlim")}</span>
										</button>
									</div>
								</div>

								<div className="sls-edit-group">
									<div className="sls-edit-label-row">
										<span className="sls-edit-label">{t("skins.capeLabel")}</span>
										{active?.provider === "ely" && (
											<button
												type="button"
												className="text-btn"
												onClick={() => void window.launcher.openElySkinsPortal("https://ely.by/skins")}
											>
												{t("skins.elyPortal")}
											</button>
										)}
									</div>
									<div className="sls-cape-grid">
										<button
											type="button"
											className={`sls-cape-opt none ${editCapeId === null ? "active" : ""}`}
											disabled={editSaving || active?.provider === "ely"}
											onClick={() => setEditCapeId(null)}
										>
											<X size={16} />
											<span>{t("skins.capeNone")}</span>
										</button>
										{capesList.map(cape => {
											const cUrl = cape.dataUrl || cape.url;
											const isSel = editCapeId === cape.id;
											return (
												<button
													key={cape.id}
													type="button"
													className={`sls-cape-opt ${isSel ? "active" : ""}`}
													disabled={editSaving}
													title={cape.alias}
													onClick={() => setEditCapeId(cape.id)}
												>
													{cUrl ? <CapeThumb url={cUrl} className="sls-cape-opt-canvas" /> : <span>{cape.alias}</span>}
												</button>
											);
										})}
									</div>
								</div>
							</div>
						</div>

						<div className="sls-edit-foot">
							<button type="button" className="ghost-btn" disabled={editSaving} onClick={() => setEditOpen(false)}>
								<X size={14} />{t("common.cancel")}
							</button>
							<button type="button" className="primary" disabled={editSaving} onClick={() => void handleSaveEdit()}>
								{editSaving ? <span className="spinner-sm" /> : <Save size={14} />}
								{editSaving ? t("common.saving") : t("skins.saveSkin")}
							</button>
						</div>
					</div>
				</div>,
				document.body
			)}

			{studioOpen && createPortal(
				<div className="sls-studio-backdrop" onClick={e => { if (e.target === e.currentTarget) setStudioOpen(false); }}>
					<div className="sls-studio">
						<button type="button" className="icon-btn sls-studio-close" onClick={() => setStudioOpen(false)}><X size={17} /></button>
						<Suspense fallback={<div className="empty compact" style={{ minHeight: 340 }}><div className="spinner" /></div>}>
							<Skin3DPreview skinUrl={previewUrl} capeUrl={previewCapeUrl} model={previewModel} username={previewName} onNotify={onNotify} />
						</Suspense>
					</div>
				</div>,
				document.body
			)}
		</section>
	);
}