# promotional-website Specification

## Purpose
The static landing page under `website/` (deployed by Vercel, see `ci-cd-pipeline`): what Whispy V2 is, how to install it, and an animated menu-bar demo that shows only what the app has. The documentation it links to is generated into `website/docs/` (see `user-facing-docs`).

Scenario test tiers follow the convention in `../TESTING-TIERS.md`.
## Requirements
### Requirement: Static promotional landing page
The system SHALL provide a static, dependency-free promotional website under `website/` that renders without any build step or runtime server-side processing.

#### Scenario: Page opens standalone
- **WHEN** `website/index.html` is opened directly in a browser (file:// or static host)
- **THEN** the page renders fully without requiring a build step, package install, or backend

#### Scenario: No external runtime requests for core rendering
- **WHEN** the page loads with no network access
- **THEN** core layout, branding, and logo render correctly because all required assets are local

### Requirement: Value proposition and content sections
The promotional page SHALL communicate Whispy's purpose as a cross-platform (macOS, and Linux under X11 and Wayland) local voice-dictation tool and route visitors to install and source. Where the page names the transcription engine, it SHALL name Parakeet, with whisper small as its fallback, never faster-whisper.

#### Scenario: Hero communicates the product
- **WHEN** a visitor views the page
- **THEN** the hero presents the product name "Whispy" and a concise tagline describing local, cross-platform (macOS and Linux) voice dictation — not macOS-only

#### Scenario: Privacy copy names the current model
- **WHEN** a visitor reads the privacy / local-processing statement
- **THEN** it SHALL attribute local transcription to `nvidia/parakeet-tdt-0.6b-v3` and SHALL NOT mention faster-whisper

#### Scenario: Trigger described as configurable
- **WHEN** the page references the push-to-talk key
- **THEN** it describes a configurable trigger key rather than a hard-coded Fn-only key, noting the platform defaults (Fn on macOS, Right Ctrl on Linux)

#### Scenario: Required content sections present
- **WHEN** the page is rendered
- **THEN** it includes feature highlights, a "how it works" flow, a privacy/local-processing statement, and an install call-to-action

#### Scenario: Install instructions are cross-platform and accurate
- **WHEN** a visitor reads the install section
- **THEN** it presents both a macOS and a Linux/X11 install path, states that audio capture uses `sounddevice`/PortAudio, and does NOT list `sox` as a requirement

#### Scenario: Links to the repository
- **WHEN** a visitor wants the source or install instructions
- **THEN** the page links to the GitHub repository `https://github.com/albrones/whispy`

### Requirement: Brand-consistent responsive presentation
The promotional page SHALL use the Whispy brand identity and adapt to viewport size.

#### Scenario: Brand color applied
- **WHEN** the page is styled
- **THEN** the Whispy brand green `#24bf9e` is used as the primary accent on a dark theme

#### Scenario: Responsive layout
- **WHEN** the page is viewed on a narrow (mobile) or wide (desktop) viewport
- **THEN** the layout adapts without horizontal overflow

#### Scenario: Animation respects reduced-motion
- **WHEN** the user has `prefers-reduced-motion` enabled
- **THEN** the decorative waveform animation is disabled

### Requirement: Site states the correct license
The promotional website SHALL state the project's actual license (GPLv3), consistent with `LICENSE`, the README, and the Homebrew formula.

#### Scenario: License is displayed
- **WHEN** the site references the project license
- **THEN** it SHALL say GPLv3 (and SHALL NOT claim MIT)

### Requirement: Social preview image renders
The site SHALL provide an Open Graph / Twitter card image in a format social platforms render (PNG/JPG, not SVG).

#### Scenario: Link is shared on social media
- **WHEN** a page URL is shared and a platform fetches `og:image` / `twitter:image`
- **THEN** the referenced image SHALL be a PNG/JPG that renders (not an SVG that shows blank)

### Requirement: Site copy and demo match the app's menu
The site SHALL depict only menus and settings that exist in the shipped app. The animated menu-bar demo SHALL show the Trigger row and the « Interface language » row (System by default), the version line « Whispy X.Y.Z · up to date », and SHALL NOT show a Model row or a bare « Language » row, which would read as a dictation setting: the dictation language is detected.

#### Scenario: Demo dropdown shows no removed settings
- **WHEN** the animated menu-bar demo is rendered
- **THEN** its dropdown SHALL contain « Trigger » and « Interface language: System », and no « Model » or bare « Language » row

_Tier: unit — `tests/test_website.py` (`test_demo_menu_mirrors_the_real_menu`)._

#### Scenario: No copy implies a choice of model size
- **WHEN** feature cards and body copy are read
- **THEN** none SHALL offer a choice between transcription models, model sizes, or quality tiers

_Tier: unit — `tests/test_website.py` (`test_site_offers_no_model_choice`)._

### Requirement: Site carries model attribution
Because the transcription model is CC-BY-4.0, the page SHALL credit NVIDIA for `parakeet-tdt-0.6b-v3` alongside its existing licence statement.

#### Scenario: Attribution appears near the licence statement
- **WHEN** a visitor reads the page's licence information
- **THEN** it SHALL state that Whispy is GPL-3.0 and credit the model to NVIDIA under CC-BY-4.0
