# Testing tier convention

Every scenario in the capability specs is tagged with the test tier that
proves it, as an italic line directly under the scenario:
`_Tier: <tier> — <where>._`. Where names the test, script or file, so the
proof can be run. A scenario proven at two levels lists both, separated by
`;`.

| Tier | Meaning | Runs in CI? |
|------|---------|-------------|
| `unit` | Rust `#[test]` in `v2/` (pure logic, or the controller with a fake microphone, inserter and clock), or a pytest guard in `tests/`. | yes (`make test`; CI jobs `v2`, `v2-linux`, `test`) |
| `unit-pure` | A `unit` test of pure logic outside Rust, such as the Omarchy panel model run under node. | yes |
| `unit-mocked` | A pytest guard that runs a shell script or adapter with its commands stubbed (fake `cargo`, `systemctl`, `hyprctl`, `whispy2` on `PATH`). | yes |
| `bench` | `cargo run --release --bin banc` and its modes (`--labelled`, `--streaming`, `--trial`), on a Mac holding the models and the user's clips; the numbers land in `v2/bench/REPORT.md`. | no |
| `e2e` / `live` | The real app or installer driven end to end in Docker: `v2/whispy2/linux-e2e/` (Xvfb with XTest, sway headless, PulseAudio null sink, a fresh Debian with systemd, the real models). | no (`v2/whispy2/linux-e2e/run.sh <models-dir>`) |
| `script` | A command run on the Mac whose output proves it (`make app`, `codesign -dvv`, `make reinstall`). | no |
| `review` | Read in the code: a property no test can observe cheaply (an execution provider never registered, a file gitignored). | no |
| `manual` / `manual-ui` | A person on the real machine: a key pressed, the menu read through the Accessibility API, a notification seen, Hyprland on Omarchy. | no |

A scenario tagged only `bench`, `e2e`, `live`, `script`, `review` or `manual`
is **not** proven by a green CI run: it needs that run, on that machine.
