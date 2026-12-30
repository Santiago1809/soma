# CONTEXT.md — what sôma is and where it stands

Snapshot: **v0.5.3** published (Gemini, OpenAI and Anthropic with a model selector; local backup export/import). Update this file when features ship or decisions change. Detail per feature: `odd/tasks/calorie-tracker.md` (local only, git-ignored; specs `S1…S30`, tasks `T1…T58`, chronological `## Log`).

## Product

**sôma** is a personal, free, Fitia-like Android calorie tracker. One owner, one phone, no accounts, no backend: data stays on the device (SQLite). The user brings their own Gemini API key, typed into the app. Distribution is GitHub Releases on this public repo; the app updates itself in-app from `latest.json`.

Target platform: Android 10+. Performance and APK/model sizes matter.

## What it does

- **Log meals** by photo, free text, voice dictation or barcode; review/edit items before saving ("Revisa y guarda"). Each item has an amount and a unit (`g` or `ml`). Add more items to the same meal from review (photo, gallery, text, dictation, barcode): they append, keep edited amounts, can be removed individually, and save as one meal with one photo.
- **Calories are researched, not guessed (S25):** after identifying items, a 3-voter "council" of light Gemini calls decides per item whether the value is well known or needs a web lookup; research uses Gemini with Google Search grounding (grounded text → schema-constrained conversion). Items show «Investigado» (with source link) or «Estimado»; failures degrade to the estimate. Toggle in Ajustes.
- **Barcode / products:** Open Food Facts lookup, label reading, custom products.
- **Daily balance:** calorie gauge and three macro bars with ranges and text states from `plan.rs` (S52); without a plan the gauge uses the manual goal and grams as text, with no bars. Resizable Android home-screen widget (one `WidgetProvider`) with three tiers by size: small shows remaining calories, medium (default 4×2) draws the semicircular calorie gauge with the remaining/over figure inside the arc, and large draws the calorie gauge plus three macro bars with consumed grams and status text (or gauge-only without a plan or on older snapshots), reading pre-computed ranges and status texts (including zero-consumption statuses for stale dates) from `soma-widget.json`.
- **Plan (S4, S24):** Mifflin-St Jeor × activity factor = formula TDEE; **adaptive TDEE** blends in the observed expenditure (logged intake vs smoothed weight trend, 7700 kcal/kg, ≥3 weigh-ins and ≥10 logged days in a 14–28 day window, clamped 0.7–1.3× formula, switch in Ajustes). Loss deficit is capped at 25 % of TDEE and 1 % body weight per week, plus a safety floor. **Gain phase machine (S51):** goal "gain" with a target weight moves between three phases using the 7-day weight trend: surplus (Gain) below target, maintain (Maintain) from target to target + 2 kg, and recomposition (Recomposition) more than 2 kg over, with hysteresis (Maintain returns to Gain below target − 1 kg; Recomposition returns to Maintain at or below target, then chains). Recomposition applies a deficit of 20 % × min(1, max(0.5, (P − O) / 7)) of TDEE, floored at max(BMR, safety floor) rounded up to 10 kcal; Maintain targets TDEE, and only Recomposition/Lose are blocked for minors or underweight targets. The phase persists under the `gain_phase` setting (reset when target or goal changes, ignored if corrupt), is shared by app, widget, history and routine, and a transition leaves a dismissible notice on Hoy. The 1 kg / 2 kg margins and the 0.5 floor are design choices, not clinical values. No deficit is applied to minors or towards a target with BMI under 18.5 (`deficit_blocked`). Macro targets and ranges (S52) come from one function in `plan.rs`: protein 1.8 g/kg × the explicit reference weight `protein_reference_kg` = min(latest weight, target weight), with an upper reference of 2.4 g/kg; fat 20–35 % of calories (minimum 25 % for minors) around a 25 % target; carbs the rest with a design-choice range of ±10 % around the rounded goal. The fat 20–35 % band is a general-population reference for adults, and the 2.4 g/kg protein reference is a sports criterion, not a National Academies value; the ratios and margins are design choices. Only calories have a hard limit and turn red; macro states are text ("faltan N g", "quedan N g", "meta cumplida", "en tu rango", "N g sobre tu rango/referencia") computed in the core from rounded consumed grams and never depend on calories.
- **History & progress (S29):** Historial screen (7/14/30/90/all days): days in/over goal, average, streak, bar chart with the goal line; each day is compared with the goal in force that day (`goal_history` table). Progreso has weight/waist charts with period selector.
- **Routine (S10, S22, S23, S27, S28):** Gemini-generated gym routine; one exercise per swipeable card with reference images (free-exercise-db, fetched at run time and cached, not bundled), set checkboxes, kg only for strength exercises, last-time weights. Routine preferences include an optional list of available gym machines (`machines`, max 40 × 80 chars) that can be photographed in the routine form (1–6 photos, sent to the configured AI provider only, never stored) and are merged into an editable list; the prompt restricts the routine to those machines plus bodyweight exercises.
- **Meal photos (S26):** open a meal's photo full screen, save to gallery or share.
- **Voice dictation (S15/S18/S19):** on-device sherpa-onnx; models (Moonshine base es recommended, Whisper small, Parakeet v3 experimental) are downloaded on demand. Native libs are fetched by `scripts/fetch-sherpa-libs.sh` (pinned sha256, gitignored).
- **Updater (S12):** in-app update from GitHub Releases.
- **Backup export/import (S34):** Ajustes > Tus datos saves/opens `soma-copia-AAAA-MM-DD.soma` (ZIP with manifest, data and optional photos) with optional password encryption (Argon2id + XChaCha20-Poly1305 over the whole file), Android document picker (ACTION_CREATE_DOCUMENT / ACTION_OPEN_DOCUMENT) and share via the existing FileProvider; preview then merge (idempotent by stable meal ids) or replace (S17 confirm plus automatic safety copy restorable from the same screen). Secrets are never exported; replace keeps local AI keys and other device-only settings.
- **Accessibility:** labelled controls, focus management, 200 % font tested via `scripts/a11y-check.mjs`.

## Architecture in one paragraph

Hexagonal-ish: `calorias-core` holds the domain and ports/adapters and is the only place with business rules; `src-tauri` exposes them as Tauri commands (single `payload` argument convention) plus Android plugins in Kotlin (installer, widget, speech, photo, documents); `ui` is a Leptos CSR SPA talking to commands through `bridge.rs`. The UI is a single-page app with its own history-API navigation stack. Persistence is SQLite with additive migrations; settings are key/value rows (`adaptive`, `web_research`, …).

AI keys live only in the Android Keystore vault (`VaultPlugin.kt`, `src-tauri/src/secrets.rs`), never in SQLite; see `docs/ai-keys.md`. The published APK keeps the `.debug` package but must not be debuggable (`publish-release.sh` enforces it). An encrypted sync engine (`cloud_sync`, `supabase/`, `docs/cloud-sync.md`) exists in the core but no screen or command uses it yet.

## Decisions worth knowing

- Rust everywhere possible; Tauri 2 + Leptos replaced Dioxus (Dioxus 0.7 could not pick photos on Android).
- Gemini default model `gemini-3.5-flash-lite` (`adapters/gemini.rs::DEFAULT_MODEL`); research is two calls because grounding + response schema in one call is unreliable.
- Whisper was dropped for Moonshine after on-PC accuracy tests (WER: Moonshine 2.2 %, Parakeet 3.6 %, Zipformer 5.1 %, Whisper small 7.3 %); on-device speed is still unmeasured.
- Exercise images are **not** redistributed (image license of free-exercise-db unconfirmed): runtime fetch from `raw.githubusercontent.com`, personal use.
- CI in the cloud was considered and declined for now: signing with the owner's debug keystore must stay stable, builds are done locally and published with `scripts/publish-release.sh`.

## Known gaps / unverified

- Kotlin plugins (photo save/share, widget, speech, installer, document picker/share) are only compile-checked on the Rust side; behaviour is verified on the phone by the owner.
- Council + grounded research have never been run against the real Gemini API in tests (mocked HTTP only); latency/cost per meal (up to 3 vote calls per item) is unmeasured.
- Layout bugs that only appear in the real Android WebView are only partly caught: the a11y script has a mobile-emulation scenario (411 px, large images) but it is still desktop Chromium. Root cause of the 0.4.9 zoom-out: a flex scroll container (`.xtrack`) needs `contain: layout paint` so its strip does not widen the document.
- TalkBack has not been tested. Parakeet may not fit in memory on low-RAM devices.

## Working agreement (summary)

The owner reports bugs from the real phone, the agent reproduces first, fixes, verifies, publishes a release and reports back with the APK link and what to check. See `AGENTS.md` for the exact commands and rules.
