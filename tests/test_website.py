"""Guards for the static website under ``website/``.

The home pages, English at / and French at /fr/, come from docs/site/ through
scripts/build_site.py. What only a browser can tell (overflow, contrast, the
demo) is not tested here.
"""

import json
import re
import struct
from pathlib import Path

import pytest

import build_site
from build_site import LANGUAGES, SITE_URL

REPO = Path(__file__).resolve().parent.parent
WEBSITE_DIR = REPO / "website"
HOME = {lang: WEBSITE_DIR / spec[0] / "index.html" for lang, spec in LANGUAGES.items()}
REPO_URL = "https://github.com/albrones/whispy"
FONTS = WEBSITE_DIR / "assets" / "fonts"


@pytest.fixture(params=sorted(LANGUAGES))
def lang(request) -> str:
    return request.param


@pytest.fixture
def html(lang: str) -> str:
    return HOME[lang].read_text(encoding="utf-8")


def _section(html: str, anchor: str) -> str:
    return html.split(f'id="{anchor}"', 1)[1].split("</section>", 1)[0]


def _panel(html: str, name: str) -> str:
    return html.split(f'id="p-{name}"', 1)[1].split("</ol>", 1)[0]


def _meta(html: str, name: str) -> str:
    m = re.search(rf'<meta (?:property|name)="{re.escape(name)}" content="([^"]*)">', html)
    assert m is not None, f"missing {name}"
    return m[1]


# --- Generated files ---------------------------------------------------------


def test_the_home_pages_are_not_stale():
    assert build_site.check() == [], build_site.STALE_MESSAGE


def test_both_languages_have_the_same_texts():
    en, fr = (json.loads((REPO / f"docs/site/{code}.json").read_text(encoding="utf-8")) for code in ("en", "fr"))
    assert list(en) == list(fr)
    assert list(en["page_data"]) == list(fr["page_data"])


def test_the_package_links_are_the_names_the_release_builds(html: str):
    """packaging/linux/build_packages.sh names the files; the page links to them."""
    script = (REPO / "packaging/linux/build_packages.sh").read_text(encoding="utf-8")
    assert 'NAME="whispy2-$VERSION-linux-$ARCH"' in script and '"dist/$NAME.tar.gz"' in script
    assert '"dist/whispy2_${VERSION}_$DEB_ARCH.deb"' in script
    v = build_site.version()
    names = {
        "deb": [f"whispy2_{v}_amd64.deb", f"whispy2_{v}_arm64.deb"],
        "other": [f"whispy2-{v}-linux-x86_64.tar.gz", f"whispy2-{v}-linux-aarch64.tar.gz"],
    }
    for panel, files in names.items():
        links = re.findall(rf'href="{REPO_URL}/releases/download/([^"]+)"', _panel(html, panel))
        assert links == [f"v{v}/{file}" for file in files]


# --- The address, the two languages, search engines --------------------------


def test_the_address_of_the_site_is_the_same_everywhere():
    """SITE_URL is the only place that sets it; the READMEs can only repeat it."""
    files = [REPO / "README.md", REPO / "CONTRIBUTING.md", *WEBSITE_DIR.rglob("*.html")]
    files += [WEBSITE_DIR / "robots.txt", WEBSITE_DIR / "sitemap.xml"]
    for file in files:
        text = file.read_text(encoding="utf-8")
        for address in re.findall(r"https://[\w.-]+\.vercel\.app", text):
            assert f"{address}/" == SITE_URL, file
    assert SITE_URL + "docs/" in (REPO / "README.md").read_text(encoding="utf-8")
    sources = [*(REPO / "docs" / "site").iterdir(), *(REPO / "docs" / "src").iterdir(), *WEBSITE_DIR.glob("*.js")]
    host = SITE_URL.split("/")[2]
    assert [f.name for f in sources if host in f.read_text(encoding="utf-8")] == []


def test_each_language_names_itself_and_the_other(lang: str, html: str):
    assert f'<html lang="{lang}">' in html
    assert f'<link rel="canonical" href="{SITE_URL}{LANGUAGES[lang][0]}">' in html
    alternates = dict(re.findall(r'<link rel="alternate" hreflang="([^"]+)" href="([^"]+)">', html))
    assert alternates == {"en": SITE_URL, "fr": SITE_URL + "fr/", "x-default": SITE_URL}
    other, href, name = {"en": ("fr", "fr/", "Français"), "fr": ("en", "../", "English")}[lang]
    assert f'href="{href}" lang="{other}" hreflang="{other}">{name}</a>' in html


def test_search_engines_may_index_the_page(html: str):
    assert "noindex" not in html
    assert 50 <= len(_meta(html, "description")) <= 180


def test_the_share_image_exists_in_the_language_of_the_page(lang: str, html: str):
    image = _meta(html, "og:image")
    assert image == f"{SITE_URL}assets/og-image-{lang}.png"
    data = (WEBSITE_DIR / image.removeprefix(SITE_URL)).read_bytes()
    assert data.startswith(b"\x89PNG")
    assert struct.unpack(">II", data[16:24]) == (1200, 630)
    assert _meta(html, "og:url") == SITE_URL + LANGUAGES[lang][0]


def test_structured_data(lang: str, html: str):
    blocks = re.findall(r'<script type="application/ld\+json">(.*?)</script>', html, re.DOTALL)
    assert len(blocks) == 1
    app = json.loads(blocks[0])
    assert app["@type"] == "SoftwareApplication"
    assert app["softwareVersion"] == build_site.version()
    assert app["url"] == SITE_URL + LANGUAGES[lang][0]
    assert app["offers"]["price"] == "0"


def test_robots_and_sitemap_list_every_page():
    assert f"Sitemap: {SITE_URL}sitemap.xml" in (WEBSITE_DIR / "robots.txt").read_text(encoding="utf-8")
    listed = re.findall(r"<loc>([^<]+)</loc>", (WEBSITE_DIR / "sitemap.xml").read_text(encoding="utf-8"))
    pages = [p.relative_to(WEBSITE_DIR).as_posix() for p in WEBSITE_DIR.rglob("*.html")]
    assert sorted(listed) == sorted(SITE_URL + re.sub(r"index[.]html$", "", page) for page in pages)


# --- Links and files ---------------------------------------------------------


@pytest.mark.parametrize(
    "page", sorted(WEBSITE_DIR.rglob("*.html")), ids=lambda p: p.relative_to(WEBSITE_DIR).as_posix()
)
def test_local_links_and_files_exist(page: Path):
    text = page.read_text(encoding="utf-8")
    missing = []
    for ref in re.findall(r'(?:href|src)="([^"]+)"', text):
        if re.match(r"[a-z]+:", ref):
            continue
        path, _, anchor = ref.partition("#")
        target = (page.parent / path).resolve() if path else page
        target = target / "index.html" if target.is_dir() else target
        if not target.is_file() or (anchor and f'id="{anchor}"' not in target.read_text(encoding="utf-8")):
            missing.append(ref)
    assert not missing


def test_nothing_is_loaded_from_another_site(html: str):
    loaded = re.findall(r'<(?:script|img|iframe)[^>]* src="([^"]+)"', html)
    loaded += re.findall(r'<link rel="(?:stylesheet|preload|icon)"[^>]* href="([^"]+)"', html)
    css = (WEBSITE_DIR / "home.css").read_text(encoding="utf-8")
    loaded += re.findall(r"url\(([^)]+)\)", css)
    assert len(loaded) >= 5
    assert [ref for ref in loaded if "//" in ref] == []
    assert "@import" not in css


def test_the_font_comes_with_its_licence():
    assert (FONTS / "atkinson-hyperlegible-next.woff2").read_bytes().startswith(b"wOF2")
    assert "SIL OPEN FONT LICENSE Version 1.1" in (FONTS / "OFL.txt").read_text(encoding="utf-8")


def test_reduced_motion_is_honoured():
    for name in ("home.css", "home.js"):
        assert "prefers-reduced-motion: reduce" in (WEBSITE_DIR / name).read_text(encoding="utf-8").replace(
            "motion:reduce", "motion: reduce"
        )


# --- What the page says ------------------------------------------------------


def test_the_demo_menu_shows_the_real_menu(lang: str, html: str):
    """Every row of the demo exists in the app, in the same words."""
    app = json.loads((REPO / f"v2/whispy2/i18n/{lang}.json").read_text(encoding="utf-8"))
    menu = html.split('id="menu"', 1)[1].split('<div class="window"', 1)[0]
    # French puts a no-break space before the colon on the page.
    menu = menu.replace("\u00a0", " ")
    rows = [row for row in re.findall(r"<div[^>]*>([^<]*)</div>", menu) if row]
    keys = "correct_word dictionary emojis copy_to_clipboard toggle_mode type_while_speaking clean_text".split()
    assert rows == [
        app["menu.header"].format(version=build_site.version()),
        "●  " + app["status.ready"],
        *(app[f"menu.{key}"] for key in keys),
        app["menu.trigger"].format(key="Fn"),
    ]


def test_each_computer_gets_its_way_to_install(html: str):
    bootstrap = "curl -fsSL https://raw.githubusercontent.com/albrones/whispy/main/scripts/bootstrap.sh | bash"
    assert bootstrap in _panel(html, "mac") and "Whispy V2" in _panel(html, "mac")
    assert "sudo apt install ./whispy2_*.deb" in _panel(html, "deb")
    assert bootstrap in _panel(html, "omarchy") and "omarchy-dictation-use whispy" in _panel(html, "omarchy")
    assert "whispy2-*-linux-*/install-whispy.sh" in _panel(html, "other")
    # The .deb comes before the ways to install on the other Linux systems.
    assert html.index('id="p-deb"') < html.index('id="p-omarchy"') < html.index('id="p-other"')


def test_the_shortcut_finds_whispy_where_each_package_puts_it(html: str):
    """The .deb installs in /usr/bin; the archive in ~/.local/bin, which desktops do not search."""
    assert "<code>whispy2 send toggle</code>" in _panel(html, "deb")
    assert "~/.local/bin" not in _panel(html, "deb")
    assert "<code>sh -c '~/.local/bin/whispy2 send toggle'</code>" in _panel(html, "other")


def test_links_to_the_guides_and_the_source(html: str):
    assert re.search(r'href="(\.\./)?docs/install\.html"', _section(html, "install"))
    assert f'href="{REPO_URL}"' in html


def test_licences_and_model_credit(html: str):
    footer = html.split("<footer", 1)[1]
    for credit in ("GPLv3", "Parakeet TDT 0.6B v3", "NVIDIA Corporation", "CC-BY-4.0"):
        assert credit in footer
    assert "MIT" not in html


def _without_the_trial(html: str) -> str:
    """The page and its texts, but for « Try it yourself »: its button, its area, its messages."""
    before, _, rest = html.partition('<div class="try-call">')
    trial, _, after = rest.partition('<section id="examples">')
    assert 'id="try"' in trial and "<section" not in trial, "the trial is no longer where this test looks for it"
    data = re.search(r'<script type="application/json" id="page-data">(.*?)</script>', after, re.DOTALL)
    texts = json.loads(data[1])
    texts.pop("try")
    return before + after.replace(data[1], json.dumps(texts, ensure_ascii=False))


def test_site_offers_no_model_choice(html: str):
    """The app has one engine and no choice of it. Only the trial, in a browser, has a light version."""
    claims = ("pick your model", "model size", "tunable models", "light version", "real model")
    claims += ("choisissez votre modèle", "taille du modèle", "version légère", "vrai modèle")
    page = _without_the_trial(html).lower()
    assert [claim for claim in claims if claim in page] == []


# --- The trial (its behaviour is in test_website_try.py) ----------------------


def test_the_trial_is_right_under_the_demo_and_closed(html: str):
    assert html.index('id="scene"') < html.index('id="try-open"') < html.index('id="try"') < html.index('id="examples"')
    assert re.search(r'<div class="try wrap" id="try"[^>]* hidden>', html)


def test_the_page_loads_nothing_of_the_trial(html: str):
    """Only home.js names it, to fetch it at the click."""
    assert not re.search(r"""(?:src|href)=["'][^"']*\btry/""", html)
    script = (WEBSITE_DIR / "home.js").read_text(encoding="utf-8")
    first, last = re.findall(r".*\btry/.*", script)
    assert first.startswith("const TRIAL = [") and last == '    trial ??= await import("./try/ui.js");'
    # Every file ui.js needs to start is fetched before it is imported: a missing one can be tried again.
    needed, waiting = set(), ["ui.js"]
    while waiting:
        name = waiting.pop()
        needed.add(name)
        waiting += re.findall(r'^import .* from "\./([\w.]+)";$', (WEBSITE_DIR / "try" / name).read_text("utf-8"), re.M)
    assert {f"{name}.js" for name in re.findall(r'"(\w+)"', first)} == needed


def test_the_trial_says_it_makes_more_mistakes_and_how_to_install(lang: str, html: str):
    about = html.split('id="try-about-light">', 1)[1].split("</p>", 1)[0]
    assert {"en": "more mistakes than the app", "fr": "plus de fautes que l’app"}[lang] in about
    assert 'href="#install"' in about


def test_the_trial_has_the_same_messages_in_both_languages():
    en, fr = (
        json.loads((REPO / f"docs/site/{code}.json").read_text(encoding="utf-8"))["page_data"]["try"]
        for code in ("en", "fr")
    )
    assert list(en) == list(fr)
    holes = [{key: re.findall(r"{\w+}", value) for key, value in texts.items()} for texts in (en, fr)]
    assert holes[0] == holes[1]
    used = set(re.findall(r"\btext\.(\w+)", (WEBSITE_DIR / "try/ui.js").read_text(encoding="utf-8")))
    assert used <= set(en)


def test_the_fake_engine_is_not_published():
    assert [p.name for p in WEBSITE_DIR.rglob("*") if "fake" in p.name.lower()] == []
    published = [p for p in (WEBSITE_DIR / "try").glob("*.js") if "fakeEngine" in p.read_text(encoding="utf-8")]
    assert published == []


def test_no_claim_of_the_python_app_left(html: str):
    """Measured on the Python app, removed with it, or never true of the Rust one."""
    lowered = html.lower()
    for gone in ("faster-whisper", "75 ms", "1.4 gb", "chime", "zero data", "sox", "learns your words", "homebrew"):
        assert gone not in lowered, gone
