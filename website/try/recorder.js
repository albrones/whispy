// Runs on the browser's audio thread: hands the microphone's samples to mic.js in small batches.
const BATCH = 1024;

class Recorder extends AudioWorkletProcessor {
  constructor() {
    super();
    this.on = false;
    this.empty();
    this.port.onmessage = ({ data }) => {
      this.on = data === "start";
      if (data === "start") this.empty();
      if (data === "stop") {
        this.send();
        this.port.postMessage("end");
      }
    };
  }
  empty() {
    this.batch = new Float32Array(BATCH);
    this.filled = 0;
  }
  send() {
    if (this.filled) this.port.postMessage(this.batch.slice(0, this.filled));
    this.filled = 0;
  }
  // The outputs are left as they are, which is silence: the voice is never played back.
  process([[channel]]) {
    if (!this.on || !channel) return true;
    for (const sample of channel) {
      this.batch[this.filled++] = sample;
      if (this.filled === BATCH) this.send();
    }
    return true;
  }
}
registerProcessor("whispy-recorder", Recorder);
