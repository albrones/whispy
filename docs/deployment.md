# Deployment

This document covers how the Whispy promotional website is deployed.

## Overview

The static site under [`website/`](../website) is deployed by **Vercel's
native Git integration**, connected directly to the `albrones/whispy`
repository (Vercel project: `whispy`). There is no GitHub Actions workflow
involved — Vercel watches the repo itself and deploys on merge to `main`:

| Trigger                    | Result                                  |
| --------------------------- | ---------------------------------------- |
| Push to `main`               | Vercel **production** deploy             |
| Pull request (any branch)   | **skipped** — no preview deployment      |

Preview deployments are suppressed through `ignoreCommand` in `vercel.json`.
Vercel's [Ignored Build Step](https://vercel.com/docs/project-configuration/git-settings#ignored-build-step)
reads the command's **exit code**: `0` skips the build, `1` runs it. The
command therefore tests for the case it wants to skip — `VERCEL_ENV` being
`preview` — and nothing else.

**The test must not be inverted.** It was first written as
`[ "$VERCEL_ENV" != "production" ]`, which reads correctly but fails open on
the wrong side: if `VERCEL_ENV` is not exposed to the ignore step, it is the
empty string, `"" != "production"` is true, the command exits 0, and *every*
build is skipped — production included. That is what happened between
2026-09-14 and 2026-10-05: three weeks of merges to `main` recorded as
"Canceled" deployments with the site frozen on the commit before the change,
with no failure anywhere to notice. Written as `= "preview"`, an unset
variable falls through to a build, so the worst case is a preview deploy
nobody reads rather than a production deploy nobody gets.

Vercel still registers a "Canceled" deployment for each skipped build; a
canceled *production* deployment is the signal that this has broken again.

Because the site has no build step (see below), every push to `main`
deploys, not just ones touching `website/**` — there is no path filter. For a
static, build-free site this is cheap and acceptable; it also means an
app-only merge still triggers a (no-op, near-instant) deploy.

## Configuration

All configuration is versioned in the repo root, so it travels with the code
instead of living in unversioned Vercel project settings:

- **[`vercel.json`](../vercel.json)** — tells Vercel this is a static site
  with no build step, that the deployable output is the `website/`
  directory, and that only production builds should run (its `headers` are
  described below):

  ```json
  {
    "$schema": "https://openapi.vercel.sh/vercel.json",
    "framework": null,
    "buildCommand": "",
    "outputDirectory": "website",
    "git": { "deploymentEnabled": { "main": true, "**": false } },
    "ignoreCommand": "[ \"$VERCEL_ENV\" = \"preview\" ]"
  }
  ```

  Its `headers` put the two home pages and `/try/` in
  [cross-origin isolation](https://developer.mozilla.org/en-US/docs/Web/API/Window/crossOriginIsolated),
  which browsers require before they let the speech engine of `website/try/` use
  several processor cores (about 0.6 s a sentence instead of 2.5 s on an Apple M5
  Pro). An isolated page can only show files of another site that allow it, so
  these pages keep loading everything from the site itself. The guides under
  `/docs/` have no such headers. Without them the engine still works, on one core.

- **[`.vercelignore`](../.vercelignore)** — restricts what gets uploaded to
  Vercel to the site itself (`website/**` and `vercel.json`), excluding the
  app source, `.venv`, and local env files. This matters for CLI deploys run
  from a local checkout (`vercel deploy`); a Git-integration build instead
  clones the repository directly on Vercel's side, so `.vercelignore` isn't
  what scopes those builds — `outputDirectory` in `vercel.json` is.

No GitHub repository secrets are required for this deploy path — Vercel
authenticates and builds independently once the Git integration is
connected. The `VERCEL_ORG_ID` / `VERCEL_PROJECT_ID` secrets used by the
prior Actions-based workflow are no longer needed and can be deleted from
the repository's **Settings → Secrets and variables → Actions**.

## Address

The address of the site is `SITE_URL` in `scripts/build_site.py`. To move it, change it
there, run `make docs`, then replace it in `README.md` and `CONTRIBUTING.md`:
`tests/test_website.py` names the file still on the old one.

## Manual deploy fallback

If you ever need to deploy outside of the normal merge-to-`main` flow (e.g. to debug
a Vercel-specific issue locally), run from the repo root:

```bash
npx vercel deploy --prod
```

This requires the local checkout to be linked to the Vercel project first
(`npx vercel link`, which writes `.vercel/project.json` — git-ignored, never
commit it).

## Related pipelines

- [`ci.yml`](../.github/workflows/ci.yml) — lint and test the Rust app (`v2/`) and the
  Python tooling on every pull request. A new commit cancels the checks of the one
  before it, on pull requests only.
- [`release.yml`](../.github/workflows/release.yml) — on every push to `main`,
  runs `ci.yml`, builds and tries the Linux packages (`packages.yml`), then publishes
  with them the next version without any manual step:
  `scripts/release.py` reads the conventional commits since the last `vX.Y.Z`
  tag (`fix` → patch, `feat` → minor, `!`/`BREAKING CHANGE` → major; `chore`,
  `docs`… alone → no release), stamps the version into the sources and the
  CHANGELOG, regenerates the home pages (their links to the Linux packages follow the
  version; they answer once the release holds the packages, a moment after the site), and the workflow commits `chore(release): vX.Y.Z`, tags it and
  creates the GitHub release. Never push a version tag by hand. The macOS job of
  `ci.yml` is not run again when the merged pull request just passed every macOS
  check on the same content (`scripts/macos_validated.py`); in any doubt it is.
