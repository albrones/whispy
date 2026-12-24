"""« Try it yourself » on the home page, in a headless Chrome, against the fake engine.

What is checked is the page: its screens, the two gestures, the microphone, and that nothing is
fetched or asked before the click. tests/trial/fake-engine.js stands for the engine; the
microphone is Chrome's own fake one, which plays a hum.
"""

import json
import re
import threading
import time

import pytest

from .chrome import Chrome, find
from .trial.serve import server

pytestmark = pytest.mark.skipif(find() is None, reason="Chrome is not installed")

PHASE = "document.querySelector('#try-box').dataset.phase"
READY = f"{PHASE} === 'ready'"
LISTENING = f"{PHASE} === 'listening'"
TEXTS = "[...document.querySelectorAll('#try-text p:not(.try-example)')].map((p) => p.textContent)"
FRENCH, ENGLISH = "Bonjour, je dicte ma première phrase.", "And this is my second one, in English."
# Counts the requests for the microphone, and lets a test answer them itself.
COUNT_MIC = """
  window.asked = 0;
  window.tracks = [];
  const real = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
  navigator.mediaDevices.getUserMedia = async (wanted) => {
    window.asked++;
    const stream = await (window.answer ?? real)(wanted);
    window.tracks.push(...stream.getTracks());
    return stream;
  };
"""


@pytest.fixture(scope="module")
def site():
    http = server()
    threading.Thread(target=http.serve_forever, daemon=True).start()
    yield f"http://localhost:{http.server_port}"
    http.shutdown()


@pytest.fixture(scope="module")
def browser():
    chrome = Chrome()
    yield chrome
    chrome.close()


@pytest.fixture
def visit(browser, site):
    """Opens the page as a new visitor; on the way out, no script may have thrown."""

    def open_page(fake: str = "", lang: str = "en", click: bool = True, answer: str = "", **visitor) -> Chrome:
        browser.open(f"{site}/{'fr/' if lang == 'fr' else ''}?fake={fake}", **visitor)
        browser.js(COUNT_MIC + (f"window.answer = {answer};" if answer else ""))
        if click:
            browser.click("#try-open")
        return browser

    yield open_page
    assert browser.errors() == []


def shown(page: Chrome, selector: str) -> str:
    """What a visitor reads there, "" when it is hidden."""
    return (
        page.js(f"document.querySelector({json.dumps(selector)}).innerText.trim()")
        if page.js(f"document.querySelector({json.dumps(selector)}).checkVisibility()")
        else ""
    )


def dictate(page: Chrome, start, end, lines: int) -> None:
    page.until(READY)
    start()
    page.until(LISTENING)
    time.sleep(0.5)
    end()
    page.until(READY)
    assert len(page.js(TEXTS)) == lines, shown(page, "#try-status")


def key_of(page: Chrome) -> tuple[str, str, int]:
    on_mac = page.js("/mac/i.test(navigator.platform)")
    return ("AltRight", "Alt", 1) if on_mac else ("ControlRight", "Control", 2)


# --- Before the click ---------------------------------------------------------


def test_nothing_is_fetched_or_asked_before_the_click(visit, site):
    page = visit(click=False)
    page.key("rawKeyDown", "AltRight", "Alt", 1)
    page.key("rawKeyDown", "ControlRight", "Control", 2)
    time.sleep(0.5)
    urls = [request["url"] for request in page.requests()]
    assert len(urls) >= 4
    assert [url for url in urls if not url.startswith(f"{site}/") or "/try/" in url] == []
    assert page.js("window.asked") == 0
    assert shown(page, "#try") == ""

    page.click("#try-open")
    page.until(READY)
    assert page.js("window.asked") == 1
    assert any("/try/engine.js" in request["url"] for request in page.requests())


# --- The two gestures ---------------------------------------------------------


def test_hold_the_button_then_the_key(visit):
    page = visit()
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)
    code, key, flag = key_of(page)
    dictate(page, lambda: page.key("rawKeyDown", code, key, flag), lambda: page.key("keyUp", code, key), 2)
    assert page.js(TEXTS) == [FRENCH, ENGLISH]
    assert "0.6 seconds" in shown(page, "#try-status")
    heard = [call for call in page.js("fakeEngineCalls") if "transcribe" in call]
    assert all(call["float32"] and 0.4 < call["seconds"] < 3 for call in heard), heard


def test_hold_the_space_bar_on_the_button(visit):
    page = visit()
    page.until(READY)
    page.js("document.querySelector('#try-talk').focus()")
    dictate(page, lambda: page.key("rawKeyDown", "Space", " "), lambda: page.key("keyUp", "Space", " "), 1)


def test_toggle_starts_with_one_press_and_writes_with_the_next(visit):
    page = visit()
    page.click("#try-mode label:last-of-type")
    dictate(page, lambda: page.click("#try-talk"), lambda: page.click("#try-talk"), 1)


def test_a_screen_reader_that_cannot_hold_toggles(visit):
    page = visit()
    click = "document.querySelector('#try-talk').click()"
    dictate(page, lambda: page.js(click), lambda: page.js(click), 1)


def test_a_finger_holds_the_button_on_a_phone(visit):
    page = visit(phone=True, lang="fr")
    dictate(page, lambda: page.touch("#try-talk"), lambda: page.touch(None), 1)
    assert shown(page, "#try-key") == ""  # no keyboard to speak of


def test_a_shortcut_is_not_a_dictation(visit):
    page = visit()
    page.until(READY)
    code, key, flag = key_of(page)
    page.key("rawKeyDown", code, key, flag)
    page.until(LISTENING)
    page.key("rawKeyDown", "KeyC", "c", flag)
    page.until(READY)
    page.key("keyUp", code, key)
    time.sleep(0.3)
    assert page.js(TEXTS) == []


def test_the_app_typing_on_the_same_key_does_not_end_a_dictation(visit):
    """Whispy set on the trial's key hears it too, and types: every character on the A key, no modifier."""
    page = visit()
    page.until(READY)
    page.js("document.querySelector('#try-talk').focus({preventScroll: true})")
    code, key, flag = key_of(page)
    page.key("rawKeyDown", code, key, flag)
    page.until(LISTENING)
    before = page.js("scrollY")
    for focus in ("#try-talk", "#try"):
        page.js(f"document.querySelector('{focus}').focus({{preventScroll: true}})")
        for character in "un mur ":
            page.key("keyDown", "KeyA", character, text=character)
            page.key("keyUp", "KeyA", character)
    time.sleep(0.5)
    assert page.js(PHASE) == "listening" and page.js("scrollY") == before
    page.key("keyUp", code, key)
    page.until(READY)
    assert page.js(TEXTS) == [FRENCH]


def test_a_tap_in_hold_mode_says_to_hold(visit):
    page = visit()
    page.until(READY)
    page.click("#try-talk")
    page.until(f"{READY} && document.querySelector('#try-status').textContent.includes('short')")
    assert page.js(TEXTS) == []


# --- What the engine receives -------------------------------------------------


@pytest.mark.parametrize("rate", [24000, 44100, 48000])
def test_what_is_above_8_khz_does_not_fold_back_onto_the_speech(visit, rate):
    """The level, out over in, of a tone in the speech, then of one that 16 kHz cannot carry."""
    speech, hiss = visit(click=False).js(f"""
      import("/try/mic.js").then(({{ to16k }}) => [1000, 11000].map((pitch) => {{
        const input = Float32Array.from({{ length: {rate} }}, (_, i) => Math.sin((2 * Math.PI * pitch * i) / {rate}));
        const middle = to16k(input, {rate}).subarray(4000, 12000);
        return Math.sqrt((2 * middle.reduce((sum, x) => sum + x * x, 0)) / middle.length);
      }}))
    """)
    assert speech == pytest.approx(1, abs=0.01)
    assert hiss < 0.01


# --- What leaves the page -----------------------------------------------------


def test_a_dictation_makes_no_request(visit):
    page = visit()
    page.until(READY)
    before = len(page.requests())
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)
    assert [request["url"] for request in page.requests()[before:]] == []


def test_closing_forgets_the_text_and_frees_the_microphone(visit):
    page = visit()
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)
    page.click("#try-open")
    assert shown(page, "#try") == "" and page.js(TEXTS) == []
    assert page.js("window.tracks.map((track) => track.readyState)") == ["ended"]
    assert page.js("fakeEngineCalls.at(-1)") == {"unload": True}
    page.click("#try-open")  # and it opens again
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)


# --- The screens --------------------------------------------------------------


def test_the_download_shows_its_size_and_its_progress(visit):
    page = visit("slow", lang="fr")
    page.until("document.querySelector('#try-bar').value > 0")
    assert re.fullmatch(r"\d+\sMo sur 88\sMo", shown(page, "#try-count"))
    assert shown(page, "#try-status") == "Téléchargement de la version légère"


def test_a_second_visit_does_not_download(visit):
    page = visit("cached")
    page.until(f"{READY} || document.querySelector('#try-status').textContent.startsWith('Already')")
    assert shown(page, "#try-count") == ""
    page.until(READY)
    assert "already on this device" in shown(page, "#try-real-start")


def test_the_light_version_is_said_to_make_more_mistakes(visit):
    page = visit()
    assert "more mistakes than the app" in shown(page, "#try-about-light")
    assert page.js("document.querySelector('#try-about-light a').getAttribute('href')") == "#install"


@pytest.mark.parametrize(
    "error, says",
    [("NotAllowedError", "blocked"), ("NotFoundError", "No microphone"), ("NotReadableError", "does not answer")],
)
def test_without_a_microphone_the_page_says_why_and_tries_again(visit, error, says):
    page = visit(answer=f"async () => {{ throw new DOMException('', '{error}') }}")
    page.until(READY)
    page.until("!document.querySelector('#try-problem').hidden")
    assert says in shown(page, "#try-problem") and shown(page, "#try-talk") == ""
    page.js("window.answer = null")
    page.click("#try-again")
    page.until("document.querySelector('#try-problem').hidden")
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)


def test_the_question_of_the_browser_does_not_start_a_dictation(visit):
    """The visitor let go to answer it: the microphone must not stay on them."""
    page = visit(answer="() => new Promise((next) => (window.allow = next))")
    page.until(READY)
    page.press("#try-talk")
    page.until(f"{PHASE} === 'asking'")
    page.release()
    page.js(
        "(async () => allow(await (window.answer = null, new AudioContext().createMediaStreamDestination().stream)))()"
    )
    page.until(f"{READY} && document.querySelector('#try-status').textContent.includes('microphone is on')")


def test_silence_is_not_sent_to_the_engine(visit):
    page = visit(answer="async () => new AudioContext().createMediaStreamDestination().stream")
    page.until(READY)
    page.press("#try-talk")
    page.until(LISTENING)
    time.sleep(0.5)
    page.release()
    page.until(f"{READY} && document.querySelector('#try-status').textContent.startsWith('Nothing heard')")
    assert not any("transcribe" in call for call in page.js("fakeEngineCalls"))


def test_words_the_engine_does_not_find_are_nothing_heard(visit):
    page = visit("deaf")
    page.until(READY)
    page.press("#try-talk")
    page.until(LISTENING)
    time.sleep(0.5)
    page.release()
    page.until(f"{READY} && document.querySelector('#try-status').textContent.startsWith('Nothing heard')")


def test_a_failed_transcription_brings_the_light_version_back(visit):
    page = visit("text-fails")
    page.until(READY)
    page.press("#try-talk")
    page.until(LISTENING)
    time.sleep(0.5)
    page.release()
    page.until(f"{READY} && document.querySelector('#try-status').textContent.includes('could not be transcribed')")
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)


def test_a_cut_connection_can_be_tried_again(visit):
    page = visit("cut")
    page.until(f"{PHASE} === 'broken'")
    assert "connection was cut" in shown(page, "#try-problem")
    page.click("#try-again")
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)


def test_the_click_without_network_can_be_tried_again(visit):
    """The trial's own files are not there either."""
    page = visit(click=False)
    page.send("Network.setBlockedURLs", urls=["*/try/ui.js"])
    page.click("#try-open")
    page.until(f"{PHASE} === 'broken'")
    assert shown(page, "#try-again")
    page.send("Network.setBlockedURLs", urls=[])
    page.click("#try-again")
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)


@pytest.mark.parametrize("fake, says", [("no-light", "cannot run the trial"), ("full", "not enough room")])
def test_a_device_that_cannot_run_the_light_version_is_told(visit, fake, says):
    page = visit(fake)
    page.until(f"{PHASE} === 'broken'")
    assert says in shown(page, "#try-problem")
    assert bool(shown(page, "#try-again")) == (fake == "full")
    assert shown(page, "#try-about-light a")


# --- The real model -----------------------------------------------------------


def test_the_real_model_says_its_size_then_takes_over(visit):
    page = visit()
    page.until(READY)
    assert "685 MB" in shown(page, "#try-real-start")
    page.click("#try-real-start")
    page.until("document.querySelector('#try-about-light').hidden")
    assert "real model" in shown(page, "#try-about-real") and shown(page, "#try-real-start") == ""
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)
    assert page.js("fakeEngineCalls.at(-1).transcribe") == "real"


def test_the_light_version_works_during_the_long_download_which_can_be_cancelled(visit):
    page = visit("slow")
    page.until(READY, 15)
    page.click("#try-real-start")
    page.until("document.querySelector('#try-real-bar').value > 0")
    assert "of 685 MB" in shown(page, "#try-real-count")
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)
    assert page.js("fakeEngineCalls.at(-1).transcribe") == "light"
    page.click("#try-real-cancel")
    page.until("!document.querySelector('#try-real-start').hidden")


@pytest.mark.parametrize(
    "fake, says",
    [
        ("no-real", "too heavy for a phone"),
        ("no-memory", "8 GB of memory"),
        ("no-room", "not enough room"),
        ("real-fails", "cannot run on this device"),
        ("cut", "connection was cut"),
    ],
)
def test_without_the_real_model_the_light_one_still_works(visit, fake, says):
    page = visit(fake)
    if fake == "cut":
        page.until(f"{PHASE} === 'broken'")
        page.click("#try-again")
    page.until(READY)
    if not fake.startswith("no-"):
        page.click("#try-real-start")
    page.until(f"document.querySelector('#try-real-note').textContent.includes({json.dumps(says)})")
    assert "light version still works" in shown(page, "#try-real-note")
    assert bool(shown(page, "#try-real-start")) == (fake == "cut")
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)
    assert page.js("fakeEngineCalls.at(-1).transcribe") == "light"


@pytest.mark.parametrize(
    "chain, said",
    [
        # Each word, then what follows it with its score: the likeliest makes a loop, the next one ends it.
        ({"": [["la", 9]], "la": [["Ġsuite", 9]], "Ġsuite": [["Ġla", 9], ["", 7]], "Ġla": [["Ġsuite", 9]]}, "la suite"),
        # Nothing ends it, at any temperature.
        ({"": [["la", 9]], "la": [["Ġsuite", 9]], "Ġsuite": [["Ġla", 9]], "Ġla": [["Ġsuite", 9]]}, "la suite"),
        # Said for real.
        (
            {
                "": [["non", 9]],
                "non": [["Ġnon", 9]],
                "Ġnon": [["Ġnon,", 9]],
                "Ġnon,": [["Ġmerci", 9]],
                "Ġmerci": [["", 9]],
            },
            "non non non, merci",
        ),
    ],
)
def test_the_light_model_does_not_write_a_loop(browser, chain, said):
    http = server(fake=False)
    threading.Thread(target=http.serve_forever, daemon=True).start()
    browser.open(f"http://localhost:{http.server_port}/")
    read = """async (chain) => {
      const { whisper } = await import("/try/whisper.js");
      const END = 50257, words = Object.keys(chain).filter(Boolean), id = (word) => (word ? 100 + words.indexOf(word) : END);
      class Tensor { constructor(type, data, dims) { Object.assign(this, { data, dims }); } }
      const decoder = { inputNames: [], async run({ input_ids: { data } }) {
        const size = 51865, logits = new Float32Array(data.length * size).fill(-99);
        const last = Number(data.at(-1));
        for (const [word, score] of chain[words[last - 100] ?? ""]) logits[(data.length - 1) * size + id(word)] = score;
        return { logits: new Tensor("", logits, [1, data.length, size]) };
      } };
      const encoder = { run: async () => ({ last_hidden_state: null }) };
      const vocabulary = JSON.stringify(Object.fromEntries(words.map((word) => [word, id(word)])));
      Math.random = () => 0.9999;
      return whisper({ Tensor }, { encoder, decoder }, new TextEncoder().encode(vocabulary))(new Float32Array(16000 * 20));
    }"""
    text = browser.js(f"({read})({json.dumps(chain)})")
    http.shutdown()
    assert text == said


TWICE = "Il faut fermer la porte. Il faut fermer la porte."
MERVILLES = "Il y a des mérvilles de sènes, des mérvilles de sènes, des mérvilles de sènes."


@pytest.mark.parametrize(
    "readings, written",
    [
        # Said for real, by one word or twice: read once, written as it is.
        (["C'est très très bien."], "C'est très très bien."),
        (["Non non non."], "Non non non."),
        (["Allez, allez, allez, on y va !"], "Allez, allez, allez, on y va !"),
        (["Vas-y, vas-y, vas-y !"], "Vas-y, vas-y, vas-y !"),
        (["Mon numéro est le 06, 12, 12, 12, 12."], "Mon numéro est le 06, 12, 12, 12, 12."),
        ([TWICE], TWICE),
        # A few words, three times: a loop too short to shrink much. The next reading goes on.
        ([MERVILLES, "Il y a des scènes."], "Il y a des scènes."),
        (["Près d'une, d'une, d'une ville.", "Près d'une ville."], "Près d'une ville."),
        # Heard again with the same words, then said for real.
        (["Un deux, un deux, un deux, test.", "Un deux un deux un deux tests."], "Un deux, un deux, un deux, test."),
        # Other words each time, and nothing better: the first reading, without its loop.
        (
            [MERVILLES] + [f"Il y a{f' de la {word}' * 3}." for word in ("ligue", "suite", "fin")],
            "Il y a des mérvilles de sènes.",
        ),
        # One loop hides another.
        (
            ["Tout à la, à la, à la suite la suite la suite."]
            + [f"Il y a{f' de la {word}' * 3}." for word in ("ligue", "ville", "fin")],
            "Tout à la suite.",
        ),
    ],
)
def test_a_few_words_written_three_times_are_read_again(browser, readings, written):
    http = server(fake=False)
    threading.Thread(target=http.serve_forever, daemon=True).start()
    browser.open(f"http://localhost:{http.server_port}/")
    read = """async (readings) => {
      const { whisper } = await import("/try/whisper.js");
      const { withoutLoop } = await import("/try/loops.js");
      // The vocabulary spells the bytes of a word one character each: GPT-2's, as in whisper.js.
      const spelling = [];
      for (let byte = 0, extra = 256; byte < 256; byte++) {
        spelling[byte] = String.fromCharCode((byte > 32 && byte < 127) || (byte > 160 && byte !== 173) ? byte : extra++);
      }
      const spell = (word) => Array.from(new TextEncoder().encode(word), (byte) => spelling[byte]).join("");
      const END = 50257, vocabulary = {}, id = (word) => (vocabulary[spell(word)] ??= 100 + Object.keys(vocabulary).length);
      const tokens = readings.map((text) => text.split(/(?= )/).map(id));
      // What comes next, call after call: the first word is asked once, for every reading.
      const answers = [tokens[0][0], tokens[0][0], ...tokens.flatMap((reading) => [...reading.slice(1), END])];
      class Tensor { constructor(type, data, dims) { Object.assign(this, { data, dims }); } }
      const decoder = { inputNames: [], async run({ input_ids: { data } }) {
        if (!answers.length) throw new Error("one reading too many");
        const size = 51865, logits = new Float32Array(data.length * size).fill(-99);
        logits[(data.length - 1) * size + answers.shift()] = 9;
        return { logits: new Tensor("", logits, [1, data.length, size]) };
      } };
      const encoder = { run: async () => ({ last_hidden_state: null }) };
      const light = whisper({ Tensor }, { encoder, decoder }, new TextEncoder().encode(JSON.stringify(vocabulary)));
      const text = await withoutLoop(await light(new Float32Array(16000 * 20)));
      return { text, left: answers.length };
    }"""
    done = browser.js(f"({read})({json.dumps(readings)})")
    http.shutdown()
    assert done == {"text": written, "left": 0}


LONG = (
    "Les voyageurs qui prennent le dernier train du soir arrivent souvent fatigués, mais ils gardent un beau souvenir "
    "du trajet, des collines sombres et du fleuve qui brille sous la lune. Quelques photographes montent exprès dans "
    "la première voiture pour saisir ce paysage, puis redescendent aussitôt vers la capitale avec leur matériel."
)


def test_a_loop_that_nothing_ended_is_written_once(browser):
    http = server(fake=False)
    threading.Thread(target=http.serve_forever, daemon=True).start()
    browser.open(f"http://localhost:{http.server_port}/")
    said = {
        "Je fus" + " de la fin" * 12 + " de la": "Je fus de la fin de la",
        "Un, " * 30 + "un.": "Un, un.",
        # At the end of a long text, where the whole still compresses little.
        LONG + " de la suite" * 11: LONG + " de la suite",
        # A long sentence, three times.
        "Il a été ajouté à la liste des villes où les trains de nuit s'arrêtent encore chaque dimanche matin. " * 3: (
            "Il a été ajouté à la liste des villes où les trains de nuit s'arrêtent encore chaque dimanche matin. "
        ),
        # Another comma, or none, from one time to the next.
        "Il va, il va il va, il va, il va il va, il va, il va il va, il va, il va il va.": "Il va.",
        "Non non non, ce n'est pas ça.": "Non non non, ce n'est pas ça.",
        "Non, non, non, non, non, non, je ne veux pas.": "Non, non, non, non, non, non, je ne veux pas.",
        "C'est très très bien, encore et encore et encore.": "C'est très très bien, encore et encore et encore.",
    }
    written = browser.js(
        f"import('/try/loops.js').then((loops) => Promise.all({json.dumps(list(said))}.map(loops.withoutLoop)))"
    )
    http.shutdown()
    assert written == list(said.values())


def test_brave_is_not_refused_the_real_model_for_a_memory_it_makes_up(browser):
    http = server(fake=False)
    threading.Thread(target=http.serve_forever, daemon=True).start()
    browser.open(f"http://localhost:{http.server_port}/")
    browser.js("Object.defineProperty(navigator, 'deviceMemory', { get: () => 4 })")
    support = "import('/try/engine.js').then((engine) => engine.support())"
    assert browser.js(support) == {"light": True, "real": False, "reason": "memory"}
    browser.js("navigator.brave = {}")
    assert browser.js(support).get("reason") != "memory"
    http.shutdown()


def test_a_phone_is_told_during_the_download_that_the_real_model_is_not_for_it(visit):
    page = visit("slow,no-real", phone=True)
    page.until("document.querySelector('#try-bar').value > 0")
    assert "too heavy for a phone" in shown(page, "#try-real-note")
    assert shown(page, "#try-real-start") == ""


# --- Everyone -----------------------------------------------------------------


def test_less_motion_lights_the_bars_instead_of_moving_them(visit):
    page = visit(calm=True)
    page.until(READY)
    heights = "[...document.querySelectorAll('#try-pill span')].map((bar) => bar.getBoundingClientRect().height)"
    before = page.js(heights)
    page.press("#try-talk")
    page.until(f"{LISTENING} && document.querySelectorAll('#try-pill .rest').length < 11")
    assert page.js(heights) == before
    assert page.js("document.getAnimations().filter((a) => a.playState === 'running').length") == 0
    page.release()
    page.until(READY)


@pytest.mark.parametrize("lang", ["en", "fr"])
def test_a_phone_shows_it_whole_with_targets_for_a_finger(visit, lang):
    page = visit(lang=lang, phone=True)
    page.until(READY)
    assert page.js("document.documentElement.scrollWidth") == 390
    sizes = page.js(
        "[...document.querySelectorAll('#try button, #try-open, #try-mode label')].filter((b) => b.checkVisibility())"
        ".map((b) => [b.textContent, b.getBoundingClientRect().height])"
    )
    assert len(sizes) == 5 and [size for size in sizes if size[1] < 44] == []


@pytest.mark.parametrize("lang", ["en", "fr"])
def test_the_button_stays_under_the_finger(visit, lang):
    # A message takes one line or two on a phone: the button must not move for it.
    page = visit(phone=True, lang=lang)
    page.until(READY)
    tops = page.js("""(() => {
      const messages = JSON.parse(document.querySelector("#page-data").textContent).try;
      const said = ["ready", "asking", "mic_ready", "listening", "working", "written", "written_limit", "nothing", "short", "text_failed"];
      const status = document.querySelector("#try-status");
      return said.map((name) => {
        status.textContent = messages[name];
        return [name, document.querySelector("#try-talk").getBoundingClientRect().top];
      });
    })()""")
    assert len({top for _, top in tops}) == 1, tops


def test_a_phone_goes_to_the_trial_at_once(visit):
    # The microphone question of a phone comes during a smooth scroll and stops it halfway.
    page = visit(phone=True)
    page.until(READY)
    page.click("#try-open")
    place = "(document.querySelector('#try-open').scrollIntoView({block: 'end', behavior: 'instant'}),"
    place += " document.querySelector('#try-open').click(), document.querySelector('#try').getBoundingClientRect().top)"
    assert 0 <= page.js(place) < 40


# --- Hurried visitors ---------------------------------------------------------

HIDE = """
  Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
  document.dispatchEvent(new Event("visibilitychange"));
"""


def test_a_press_during_the_transcription_does_not_leave_the_microphone_on(visit):
    page = visit("slow")
    page.until(READY, 15)
    page.press("#try-talk")
    page.until(LISTENING)
    time.sleep(0.5)
    page.release()
    page.press("#try-talk")  # too early: still transcribing
    page.until(READY)
    page.release()
    time.sleep(0.3)
    assert page.js(PHASE) == "ready"


def test_opening_twice_while_the_files_arrive_opens_once(visit):
    page = visit(click=False)
    page.js("for (let i = 0; i < 3; i++) document.querySelector('#try-open').click()")
    page.until(READY)
    assert page.js("fakeEngineCalls") == [{"load": "light"}]
    page.click("#try-mode label:last-of-type")
    code, key, flag = key_of(page)

    def tap():
        page.key("rawKeyDown", code, key, flag)
        page.key("keyUp", code, key)

    dictate(page, tap, tap, 1)


def test_leaving_the_page_right_after_a_sentence_still_writes_it(visit):
    page = visit()
    page.until(READY)
    page.press("#try-talk")
    page.until(LISTENING)
    time.sleep(0.5)
    page.release()
    page.js(HIDE)
    page.until(READY)
    assert page.js(TEXTS) == [FRENCH]
    assert page.js("window.tracks.map((track) => track.readyState)") == ["ended"]


def test_a_button_that_loses_the_focus_stops_the_space_bar(visit):
    """As it does with its whole window: the release of the key is told to something else."""
    page = visit()
    page.until(READY)
    page.js("document.querySelector('#try-talk').focus()")
    page.key("rawKeyDown", "Space", " ")
    page.until(LISTENING)
    time.sleep(0.5)
    page.js("document.querySelector('#try-text').focus()")
    page.until(READY, 3)
    assert page.js(TEXTS) == [FRENCH]


@pytest.mark.parametrize(
    "answer", ["Promise.reject(new DOMException('', 'InvalidStateError'))", "new Promise(() => {})"]
)
def test_a_microphone_that_does_not_wake_up_is_said(visit, answer):
    page = visit()
    page.until(READY)
    page.js(f"""
      Object.defineProperty(BaseAudioContext.prototype, "state", {{ configurable: true, get: () => "suspended" }});
      AudioContext.prototype.resume = () => {answer};
    """)
    page.press("#try-talk")
    page.until("!document.querySelector('#try-problem').hidden", 5)
    page.release()
    assert "does not answer" in shown(page, "#try-problem") and page.js(PHASE) == "ready"


def test_a_file_cut_behind_the_first_one_can_be_tried_again(visit):
    page = visit(click=False)
    page.send("Network.setBlockedURLs", urls=["*/try/engine.js*"])
    page.click("#try-open")
    page.until(f"{PHASE} === 'broken'")
    page.send("Network.setBlockedURLs", urls=[])
    page.click("#try-again")
    dictate(page, lambda: page.press("#try-talk"), page.release, 1)


def test_the_microphone_allowed_after_reopening_is_used(visit):
    page = visit(answer="() => new Promise((next) => (window.allow = next))")
    page.until(READY)
    page.click("#try-open")
    page.click("#try-open")
    page.until(READY)
    page.js(
        "(async () => allow(await (window.answer = null, new AudioContext().createMediaStreamDestination().stream)))()"
    )
    page.press("#try-talk")
    page.until(LISTENING, 3)
    page.release()
    page.until(READY)
