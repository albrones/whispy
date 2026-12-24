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
  return text.replace(/(?<![\p{L}\p{N}])(\S(?:.{0,200}?\S)??)(?:[\s,.]+\1){2,}(?![\p{L}\p{N}])/gu, "$1");
}
