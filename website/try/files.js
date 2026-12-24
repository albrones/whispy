// What each engine downloads: pinned addresses, real sizes, SHA-256.
//
// The models come straight from the Hugging Face Hub, where their authors publish
// them, and the runtime from the npm package served by jsDelivr: they are too heavy
// for this repository, both answer cross-origin requests, and a pinned revision or
// version cannot change. worker.js checks every file against its SHA-256 anyway.
const HUB = "https://huggingface.co";
const WHISPER = `${HUB}/onnx-community/whisper-base/resolve/27a07b4b52b3a4c5886134bb4320e93e1a4bbc7c`;
// The very files the app runs: v2/whispy-core/src/models.rs, same revision, same SHA-256.
const PARAKEET = `${HUB}/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/58ad42ca7cd6be27495249391ac7ad53db30d16e`;

// ONNX Runtime Web 1.31.1. Its JavaScript half is in vendor/; the two go together.
const RUNTIME = {
  key: "runtime",
  url: "https://cdn.jsdelivr.net/npm/onnxruntime-web@1.31.1/dist/ort-wasm-simd-threaded.wasm",
  bytes: 14_848_852,
  sha256: "4b884c203b0fa48d057be3332c65513ff85aa3c5bddd6946acc0fab7ecda001d",
};
/** Size of vendor/ort.wasm.bundle.min.mjs, which the site serves itself. */
export const LIBRARY_BYTES = 77_024;

export const FILES = {
  light: [
    RUNTIME,
    {
      key: "encoder",
      url: `${WHISPER}/onnx/encoder_model_q4.onnx`,
      bytes: 18_772_451,
      sha256: "9d4e9c31e8559e71de3e0e49d60b830951484699ef53747a4a06261bbbc8cb88",
    },
    {
      key: "decoder",
      url: `${WHISPER}/onnx/decoder_model_merged_int8.onnx`,
      bytes: 53_693_315,
      sha256: "fa3ef9902734ce5ae6f9ef2bdb2ba9a6c4b5785b09f4f420ce036573dc9d090b",
    },
    {
      key: "vocabulary",
      url: `${WHISPER}/vocab.json`,
      bytes: 1_036_584,
      sha256: "50d6a919f0a0601d56a04eb583c780d18553aa388254ba3158eb6a00f13e2c1a",
    },
  ],
  real: [
    RUNTIME,
    {
      key: "encoder",
      url: `${PARAKEET}/encoder-model.int8.onnx`,
      bytes: 652_183_999,
      sha256: "6139d2fa7e1b086097b277c7149725edbab89cc7c7ae64b23c741be4055aff09",
    },
    {
      key: "decoder",
      url: `${PARAKEET}/decoder_joint-model.int8.onnx`,
      bytes: 18_202_004,
      sha256: "eea7483ee3d1a30375daedc8ed83e3960c91b098812127a0d99d1c8977667a70",
    },
    {
      key: "vocabulary",
      url: `${PARAKEET}/vocab.txt`,
      bytes: 93_939,
      sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
    },
  ],
};

export const CACHE = "whispy-try";
/** Bytes fetched the first time, all included. */
export const size = (id) => FILES[id].reduce((sum, file) => sum + file.bytes, LIBRARY_BYTES);
