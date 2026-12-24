// The light model: Whisper base, quantized to 4 and 8 bits. In French or in English: the
// model says which of the two it hears, nobody has to choose. The likeliest word each time,
// and when that gets the model stuck on the same few words, again with some chance in the
// choice, as openai/whisper does (transcribe.py, decode_with_fallback).
import { isLoop, repeats, saidOnce, WINDOW } from "./loops.js";
import { whisperMel } from "./mel.js";
import { highest } from "./parakeet.js";

const END = 50257;
const START = 50258;
const LANGUAGES = [50259, 50265]; // <|en|>, <|fr|>
const TRANSCRIBE = 50359;
const NO_SPEECH = 50362;
const NO_TIMESTAMPS = 50363;
const TEMPERATURES = [0, 0.2, 0.4, 0.6]; // openai/whisper goes to 1, where this small model writes nonsense
const LOOK_EVERY = 16; // tokens: a loop is given up as soon as it shows, not at its end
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
    const nothing = {};
    for (const name of caches) nothing[name] = new Tensor("float32", new Float32Array(0), [1, heads, 0, width]);

    /** Feeds `tokens` after those of `past`: the scores of what comes next, and the new past. */
    async function next(tokens, past) {
      const isFirst = past === nothing;
      const out = await decoder.run({
        input_ids: new Tensor("int64", BigInt64Array.from(tokens, BigInt), [1, tokens.length]),
        encoder_hidden_states: heard,
        use_cache_branch: new Tensor("bool", [!isFirst], [1]),
        ...past,
      });
      const now = {};
      for (const name of caches) {
        // The encoder's half is computed once, on the first pass.
        now[name] = isFirst || name.includes(".decoder.") ? out[name.replace("past_key_values", "present")] : past[name];
      }
      const size = out.logits.dims[2];
      return { scores: out.logits.data.slice((tokens.length - 1) * size, tokens.length * size), past: now };
    }

    const heardFirst = await next([START], nothing);
    if (probability(heardFirst.scores, NO_SPEECH) > 0.6) return "";
    const language = LANGUAGES.reduce((a, b) => (heardFirst.scores[b] > heardFirst.scores[a] ? b : a));
    const prompt = await next([language, TRANSCRIBE, NO_TIMESTAMPS], heardFirst.past);
    for (const id of NOT_FIRST) prompt.scores[id] = -Infinity;
    // The decoder has room for 448 tokens, half of it for a prompt.
    const most = Math.min(220, 20 + (TOKENS_PER_SECOND * samples.length) / 16000);

    async function decode(temperature) {
      let { scores, past } = prompt;
      const bytes = [];
      let isStuck = false;
      for (let count = 1; count <= most && !isStuck; count++) {
        const words = scores.slice(0, START);
        for (const id of NOT_SPEECH) words[id] = -Infinity;
        const token = temperature ? drawn(words, temperature) : highest(words);
        if (token === END) break;
        for (const character of pieces[token]) bytes.push(byteOf.get(character));
        if (count % LOOK_EVERY === 0) isStuck = await isLoop(Uint8Array.from(bytes.slice(-WINDOW)));
        ({ scores, past } = await next([token], past));
      }
      const spoken = Uint8Array.from(bytes);
      return { text: new TextDecoder().decode(spoken), isStuck: isStuck || (await isLoop(spoken)) };
    }

    // A few words written three times may have been said three times: another reading then hears
    // the same ones. In a loop, the words change from one reading to the next.
    const doubtful = [];
    let last;
    for (const temperature of TEMPERATURES) {
      last = await decode(temperature);
      if (last.isStuck) continue;
      const said = repeats(last.text).map((repeat) => repeat.said).join("|");
      if (!said) return last.text;
      const confirmed = doubtful.find((reading) => reading.said === said);
      if (confirmed) return confirmed.text;
      doubtful.push({ said, text: last.text });
    }
    // Nothing better: a whole reading, the least random one, rather than one given up on the way.
    return doubtful.length ? saidOnce(doubtful[0].text) : last.text;
  };
}

/** One token at random, the likeliest more often: less so as the temperature rises. */
function drawn(scores, temperature) {
  const top = scores[highest(scores)];
  const weights = scores.map((score) => Math.exp((score - top) / temperature));
  let left = Math.random() * weights.reduce((sum, weight) => sum + weight, 0);
  return Math.max(0, weights.findIndex((weight) => (left -= weight) < 0));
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
