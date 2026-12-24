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
// microphone in Firefox before 148 (bugzilla.mozilla.org 1674892).
async function convert(chunks, rate) {
  const length = chunks.reduce((sum, chunk) => sum + chunk.length, 0);
  if (!length) return new Float32Array(0);
  const offline = new OfflineAudioContext(1, Math.ceil((length * RATE) / rate), RATE);
  const buffer = offline.createBuffer(1, length, rate);
  let at = 0;
  for (const chunk of chunks) {
    buffer.copyToChannel(chunk, 0, at);
    at += chunk.length;
  }
  const source = offline.createBufferSource();
  source.buffer = buffer;
  source.connect(offline.destination);
  source.start();
  return (await offline.startRendering()).getChannelData(0);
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
      return convert(said, context.sampleRate);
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
