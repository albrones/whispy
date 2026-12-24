// The trial of the home page: its screens and its two gestures. home.js imports this file at the
// first click on « Try it yourself », never before: until then the page fetches nothing for it.
// engine.js transcribes on the device; its contract is in openspec/specs/promotional-website/spec.md.
import * as engine from "./engine.js";
import { isSilence, openMic } from "./mic.js";

const $ = (id) => document.getElementById(id);
const text = JSON.parse($("page-data").textContent).try;
const language = document.documentElement.lang;
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const box = $("try-box");
const talk = $("try-talk");
const bars = [...$("try-pill").children];

const LIMIT_S = 30; // one dictation
const SHORTEST_S = 0.3; // under this a press is a tap, not a sentence
const IDLE_MS = 60_000; // then the microphone is closed

// A site cannot read Fn. A modifier alone types nothing, scrolls nothing and is not a letter a
// screen reader uses; it is also a key the app offers (Right Option) or its default (Right Ctrl).
const apple = /mac|iphone|ipad/i.test(navigator.userAgentData?.platform || navigator.platform || "");
const KEY = apple ? "AltRight" : "ControlRight";

const fill = (sentence, values) => sentence.replace(/\{(\w+)\}/g, (_, name) => values[name]);
const size = (bytes) =>
  new Intl.NumberFormat(language, { style: "unit", unit: "megabyte", maximumFractionDigits: 0 }).format(bytes / 1e6);
const seconds = (ms) =>
  new Intl.NumberFormat(language, { style: "unit", unit: "second", unitDisplay: "long", maximumFractionDigits: 1 }).format(ms / 1000);

let session = null; // the AbortController of the open trial
let phase = "loading"; // loading, ready, asking, listening, working or broken
let message = "";
let mode = "hold";
let micProblem = "";
let loadProblem = "";
let canRetry = true;

/* ---- what is on screen ---- */
function render() {
  const problem = phase === "broken" ? loadProblem : micProblem;
  box.dataset.phase = phase;
  box.dataset.mode = mode;
  box.toggleAttribute("data-problem", !!problem);
  // Said aloud while the microphone is open, « Listening » would be transcribed too.
  $("try-status").ariaLive = phase === "listening" ? "off" : "polite";
  if (problem && phase !== "loading") $("try-status").textContent = "";
  else if ($("try-status").textContent !== message) $("try-status").textContent = message;
  if (problem !== $("try-problem-text").textContent) $("try-problem-text").textContent = problem;
  const pressed = document.activeElement === $("try-again");
  $("try-problem").hidden = !problem;
  $("try-again").hidden = phase === "broken" && !canRetry;

  const speaking = phase === "listening" || phase === "asking";
  const label = mode === "hold" ? (speaking ? "talk_release" : "talk_hold") : speaking ? "talk_stop" : "talk_press";
  if (talk.textContent !== text[label]) talk.textContent = text[label];
  // Not `disabled`, which would take the keyboard focus away in the middle of a dictation.
  talk.ariaDisabled = phase === "loading" || phase === "working";
  $("try-real-start").ariaDisabled = phase === "loading";
  if (pressed && !problem) talk.focus({ preventScroll: true });
}
function show(next, words = message) {
  phase = next;
  message = words;
  render();
}
function showKey() {
  const key = document.createElement("kbd");
  key.textContent = apple ? text.right_option : text.right_ctrl;
  const [before, after] = text[`key_${mode}`].split("{key}");
  $("try-key").replaceChildren(before, key, after);
}
function level(loudness) {
  const height = phase === "listening" ? Math.min(1, Math.sqrt(loudness) * 2.4) : 0;
  bars.forEach((bar, k) => {
    const shape = 1 - Math.abs(k - 5) / 6;
    // Less motion: the bars stand still and light up from the middle, like a meter.
    bar.classList.toggle("rest", calm.matches && height < 1 - shape);
    bar.style.height = calm.matches ? `${8 + 26 * shape}px` : `${6 + 30 * height * shape * (0.75 + 0.25 * Math.random())}px`;
  });
}
function write(sentence) {
  const line = document.createElement("p");
  line.textContent = sentence;
  $("try-text").querySelector(".try-example")?.setAttribute("hidden", "");
  $("try-text").append(line);
  $("try-text").scrollTop = $("try-text").scrollHeight;
}

/* ---- the models ---- */
// The engine gives its failures a `code`, and support() a `reason`: see its first lines.
const LOAD_PROBLEMS = { network: "cut", storage: "full" };
const REAL_PROBLEMS = { mobile: "real_mobile", memory: "real_memory", storage: "real_full" };

async function download(id, bar, count, signal, onDone = () => {}) {
  const cached = await engine.isCached(id).catch(() => false);
  signal.throwIfAborted();
  const expected = engine.MODELS[id].bytes;
  const progress = ({ loaded, total }) => {
    if (signal.aborted) return;
    const all = total || expected;
    if (loaded >= all) {
      bar.removeAttribute("value"); // on the device, being started: no more to count
      count.textContent = "";
      return onDone();
    }
    bar.max = all;
    bar.value = loaded;
    count.textContent = fill(text.count, { loaded: size(loaded), total: size(all) });
  };
  bar.removeAttribute("value");
  count.textContent = "";
  if (!cached) progress({ loaded: 0, total: expected });
  return { cached, done: engine.load(id, { signal, onProgress: cached ? () => {} : progress }) };
}

async function loadLight() {
  const { signal } = session;
  show("loading", text.checking);
  try {
    const able = await engine.support();
    signal.throwIfAborted();
    if (!able.light) {
      canRetry = false;
      loadProblem = text.unsupported;
      closeMic();
      return show("broken");
    }
    // Said now, not after a download that lasts minutes on a phone.
    if (!able.real) realRow({ note: realProblem(able.reason) });
    const started = () => show("loading", text.starting);
    const { cached, done } = await download("light", $("try-bar"), $("try-count"), signal, started);
    show("loading", cached ? text.opening : text.downloading);
    await done;
    signal.throwIfAborted();
    show("ready", text.ready);
    if (able.real) await offerReal();
    else realRow({ note: whyNotReal(able.reason) });
  } catch (error) {
    if (signal.aborted) return;
    console.error(error);
    loadProblem = text[LOAD_PROBLEMS[error.code] ?? "failed"];
    show("broken");
  }
}

let realDownload = null;
let light = Promise.resolve(); // settled when the light version is back, see stop()

function aboutReal(on) {
  $("try-about-light").hidden = on;
  $("try-about-real").hidden = !on;
}
function realRow({ button = "", loading = false, note = "" }) {
  $("try-real-start").textContent = button;
  $("try-real-start").hidden = !button;
  $("try-real-load").hidden = !loading;
  $("try-real-note").textContent = note;
}
const realProblem = (reason) => text[REAL_PROBLEMS[reason] ?? "real_impossible"];
const whyNotReal = (reason) => `${realProblem(reason)} ${text.light_works}`;
async function offerReal(note = text.real_note) {
  const cached = await engine.isCached("real").catch(() => false);
  if (cached && note === text.real_note) note = "";
  realRow({ button: cached ? text.real_cached : fill(text.real, { size: size(engine.MODELS.real.bytes) }), note });
}
async function loadReal() {
  if (phase === "loading" || realDownload) return;
  const { signal: open } = session;
  realDownload = new AbortController();
  const { signal } = realDownload;
  realRow({ loading: true, note: text.real_loading });
  $("try-real-cancel").focus();
  try {
    await (await download("real", $("try-real-bar"), $("try-real-count"), signal)).done;
    signal.throwIfAborted();
    realRow({ note: text.real_on });
    aboutReal(true);
  } catch (error) {
    if (open.aborted) return;
    // Cancelled here, or by the engine when it had to bring the light version back.
    if (signal.aborted || error.name === "AbortError") await offerReal();
    else {
      console.error(error);
      if (error.code === "network") await offerReal(`${text.real_cut} ${text.light_works}`);
      else realRow({ note: whyNotReal(error.code) });
    }
  } finally {
    if (!open.aborted) {
      realDownload = null;
      if (document.activeElement === document.body) talk.focus({ preventScroll: true });
    }
  }
}

/* ---- the microphone ---- */
const MIC_PROBLEMS = { NotAllowedError: "mic_refused", SecurityError: "mic_refused", NotFoundError: "mic_missing" };
let mic = null;
let asking = null;
let idle = 0;

function askMic() {
  if (mic?.live) return Promise.resolve();
  mic?.close();
  mic = null;
  // `session` is read when the answer comes: the trial may have been closed, then opened again.
  asking ??= openMic(level)
    .then(
      (opened) => {
        if (session.signal.aborted) return opened.close();
        mic = opened;
        micProblem = "";
        rest();
      },
      (error) => {
        if (!session.signal.aborted) micProblem = text[MIC_PROBLEMS[error.name] ?? "mic_busy"];
      }
    )
    .finally(() => {
      asking = null;
      if (!session.signal.aborted) render();
    });
  return asking;
}
function closeMic() {
  clearTimeout(idle);
  mic?.close();
  mic = null;
}
function rest() {
  clearTimeout(idle);
  if (document.hidden) closeMic();
  else idle = setTimeout(closeMic, IDLE_MS);
}

/* ---- one dictation ---- */
let wanted = false; // still held, or not stopped yet
let limit = 0;
let since = 0;

async function start() {
  if (phase !== "ready") return;
  const { signal } = session;
  wanted = true;
  show("asking", mic?.live ? text.ready : text.asking);
  const wasOpen = mic?.live;
  await askMic();
  if (signal.aborted) return;
  if (!mic) return show("ready", text.ready);
  // The browser's question came in between: nobody is holding any more.
  if (!wanted) return show("ready", wasOpen ? text.short : text.mic_ready);
  clearTimeout(idle);
  try {
    await mic.start();
  } catch (error) {
    if (signal.aborted) return;
    console.error(error);
    if (mic) micProblem = text.mic_busy;
    closeMic();
  }
  if (signal.aborted) return;
  if (!mic) return show("ready", text.ready); // or the page was hidden meanwhile
  since = performance.now();
  limit = setTimeout(() => stop(true), LIMIT_S * 1000);
  show("listening", text.listening);
  if (!wanted) stop();
}
async function stop(atLimit = false) {
  wanted = false;
  if (phase !== "listening") return;
  const { signal } = session;
  const lasted = (performance.now() - since) / 1000;
  clearTimeout(limit);
  show("working", text.working);
  level(0);
  let result = text.text_failed;
  try {
    const samples = await mic.stop();
    if (lasted < SHORTEST_S) result = mode === "hold" ? text.short : text.nothing;
    else if (isSilence(samples)) result = text.nothing;
    else {
      await light;
      const { text: said, ms } = await engine.transcribe(samples);
      if (signal.aborted) return;
      result = text.nothing;
      if (said.trim()) {
        write(said.trim());
        result = atLimit ? text.written_limit : fill(text.written, { time: seconds(ms) });
      }
    }
  } catch (error) {
    if (signal.aborted) return;
    console.error(error);
    // An engine that failed is gone, and with it the real model: the light version comes back.
    light = engine.load("light").catch(console.error);
    if (!$("try-about-real").hidden) realRow({ note: whyNotReal() });
    aboutReal(false);
  }
  if (signal.aborted) return;
  rest();
  show("ready", result);
}
function cancel() {
  wanted = false;
  if (phase !== "listening") return;
  clearTimeout(limit);
  mic.cancel();
  level(0);
  rest();
  show("ready", text.ready);
}
const toggle = () => (phase === "listening" || phase === "asking" ? stop() : start());

/* ---- the gestures: the button ---- */
let byPointer = false;
let released = 0;
talk.onpointerdown = (e) => {
  if (e.button || !e.isPrimary) return;
  clearTimeout(released);
  byPointer = true;
  if (mode !== "hold") return;
  talk.setPointerCapture(e.pointerId);
  start();
};
talk.onpointerup = talk.onpointercancel = () => {
  if (mode === "hold") stop();
  released = setTimeout(() => (byPointer = false), 400); // after the click that ends this press
};
let byKeyboard = false;
talk.onkeydown = (e) => {
  if (mode !== "hold" || (e.key !== " " && e.key !== "Enter")) return;
  e.preventDefault();
  if (e.repeat) return;
  byKeyboard = true;
  start();
};
talk.onkeyup = (e) => {
  if (mode !== "hold" || (e.key !== " " && e.key !== "Enter")) return;
  e.preventDefault();
  byKeyboard = false;
  stop();
};
// The release of a key is told to whatever has the focus then, not to this button.
talk.onblur = () => {
  if (byKeyboard) stop();
  byKeyboard = false;
};
talk.onclick = () => {
  // A screen reader or a switch clicks without pressing: it cannot hold, so it always toggles.
  if (mode === "toggle" || !byPointer) toggle();
};
talk.oncontextmenu = (e) => e.preventDefault(); // a long press on a phone

/* ---- the gestures: the key ---- */
let keyDown = false;
function onScreen() {
  const area = box.getBoundingClientRect();
  return area.bottom > 0 && area.top < innerHeight;
}
function listenToKey(signal) {
  addEventListener(
    "keydown",
    (e) => {
      if (e.code !== KEY) {
        // With another key it is a shortcut, such as Ctrl+C: not for us. But a letter that comes
        // without the modifier being held is typed by an app: see below.
        if (!keyDown || !(apple ? e.altKey : e.ctrlKey)) return;
        cancel();
        keyDown = false;
        return;
      }
      const modifiers = [e.ctrlKey, e.altKey, e.metaKey, e.shiftKey].filter(Boolean).length;
      if (e.repeat || modifiers > 1 || !onScreen()) return;
      keyDown = true;
      if (mode === "hold") start();
      else toggle();
    },
    { signal }
  );
  addEventListener(
    "keyup",
    (e) => {
      if (e.code !== KEY || !keyDown) return;
      keyDown = false;
      if (mode === "hold") stop();
    },
    { signal }
  );
  // The Whispy app, set on this same key, types here what it hears. On a Mac its spaces do not come
  // from the space bar: they must not press a button, nor scroll the trial off the screen.
  for (const kind of ["keydown", "keyup"]) {
    addEventListener(
      kind,
      (e) => {
        if (e.key !== " " || !e.code || e.code === "Space") return;
        e.preventDefault();
        e.stopImmediatePropagation();
      },
      { signal, capture: true }
    );
  }
  // The release of a key is never told to a window that lost the focus.
  addEventListener(
    "blur",
    () => {
      if (keyDown && mode === "hold") stop();
      keyDown = false;
    },
    { signal }
  );
  document.addEventListener(
    "visibilitychange",
    () => {
      if (!document.hidden) return;
      if (phase === "listening") stop();
      else if (phase !== "working") closeMic(); // rest() does it once the text is written
    },
    { signal }
  );
}

$("try-mode").onchange = (e) => {
  if (phase === "listening") cancel();
  mode = e.target.value;
  showKey();
  render();
};
$("try-again").onclick = () => {
  if (phase === "broken") loadLight();
  if (!mic) askMic();
};
$("try-real-start").onclick = loadReal;
$("try-real-cancel").onclick = () => realDownload?.abort();

/* ---- opened and closed by home.js ---- */
export function open() {
  session = new AbortController();
  mode = $("try-mode").querySelector(":checked").value;
  micProblem = loadProblem = "";
  canRetry = true;
  light = Promise.resolve();
  aboutReal(false);
  realRow({ button: fill(text.real, { size: size(engine.MODELS.real.bytes) }), note: text.real_note });
  showKey();
  level(0);
  listenToKey(session.signal);
  loadLight();
  askMic();
}
/** Forgets everything: the sound, the text, the models in memory (their files stay cached). */
export function close() {
  session.abort();
  realDownload?.abort();
  realDownload = null;
  clearTimeout(limit);
  wanted = keyDown = false;
  closeMic();
  for (const line of $("try-text").querySelectorAll("p:not(.try-example)")) line.remove();
  $("try-text").querySelector(".try-example").hidden = false;
  engine.unload().catch(console.error);
}
