// The microphone of the trial: samples kept in memory, handed over as 16 kHz mono, never sent.
const RATE = 16000;
// People let go on their last syllable: listen a little longer.
const TAIL_MS = 150;
// The app's silence gate (v2/whispy-core/src/audio.rs): the loudest half second under this level.
const SILENCE_RMS = 0.005;
const WINDOW = RATE / 2;
// A phone call or a locked screen can leave the audio asleep for good.
const WAKE_MS = 3000;

function rms(samples) {
  let sum = 0;
  for (const sample of samples) sum += sample * sample;
  return Math.sqrt(sum / (samples.length || 1));
}

export function isSilence(samples) {
  for (let start = 0; ; start += WINDOW / 5) {
    if (rms(samples.subarray(start, start + WINDOW)) >= SILENCE_RMS) return false;
    if (start + WINDOW >= samples.length) return true;
  }
}

// The microphone is recorded at its own rate, then converted: a 16 kHz AudioContext refuses the
// microphone in Firefox before 148 (bugzilla.mozilla.org 1674892). Same windowed sinc as the app
// (v2/whispy2/src/resample.rs): Chromium and WebKit convert without a filter, and what the
// microphone hears above 8 kHz, every « s » for one, would fold back onto the speech.
export function to16k(input, rate) {
  if (rate === RATE) return input;
  const step = rate / RATE;
  const cutoff = 0.92 / Math.max(1, step);
  const half = Math.ceil(16 * Math.max(1, step));
  // An output sample falls on, or between, two input samples, in a few ways only: 1 from 48 kHz,
  // 160 from 44.1 kHz. One set of weights for each.
  const weights = new Map();
  const weigh = (offset) =>
    Float32Array.from({ length: 2 * half + 1 }, (_, k) => {
      const x = Math.PI * (k - half - offset);
      const sinc = x ? Math.sin(x * cutoff) / x : cutoff;
      return Math.abs(x) < Math.PI * half ? sinc * 0.5 * (1 + Math.cos(x / half)) : 0;
    });
  const output = new Float32Array(Math.floor(input.length / step));
  for (let i = 0; i < output.length; i++) {
    const phase = (i * rate) % RATE;
    const from = (i * rate - phase) / RATE - half;
    if (!weights.has(phase)) weights.set(phase, weigh(phase / RATE));
    const row = weights.get(phase);
    let sum = 0;
    for (let k = Math.max(0, -from); k < row.length && from + k < input.length; k++) sum += input[from + k] * row[k];
    output[i] = sum;
  }
  return output;
}

function join(chunks) {
  const whole = new Float32Array(chunks.reduce((sum, chunk) => sum + chunk.length, 0));
  let at = 0;
  for (const chunk of chunks) {
    whole.set(chunk, at);
    at += chunk.length;
  }
  return whole;
}

/** Asks for the microphone. Rejects with the DOMException of getUserMedia. */
export async function openMic(onLevel) {
  if (!navigator.mediaDevices) throw new DOMException("no secure context", "NotAllowedError");
  const stream = await navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1 } });
  const [track] = stream.getAudioTracks();
  let context;
  let node;
  try {
    // Created once the microphone is open: Safari lets a page that records start its audio.
    context = new AudioContext();
    await context.audioWorklet.addModule(new URL("./recorder.js", import.meta.url));
    node = new AudioWorkletNode(context, "whispy-recorder", { channelCount: 1, channelCountMode: "explicit" });
    context.createMediaStreamSource(stream).connect(node).connect(context.destination);
  } catch (error) {
    track.stop();
    context?.close();
    throw error;
  }

  let chunks = [];
  let ended = null;
  node.port.onmessage = ({ data }) => {
    if (data === "end") return ended?.();
    chunks.push(data);
    onLevel(rms(data));
  };

  return {
    get live() {
      return track.readyState === "live" && context.state !== "closed";
    },
    /** Rejects when the audio does not wake up. */
    async start() {
      chunks = [];
      if (context.state !== "running") {
        const late = new Promise((_, reject) => setTimeout(() => reject(new Error("the audio did not wake up")), WAKE_MS));
        await Promise.race([context.resume(), late]);
      }
      node.port.postMessage("start");
    },
    /** Resolves with what was said since start(), a Float32Array at 16 kHz. */
    async stop() {
      await new Promise((next) => setTimeout(next, TAIL_MS));
      await new Promise((next) => {
        ended = next;
        node.port.postMessage("stop");
        // The audio thread is gone when the microphone was unplugged: keep what came.
        setTimeout(next, 500);
      });
      const said = chunks;
      chunks = [];
      return to16k(join(said), context.sampleRate);
    },
    cancel() {
      node.port.postMessage("cancel");
      chunks = [];
    },
    close() {
      track.stop();
      chunks = [];
      if (context.state !== "closed") context.close();
    },
  };
}
