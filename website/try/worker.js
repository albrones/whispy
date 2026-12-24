// The heavy half of engine.js: downloads, checks, keeps and runs the models, away
// from the page's thread. Nothing here sends anything: fetch() only reads files.js.
import * as ort from "./vendor/ort.wasm.bundle.min.mjs";
import { CACHE, FILES, LIBRARY_BYTES, size } from "./files.js";
import { withoutLoop } from "./loops.js";
import { parakeet } from "./parakeet.js";
import { whisper } from "./whisper.js";

const RATE = 16000;
const LONGEST = 30 * RATE; // Whisper reads 30 s at a time; Parakeet's memory grows with the clip
const SILENCE = 0.005; // the app's gates: v2/whispy-core/src/audio.rs
const LOUDNESS = 0.05;
const STALLED_MS = 30_000;

let transcribe = null;

class Failure extends Error {
  constructor(code, message) {
    super(message);
    this.code = code;
  }
}

onmessage = async ({ data: { call, id, samples } }) => {
  try {
    if (call === "load") {
      await load(id);
      postMessage({});
    } else {
      const start = performance.now();
      const text = await read(samples);
      postMessage({ result: { text, ms: Math.round(performance.now() - start) } });
    }
  } catch (error) {
    const code = error instanceof Failure ? error.code : "engine";
    postMessage({ error: { code, message: String(error?.message ?? error) } });
  }
};

async function load(id) {
  const files = await download(id);
  ort.env.wasm.wasmBinary = files.runtime;
  // Threads need the isolation headers of vercel.json; without them, one does the work.
  ort.env.wasm.numThreads = self.crossOriginIsolated ? Math.min(8, Math.ceil(navigator.hardwareConcurrency / 2)) : 1;
  const open = async (key) => {
    const bytes = files[key];
    delete files[key]; // 650 MB: let it go as soon as the runtime has its copy
    return ort.InferenceSession.create(bytes, { executionProviders: ["wasm"] });
  };
  const sessions = { encoder: await open("encoder"), decoder: await open("decoder") };
  transcribe = { light: whisper, real: parakeet }[id](ort, sessions, files.vocabulary);
  await transcribe(new Float32Array(RATE)); // the first run is the slowest: not during a dictation
}

/** Every file of the engine, from the cache or from the network, by its key. */
async function download(id) {
  const cache = await openCache();
  const total = size(id);
  let loaded = LIBRARY_BYTES;
  let told = 0;
  const tell = (bytes) => {
    loaded += bytes;
    if (loaded < total && performance.now() - told < 100) return;
    told = performance.now();
    postMessage({ progress: { loaded, total } });
  };
  const files = {};
  const missing = [];
  for (const file of FILES[id]) {
    const kept = await cache.match(file.url);
    if (kept) {
      files[file.key] = new Uint8Array(await kept.arrayBuffer());
      tell(file.bytes);
    } else missing.push(file);
  }
  const needed = missing.reduce((sum, file) => sum + file.bytes, 0);
  const { quota = Infinity, usage = 0 } = (await navigator.storage?.estimate?.()) ?? {};
  if (needed > quota - usage) throw new Failure("storage", `${needed} bytes needed, ${quota - usage} left`);
  for (const file of missing) {
    const bytes = await fetchFile(file, tell);
    try {
      await cache.put(file.url, new Response(bytes, { headers: { "Content-Length": file.bytes } }));
    } catch (error) {
      throw new Failure("storage", `${error.message} (${file.url})`);
    }
    files[file.key] = bytes;
  }
  return files;
}

async function openCache() {
  try {
    const cache = await caches.open(CACHE);
    // Files of an earlier version of this page are of no use any more.
    const known = new Set(Object.values(FILES).flatMap((files) => files.map((file) => file.url)));
    for (const { url } of await cache.keys()) if (!known.has(url)) await cache.delete(url);
    return cache;
  } catch (error) {
    throw new Failure("storage", `no cache: ${error.message}`);
  }
}

async function fetchFile({ url, bytes: expected, sha256 }, tell) {
  const bytes = new Uint8Array(expected);
  const controller = new AbortController();
  let stalled;
  const alive = () => {
    clearTimeout(stalled);
    stalled = setTimeout(() => controller.abort(new Error("no data for 30 s")), STALLED_MS);
  };
  let at = 0;
  try {
    alive();
    // no-store: the file is kept below, not a second time in the HTTP cache.
    const response = await fetch(url, { cache: "no-store", credentials: "omit", referrerPolicy: "no-referrer", signal: controller.signal });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const reader = response.body.getReader();
    for (let chunk; !(chunk = await reader.read()).done; ) {
      bytes.set(chunk.value, at);
      at += chunk.value.length;
      tell(chunk.value.length);
      alive();
    }
    if (at !== expected) throw new Error(`${at} bytes instead of ${expected}`);
  } catch (error) {
    throw new Failure("network", `${error.message} (${url})`);
  } finally {
    clearTimeout(stalled);
  }
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  const found = Array.from(digest, (byte) => byte.toString(16).padStart(2, "0")).join("");
  if (found !== sha256) throw new Failure("network", `damaged file, SHA-256 ${found} (${url})`);
  return bytes;
}

async function read(samples) {
  const energy = new Float64Array(samples.length + 1);
  for (let i = 0; i < samples.length; i++) energy[i + 1] = energy[i] + samples[i] ** 2;
  const rms = (from, to) => Math.sqrt((energy[to] - energy[from]) / (to - from));

  const window = Math.min(samples.length, RATE / 2);
  let loudest = 0;
  for (let i = 0; window && i + window <= samples.length; i += RATE / 10) loudest = Math.max(loudest, rms(i, i + window));
  if (loudest < SILENCE) return "";
  const gain = Math.max(1, LOUDNESS / rms(0, samples.length));
  const louder = samples.map((sample) => Math.max(-1, Math.min(1, sample * gain)));

  const texts = [];
  for (let from = 0; from < louder.length; ) {
    let to = louder.length;
    if (to - from > LONGEST) {
      // Cut at the quietest 0.2 s of the last ten seconds.
      to = from + LONGEST;
      for (let i = to - 10 * RATE, quietest = Infinity; i < from + LONGEST - RATE / 5; i += RATE / 20) {
        const level = rms(i, i + RATE / 5);
        if (level < quietest) [quietest, to] = [level, i + RATE / 10];
      }
    }
    texts.push(await withoutLoop((await transcribe(louder.subarray(from, to))).trim()));
    from = to;
  }
  return texts.filter(Boolean).join(" ");
}
