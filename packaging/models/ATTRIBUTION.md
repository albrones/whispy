Copies of the speech models Whispy downloads at first launch. Whispy fetches
them from Hugging Face; it comes here only when a file is gone from there or
is no longer the one it expects. The files are unmodified copies, byte for byte,
checked against the SHA-256 pinned in `v2/whispy-core/src/models.rs`.

This is not a version of Whispy: the app is in the
[latest release](https://github.com/albrones/whispy/releases/latest).

## Parakeet TDT 0.6B v3

`encoder-model.int8.onnx`, `decoder_joint-model.int8.onnx`, `vocab.txt`

- Copyright (c) NVIDIA Corporation. Model:
  <https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3>
- Licensed under the Creative Commons Attribution 4.0 International License
  (CC-BY-4.0): <https://creativecommons.org/licenses/by/4.0/>. Provided as is,
  without warranties, as section 5 of that license says.
- Changes to NVIDIA's original: exported to ONNX and quantized to int8 by
  `istupakov`, published under the same license at
  <https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx> (revision
  `58ad42ca7cd6be27495249391ac7ad53db30d16e`). Whispy changed nothing.

NVIDIA does not endorse Whispy.

## Whisper small

`ggml-small.bin`

- Model: Copyright (c) 2022 OpenAI, <https://github.com/openai/whisper>.
- Conversion to ggml: Copyright (c) 2023-2026 The ggml authors, published at
  <https://huggingface.co/ggerganov/whisper.cpp> (revision
  `5359861c739e955e79d9a303bcbc70fb988958b1`).
- Both under the MIT License:

> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.
