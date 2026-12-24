// Log-mel features. Both models read a spectrogram, each made its own way: the
// numbers below are theirs (v2/whispy-core/src/mel.rs, openai/whisper audio.py).
const RATE = 16000;
const HOP = 160;
const WINDOW = 400;

/** Power spectrum of `size` real samples: halved while even, then summed directly. */
function spectrum(size) {
  const cos = Float64Array.from({ length: size }, (_, i) => Math.cos((2 * Math.PI * i) / size));
  const sin = Float64Array.from({ length: size }, (_, i) => -Math.sin((2 * Math.PI * i) / size));
  const re = new Float64Array(size);
  const im = new Float64Array(size);
  const scratch = new Float64Array(2 * size);
  const power = new Float64Array(size / 2 + 1);
  function transform(x, from, step, n, at) {
    if (n % 2) {
      for (let k = 0; k < n; k++) {
        let a = 0;
        let b = 0;
        for (let i = 0; i < n; i++) {
          const turn = ((i * k) % n) * step;
          a += x[from + i * step] * cos[turn];
          b += x[from + i * step] * sin[turn];
        }
        re[at + k] = a;
        im[at + k] = b;
      }
      return;
    }
    const half = n / 2;
    transform(x, from, step * 2, half, at);
    transform(x, from + step, step * 2, half, at + half);
    for (let k = 0; k < half; k++) {
      const i = at + k;
      const j = i + half;
      const a = re[j] * cos[k * step] - im[j] * sin[k * step];
      const b = re[j] * sin[k * step] + im[j] * cos[k * step];
      re[j] = re[i] - a;
      im[j] = im[i] - b;
      re[i] += a;
      im[i] += b;
    }
  }
  return (x) => {
    transform(x, 0, 1, size, 0);
    for (let k = 0; k < power.length; k++) power[k] = re[k] * re[k] + im[k] * im[k];
    return power;
  };
}

/** librosa.filters.mel(norm="slaney"): for each band, its first bin and its weights. */
function filterbank(bands, size) {
  const step = Math.log(6.4) / 27;
  const hz = (mel) => (mel < 15 ? (mel * 200) / 3 : 1000 * Math.exp(step * (mel - 15)));
  const top = 15 + Math.log(RATE / 2 / 1000) / step;
  const points = Array.from({ length: bands + 2 }, (_, i) => hz((top * i) / (bands + 1)));
  return Array.from({ length: bands }, (_, m) => {
    const [low, mid, high] = points.slice(m, m + 3);
    const weights = Array.from({ length: size / 2 + 1 }, (_, bin) => {
      const f = (RATE * bin) / size;
      return Math.max(0, Math.min((f - low) / (mid - low), (high - f) / (high - mid))) * (2 / (high - low));
    });
    const first = weights.findIndex((w) => w > 0);
    return first < 0 ? { first: 0, weights: [] } : { first, weights: weights.slice(first).filter((w) => w > 0) };
  });
}

/** `(signal, frames) => energy[band * frames + frame]`; frame t starts at signal[t * HOP]. */
function melEnergies(bands, size, window) {
  const transform = spectrum(size);
  const filters = filterbank(bands, size);
  const slice = new Float64Array(size);
  return (signal, frames) => {
    const out = new Float32Array(bands * frames);
    for (let t = 0; t < frames; t++) {
      for (let i = 0; i < size; i++) slice[i] = signal[t * HOP + i] * window[i];
      const power = transform(slice);
      for (let m = 0; m < bands; m++) {
        const { first, weights } = filters[m];
        let energy = 0;
        for (let i = 0; i < weights.length; i++) energy += power[first + i] * weights[i];
        out[m * frames + t] = energy;
      }
    }
    return out;
  };
}

/** NeMo: 128 bands, pre-emphasis, each band centred and scaled over the clip. */
export function parakeetMel() {
  const bands = 128;
  const size = 512;
  const window = new Float64Array(size);
  const margin = (size - WINDOW) / 2;
  for (let i = 0; i < WINDOW; i++) window[margin + i] = 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (WINDOW - 1));
  const energies = melEnergies(bands, size, window);
  return (samples) => {
    const valid = Math.floor(samples.length / HOP);
    const frames = valid + 1;
    const signal = new Float32Array(samples.length + size);
    for (let i = 0; i < samples.length; i++) signal[size / 2 + i] = samples[i] - 0.97 * (i ? samples[i - 1] : 0);
    const data = energies(signal, frames);
    for (let m = 0; m < bands; m++) {
      const row = data.subarray(m * frames, (m + 1) * frames);
      let mean = 0;
      for (let t = 0; t < frames; t++) row[t] = Math.log(row[t] + 2 ** -24);
      for (let t = 0; t < valid; t++) mean += row[t] / valid;
      let variance = 0;
      for (let t = 0; t < valid; t++) variance += (row[t] - mean) ** 2 / (valid - 1);
      const scale = Math.sqrt(variance) + 1e-5;
      for (let t = 0; t < frames; t++) row[t] = t < valid ? (row[t] - mean) / scale : 0;
    }
    return { data, bands, frames, valid };
  };
}

/** Whisper: 80 bands over 30 s whatever the clip, the rest being silence. */
export function whisperMel() {
  const bands = 80;
  const frames = 3000;
  const window = Float64Array.from({ length: WINDOW }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / WINDOW));
  const energies = melEnergies(bands, WINDOW, window);
  return (samples) => {
    const half = WINDOW / 2;
    const signal = new Float32Array(frames * HOP + WINDOW);
    signal.set(samples.subarray(0, frames * HOP), half);
    for (let i = 1; i <= half; i++) signal[half - i] = signal[half + i];
    // Frames past the clip hold only silence: their energy is 0, no need to compute it.
    const heard = Math.min(frames, Math.ceil((samples.length + half) / HOP) + 1);
    const energy = energies(signal, heard);
    const data = new Float32Array(bands * frames).fill(-10);
    let highest = -10;
    for (let m = 0; m < bands; m++) {
      for (let t = 0; t < heard; t++) {
        const value = Math.log10(Math.max(1e-10, energy[m * heard + t]));
        data[m * frames + t] = value;
        if (value > highest) highest = value;
      }
    }
    for (let i = 0; i < data.length; i++) data[i] = (Math.max(data[i], highest - 8) + 4) / 4;
    return { data, bands, frames };
  };
}
