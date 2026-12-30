//! Android home-screen balance widget summary.
//!
//! The Rust side writes an atomic, small JSON snapshot (`soma-widget.json`)
//! into `app_data_dir()` (the app data directory root on Android) that the
//! native Kotlin widget reads on `onUpdate` and refreshes through a
//! `FileObserver` whenever a new snapshot lands.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use calorias_core::adapters::sqlite::MealLog;
use calorias_core::domain::Nutrients;
use calorias_core::plan::{MacroRange, MacroRanges, MacroStatuses, PersonalPlan, macro_statuses};
use serde::{Deserialize, Serialize};

use crate::backend::{
    DEFAULT_GOAL_KCAL, build_plan_overview, effective_goal_kcal, is_valid_date, parse_stored_goal,
    stored_adaptive,
};

pub const WIDGET_FILE_NAME: &str = "soma-widget.json";
const MAX_KCAL: f64 = 1_000_000.0;
const MAX_MACRO_G: f64 = 100_000.0;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Integer macro range (rounded whole grams) stored in `soma-widget.json`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetMacroRange {
    pub min_g: i64,
    pub goal_g: i64,
    pub max_g: i64,
}

/// Integer macro ranges for the three macros in `soma-widget.json`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetMacroRanges {
    pub protein: WidgetMacroRange,
    pub fat: WidgetMacroRange,
    pub carbs: WidgetMacroRange,
}

/// Rounded consumed macro grams stored in `soma-widget.json`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetMacroConsumed {
    pub protein_g: i64,
    pub fat_g: i64,
    pub carbs_g: i64,
}

/// Snapshot consumed by `WidgetProvider` in the Android app.
///
/// Existing keys keep their exact name and meaning; macro fields are omitted
/// when there is no personalized plan so older snapshots and no-plan snapshots
/// stay minimal and forward/backward compatible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetSummary {
    pub date: String,
    pub goal_kcal: i64,
    pub consumed_kcal: i64,
    pub remaining_kcal: i64,
    pub updated_at_unix: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macro_ranges: Option<WidgetMacroRanges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macro_consumed: Option<WidgetMacroConsumed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macro_statuses: Option<MacroStatuses>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero_macro_statuses: Option<MacroStatuses>,
}

fn sanitize_goal(value: f64) -> i64 {
    if !value.is_finite() || value <= 0.0 || value > MAX_KCAL {
        DEFAULT_GOAL_KCAL as i64
    } else {
        (value.round() as i64).max(1)
    }
}

fn sanitize_consumed(value: f64) -> i64 {
    if !value.is_finite() || value < 0.0 {
        0
    } else if value > MAX_KCAL {
        MAX_KCAL as i64
    } else {
        (value.round() as i64).max(0)
    }
}

fn sanitize_timestamp(value: i64) -> i64 {
    value.max(0)
}

fn sanitize_grams(value: f64) -> i64 {
    if !value.is_finite() || value < 0.0 {
        0
    } else if value > MAX_MACRO_G {
        MAX_MACRO_G as i64
    } else {
        (value.round() as i64).max(0)
    }
}

fn sanitize_macro_range(range: &MacroRange) -> Option<WidgetMacroRange> {
    let goal = sanitize_grams(range.goal_g);
    let min = sanitize_grams(range.min_g).min(goal);
    let max = sanitize_grams(range.max_g).max(goal);
    if max <= 0 {
        return None;
    }
    Some(WidgetMacroRange {
        min_g: min,
        goal_g: goal,
        max_g: max,
    })
}

fn to_core_macro_ranges(ranges: &WidgetMacroRanges) -> MacroRanges {
    MacroRanges {
        protein: MacroRange {
            min_g: ranges.protein.min_g as f64,
            goal_g: ranges.protein.goal_g as f64,
            max_g: ranges.protein.max_g as f64,
        },
        fat: MacroRange {
            min_g: ranges.fat.min_g as f64,
            goal_g: ranges.fat.goal_g as f64,
            max_g: ranges.fat.max_g as f64,
        },
        carbs: MacroRange {
            min_g: ranges.carbs.min_g as f64,
            goal_g: ranges.carbs.goal_g as f64,
            max_g: ranges.carbs.max_g as f64,
        },
    }
}

/// Builds a sanitized summary without macro bars (manual goal / no plan).
#[cfg(test)]
pub fn build_summary(
    date: &str,
    goal_kcal: f64,
    consumed_kcal: f64,
    updated_at_unix: i64,
) -> WidgetSummary {
    build_summary_with_plan(
        date,
        goal_kcal,
        &Nutrients {
            kcal: consumed_kcal,
            protein_g: 0.0,
            carbs_g: 0.0,
            fat_g: 0.0,
        },
        None,
        updated_at_unix,
    )
}

/// Single snapshot builder shared by `load_today` and `summary_for_log`.
/// Non-finite, negative or huge numbers never reach the widget; macro ranges,
/// consumed grams, current status texts and zero-consumption status texts are
/// populated from `plan.macro_ranges` and `macro_statuses` when a valid plan
/// exists, and omitted otherwise.
pub fn build_summary_with_plan(
    date: &str,
    goal_kcal: f64,
    consumed: &Nutrients,
    plan: Option<&PersonalPlan>,
    updated_at_unix: i64,
) -> WidgetSummary {
    let goal = sanitize_goal(goal_kcal);
    let consumed_kcal = sanitize_consumed(consumed.kcal);
    let macros = plan.and_then(|plan| {
        let protein = sanitize_macro_range(&plan.macro_ranges.protein)?;
        let fat = sanitize_macro_range(&plan.macro_ranges.fat)?;
        let carbs = sanitize_macro_range(&plan.macro_ranges.carbs)?;
        let ranges = WidgetMacroRanges {
            protein,
            fat,
            carbs,
        };
        let consumed_macros = WidgetMacroConsumed {
            protein_g: sanitize_grams(consumed.protein_g),
            fat_g: sanitize_grams(consumed.fat_g),
            carbs_g: sanitize_grams(consumed.carbs_g),
        };
        let core_ranges = to_core_macro_ranges(&ranges);
        let statuses = macro_statuses(
            &core_ranges,
            consumed_macros.protein_g as f64,
            consumed_macros.fat_g as f64,
            consumed_macros.carbs_g as f64,
        );
        let zero_statuses = macro_statuses(&core_ranges, 0.0, 0.0, 0.0);
        Some((ranges, consumed_macros, statuses, zero_statuses))
    });
    let (macro_ranges, macro_consumed, macro_statuses, zero_macro_statuses) = match macros {
        Some((r, c, s, z)) => (Some(r), Some(c), Some(s), Some(z)),
        None => (None, None, None, None),
    };
    WidgetSummary {
        date: date.to_string(),
        goal_kcal: goal,
        consumed_kcal,
        remaining_kcal: goal.saturating_sub(consumed_kcal),
        updated_at_unix: sanitize_timestamp(updated_at_unix),
        macro_ranges,
        macro_consumed,
        macro_statuses,
        zero_macro_statuses,
    }
}

/// Serializes a summary, rejecting malformed dates before anything is written.
pub fn summary_json(summary: &WidgetSummary) -> Result<String, String> {
    if !is_valid_date(&summary.date) {
        return Err("Fecha inválida.".into());
    }
    serde_json::to_string(summary).map_err(|err| format!("No pude serializar el widget: {err}"))
}

/// Computes the effective daily summary exactly like `load_today` (profile +
/// latest measurement plan target when available, otherwise `goal_kcal`).
pub fn summary_for_log(
    log: &MealLog,
    date: &str,
    now_unix: i64,
) -> Result<WidgetSummary, String> {
    if !is_valid_date(date) {
        return Err("Fecha inválida.".into());
    }
    let fallback_goal = parse_stored_goal(
        log.get_setting("goal_kcal")
            .map_err(|err| format!("No pude leer los ajustes del widget: {err}"))?
            .as_deref(),
    );
    let profile = log.load_profile().ok().flatten();
    let measurements = log
        .list_measurements()
        .map_err(|err| format!("No pude leer las mediciones del widget: {err}"))?;
    let intake = log
        .intake_by_day()
        .map_err(|err| format!("No pude leer la ingesta del widget: {err}"))?;
    let adaptive = stored_adaptive(
        log.get_setting("adaptive")
            .map_err(|err| format!("No pude leer los ajustes del widget: {err}"))?
            .as_deref(),
    );
    let previous_phase = log
        .usable_gain_phase(profile.as_ref())
        .map_err(|err| format!("No pude leer el estado de ganancia del widget: {err}"))?;
    let overview = build_plan_overview(
        profile,
        measurements,
        date,
        fallback_goal,
        &intake,
        adaptive,
        previous_phase,
    );
    let goal_kcal = effective_goal_kcal(fallback_goal, overview.plan.as_ref());
    let daily = log
        .daily_summary(date, goal_kcal)
        .map_err(|err| format!("No pude resumir el día del widget: {err}"))?;
    Ok(build_summary_with_plan(
        date,
        goal_kcal,
        &daily.consumed,
        overview.plan.as_ref(),
        now_unix,
    ))
}

/// Atomically writes the summary into `dir/soma-widget.json` (temp file in the
/// same directory + rename) so the widget never reads a half-written file.
pub fn write_summary(dir: &Path, summary: &WidgetSummary) -> Result<PathBuf, String> {
    let json = summary_json(summary)?;
    fs::create_dir_all(dir).map_err(|err| format!("No pude crear la carpeta del widget: {err}"))?;
    let target = dir.join(WIDGET_FILE_NAME);
    let nonce = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(
        ".{WIDGET_FILE_NAME}.{}.{}.tmp",
        std::process::id(),
        nonce
    ));

    let write_result = (|| -> Result<(), String> {
        let mut file =
            File::create(&temp).map_err(|err| format!("No pude escribir el widget: {err}"))?;
        file.write_all(json.as_bytes())
            .map_err(|err| format!("No pude escribir el widget: {err}"))?;
        let _ = file.sync_all();
        drop(file);
        fs::rename(&temp, &target)
            .map_err(|err| format!("No pude guardar el widget: {err}"))?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    write_result.map(|()| target)
}

/// Current local calendar date (`YYYY-MM-DD`) for hooks without an explicit day.
pub fn current_local_ymd() -> Option<String> {
    let formatted = chrono::Local::now().format("%Y-%m-%d").to_string();
    is_valid_date(&formatted).then_some(formatted)
}

/// Unix epoch seconds, clamped to 0 for clocks before 1970.
pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs().min(i64::MAX as u64) as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    use calorias_core::domain::{FoodItem, Meal, Nutrients};
    use calorias_core::plan::{ActivityLevel, Goal, Measurement, Profile, Sex};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "soma-widget-test-{}-{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn meal(date: &str, kcal: f64) -> Meal {
        Meal {
            id: None,
            date: date.into(),
            eaten_at_unix: 1_700_000_000,
            items: vec![FoodItem {
                name: "Arroz".into(),
                grams: 100.0,
                nutrients: Nutrients {
                    kcal,
                    protein_g: 2.7,
                    carbs_g: 28.0,
                    fat_g: 0.3,
                },
                unit: calorias_core::domain::PortionUnit::G,
                source: None,
            }],
        }
    }

    fn profile() -> Profile {
        Profile {
            sex: Sex::Male,
            birth_date: "1996-01-01".into(),
            height_cm: 180.0,
            activity_level: ActivityLevel::Moderate,
            goal: Goal::Lose,
            pace_kg_per_week: 0.5,
            target_weight_kg: Some(75.0),
        }
    }

    fn measurement(date: &str, weight_kg: f64) -> Measurement {
        Measurement {
            date: date.into(),
            weight_kg,
            waist_cm: Some(90.0),
            neck_cm: Some(38.0),
            hip_cm: None,
        }
    }

    #[test]
    fn summary_rounds_negative_remaining_and_sanitizes_hostile_numbers() {
        let normal = build_summary("2026-12-18", 2000.0, 865.4, 123);
        assert_eq!(
            normal,
            WidgetSummary {
                date: "2026-12-18".into(),
                goal_kcal: 2000,
                consumed_kcal: 865,
                remaining_kcal: 1135,
                updated_at_unix: 123,
                macro_ranges: None,
                macro_consumed: None,
                macro_statuses: None,
                zero_macro_statuses: None,
            }
        );

        let over = build_summary("2026-12-18", 2000.0, 2125.6, -50);
        assert_eq!(over.goal_kcal, 2000);
        assert_eq!(over.consumed_kcal, 2126);
        assert_eq!(over.remaining_kcal, -126);
        assert_eq!(over.updated_at_unix, 0);

        for hostile_goal in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -5.0, 0.0, 1e12] {
            let summary = build_summary("2026-12-18", hostile_goal, 100.0, 1);
            assert_eq!(summary.goal_kcal, DEFAULT_GOAL_KCAL as i64, "goal {hostile_goal}");
        }
        for (hostile_consumed, expected) in [
            (f64::NAN, 0),
            (f64::INFINITY, 0),
            (f64::NEG_INFINITY, 0),
            (-1.0, 0),
            (1e12, MAX_KCAL as i64),
        ] {
            let summary = build_summary("2026-12-18", 2000.0, hostile_consumed, 1);
            assert_eq!(summary.consumed_kcal, expected, "consumed {hostile_consumed}");
            assert_eq!(summary.remaining_kcal, summary.goal_kcal - expected);
        }
        let huge = build_summary("2026-12-18", f64::MAX, f64::MAX, i64::MIN);
        assert_eq!(huge.goal_kcal, DEFAULT_GOAL_KCAL as i64);
        assert_eq!(huge.consumed_kcal, MAX_KCAL as i64);
        assert_eq!(huge.remaining_kcal, DEFAULT_GOAL_KCAL as i64 - MAX_KCAL as i64);
        assert_eq!(huge.updated_at_unix, 0);
    }

    #[test]
    fn json_has_exact_shape_and_rejects_bad_dates() {
        let summary = build_summary("2026-12-18", 2000.0, 865.0, 123);
        let json = summary_json(&summary).unwrap();
        assert_eq!(
            json,
            r#"{"date":"2026-12-18","goal_kcal":2000,"consumed_kcal":865,"remaining_kcal":1135,"updated_at_unix":123}"#
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "date": "2026-12-18",
                "goal_kcal": 2000,
                "consumed_kcal": 865,
                "remaining_kcal": 1135,
                "updated_at_unix": 123
            })
        );

        for bad_date in ["", "2026-13-01", "2026-02-30", "18-12-2026", "2026-12-18\n", "hoy"] {
            let bad = build_summary(bad_date, 2000.0, 0.0, 1);
            assert!(summary_json(&bad).is_err(), "date {bad_date:?}");
        }
    }

    #[test]
    fn atomic_write_creates_directory_replaces_and_leaves_no_temp_files() {
        let tmp = TempDir::new();
        let dir = tmp.path().join("nested").join("files");
        let first = build_summary("2026-12-18", 2000.0, 865.0, 1);
        let second = build_summary("2026-12-18", 2000.0, 900.0, 2);

        let target = write_summary(&dir, &first).unwrap();
        assert_eq!(target, dir.join(WIDGET_FILE_NAME));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), summary_json(&first).unwrap());

        write_summary(&dir, &second).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), summary_json(&second).unwrap());

        let entries: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec![WIDGET_FILE_NAME.to_string()]);

        let bad = build_summary("not-a-date", 2000.0, 0.0, 3);
        assert!(write_summary(&dir, &bad).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), summary_json(&second).unwrap());
        let entries_after: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries_after, vec![WIDGET_FILE_NAME.to_string()]);

        let file_as_dir = tmp.path().join("not-a-dir");
        std::fs::write(&file_as_dir, b"x").unwrap();
        assert!(write_summary(&file_as_dir, &first).is_err());
        assert_eq!(std::fs::read_to_string(&file_as_dir).unwrap(), "x");
    }

    #[test]
    fn concurrent_readers_never_observe_partial_json() {
        let tmp = TempDir::new();
        let dir = tmp.path().to_path_buf();
        let initial = build_summary("2026-12-18", 2000.0, 0.0, 1);
        write_summary(&dir, &initial).unwrap();
        let target = dir.join(WIDGET_FILE_NAME);

        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reader_done = done.clone();
        let reader_target = target.clone();
        let reader = std::thread::spawn(move || {
            let mut reads = 0u32;
            while !reader_done.load(Ordering::Relaxed) || reads < 200 {
                match std::fs::read_to_string(&reader_target) {
                    Ok(raw) => {
                        let parsed: WidgetSummary = serde_json::from_str(&raw)
                            .unwrap_or_else(|err| panic!("partial JSON observed: {err}: {raw:?}"));
                        assert_eq!(parsed.date, "2026-12-18");
                        reads += 1;
                    }
                    Err(err) => panic!("summary disappeared mid-write: {err}"),
                }
                if reads > 5000 {
                    break;
                }
            }
        });

        for i in 0..200 {
            let summary = build_summary("2026-12-18", 2000.0, i as f64, i);
            write_summary(&dir, &summary).unwrap();
        }
        done.store(true, Ordering::Relaxed);
        reader.join().unwrap();
    }

    #[test]
    fn summary_for_log_uses_effective_goal_meals_and_ignores_other_days() {
        let mut log = MealLog::open_in_memory().unwrap();
        let empty = summary_for_log(&log, "2026-12-18", 42).unwrap();
        assert_eq!(
            empty,
            build_summary("2026-12-18", 2000.0, 0.0, 42)
        );

        log.set_setting("goal_kcal", "1800").unwrap();
        log.add_meal(&meal("2026-12-18", 400.0)).unwrap();
        log.add_meal(&meal("2026-12-18", 300.0)).unwrap();
        log.add_meal(&meal("2026-12-17", 900.0)).unwrap();
        let with_meals = summary_for_log(&log, "2026-12-18", 43).unwrap();
        assert_eq!(with_meals.goal_kcal, 1800);
        assert_eq!(with_meals.consumed_kcal, 700);
        assert_eq!(with_meals.remaining_kcal, 1100);
        assert_eq!(with_meals.updated_at_unix, 43);

        let over = summary_for_log(&log, "2026-12-16", 44).unwrap();
        let day = summary_for_log(&log, "2026-12-18", 44).unwrap();
        assert_eq!(over.goal_kcal, day.goal_kcal);
        assert!(summary_for_log(&log, "2026-13-01", 1).is_err());
        assert!(summary_for_log(&log, "", 1).is_err());
    }

    #[test]
    fn summary_for_log_plan_target_overrides_manual_goal_and_can_go_negative() {
        let mut log = MealLog::open_in_memory().unwrap();
        log.set_setting("goal_kcal", "1800").unwrap();
        log.save_profile(&profile()).unwrap();
        log.upsert_measurement(&measurement("2026-01-01", 80.0)).unwrap();
        log.add_meal(&meal("2026-12-18", 2500.0)).unwrap();

        let summary = summary_for_log(&log, "2026-12-18", 7).unwrap();
        assert_eq!(summary.goal_kcal, 2210);
        assert_eq!(summary.consumed_kcal, 2500);
        assert_eq!(summary.remaining_kcal, -290);
        assert_eq!(summary.updated_at_unix, 7);
        assert_eq!(summary.date, "2026-12-18");

        // Corrupt profile behaves like no plan, falling back to the manual goal.
        log.set_setting("profile", "not json").unwrap();
        let fallback = summary_for_log(&log, "2026-12-18", 7).unwrap();
        assert_eq!(fallback.goal_kcal, 1800);
        assert_eq!(fallback.remaining_kcal, 1800 - 2500);
    }

    #[test]
    fn summary_for_log_does_not_write_files_by_itself() {
        let tmp = TempDir::new();
        let log = MealLog::open_in_memory().unwrap();
        let _ = summary_for_log(&log, "2026-12-18", 1).unwrap();
        let count = std::fs::read_dir(tmp.path()).unwrap().count();
        assert_eq!(count, 0);
        assert!(!tmp.path().join(WIDGET_FILE_NAME).exists());
    }

    #[test]
    fn date_and_clock_helpers_return_sane_values() {
        let today = current_local_ymd().unwrap();
        assert!(is_valid_date(&today));
        assert_eq!(today.len(), 10);
        assert!(now_unix_secs() > 0);
    }

    fn meal_with_macros(date: &str, kcal: f64, protein_g: f64, fat_g: f64, carbs_g: f64) -> Meal {
        Meal {
            id: None,
            date: date.into(),
            eaten_at_unix: 1_700_000_000,
            items: vec![FoodItem {
                name: "Comida".into(),
                grams: 100.0,
                nutrients: Nutrients {
                    kcal,
                    protein_g,
                    carbs_g,
                    fat_g,
                },
                unit: calorias_core::domain::PortionUnit::G,
                source: None,
            }],
        }
    }

    fn control_plan() -> PersonalPlan {
        // Control case from S52(a): K = 2.710, R = 90 -> protein 162/216, fat 60/75/105, carbs 312/347/382.
        let p = Profile {
            sex: Sex::Male,
            birth_date: "1996-01-01".into(),
            height_cm: 185.0,
            activity_level: ActivityLevel::Moderate,
            goal: Goal::Maintain,
            pace_kg_per_week: 0.0,
            target_weight_kg: Some(90.0),
        };
        let m = Measurement {
            date: "2026-12-18".into(),
            weight_kg: 90.0,
            waist_cm: Some(88.0),
            neck_cm: Some(38.0),
            hip_cm: None,
        };
        let mut plan = calorias_core::plan::calculate_plan(&p, &m, "2026-12-18").unwrap();
        let macro_plan =
            calorias_core::plan::build_macro_plan(plan.age_years, 90.0, Some(90.0), 2710.0);
        plan.target_kcal = 2710.0;
        plan.macro_ranges = macro_plan.ranges;
        plan
    }

    #[test]
    fn s52_control_cases_and_zero_statuses_are_exact_in_widget_snapshot() {
        let plan = control_plan();

        // Case 1: 100 P / 50 G / 420 C = 2.530 kcal -> remaining 180, faltan 62 g, faltan 10 g, 38 g sobre tu rango.
        let case1 = build_summary_with_plan(
            "2026-12-18",
            plan.target_kcal,
            &Nutrients {
                kcal: 2530.0,
                protein_g: 100.0,
                fat_g: 50.0,
                carbs_g: 420.0,
            },
            Some(&plan),
            100,
        );
        assert_eq!(case1.goal_kcal, 2710);
        assert_eq!(case1.consumed_kcal, 2530);
        assert_eq!(case1.remaining_kcal, 180);
        assert_eq!(
            case1.macro_ranges,
            Some(WidgetMacroRanges {
                protein: WidgetMacroRange { min_g: 162, goal_g: 162, max_g: 216 },
                fat: WidgetMacroRange { min_g: 60, goal_g: 75, max_g: 105 },
                carbs: WidgetMacroRange { min_g: 312, goal_g: 347, max_g: 382 },
            })
        );
        assert_eq!(
            case1.macro_consumed,
            Some(WidgetMacroConsumed { protein_g: 100, fat_g: 50, carbs_g: 420 })
        );
        assert_eq!(
            case1.macro_statuses,
            Some(MacroStatuses {
                protein: "faltan 62 g".into(),
                fat: "faltan 10 g".into(),
                carbs: "38 g sobre tu rango".into(),
            })
        );
        assert_eq!(
            case1.zero_macro_statuses,
            Some(MacroStatuses {
                protein: "faltan 162 g".into(),
                fat: "faltan 60 g".into(),
                carbs: "quedan 347 g".into(),
            })
        );

        // Case 2: 165 P / 105 G / 380 C = 3.125 kcal -> over by 415, meta cumplida, en tu rango, en tu rango.
        let case2 = build_summary_with_plan(
            "2026-12-18",
            plan.target_kcal,
            &Nutrients {
                kcal: 3125.0,
                protein_g: 165.0,
                fat_g: 105.0,
                carbs_g: 380.0,
            },
            Some(&plan),
            101,
        );
        assert_eq!(case2.remaining_kcal, -415);
        assert_eq!(
            case2.macro_statuses,
            Some(MacroStatuses {
                protein: "meta cumplida".into(),
                fat: "en tu rango".into(),
                carbs: "en tu rango".into(),
            })
        );
        // Zero-consumption statuses stay identical regardless of today's intake.
        assert_eq!(case2.zero_macro_statuses, case1.zero_macro_statuses);
    }

    #[test]
    fn old_snapshot_without_macro_fields_and_no_plan_stay_compatible() {
        let legacy_raw = r#"{"date":"2026-12-18","goal_kcal":2000,"consumed_kcal":865,"remaining_kcal":1135,"updated_at_unix":123}"#;
        let parsed: WidgetSummary = serde_json::from_str(legacy_raw).unwrap();
        assert_eq!(parsed.goal_kcal, 2000);
        assert_eq!(parsed.consumed_kcal, 865);
        assert_eq!(parsed.remaining_kcal, 1135);
        assert_eq!(parsed.macro_ranges, None);
        assert_eq!(parsed.macro_consumed, None);
        assert_eq!(parsed.macro_statuses, None);
        assert_eq!(parsed.zero_macro_statuses, None);
        // Re-serializing omits the optional macro keys cleanly.
        assert_eq!(summary_json(&parsed).unwrap(), legacy_raw);

        // No plan in MealLog -> manual goal, no macro fields.
        let mut log = MealLog::open_in_memory().unwrap();
        log.set_setting("goal_kcal", "1950").unwrap();
        log.add_meal(&meal_with_macros("2026-12-18", 650.0, 45.0, 20.0, 70.0))
            .unwrap();
        let no_plan = summary_for_log(&log, "2026-12-18", 55).unwrap();
        assert_eq!(no_plan.goal_kcal, 1950);
        assert_eq!(no_plan.consumed_kcal, 650);
        assert_eq!(no_plan.remaining_kcal, 1300);
        assert!(no_plan.macro_ranges.is_none());
        assert!(no_plan.macro_consumed.is_none());
        assert!(no_plan.macro_statuses.is_none());
        assert!(no_plan.zero_macro_statuses.is_none());
        let no_plan_val: serde_json::Value =
            serde_json::from_str(&summary_json(&no_plan).unwrap()).unwrap();
        assert!(no_plan_val.get("macro_ranges").is_none());
    }

    #[test]
    fn another_day_and_both_writers_produce_identical_snapshots() {
        let mut log = MealLog::open_in_memory().unwrap();
        log.set_setting("goal_kcal", "1800").unwrap();
        log.save_profile(&profile()).unwrap();
        log.upsert_measurement(&measurement("2026-01-01", 80.0)).unwrap();
        log.add_meal(&meal_with_macros("2026-12-18", 920.4, 72.6, 31.2, 85.4))
            .unwrap();

        // Writer 1: summary_for_log (used by save_meal, delete_meal, save_plan, save_measurement, cloud sync, import).
        let from_summary_for_log = summary_for_log(&log, "2026-12-18", 777).unwrap();

        // Writer 2: load_today path (computes build_plan_overview + effective_goal_kcal + daily_summary + build_summary_with_plan).
        let fallback_goal = parse_stored_goal(log.get_setting("goal_kcal").unwrap().as_deref());
        let loaded_profile = log.load_profile().ok().flatten();
        let measurements = log.list_measurements().unwrap();
        let intake = log.intake_by_day().unwrap();
        let adaptive = stored_adaptive(log.get_setting("adaptive").unwrap().as_deref());
        let previous_phase = log.usable_gain_phase(loaded_profile.as_ref()).unwrap();
        let overview = build_plan_overview(
            loaded_profile,
            measurements,
            "2026-12-18",
            fallback_goal,
            &intake,
            adaptive,
            previous_phase,
        );
        let goal_kcal = effective_goal_kcal(fallback_goal, overview.plan.as_ref());
        let daily = log.daily_summary("2026-12-18", goal_kcal).unwrap();
        let from_load_today = build_summary_with_plan(
            "2026-12-18",
            goal_kcal,
            &daily.consumed,
            overview.plan.as_ref(),
            777,
        );

        assert_eq!(from_summary_for_log, from_load_today);
        assert_eq!(
            summary_json(&from_summary_for_log).unwrap(),
            summary_json(&from_load_today).unwrap()
        );
        assert!(from_summary_for_log.macro_ranges.is_some());
        assert_eq!(
            from_summary_for_log.macro_consumed,
            Some(WidgetMacroConsumed { protein_g: 73, fat_g: 31, carbs_g: 85 })
        );

        // Another day with zero meals matches the zero_macro_statuses stored in the previous day's snapshot.
        let next_day = summary_for_log(&log, "2026-12-19", 800).unwrap();
        assert_eq!(next_day.consumed_kcal, 0);
        assert_eq!(next_day.remaining_kcal, next_day.goal_kcal);
        assert_eq!(
            next_day.macro_consumed,
            Some(WidgetMacroConsumed { protein_g: 0, fat_g: 0, carbs_g: 0 })
        );
        assert_eq!(next_day.macro_statuses, from_summary_for_log.zero_macro_statuses);
    }

    #[test]
    fn non_finite_negative_and_degenerate_macro_values_never_corrupt_snapshot() {
        let mut plan = control_plan();
        let hostile_consumed = Nutrients {
            kcal: f64::NAN,
            protein_g: f64::INFINITY,
            fat_g: -45.0,
            carbs_g: 9e18,
        };
        let sanitized =
            build_summary_with_plan("2026-12-18", f64::NEG_INFINITY, &hostile_consumed, Some(&plan), 9);
        assert_eq!(sanitized.goal_kcal, DEFAULT_GOAL_KCAL as i64);
        assert_eq!(sanitized.consumed_kcal, 0);
        assert_eq!(
            sanitized.macro_consumed,
            Some(WidgetMacroConsumed {
                protein_g: 0,
                fat_g: 0,
                carbs_g: MAX_MACRO_G as i64,
            })
        );
        // Must serialize to valid JSON with no NaN/Infinity tokens.
        let raw = summary_json(&sanitized).unwrap();
        assert!(!raw.contains("NaN") && !raw.contains("Inf"));

        // Degenerate zero/NaN macro ranges drop macro bars safely rather than emitting 0-max ranges.
        plan.macro_ranges.protein = MacroRange {
            min_g: f64::NAN,
            goal_g: 0.0,
            max_g: 0.0,
        };
        let dropped = build_summary_with_plan(
            "2026-12-18",
            2000.0,
            &Nutrients { kcal: 500.0, protein_g: 30.0, fat_g: 10.0, carbs_g: 40.0 },
            Some(&plan),
            10,
        );
        assert!(dropped.macro_ranges.is_none());
        assert!(dropped.macro_consumed.is_none());
        assert!(dropped.macro_statuses.is_none());
        assert!(dropped.zero_macro_statuses.is_none());
    }
}
