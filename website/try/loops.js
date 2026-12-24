// A model can get stuck on the same few words. openai/whisper sees it the same way: a text
// that repeats itself shrinks a lot once compressed, by zlib, and what people say does not.
const REPETITIVE = 2.4;

/** Does this text, in UTF-8, only repeat itself? */
export async function isLoop(bytes) {
  const compressed = new Blob([bytes]).stream().pipeThrough(new CompressionStream("deflate"));
  return bytes.length / (await new Response(compressed).arrayBuffer()).byteLength > REPETITIVE;
}

/** The last net, for either model: in a loop, what comes three times in a row or more is kept once. */
export async function withoutLoop(text) {
  if (!(await isLoop(new TextEncoder().encode(text)))) return text;
  return text.replace(/(?<![\p{L}\p{N}])(\S(?:.{0,200}?\S)??)(?:[\s,.]+\1){2,}(?![\p{L}\p{N}])/gu, "$1");
}
