// The engine of "Try it yourself": speech to text in the visitor's browser.
//
//   MODELS                                  { light: { name, bytes }, real: { name, bytes } }
//   support()                               { light, real, reason }: what this device can run
//   isCached(id)                            is everything already on this device?
//   load(id, { onProgress, signal })        onProgress({ loaded, total }), in bytes
//   transcribe(samples)                     mono 16 kHz Float32Array -> { text, ms }
//   unload()                                frees the memory; the files stay on the device
//
// Importing this module downloads nothing: only load() does. The sound and the text
// stay in this page and its worker. A model being loaded takes over once it is ready:
// until then, or if it fails, the one before keeps transcribing.
//
// A failure is an Error with a `code`:
//   "network"      the download was cut, refused, or arrived damaged; load() again resumes
//                  after the files already complete
//   "storage"      no room left on this device, or storage is forbidden
//   "engine"       the browser could not run the model (memory, most often)
//   "not-loaded"   transcribe() without a loaded model
// Cancelling, by `signal`, by unload() or by another load(), rejects with an AbortError.
//
// The `reason` of support() is the first thing missing for what is false:
//   "browser"  too old, or not a secure page     "mobile"   the real model on a phone or tablet
//   "memory"   under 8 GB                         "storage"  no room for the files
import { CACHE, FILES, size } from "./files.js";

export const MODELS = {
  light: { name: "Whisper base", bytes: size("light") },
  real: { name: "Parakeet TDT 0.6B v3", bytes: size("real") },
};

let active = null; // the engine in use: see start()
let loading = null; // the one being prepared

export async function support() {
  const isAble = isSecureContext && canRunSimd() && "caches" in self && "CompressionStream" in self;
  if (!isAble) return { light: false, real: false, reason: "browser" };
  const reason = await whyNotReal();
  return reason ? { light: true, real: false, reason } : { light: true, real: true };
}

async function whyNotReal() {
  // An iPad says it is a Mac, but no Mac has a touch screen.
  const isMobile = /Android|iPhone|iPad|Mobile/i.test(navigator.userAgent) || (/Mac/.test(navigator.platform) && navigator.maxTouchPoints > 1);
  if (isMobile) return "mobile";
  // Only Chromium says; the others are given a chance. So is Brave, which answers at random.
  if (!navigator.brave && navigator.deviceMemory < 8) return "memory";
  if (await isCached("real")) return null;
  const { quota = Infinity, usage = 0 } = (await navigator.storage?.estimate?.()) ?? {};
  return quota - usage < MODELS.real.bytes ? "storage" : null;
}

/** A function of the smallest module that uses 128-bit SIMD, which the runtime needs. */
function canRunSimd() {
  const bytes = [0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 123, 3, 2, 1, 0, 10, 10, 1, 8, 0, 65, 0, 253, 15, 253, 98, 11];
  return typeof WebAssembly === "object" && WebAssembly.validate(Uint8Array.from(bytes));
}

export async function isCached(id) {
  try {
    if (!(await caches.has(CACHE))) return false;
    const cache = await caches.open(CACHE);
    const found = await Promise.all(FILES[id].map((file) => cache.match(file.url)));
    return found.every(Boolean);
  } catch {
    return false;
  }
}

export async function load(id, { onProgress, signal } = {}) {
  signal?.throwIfAborted();
  if (!FILES[id]) throw new TypeError(`unknown model: ${id}`);
  loading?.stop();
  if (active?.id === id) return onProgress?.({ loaded: size(id), total: size(id) });
  const engine = start(id);
  const cancel = () => engine.stop(signal.reason);
  signal?.addEventListener("abort", cancel);
  loading = engine;
  try {
    await engine.ask({ call: "load", id }, onProgress);
  } catch (error) {
    engine.stop(); // and with it, its downloads
    throw error;
  } finally {
    signal?.removeEventListener("abort", cancel);
    if (loading === engine) loading = null;
  }
  const before = active;
  active = engine;
  before?.queue.then(() => before.stop()); // once the dictation it is reading is done
}

export async function transcribe(samples) {
  const engine = active;
  if (!engine) throw failure("not-loaded", "load() a model first");
  const turn = engine.queue.then(() => engine.ask({ call: "transcribe", samples }));
  engine.queue = turn.catch(() => {});
  try {
    return await turn;
  } catch (error) {
    // A runtime that failed once does not recover: the next load() starts a new one.
    if (error.code === "engine") {
      engine.stop();
      if (active === engine) active = null;
    }
    throw error;
  }
}

export async function unload() {
  loading?.stop();
  active?.stop();
  active = null;
}

/** A worker that answers one question at a time, until it is stopped. */
function start(id) {
  const worker = new Worker(new URL("worker.js", import.meta.url), { type: "module" });
  let stop;
  const stopped = new Promise((_, reject) => {
    stop = (reason = new DOMException("engine stopped", "AbortError")) => {
      worker.terminate();
      reject(reason);
    };
  });
  stopped.catch(() => {});
  const ask = (message, onProgress) => {
    const answer = new Promise((resolve, reject) => {
      worker.onmessage = ({ data }) => {
        if (data.progress) onProgress?.(data.progress);
        else if (data.error) reject(failure(data.error.code, data.error.message));
        else resolve(data.result);
      };
      worker.onerror = (event) => {
        event.preventDefault();
        reject(failure("engine", event.message || "the worker did not start"));
      };
      worker.postMessage(message);
    });
    return Promise.race([answer, stopped]);
  };
  return { id, ask, stop, queue: Promise.resolve() };
}

function failure(code, message) {
  return Object.assign(new Error(message), { code });
}
