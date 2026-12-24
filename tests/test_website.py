"""Structural tests for the static promotional website under ``website/``.

There is no JS/browser test harness in this project, so the high-value
regressions for a static site are validated from Python: that the page exists,
carries the brand identity and required content sections, links to the
repository, and that every locally-referenced asset actually exists on disk
(the most common static-site breakage when files are renamed or moved).
"""

import json
import re
from pathlib import Path

import pytest

WEBSITE_DIR = Path(__file__).resolve().parent.parent / "website"
INDEX = WEBSITE_DIR / "index.html"
BRAND_GREEN = "#24bf9e"
REPO_URL = "https://github.com/albrones/whispy"
# Canonical host the site declares. Update alongside index.html when a custom
# domain is attached in Vercel.
CANONICAL_HOST = "whispy-dun.vercel.app"


@pytest.fixture(scope="module")
def html() -> str:
    return INDEX.read_text(encoding="utf-8")


def test_index_exists():
    assert INDEX.is_file(), "website/index.html is missing"


def test_brand_name_present(html: str):
    assert "Whispy" in html


def test_brand_color_applied():
    css = (WEBSITE_DIR / "styles.css").read_text(encoding="utf-8")
    assert BRAND_GREEN in css, "brand green accent missing from stylesheet"


def test_links_to_repository(html: str):
    assert REPO_URL in html


@pytest.mark.parametrize("anchor", ["features", "how", "privacy", "install"])
def test_required_sections_present(html: str, anchor: str):
    assert f'id="{anchor}"' in html, f"missing required section #{anchor}"


def test_has_title_and_description(html: str):
    assert "<title>" in html and "Whispy" in html
    assert re.search(r'<meta\s+name="description"', html), "missing meta description"


def test_reduced_motion_supported():
    css = (WEBSITE_DIR / "styles.css").read_text(encoding="utf-8")
    js = (WEBSITE_DIR / "script.js").read_text(encoding="utf-8")
    assert "prefers-reduced-motion" in css
    assert "prefers-reduced-motion" in js, "waveform animation must honor reduced motion"


def test_states_correct_license(html: str):
    """The site must state GPLv3 (the project license), never MIT."""
    assert "GPLv3" in html, "site must state the GPLv3 license"
    assert "MIT" not in html, "site must not claim an MIT license"


def test_no_sox_dependency_claim(html: str):
    """sox is no longer a dependency (sounddevice/PortAudio); the site must not
    tell users to install it."""
    assert "brew install sox" not in html
    assert "requires sox" not in html.lower()


def test_og_image_is_not_svg(html: str):
    """Open Graph / Twitter card images must be a real raster format (SVG does
    not render in social previews)."""
    og = re.search(r'property="og:image"\s+content="([^"]+)"', html)
    assert og is not None, "missing og:image"
    assert og.group(1).lower().endswith((".png", ".jpg", ".jpeg")), "og:image must be PNG/JPG, not SVG"


def test_has_canonical_link(html: str):
    """A single canonical URL on the declared host, so crawlers index one origin."""
    m = re.search(r'<link\s+rel="canonical"\s+href="([^"]+)"', html)
    assert m is not None, 'missing <link rel="canonical">'
    assert CANONICAL_HOST in m.group(1), "canonical href must point at the canonical host"


def test_og_image_is_absolute(html: str):
    """Social crawlers do not resolve relative paths — og/twitter images must be
    absolute URLs on the canonical host."""
    for prop in (r'property="og:image"', r'name="twitter:image"'):
        m = re.search(prop + r'\s+content="([^"]+)"', html)
        assert m is not None, f"missing {prop} tag"
        url = m.group(1)
        assert url.startswith(("http://", "https://")), f"{prop} must be an absolute URL"
        assert CANONICAL_HOST in url, f"{prop} must be on the canonical host"


def test_softwareapplication_jsonld(html: str):
    """A parseable SoftwareApplication JSON-LD block powers Google app rich results."""
    blocks = re.findall(r'<script type="application/ld\+json">(.*?)</script>', html, re.DOTALL)
    assert blocks, "missing JSON-LD structured data"
    apps = []
    for raw in blocks:
        data = json.loads(raw)  # must parse — invalid JSON fails the test
        if data.get("@type") == "SoftwareApplication":
            apps.append(data)
    assert apps, "no SoftwareApplication JSON-LD block found"
    app = apps[0]
    assert app.get("name")
    assert app.get("operatingSystem")
    assert str(app.get("offers", {}).get("price")) == "0", "free app must declare price 0"
    assert app.get("license"), "SoftwareApplication should declare a license"


def test_crawler_files_present():
    """robots.txt + sitemap.xml must exist and reference the canonical host."""
    robots = WEBSITE_DIR / "robots.txt"
    sitemap = WEBSITE_DIR / "sitemap.xml"
    assert robots.is_file(), "website/robots.txt is missing"
    assert sitemap.is_file(), "website/sitemap.xml is missing"
    robots_txt = robots.read_text(encoding="utf-8")
    assert "Sitemap:" in robots_txt, "robots.txt must declare a Sitemap"
    assert CANONICAL_HOST in robots_txt, "robots.txt sitemap must use the canonical host"
    assert CANONICAL_HOST in sitemap.read_text(encoding="utf-8"), "sitemap.xml must list the canonical host"


def test_sitemap_lists_every_page():
    listed = set(re.findall(r"<loc>([^<]+)</loc>", (WEBSITE_DIR / "sitemap.xml").read_text(encoding="utf-8")))
    pages = {p.relative_to(WEBSITE_DIR).as_posix() for p in WEBSITE_DIR.rglob("*.html")}
    assert listed == {f"https://{CANONICAL_HOST}/{re.sub(r'index[.]html$', '', page)}" for page in pages}


def _missing_local_refs(page: Path) -> list[str]:
    """Relative href/src values in ``page`` that do not resolve against its directory."""
    refs = re.findall(r'(?:href|src)="([^"]+)"', page.read_text(encoding="utf-8"))
    missing = []
    for ref in refs:
        # Skip external URLs and in-page anchors.
        if ref.startswith(("http://", "https://", "//", "#", "mailto:", "data:")):
            continue
        target = (page.parent / ref.split("#", 1)[0].split("?", 1)[0]).resolve()
        if not target.is_file() and not (target.is_dir() and (target / "index.html").is_file()):
            missing.append(ref)
    return missing


def test_all_local_assets_exist(html: str):
    """Every relative href/src in the page must resolve to a file on disk."""
    missing = _missing_local_refs(INDEX)
    assert not missing, f"referenced local assets do not exist: {missing}"


@pytest.mark.parametrize("page", sorted((WEBSITE_DIR / "docs").glob("*.html")), ids=lambda p: p.name)
def test_docs_pages_local_assets_exist(page: Path):
    missing = _missing_local_refs(page)
    assert not missing, f"{page.name} references local assets that do not exist: {missing}"


def test_header_nav_links_to_docs(html: str):
    nav = re.search(r'<nav class="nav">(.*?)</nav>', html, re.DOTALL)
    assert nav is not None, "missing header nav"
    assert re.search(r'<a href="docs/">\s*Docs\s*</a>', nav.group(1)), "header nav must link to docs/"


def test_install_section_links_to_install_guide(html: str):
    section = html.split('id="install"', 1)[1].split("</section>", 1)[0]
    assert 'href="docs/install.html"' in section, "install section must link to docs/install.html"


def test_no_claim_of_the_python_app_left(html: str):
    """Measured on the Python app, or never true of the Rust one."""
    for gone in ("75 ms", "75&nbsp;ms", "1.4 GB", "chime", "Zero data"):
        assert gone not in html, gone


def test_install_section_gives_the_package_before_building_on_linux(html: str):
    section = html.split('id="install"', 1)[1].split("</section>", 1)[0]
    assert section.index("sudo apt install ./whispy2_*.deb") < section.index("<h3>Other Linux</h3>")


def test_no_adaptive_learning_claim(html: str):
    """Adaptive correction learning was removed (tracked in issue #8); the
    site must not claim it, and the demo menu must not depict it."""
    lowered = html.lower()
    assert "learns your words" not in lowered
    assert "remembers it" not in lowered
    assert "learned words" not in lowered


def test_demo_menu_mirrors_the_real_menu(html: str):
    """The animated menu-bar demo may only depict settings that exist.

    Model went away with the Whisper backend: Parakeet ships in one size and
    detects the spoken language itself. Interface language is the interface's
    language (#64, renamed in #99), System by default, not a dictation setting.
    """
    dropdown = html.split("data-demo-dropdown", 1)[1].split("</div>\n\n", 1)[0]
    assert "<span>Trigger</span>" in dropdown, "demo dropdown missing Trigger entry"
    assert "<span>Model</span>" not in dropdown, "demo dropdown still shows a Model row"
    assert '<span>Interface language</span><span class="dd-val">System ›</span>' in dropdown, (
        "demo dropdown misses the Interface language row"
    )
    assert "<span>Language</span>" not in dropdown, "a bare Language row reads as a dictation setting"


def test_site_names_the_model_that_actually_runs(html: str):
    """The page must not present faster-whisper as the engine."""
    assert "parakeet" in html.lower()
    assert "faster-whisper" not in html.lower()


def test_site_attributes_the_model(html: str):
    """The model is CC-BY-4.0, so attribution is owed on the page."""
    assert "CC-BY-4.0" in html, "site must credit the model licence"
    assert "NVIDIA" in html, "site must credit NVIDIA for the model"


def test_site_offers_no_model_choice(html: str):
    """No copy may imply a choice of model size or quality tier."""
    lowered = html.lower()
    for claim in ("pick your model", "model size", "tunable models"):
        assert claim not in lowered, f"site still offers a model choice: {claim!r}"


def test_mentions_toggle_mode(html: str):
    """Toggle mode (press once to start, press again to stop) is a real
    capability and must be documented, not just push-to-talk hold."""
    assert "toggle mode" in html.lower(), "site must mention toggle mode"


def test_mentions_type_while_speaking(html: str):
    """Type while speaking (toggle mode types each chunk as it's transcribed,
    instead of once at stop) is a real setting and must be documented."""
    lowered = html.lower()
    assert "type while speaking" in lowered, "site must mention the Type while speaking setting"
    assert "after each pause" in lowered or "pause by pause" in lowered, (
        "site must describe typing while speaking / after each pause"
    )
