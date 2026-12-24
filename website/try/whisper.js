// The light model: Whisper base, quantized to 4 and 8 bits. Greedy decoding, in French or
// in English: the model says which of the two it hears, nobody has to choose.
import { whisperMel } from "./mel.js";
import { highest } from "./parakeet.js";

const END = 50257;
const START = 50258;
const LANGUAGES = [50259, 50265]; // <|en|>, <|fr|>
const TRANSCRIBE = 50359;
const NO_SPEECH = 50362;
const NO_TIMESTAMPS = 50363;
const TOKENS_PER_SECOND = 10; // twice a fast speaker: a model that repeats itself stops there
// Music notes, brackets, speaker dashes...: suppress_tokens in the model's generation_config.json.
const NOT_SPEECH = [
  1, 2, 7, 8, 9, 10, 14, 25, 26, 27, 28, 29, 31, 58, 59, 60, 61, 62, 63, 90, 91, 92, 93, 359, 503, 522, 542, 873, 893,
  902, 918, 922, 931, 1350, 1853, 1982, 2460, 2627, 3246, 3253, 3268, 3536, 3846, 3961, 4183, 4667, 6585, 6647, 7273,
  9061, 9383, 10428, 10929, 11938, 12033, 12331, 12562, 13793, 14157, 14635, 15265, 15618, 16553, 16604, 18362, 18956,
  20075, 21675, 22520, 26130, 26161, 26435, 28279, 29464, 31650, 32302, 32470, 36865, 42863, 47425, 49870, 50254,
];
const NOT_FIRST = [220, END]; // a lone space, or nothing at all

export function whisper({ Tensor }, { encoder, decoder }, vocabularyFile) {
  const mel = whisperMel();
  const pieces = [];
  for (const [piece, id] of Object.entries(JSON.parse(new TextDecoder().decode(vocabularyFile)))) pieces[id] = piece;
  const byteOf = bytesOfCharacters();
  const caches = decoder.inputNames.filter((name) => name.startsWith("past_key_values"));
  const layers = caches.length / 4;

  return async function transcribe(samples) {
    const { data, bands, frames } = mel(samples);
    const { last_hidden_state: heard } = await encoder.run({
      input_features: new Tensor("float32", data, [1, bands, frames]),
    });
    const [heads, width] = layers === 4 ? [6, 64] : [8, 64];
    const past = {};
    for (const name of caches) past[name] = new Tensor("float32", new Float32Array(0), [1, heads, 0, width]);

    /** Feeds `tokens` after the ones already read; the scores of what comes next. */
    async function next(tokens, isFirst = false) {
      const out = await decoder.run({
        input_ids: new Tensor("int64", BigInt64Array.from(tokens, BigInt), [1, tokens.length]),
        encoder_hidden_states: heard,
        use_cache_branch: new Tensor("bool", [!isFirst], [1]),
        ...past,
      });
      for (const name of caches) {
        // The encoder's half is computed once, on the first pass.
        if (isFirst || name.includes(".decoder.")) past[name] = out[name.replace("past_key_values", "present")];
      }
      const size = out.logits.dims[2];
      return out.logits.data.subarray((tokens.length - 1) * size, tokens.length * size);
    }

    let scores = await next([START], true);
    if (probability(scores, NO_SPEECH) > 0.6) return "";
    const language = LANGUAGES.reduce((a, b) => (scores[b] > scores[a] ? b : a));
    scores = await next([language, TRANSCRIBE, NO_TIMESTAMPS]);
    for (const id of NOT_FIRST) scores[id] = -Infinity;
    const bytes = [];
    // The decoder has room for 448 tokens, half of it for a prompt.
    const most = Math.min(220, 20 + (TOKENS_PER_SECOND * samples.length) / 16000);
    for (let count = 0; count < most; count++) {
      for (const id of NOT_SPEECH) scores[id] = -Infinity;
      const token = highest(scores.subarray(0, START));
      if (token === END) break;
      for (const character of pieces[token]) bytes.push(byteOf.get(character));
      scores = await next([token]);
    }
    return new TextDecoder().decode(Uint8Array.from(bytes));
  };
}

function probability(scores, id) {
  let sum = 0;
  for (const score of scores) sum += Math.exp(score - scores[id]);
  return 1 / sum;
}

/** The vocabulary spells bytes with printable characters (GPT-2's bytes_to_unicode). */
function bytesOfCharacters() {
  const bytes = new Map();
  let extra = 256;
  for (let byte = 0; byte < 256; byte++) {
    const isPrintable = (byte > 32 && byte < 127) || (byte > 160 && byte !== 173);
    bytes.set(String.fromCharCode(isPrintable ? byte : extra++), byte);
  }
  return bytes;
}
