// A model can get stuck on the same few words. openai/whisper sees it the same way: a text
// that repeats itself shrinks a lot once compressed, by zlib, and what people say does not.
const REPETITIVE = 2.4;
export const WINDOW = 120; // bytes, some twenty words: a loop at the end of a long text does not show in the whole

/** Does this text, in UTF-8, repeat itself, as a whole or for twenty words? */
export async function isLoop(bytes) {
  const parts = [bytes];
  for (let from = WINDOW / 2; from + WINDOW / 2 < bytes.length; from += WINDOW / 2) parts.push(bytes.subarray(from, from + WINDOW));
  for (const part of parts) if (part.length / (await compressed(part)) > REPETITIVE) return true;
  return false;
}

async function compressed(bytes) {
  const stream = new Blob([bytes]).stream().pipeThrough(new CompressionStream("deflate"));
  return (await new Response(stream).arrayBuffer()).byteLength;
}

/** The last net, for either model: in a loop, what comes three times in a row or more is kept once. */
export async function withoutLoop(text) {
  if (!(await isLoop(new TextEncoder().encode(text)))) return text;
  return saidOnce(text.replace(/(?<![\p{L}\p{N}])(\S(?:.{0,200}?\S)??)(?:[\s,.]+\1){2,}(?![\p{L}\p{N}])/gu, "$1"));
}

/**
 * What this text says three times in a row or more, by its words: too short a loop to shrink much.
 * Two words at least: "non non non" is speech, and so is "vas-y, vas-y, vas-y".
 * Where each one starts and ends, from its second time on.
 */
export function repeats(text) {
  const words = [...text.matchAll(/[\p{L}\p{N}]+(?:-[\p{L}\p{N}]+)*/gu)].map(({ 0: word, index }) => ({ word: word.toLowerCase(), from: index, to: index + word.length }));
  const found = [];
  for (let i = 0; i < words.length; i++) {
    let end = 0;
    let size = 0;
    for (let length = 2; i + 3 * length <= words.length; length++) {
      let same = i + length;
      while (same < words.length && words[same].word === words[same - length].word) same++;
      const last = same - ((same - i) % length); // whole times only
      if (last - i < 3 * length || last <= end) continue;
      if (words.slice(i, i + length).every(({ word }) => word === words[i].word)) continue;
      [end, size] = [last, length];
    }
    if (!end) continue;
    const said = words.slice(i, i + size);
    found.push({ said: said.map(({ word }) => word).join(" "), from: said.at(-1).to, to: words[end - 1].to });
    i = end - 1;
  }
  return found;
}

/** The same text, with each of its repeats() said once, and those that this brings together. */
export function saidOnce(text) {
  const found = repeats(text);
  if (!found.length) return text;
  return saidOnce(found.reduceRight((left, { from, to }) => left.slice(0, from) + left.slice(to), text));
}
