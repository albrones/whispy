---
name: Bug report
about: Report something that isn't working
title: "[Bug] "
labels: bug
---

## Description

A clear description of what the bug is.

## Steps to reproduce

1. ...
2. ...
3. ...

## Expected behavior

What you expected to happen.

## Actual behavior

What actually happened.

## Environment

- OS (macOS version, or Linux distro + X11/Wayland):
- Whispy version / commit:
- Language spoken:

<!--
Whispy recognizes 25 languages and detects them automatically — there is no
language setting. Speech outside this list will not transcribe, and that is
expected rather than a bug:

Bulgarian, Croatian, Czech, Danish, Dutch, English, Estonian, Finnish, French,
German, Greek, Hungarian, Italian, Latvian, Lithuanian, Maltese, Polish,
Portuguese, Romanian, Slovak, Slovenian, Spanish, Swedish, Russian, Ukrainian.

If nothing at all was typed, check ~/.whispy/v2/whispy2.log first: it holds one
"dictation: outcome=..." line per dictation, never its text. A clip that was too
short or too quiet is discarded before transcription, which is usually a
microphone or input-level problem rather than a language one.
-->

## Logs

Relevant lines from `~/.whispy/v2/whispy2.log` (on Linux also `journalctl --user -u whispy2`;
if an update failed, `~/.whispy/v2/update.log`):

```
paste logs here
```
