# v2-transcription-core Specification

## Purpose
Whispy V2's transcription core: turning the PCM of one dictation into the text to insert, with engines and a default configuration chosen by a reproducible bench run against V1 on the same clips.

## Requirements

### Requirement: A dictation's PCM becomes text through one call
The core SHALL take a whole dictation as 16 kHz mono samples and return the text to insert, empty when nothing was said, together with the engine that produced it. Audio files in any other format than 16 kHz mono 16-bit PCM SHALL be refused with an error naming the actual and the expected format.

#### Scenario: Speech becomes text
- **WHEN** the reference clip « à améliorer, je pense » is transcribed with the default configuration
- **THEN** the text SHALL read « À améliorer, je pense. » and name the engine that produced it

_Tier: bench — `v2/bench/REPORT.md`, reference table._

#### Scenario: A stereo or 44.1 kHz file is refused
- **WHEN** a WAV that is not 16 kHz mono 16-bit is read
- **THEN** reading SHALL fail with an error naming its channels, rate and sample format and the expected ones

_Tier: unit — `whispy-core` `audio`._

### Requirement: Silence and noise never produce text
Once gated, a clip whose loudest 0.5 s window is under RMS 0.005, or that carries less than 0.20 s of voiced frames, SHALL NOT reach an engine. Whisper output that whisper itself doubts (no-speech probability above 0.6, mean token log probability under −1) or that holds a non-Latin letter SHALL be dropped.

#### Scenario: Silence is not sent to an engine
- **WHEN** one second of digital silence is transcribed under any gated strategy
- **THEN** no engine SHALL be called and the text SHALL be empty

_Tier: unit — `whispy-core` `pipeline` (scripted engine)._

#### Scenario: The bench's non-speech clips stay empty
- **WHEN** the bench replays silence, white and brown noise and a 50 Hz hum through the default configuration
- **THEN** none of them SHALL come back with text

_Tier: bench — `v2/bench/REPORT.md`, « non-speech: invented » column._

### Requirement: One engine call never receives more than 20 seconds
A dictation longer than 20 s SHALL be split into pieces of at most 20 s, cut in the longest pause near the limit, covering every sample exactly once, and the piece texts SHALL be joined in order, without the capital a call gives its first word when that word is in the middle of a sentence (see « French stays in French »).

#### Scenario: A 65 s dictation is split
- **WHEN** 65 s of voiced audio is transcribed
- **THEN** the engine SHALL be called at least four times, never with more than 20 s, and the text SHALL hold one piece text per call in order

_Tier: unit — `whispy-core` `pipeline`, `split`._

#### Scenario: A 180 s dictation stays bounded in memory
- **WHEN** the bench transcribes a 180 s dictation in a fresh process with one engine loaded
- **THEN** its peak RSS and physical footprint SHALL be reported, and SHALL stay under 1.5 GB for Parakeet alone and for whisper alone

_Tier: bench — `v2/bench/REPORT.md`, memory table._

#### Scenario: The default pipeline stays under 1.5 GB outside a reprise
- **WHEN** the bench runs the default pipeline in a fresh process through a 180 s dictation Parakeet answers, then a ~5 s sentence Parakeet is made to miss, twice, then 32 s of quiet
- **THEN** the peak RSS and physical footprint of the dictation SHALL stay under 1.5 GB with whisper never loaded, the reprise peak and the latency the first whisper load adds SHALL be reported, and whisper SHALL be freed at the end

_Tier: bench — `v2/bench/REPORT.md`, criterion 5._

### Requirement: French stays in French
The engine takes no language and finds it in the audio; over long audio it leaves French for English half-way and translates. A reading of the primary engine over more than 6 s of audio that holds a common English word SHALL be made again on the same audio in pieces of at most 6 s, in one block as in a dictation typed while spoken. The second reading SHALL be used only when it holds at most half the common English words of the first and more common French ones; otherwise, or when a call of the second reading fails, the first SHALL stay as it was. After two second readings in a row that did not replace the first, none SHALL be made until a reading holds a common French word that English does not have (« on »). That count SHALL belong to one dictation and start from zero at the next.

Where two calls meet, the capital the engine gives the first word of a call SHALL be dropped in the middle of a sentence when that word is no name: a word of a closed list of French words that open a sentence (articles only when no capital follows them), or, inside a second reading, a word the first reading has in lowercase. Inside a second reading, the period the engine puts at the end of a call SHALL be dropped when the next piece starts in lowercase, or when the first reading has the same two words with none between them. Any other word SHALL keep its capital, and any other period SHALL stay.

#### Scenario: A sentence translated half-way
- **WHEN** a French dictation is heard as « Ensuite I continue just at prefecture… » over its whole length, and in French over each short piece
- **THEN** its text SHALL be « Ensuite je continue jusqu'à la préfecture… », in one block as typed while spoken

_Tier: unit — `whispy-core` `french_stays_french`, with an engine that drifts past 6 s._

#### Scenario: An English word that was said
- **WHEN** a French sentence says « the voice », and the short pieces say it too
- **THEN** the first reading SHALL stay, « the voice » included

_Tier: unit — `whispy-core` `french_stays_french`, `relisten`._

#### Scenario: A dictation in English
- **WHEN** a whole dictation is in English
- **THEN** its text SHALL stay in English, and no short piece SHALL be heard after two confirmations

_Tier: unit — `whispy-core` `french_stays_french`, `relisten`._

#### Scenario: French comes back, or another dictation starts
- **WHEN** French follows English in one dictation, or a French dictation follows one in English
- **THEN** its readings with English in them SHALL be heard again in short pieces

_Tier: unit — `whispy-core` `french_stays_french`, `relisten`._

#### Scenario: A capital where two calls meet
- **WHEN** a call ends on « tu tournes à gauche » and the next starts with « Et à ce moment », or with « Pierre »
- **THEN** « et » SHALL be written in lowercase, and « Pierre » SHALL keep its capital; after « à gauche. », « Et » SHALL keep it too

_Tier: unit — `whispy-core` `join`, `relisten`, `pipeline`, `stream`._

### Requirement: A second engine answers when the first hears nothing
When a fallback engine is configured and the primary engine returns empty text for a prepared piece, the fallback engine SHALL transcribe the same prepared piece and its text SHALL be used. An answer that holds no letter and no digit SHALL count as empty. In the default pipeline the fallback engine SHALL NOT be in memory until the primary first returns nothing, and SHALL be freed after 30 seconds without a call; its model file SHALL still be checked when the pipeline is created, so a missing one fails at startup.

#### Scenario: Whisper recovers what Parakeet drops
- **WHEN** the primary engine returns nothing for a gated clip and the fallback returns « à améliorer, je pense »
- **THEN** the transcript SHALL be « à améliorer, je pense » and name the fallback engine

_Tier: unit — `whispy-core` `pipeline`._

#### Scenario: Punctuation alone is no answer
- **WHEN** the primary engine returns « ... » for a gated clip
- **THEN** the fallback SHALL be called, and without a fallback the transcript SHALL be empty

_Tier: unit — `whispy-core` `pipeline`._

#### Scenario: The fallback loads on demand and is freed when idle
- **WHEN** a lazy engine is created, called twice, then left without a call for longer than its idle time, then called again
- **THEN** nothing SHALL be loaded before the first call, the two calls SHALL share one load, the engine SHALL be freed after the idle time, and the next call SHALL load it again

_Tier: unit — `whispy-core` `lazy`._

### Requirement: Parakeet runs on the CPU only
The Parakeet engine SHALL run on the ONNX Runtime CPU provider, never CoreML: a 180 s clip under CoreML reached 25 GB and took the machine down in V1.

#### Scenario: Loading Parakeet registers no other provider
- **WHEN** the Parakeet engine is loaded
- **THEN** its sessions SHALL be created without any execution provider other than the CPU one

_Tier: review — `whispy-core/src/parakeet.rs`, `session`._

### Requirement: Model files are found, or downloaded once and checked
Looking a model up SHALL never download anything: Parakeet SHALL be taken from `WHISPY_PARAKEET_DIR`, else the Hugging Face cache V1 filled, else `~/.whispy/models/parakeet-tdt-0.6b-v3-int8/`; whisper small from `WHISPY_WHISPER_MODEL`, else `~/.whispy/models/`, else `~/.jarvis/models/`. A missing model SHALL fail with the paths looked at and the variable that overrides them; the bench and the engines stop there. Only the app SHALL download the missing files, once, before it loads the models: each from a pinned Hugging Face revision, or, when that does not give the pinned file, from the same file in the `models-1` release of Whispy's repository, through the system `curl`, checked against its SHA-256 before it is moved into place (a file that does not match SHALL be dropped), into `~/.whispy/models/`. The app SHALL first say how much it downloads (« First launch: Whispy is downloading its models (N MB). ») and SHALL report a failed download as a model problem, with `curl`'s own reason and how to try again on this OS (Restart in the macOS menu, `systemctl --user restart whispy2` on Linux).

#### Scenario: A missing model names where it was looked for
- **WHEN** the whisper model is absent from every location
- **THEN** loading SHALL fail with an error listing those paths and the variable that overrides them

_Tier: unit — `whispy-core` `models`._

#### Scenario: A fresh install plans only what is missing
- **WHEN** neither model is on the machine, or one Parakeet file is already downloaded
- **THEN** the plan SHALL hold the three Parakeet files and whisper small, or every file but the one already there, each with a Hugging Face URL and a 64-character SHA-256

_Tier: unit — `models` (`a_fresh_install_plans_the_three_parakeet_files_and_whisper_small`, `a_parakeet_file_already_downloaded_is_not_fetched_again`)._

#### Scenario: A file is gone from its source
- **WHEN** the pinned URL answers an error, or gives a file with another SHA-256
- **THEN** the file SHALL come from the mirror, checked the same way; when that fails too, the error SHALL name both reasons

_Tier: unit — `models` (`a_file_gone_or_changed_at_its_source_comes_from_the_mirror`)._

#### Scenario: A file that does not match its checksum is dropped
- **WHEN** a downloaded file's SHA-256 differs from the pinned one
- **THEN** the download SHALL fail and the file SHALL NOT be left in place

_Tier: unit — `models` (`a_checked_file_lands_in_place_and_a_wrong_one_is_dropped`)._

### Requirement: The bench compares V2 with V1 and picks the default
`cargo run --release --bin banc` SHALL replay the lost clips of `~/.whispy/lost/`, the reference clips with a known text, their quiet copies and non-speech clips through every engine and strategy, alone and with the other engine as fallback, and through V1's own engine when a V1 venv is given (`WHISPY_V1_PYTHON`, a checkout of the git tag `v1`: V1's code is no longer in the tree; without one the report SHALL say V1 was not measured, and `--skip-v1` skips it); it SHALL report per configuration the share of clips with text, the word error rate, latency p50 and p95 and the ~5 s sentence p95, write `v2/bench/REPORT.md` naming the pick, and exit non-zero when the pick differs from the core's default. When the user's labelled clips are on the machine (`~/.whispy/bench`), the bench SHALL also replay them through every configuration, each as a whole pipeline (split and joined as the app does), and rank the pick on them before any unlabelled clip: a configuration that returns text on a clip labelled noise SHALL be out; then one that holds criterion 3 on those clips, the most lost speech clips with text and the fewest word errors SHALL come first. The unlabelled lost clips SHALL rank only when there are no labelled clips. Only counts from the labelled clips SHALL reach the report.

#### Scenario: The report names the default the core uses
- **WHEN** the bench runs on a Mac holding both models and V1's venv
- **THEN** `v2/bench/REPORT.md` SHALL name the picked configuration with its numbers, and the core's default configuration SHALL be that pick

_Tier: bench — `v2/bench/REPORT.md`, « Default engine and strategy »._

#### Scenario: Text on unlabelled lost clips does not move the pick
- **WHEN** one configuration returns text on more unlabelled lost clips and another recovers more of the lost speech the user labelled, with fewer word errors
- **THEN** the pick SHALL be the second

_Tier: unit — `banc` `report`._

#### Scenario: Text on a clip labelled noise rules a configuration out
- **WHEN** a configuration returns text on a clip the user labelled noise
- **THEN** it SHALL NOT be the pick while another configuration returns none

_Tier: unit — `banc` `report`._

#### Scenario: Replaying V1 leaves V1 untouched
- **WHEN** the bench runs V1 on the same clips
- **THEN** no clip SHALL be added to or removed from `~/.whispy/lost/` and V1 SHALL run offline

_Tier: review — `v2/bench/v1_replay.py`, `banc/src/v1.rs`._

### Requirement: Recovery is counted on the lost clips that hold speech
The bench SHALL count recovered lost clips both over all lost clips and over the lost clips that hold speech, as classed by a reference model larger than the shipped engines (whisper large-v3-turbo, run by `v2/bench/oracle.py` outside the app) and overridden by the user's verdicts by ear. A clip SHALL count as holding speech only when the reference model decodes a confident French or English utterance that is not one of whisper's stock one-liners, or when the user heard speech in it. The reference model's output, the clip copies and the listening page SHALL stay out of the repository.

#### Scenario: Only speech clips count toward criterion 3
- **WHEN** the oracle classes one lost clip speech, one doubtful and one no speech, and an engine returns text on all three
- **THEN** the « lost speech » count SHALL be 1 of 1, and the doubtful and no-speech clips SHALL count only in « lost: text »

_Tier: unit — `banc` `oracle`._

#### Scenario: A verdict by ear overrides the oracle
- **WHEN** `bench/oracle/verdicts.tsv` marks a doubtful clip as speech
- **THEN** the bench SHALL count it as speech and show it as heard in the lost-clip table; a verdict other than speech or no-speech, or for a clip the oracle never saw, SHALL fail with the offending line

_Tier: unit — `banc` `oracle`._

#### Scenario: Nothing private is committed
- **WHEN** the oracle runs on `~/.whispy/lost/`
- **THEN** its table, clip copies and `listen.html` SHALL be written under `v2/bench/oracle/`, which is gitignored, and `REPORT.md` SHALL hold classes and counts, never the decoded text

_Tier: review — `v2/.gitignore`, `v2/bench/oracle.py`, `banc/src/report.rs`._

### Requirement: A clip is trimmed, made louder and padded before an engine hears it
Under the default strategy, a clip that passes the gates SHALL be trimmed to its voiced span with 0.3 s of margin on each side, made louder towards an RMS of 0.05 when quieter, and, when shorter than 3 s, padded with 0.5 s of silence before and after. Parakeet then frames it with its own 0.25 s (below), so a short clip reaches it with 0.75 s of silence on each side: both paddings were measured good (V1 then `banc`) and are kept as they are. Timed passes of a dictation typed while spoken SHALL be gated but neither trimmed nor padded, so word times stay those of the recording.

#### Scenario: A short quiet clip is padded and made louder
- **WHEN** a 1 s clip of quiet speech is prepared under the default strategy
- **THEN** it SHALL come out louder and 0.5 s longer on each side than its trimmed span

_Tier: unit — `whispy-core` `pipeline` (`short_clips_are_padded_and_quiet_ones_made_louder`, `timed_words_are_gated_but_neither_trimmed_nor_padded`)._

### Requirement: Parakeet hears every input framed by silence
The Parakeet engine SHALL put 0.25 s of digital silence before and after every input it transcribes: cut tight to its speech, a clip makes Parakeet drop phrases or answer French in English (measured in V1, fcf7861, and again on the user's labelled clips).

#### Scenario: Criterion 3 holds on the user's labelled clips
- **WHEN** `banc --labelled` replays the user's labelled clips through the default pipeline
- **THEN** at least 70 % of the lost chunk clips SHALL come back with text, no lost noise clip SHALL, and V2's WER SHALL not be above V1's

_Tier: bench — `banc --labelled`._

### Requirement: The bench scores V2 on the user's labelled clips
`banc --labelled [dir]` SHALL replay every reviewed clip of the directory (`<id>.wav` with `<id>.json` holding `ref`, `kind` of chunk, noise or dictation) through the default pipeline and report, next to V1's `baseline.json`: the lost chunk clips that came back with text, the noise clips that got text, and the word error rate over chunk and dictation clips. The word error rate SHALL use V1's text normalization so both sides compare. It SHALL read the clips and write nothing, and exit non-zero when any part fails.

#### Scenario: Lost speech is counted against the 70 % target
- **WHEN** at least 70 % of the lost chunk clips come back non-empty
- **THEN** part (a) reports "holds", otherwise "NOT MET" with the counts

_Tier: unit — `banc` `labelled`._

#### Scenario: Invented text on noise is reported
- **WHEN** a noise clip comes back with text
- **THEN** part (b) reports it as NOT MET, with V1's count beside it

_Tier: unit — `banc` `labelled`._

#### Scenario: Words are compared the way V1 compares them
- **WHEN** a reference holds an apostrophe, a hyphen or an accent
- **THEN** it is split into words by V1's rule (`a-z`, digits and `à-ÿ` kept, the rest a space)

_Tier: unit — `banc` `labelled`._

### Requirement: Hesitations, corrections and spoken emojis are cleaned
Unless `clean_text` is off (see `v2-settings`), V2 SHALL clean every dictation's text before its numbers are written in digits, with local rules and no language model:
- « euh » in any length, and « heu », « hum », « hm » in a French sentence, SHALL be dropped with the punctuation around them;
- a word of a closed list of short French words (articles, « je », « de », « à », « que », « pour »…) said twice or more in a row SHALL be kept once, whatever the words around when no other language doubles it, unless French may mean both (« en avez-vous un un peu plus petit », « fais le le plus vite possible »);
- between two days, months, hours or numbers, « non » followed by a pause, « pardon » or « je veux dire » SHALL keep the second value only, unless the clause before is negative or the words after the second value start a sentence;
- « smiley » or « émoji », with no article before, followed by a listed name SHALL become the emoji.

Text no rule clearly applies to SHALL be unchanged, English included. The user docs SHALL list every emoji.

#### Scenario: Hesitations
- **WHEN** the engine writes « Euh, je voulais, hum, te dire que je je passe demain. »
- **THEN** the text SHALL be « Je voulais te dire que je passe demain. »

_Tier: unit — `whispy-core` `clean`._

#### Scenario: A short word repeated, and what only looks like it
- **WHEN** the text is « Attends vas-y pour les les les points que t'as approuvés montre les moi »
- **THEN** it SHALL read « Attends vas-y pour les points que t'as approuvés montre les moi », while « nous nous voyons », « vous vous trompez », « c'est très très bien », « ceux qui les leur donnent » and « il faut que ce que tu dis soit vrai » SHALL be unchanged

_Tier: unit — `whispy-core` `clean`, `stream`._

#### Scenario: A correction, and what only looks like one
- **WHEN** the text is « On se voit mardi, non, mercredi. »
- **THEN** it SHALL read « On se voit mercredi. », while « mardi, non, je ne peux pas », « il vient, non, je crois pas », « Pas mardi, non, mercredi » and « mardi, non mercredi » SHALL be unchanged

_Tier: unit — `whispy-core` `clean`._

#### Scenario: Emojis
- **WHEN** the text is « Smiley clin d'œil. » or « Merci, émoji cœur »
- **THEN** it SHALL read « 😉 » or « Merci ❤️ », while « J'ai mal au cœur » and « smiley licorne » SHALL be unchanged

_Tier: unit — `whispy-core` `clean`._

#### Scenario: « émoji » misheard
- **WHEN** the engine writes « Et Mogi soleil », or « et mon soleil » where « émoji soleil » is nearly as likely in the sound
- **THEN** the emoji SHALL be written, while « et moi j'ai validé » and « et mon cœur bat », clearly said, SHALL be unchanged

_Tier: unit — `whispy-core` `clean`, `second_look`; bench — `banc --emojis`._

#### Scenario: The reference clips lose no word
- **WHEN** `banc --cleaning` runs
- **THEN** it SHALL count the words the cleaning takes from the reference transcripts and time it, and exit 1 when a word is lost or a cleaning takes 10 ms

_Tier: bench; unit on the reference texts — `banc` `cleaning`._

### Requirement: Cleaned text typed while spoken is never taken back
While a dictation is typed while spoken, a word the next ones may still change (a day that may be corrected, « smiley » before its name, a comma before what may be a hesitation) SHALL be held back until they are known or the dictation stops, and nothing more. The passages typed, joined in order, SHALL equal the same words cleaned in one block.

#### Scenario: Any cut of any sentence
- **WHEN** sentences made of the words the rules look at are released word by word
- **THEN** each text typed SHALL start with the one before, and the last SHALL equal the block

_Tier: unit — `whispy-core` `clean` (`what_is_stable_is_the_start_of_the_whole`), `stream` (`a_dictation_cleaned_live_reads_as_in_one_block`)._

### Requirement: An emoji shown stays shown
While a dictation is under way, an emoji SHALL be shown once nothing can go on with its name (« cœur », then « brisé »), SHALL then be typed at once with the words before it that two passes agree on, and SHALL NOT go back to words in the caption, whatever the next passes hear there.

#### Scenario: The hearing changes from pass to pass
- **WHEN** one pass hears « émoji soleil » and the next ones « et manger soleil » in the same audio
- **THEN** the caption SHALL keep the emoji, and the text typed SHALL hold it

_Tier: unit — `whispy-core` `stream` (`an_emoji_shown_never_goes_back_to_words_when_the_hearing_changes`); bench — `banc --emojis`._

### Requirement: The user's corrections are made last
V2 SHALL replace each heard version of the user's dictionary by its written version in every dictation, after the cleaning and the numbers, and SHALL NOT change a written version afterwards. A heard version SHALL match whole words only, whatever its case and the shape of its apostrophes; a hyphen or a dot between two letters holds a word together, an elided article (« l' ») and an English « 's » do not. Where two entries overlap, the longest SHALL win. V2 SHALL NOT add an entry by itself, and no log line SHALL hold one.

While a dictation is typed while spoken, the end of the text SHALL be held back while it may be the start of a longer entry, and nothing more. The passages typed, joined in order, SHALL equal the same words corrected in one block.

#### Scenario: A group of words
- **WHEN** « cloud code » is corrected to « Claude Code » and the text is « J'ouvre cloud code dans le cloud. »
- **THEN** it SHALL read « J'ouvre Claude Code dans le cloud. »

_Tier: unit — `whispy-core` `dictionary`._

#### Scenario: Whole words only
- **WHEN** « bro » is corrected to « Bro »
- **THEN** « brosse », « bro-code » and « bro.fr » SHALL be unchanged

_Tier: unit — `whispy-core` `dictionary`._

#### Scenario: Any cut of any sentence
- **WHEN** a sentence holding corrections, hesitations and numbers is typed live in any two passages, or word by word
- **THEN** the text typed SHALL equal the block

_Tier: unit — `whispy-core` `stream` (`a_dictation_corrected_live_reads_as_in_one_block`, `the_first_word_of_a_correction_waits_for_the_next_one`)._

### Requirement: Spoken numbers are written in digits
V2 SHALL turn the French numbers in a transcript into digits before the text leaves the core, for every dictation: one block, hold, the open audio sent whole through the default pipeline, and every passage typed by « Type while speaking ». Cardinals and their compounds SHALL become digits (« soixante-dix » 70, « quatre-vingt-dix-sept » 97, « deux mille vingt-six » 2026), « pour cent » after a number SHALL give « N % », and « heures » after a number SHALL stay a word (« quatorze heures » « 14 heures »), or become « H h MM » when minutes follow (« quatorze heures trente » « 14 h 30 »). « un » and « une » SHALL stay in letters unless they end a compound (« vingt et un » 21). The rewrite SHALL be always on, with no setting. Text without French number words, English included, SHALL be unchanged; « six », « sept » and « cent » beside an English function word SHALL be left alone.

#### Scenario: The Parakeet sentence of the 24/11 manual test
- **WHEN** Parakeet writes « ajouter trois tests sous deux secondes le douze décembre à quatorze heures trente »
- **THEN** the text SHALL be « ajouter 3 tests sous 2 secondes le 12 décembre à 14 h 30 »

_Tier: unit — `whispy-core` `itn`._

#### Scenario: Compounds and percentages
- **WHEN** the text holds « soixante-dix », « quatre-vingt-dix-sept », « deux mille vingt-six » and « dix pour cent »
- **THEN** they SHALL read 70, 97, 2026 and « 10 % »

_Tier: unit — `whispy-core` `itn`._

#### Scenario: Words that do not count stay in letters
- **WHEN** the text is « un peu », « une fois », « l'un des » or « il y en a un »
- **THEN** it SHALL be unchanged, while « deux ou trois choses » SHALL read « 2 ou 3 choses »

_Tier: unit — `whispy-core` `itn`._

#### Scenario: English is untouched
- **WHEN** the text is « I have six apples » or « ten per cent of the total »
- **THEN** it SHALL be unchanged

_Tier: unit — `whispy-core` `itn`._

### Requirement: A number is never split between two typed passages
While a dictation is typed while spoken, the text committed so far SHALL be normalised as a whole, and a trailing number, or a word that may continue one (« et », « pour »), SHALL be held back until what follows is known or the dictation stops. A word starting with a hyphen that carries on a number word (« quatre-vingt » « -dix ») SHALL be read as one number. The passages typed, joined in order, SHALL equal the text of the same words normalised in one block.

#### Scenario: Cut inside a compound
- **WHEN** the passes commit « Ajoute moi les quatre-vingt » and the stop then hears « -dix tests sous demain »
- **THEN** the first passage typed SHALL be « Ajoute moi les » and all the passages joined SHALL be « Ajoute moi les 90 tests sous demain », the text of one block

_Tier: unit — `whispy-core` `stream`, with a scripted timed engine._

#### Scenario: Cut between hours and minutes
- **WHEN** the passes commit « Rappelle moi à quatorze heures » and the stop then hears « trente chez Paul »
- **THEN** the passages joined SHALL be « Rappelle moi à 14 h 30 chez Paul », the text of one block

_Tier: unit — `whispy-core` `stream`._

#### Scenario: Any cut of a sentence
- **WHEN** a sentence is released in two passages cut at any two word boundaries
- **THEN** the passages joined SHALL equal the sentence normalised in one block

_Tier: unit — `whispy-core` `itn`._

### Requirement: The bench scores V2 after number normalisation
The bench SHALL read the numbers of the expected text and of V2's text in digits before counting word errors, and its reference clips SHALL include French clips with numbers and an English clip with number words. On the user's labelled clips V2's word error rate SHALL be no worse than before this change, and the bench SHALL still exit 0.

#### Scenario: A reference written as spoken meets V2's digits
- **WHEN** the expected text is « le train de huit heures » and V2 returns « le train de 8 heures »
- **THEN** no word error SHALL be counted

_Tier: unit — `banc` `wer`; the labelled WER is measured on the Mac._

### Requirement: Parakeet gives each word its time in the audio
Parakeet SHALL return, on request, the words of its transcript with their start and end time in the input samples, read from the TDT decoder's encoder frames (80 ms each), with the silence it adds in front subtracted and every time within the input's duration. The words' texts joined by single spaces SHALL equal the plain transcript of the same input. An engine without timings SHALL say so rather than invent them.

#### Scenario: Times follow the speech
- **WHEN** Parakeet transcribes a French reference sentence with its timings
- **THEN** the words SHALL equal the plain transcript joined by spaces, their start and end times SHALL never decrease, and the last end SHALL be within the clip

_Tier: unit when the model is on the Mac — `whispy-core` `parakeet`._

### Requirement: A dictation typed while spoken is committed word by word, in context
While a dictation is typed while spoken, V2 SHALL re-transcribe its window, about 5 s already typed (starting in a gap between words) followed by the audio not yet typed, with timings at least every 0.6 s of new audio when it holds speech, and SHALL drop the words heard in the typed part. It SHALL commit a word only where two consecutive passes agree word for word up to it, and only once the model has heard 1.5 s of audio past it with more words following, or 2 s of silence when none follows. After a pause of 2 s or more with nothing pending, the audio before it SHALL be closed (silence with no engine call; any voiced sound through the full default pipeline, fallback included) and what follows heard without the typed context. No engine call SHALL receive more than 20 s: before that, the untyped audio SHALL go through the full default pipeline and be committed whole. At the stop, the untyped audio SHALL be transcribed once more in its context, or through the full default pipeline when there is no context or that hears nothing. Every committed text and the stop's text joined in order SHALL be the dictation's text, each word typed exactly once. Each pass SHALL log its counts (window length, pass time, words, stable words, committed words, overflow or not) and no dictated text.

#### Scenario: A word heard far enough past is committed
- **WHEN** two passes agree on « Je vais envoyer le rapport. Pense » and the model has heard 2.1 s past « rapport. » but only 1.2 s past « Pense »
- **THEN** « Je vais envoyer le rapport. » SHALL be committed, « Pense » SHALL stay provisional, and the next window SHALL keep the typed audio before it as context

_Tier: unit — `whispy-core` `stream`, with a scripted timed engine._

#### Scenario: A provisional period is not committed
- **WHEN** a pass ends with « on pourrait faire. » at a 1.2 s pause and the next pass, after more speech, reads « on pourrait faire vraiment de l'affichage. »
- **THEN** « faire. » SHALL never be committed with its period

_Tier: unit — `whispy-core` `stream`._

#### Scenario: Every word once, in order
- **WHEN** a 30-word dictation with pauses is streamed 50 ms at a time to an engine that hears the audio it is given
- **THEN** the typed text SHALL be the 30 words once each in order, typed in at least five commits while spoken, and no engine call SHALL receive more than 20 s

_Tier: unit — `whispy-core` `stream`._

#### Scenario: Silence costs nothing
- **WHEN** 10 s of silence follow a committed sentence
- **THEN** no engine call SHALL be made during them

_Tier: unit — `whispy-core` `stream`._

#### Scenario: The bench compares the three ways
- **WHEN** `banc --streaming` runs
- **THEN** it SHALL report, for one block, the pieces cut at pauses and the rolling re-transcription, on the reference clips and the user's labelled speech clips of 8 s or more: WER, extra sentence ends against one block, commit delay p50/p95, stop latency p50/p95 and mean pass cost; and SHALL exit 1 when a criterion of the change fails

_Tier: bench._
