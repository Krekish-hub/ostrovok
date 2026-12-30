# AGENTS.md — contribute to Ostrovok

Welcome, humans and coding agents! Ostrovok is a lightweight native Windows desktop companion, written in Rust. You are invited to invent a useful module, improve an existing one, design a new pet or outfit, or fix a small problem. Contributions are reviewed by the project owner. This file is a guide, not an agent runner, permission grant, or automatic merge mechanism.

## 1. Work in a fork and send one focused PR

1. Read [README.md](README.md) or [README.en.md](README.en.md), [PRIVACY.md](PRIVACY.md), relevant code, and any more specific repository instructions. Check existing issues and PRs for duplicates.
2. Choose a small, useful idea. State what problem it solves, its user-facing behavior, why it belongs in Ostrovok, and what you will test. For a large change, open a proposal issue first and wait for maintainer direction.
3. Fork [Krekish-hub/ostrovok](https://github.com/Krekish-hub/ostrovok) into the contributor's own authorized GitHub account. Work from upstream main, not a release tag or another contributor's branch. For example (PowerShell):
   ~~~powershell
   git clone https://github.com/YOUR_ACCOUNT/ostrovok.git
   cd ostrovok
   git remote add upstream https://github.com/Krekish-hub/ostrovok.git
   git fetch upstream
   git switch -c feat/my-idea upstream/main
   # Make and test the focused change. Review the diff before staging.
   git status --short
   git diff
   # Replace path/to/changed-file with the files actually changed.
   git add -- path/to/changed-file
   git commit -m "feat: describe the contribution"
   git push -u origin feat/my-idea
   ~~~
   Create a pull request in GitHub **from your fork's branch to Krekish-hub/ostrovok:main**. Use a descriptive title and the checklist below. If you have no GitHub identity or write authorization, prepare a patch for the human contributor; never impersonate the owner or create accounts without permission.
4. Let the GitHub checks run. Resolve issues on your own branch, and respond to reviewer feedback. Stop after submitting a ready-to-review PR. The owner chooses Approve (review) and then Merge (integrate); do not self-approve, auto-merge, push directly to upstream main, tag, or publish a release. CI success alone is not owner approval.

One PR = one feature/fix. Avoid unrelated formatting, dependency upgrades, large rewrites or generated binary dumps. If coordinating subagents, give them disjoint file scopes and pass small summaries, not the whole repository or personal context. Review their work before including it.

## 2. Ideas: extend the existing product

Prefer additions that are useful, optional, local-first and low overhead, such as a small status card, a new desktop widget, a polished pet or outfit, keyboard/accessibility improvements, or an improvement to an existing clock, timer or dock interaction. Read the current implementation first: the project may already have it. Do not copy another application's artwork or branding.

### Modules

The built-in module catalog is source code, not a public runtime plugin API. Do not propose dropping arbitrary DLLs, downloaded binaries or scripts into users' installations. The current starting points are:

- [src/isle/mods.rs](src/isle/mods.rs): the Settings → Modules catalog (stable ID, bilingual name, hint, removal message, search keywords, icon), enable/disable behavior and page availability. Follow an existing similar module through its registration, rendering and lifecycle.
- [src/parts.rs](src/parts.rs): lifecycle for selected background services/windows. If a new module needs a worker, use the existing lifecycle pattern where appropriate, make enable/disable idempotent and ensure no workers remain when disabled. Not all modules need a worker or a Part entry here.
- [src/isle/mod.rs](src/isle/mod.rs), [src/main.rs](src/main.rs), [src/lang.rs](src/lang.rs), [src/prefs.rs](src/prefs.rs): island integration, messages/entry point, language and saved settings. Inspect the nearest existing feature and use the same event, drawing and settings conventions.
- For desktop widgets, [src/isle/wid.rs](src/isle/wid.rs) and [src/isle/wid/](src/isle/wid/) describe kinds, layout, data feed, rendering, editor and desktop lifecycle. Integrate with existing resize, placement and visibility rules.

Use a unique, stable ID; add Russian and English text with the existing localization helpers. New optional features should start off, stop drawing and working when disabled, and avoid reading sensitive Windows data or making network requests without informed opt-in. Preserve prior configuration keys, history and module data, even when the user removes a module. Test missing settings as well as toggling off/on and restart. Keep OS shell replacements opt-in and reversible; do not make a new module depend on elevated permissions.

### Pets and outfits

The built-in pets use vector parts, not an external sprite-pack loader. Work with the existing format unless the owner explicitly approves a new architecture.

- [src/isle/pets.json](src/isle/pets.json) contains the built-in pets and outfits: IDs, RU/EN names, food, trick, palette and vector parts. Use a fresh ID for a new character, or preserve the ID for a deliberate visual variant. The drawing cell is 32 × 32 with the feet around y=28. Follow the existing field conventions in [src/isle/pet.rs](src/isle/pet.rs) (path, fill/stroke, group, pivot, eye movement, transform). Do not invent unsupported path commands or animation groups.
- Register a new selectable pet in [src/isle/yard.rs](src/isle/yard.rs) (KINDS); inspect accessory entries in the JSON's wear section and check every existing supported outfit. The pet renderer includes open, smiling and sleeping eyes; fit all of them to the new design. Follow the existing trick and animation implementation when introducing behavior. Inspect [src/isle/roam.rs](src/isle/roam.rs) and the existing desktop/dock paths if the change affects roaming, holding or animation.
- Prefer adding a selectable character or outfit rather than removing other pets. If proposing a replacement, explain what will change, why existing users benefit and how their saved selections are preserved. No default-character replacement or deletion of saved friendship, outfits or progress without owner review. Keep unknown-ID fallback valid.
- Add or update tests, including the registry count in pet tests only when legitimately adding/removing a supported kind; improve the assertions instead of weakening them. Verify name, portrait, eyes, movement, sleep, interaction, outfits, compact capsule and, where relevant, dock and desktop behavior. Include an original screenshot or short animation from an isolated Windows build.

Use original or clearly compatible-licensed artwork, fonts and source code. If AI-generated assets are used, disclose this, the tool and terms that permit distribution; do not include private prompts or personal data. Include attribution and license notices as needed (see [LICENSE](LICENSE) and [THIRD-PARTY.txt](THIRD-PARTY.txt)). Do not repackage a copyrighted game character or paid asset without permission.

## 3. Preserve the experience

Ostrovok targets Windows 10 (1809) and Windows 11 with native Rust/Direct2D rendering, without a browser engine. Keep the existing visual language, typography, theme/dark-light behavior, DPI scaling, motion, and translated layouts. Never make a performance claim based on a single unrelated microbenchmark: report the actual operation, setup, repeated measurements and limitations. Do not claim game FPS improvements unless measured.

- No always-running high-frequency polls, repeated allocations in a hot draw path, background work when disabled or excessive memory use.
- Respect the existing full-screen/game and obscured-desktop rendering suspension; test recovery and resource release. Test mixed DPI/refresh rate/multi-monitor behavior if affected; explicitly state if unavailable.
- Keep render/event loops responsive. Avoid blocking network/disk work on UI threads and keep caches bounded.
- Add tests for invalid input, old settings, missing optional assets and error/cleanup paths when relevant. Avoid changing the taskbar, launcher, file associations, actual install or live user settings just to test.
- Respect [PRIVACY.md](PRIVACY.md): no new telemetry, tracking, credentials, personal files or undisclosed requests. Do not log names, window titles, clipboard, secrets, device IDs or file contents. Never commit tokens, real screenshots with personal data, profiles, installers or signing materials.
- Do not change signature verification, updater trust/manifest compatibility, release scripts, GitHub workflow permissions, branch rules, or version tags to make a PR pass. Changes to release/security policy need an explicitly approved separate task. Contributors do not sign or release builds. Report vulnerabilities through [private security advisories](https://github.com/Krekish-hub/ostrovok/security/advisories/new), not a public exploit PR.

## 4. Build and verify

Use Windows with Rust MSVC and Visual Studio Build Tools (C++); Inno Setup 6 is needed for installer work. Build from the fork's branch:

~~~powershell
cargo test --release --locked
cargo build --release --locked
# Optional focused tests before the complete suite:
cargo test --release --locked isle::pet::tests
cargo test --release --locked isle::mods::tests
~~~

For visual checks, [the check workflow](.github/workflows/check.yml) produces Windows screenshots and runs tests, window smoke checks and installer verification. For a local debug visual smoke test use the repository's existing [shots script](.github/shots.ps1) after reading it: it launches isolated debug windows in quiet mode, using a separate LOCALAPPDATA in the output directory. Use a dedicated fresh temporary output directory, never your real application data directory. Do not run installer or shell-integration tests against a user's everyday environment. Use the existing test fixtures and window capture mechanisms rather than exposing real personal contents.

GitHub Actions runs check on pull requests; a fork contributor may need owner approval before the first workflow run. Wait for checks (tests/windows/setup), or clearly identify which checks could not run. Do not bypass them, disable the checks, or claim a skipped test passed. The owner reviews the PR, verifies the evidence, and handles release publishing separately.

## 5. PR description checklist

- [ ] **Idea and benefit:** what was added/improved, who needs it, why now.
- [ ] **How to try:** settings/module/pet selection and exact test steps; before/after screenshots or animation for UI changes.
- [ ] **Scope:** key files, new dependencies or assets, and their license/attribution, if any.
- [ ] **Compatibility and privacy:** defaults, saved settings and history intact, disable/rollback behavior, no undisclosed network or data collection.
- [ ] **Evidence:** exact commands, test results with pass/fail/skip counts, CI check link if available, and meaningful measurement for performance changes.
- [ ] **Limitations:** paths/hardware/edge cases you could not verify; remaining risks and follow-ups.
- [ ] **Review:** contribution is in your fork/branch; no direct main push, release, self-approval or automatic merge.

A feature is ready to review when a maintainer can reproduce it without guessing or granting unnecessary permissions. A small, well-tested improvement is better than a large unreviewable change.

## Кратко по-русски

Придумай полезный модуль, виджет, нового питомца или улучшение. Изучи существующий код, создай форк в своём аккаунте, отдельную ветку от main, внеси изменения и протестируй. Открой pull request в Krekish-hub/ostrovok → main. Приложи описание идеи, как её проверить, скриншоты или анимацию, результаты тестов, сведения о лицензиях и ограничения. Сохраняй настройки, совместимость и внешний вид; новые необязательные возможности выключены по умолчанию. Не меняй защиту обновлений, не выпускай релиз сам и не сливай PR: решение принимает владелец проекта.
