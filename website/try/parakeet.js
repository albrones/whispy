// The real model: Parakeet TDT 0.6b v3, the app's own files, decoded the way the app
// does (a port of v2/whispy-core/src/parakeet.rs, without its emoji second look).
import { parakeetMel } from "./mel.js";

const MARGIN = 4000; // 0.25 s of silence on each side, as in the app
const STATE = [2, 1, 640];
const MAX_TOKENS_PER_FRAME = 10;

export function parakeet({ Tensor }, { encoder, decoder }, vocabularyFile) {
  const mel = parakeetMel();
  const vocabulary = [];
  for (const line of new TextDecoder().decode(vocabularyFile).split("\n")) {
    const cut = line.lastIndexOf(" ");
    if (cut > 0) vocabulary[Number(line.slice(cut + 1))] = line.slice(0, cut).replaceAll("\u2581", " ");
  }
  const blank = vocabulary.indexOf("<blk>");

  return async function transcribe(samples) {
    const framed = new Float32Array(samples.length + 2 * MARGIN);
    framed.set(samples, MARGIN);
    const { data, bands, frames, valid } = mel(framed);
    const heard = await encoder.run({
      audio_signal: new Tensor("float32", data, [1, bands, frames]),
      length: new Tensor("int64", BigInt64Array.of(BigInt(valid)), [1]),
    });
    const [, width, steps] = heard.outputs.dims;
    const count = Math.min(steps, Number(heard.encoded_lengths.data[0]));
    const encoded = heard.outputs.data;

    const zero = () => new Tensor("float32", new Float32Array(STATE[0] * STATE[2]), STATE);
    let states = [zero(), zero()];
    let previous = blank;
    let text = "";
    for (let t = 0, emitted = 0; t < count; ) {
      const frame = Float32Array.from({ length: width }, (_, d) => encoded[d * steps + t]);
      const out = await decoder.run({
        encoder_outputs: new Tensor("float32", frame, [1, width, 1]),
        targets: new Tensor("int32", Int32Array.of(previous), [1, 1]),
        target_length: new Tensor("int32", Int32Array.of(1), [1]),
        input_states_1: states[0],
        input_states_2: states[1],
      });
      const logits = out.outputs.data;
      const token = highest(logits.subarray(0, vocabulary.length));
      const duration = highest(logits.subarray(vocabulary.length));
      if (token !== blank) {
        states = [out.output_states_1, out.output_states_2];
        previous = token;
        text += vocabulary[token];
        emitted++;
      }
      if (duration > 0 || token === blank || emitted === MAX_TOKENS_PER_FRAME) {
        t += Math.max(1, duration);
        emitted = 0;
      }
    }
    return text.replace(/\s(?![\p{L}\p{N}_])/gu, "");
  };
}

export function highest(values) {
  let best = 0;
  for (let i = 1; i < values.length; i++) if (values[i] > values[best]) best = i;
  return best;
}
