// A stand-in for website/try/engine.js, for the tests only: it keeps its contract and its error
// codes, and transcribes nothing. tests/trial/serve.py serves it; it is outside website/, so it is
// never published. The address of the page picks what happens: /?fake=slow,no-real
//   slow       the downloads last long enough to be looked at
//   cached     both models are already on the device
//   cut        the first download of each model loses the network halfway
//   full       there is no room for the light model
//   no-light   this browser runs no model        no-real      a phone, too small for the real one
//   no-memory  too little memory for the real one               no-room  too little space for it
//   real-fails the real one downloads, then does not start
//   deaf       nothing is understood             text-fails   the first transcription throws
const asked = new Set((new URLSearchParams(location.search).get("fake") ?? "").split(","));
const wait = (ms) => new Promise((next) => setTimeout(next, ms));
const cached = new Set(asked.has("cached") ? ["light", "real"] : []);
const cutOnce = new Set(asked.has("cut") ? ["light", "real"] : []);
const failure = (code) => Object.assign(new Error(`fake ${code} failure`), { code });
const SENTENCES = ["Bonjour, je dicte ma première phrase.", "And this is my second one, in English."];

// What the tests read: every call, and the sound received.
export const calls = (globalThis.fakeEngineCalls = []);
let current = null;

export const MODELS = {
  light: { name: "Fake light", bytes: 88_400_000 },
  real: { name: "Fake real", bytes: 685_400_000 },
};

export async function support() {
  if (asked.has("no-light")) return { light: false, real: false, reason: "browser" };
  const reasons = { "no-real": "mobile", "no-memory": "memory", "no-room": "storage" };
  const missing = Object.keys(reasons).find((name) => asked.has(name));
  return missing ? { light: true, real: false, reason: reasons[missing] } : { light: true, real: true };
}

export async function isCached(id) {
  return cached.has(id);
}

export async function load(id, { onProgress, signal } = {}) {
  calls.push({ load: id });
  if (current === id) return;
  if (asked.has("full") && id === "light") throw failure("storage");
  const total = MODELS[id].bytes;
  const steps = cached.has(id) ? 0 : asked.has("slow") ? 100 : 10;
  for (let i = 1; i <= steps; i++) {
    await wait(asked.has("slow") ? 40 : 10);
    signal?.throwIfAborted();
    if (i > steps / 2 && cutOnce.delete(id)) throw failure("network");
    onProgress?.({ loaded: (total * i) / steps, total });
  }
  await wait(100);
  signal?.throwIfAborted();
  cached.add(id);
  if (id === "real" && asked.has("real-fails")) throw failure("engine");
  current = id;
}

export async function transcribe(samples) {
  calls.push({ transcribe: current, seconds: samples.length / 16000, float32: samples instanceof Float32Array });
  await wait(asked.has("slow") ? 800 : 50);
  if (!current) throw failure("not-loaded");
  if (asked.delete("text-fails")) {
    current = null;
    throw failure("engine");
  }
  const said = calls.filter((call) => call.transcribe).length - 1;
  return { text: asked.has("deaf") ? "" : SENTENCES[said % SENTENCES.length], ms: 640 };
}

export async function unload() {
  calls.push({ unload: true });
  current = null;
}
