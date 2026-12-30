//! Personalized calorie plan, body metrics and progress calculations.

use serde::{Deserialize, Serialize};

/// Biological sex used by Mifflin-St Jeor and the US Navy body fat formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sex {
    Male,
    Female,
}

impl Sex {
    /// Minimum daily calories allowed by the safety floor.
    pub fn safety_floor_kcal(self) -> f64 {
        match self {
            Sex::Male => 1500.0,
            Sex::Female => 1200.0,
        }
    }
}

/// Daily activity multiplier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityLevel {
    Sedentary,
    Light,
    Moderate,
    Active,
    VeryActive,
}

impl ActivityLevel {
    pub fn factor(self) -> f64 {
        match self {
            ActivityLevel::Sedentary => 1.2,
            ActivityLevel::Light => 1.375,
            ActivityLevel::Moderate => 1.55,
            ActivityLevel::Active => 1.725,
            ActivityLevel::VeryActive => 1.9,
        }
    }
}

/// Weight goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Goal {
    Lose,
    Maintain,
    Gain,
}

/// Phase of a gain goal with a target weight, decided from the 7-day weight trend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GainPhase {
    Surplus,
    Maintain,
    Recomposition,
}

/// BMI category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BmiCategory {
    Underweight,
    Normal,
    Overweight,
    Obese,
}

/// Waist-to-height ratio category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaistToHeightCategory {
    Healthy,
    Elevated,
    High,
}

/// Direction of the weight trend in a progress summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressTrend {
    Losing,
    Gaining,
    Stable,
}

/// Validation errors for profile, measurements and plan calculations.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PlanError {
    #[error("La fecha debe tener el formato YYYY-MM-DD: {0}")]
    InvalidDate(String),
    #[error("La fecha no existe en el calendario: {0}")]
    InvalidCalendarDate(String),
    #[error("La edad debe estar entre 13 y 100 años")]
    AgeOutOfRange,
    #[error("La estatura debe estar entre 100 y 250 cm")]
    HeightOutOfRange,
    #[error("El peso debe estar entre 30 y 350 kg")]
    WeightOutOfRange,
    #[error("La cintura debe estar entre 40 y 250 cm")]
    WaistOutOfRange,
    #[error("El cuello debe estar entre 20 y 100 cm")]
    NeckOutOfRange,
    #[error("La cadera debe estar entre 50 y 250 cm")]
    HipOutOfRange,
    #[error("El ritmo debe ser mayor que 0 y hasta 1 kg por semana")]
    PaceOutOfRange,
    #[error("El peso objetivo debe estar entre 30 y 350 kg")]
    TargetWeightOutOfRange,
}

/// Profile needed to calculate a personalized calorie plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub sex: Sex,
    pub birth_date: String,
    pub height_cm: f64,
    pub activity_level: ActivityLevel,
    pub goal: Goal,
    #[serde(default)]
    pub pace_kg_per_week: f64,
    #[serde(default)]
    pub target_weight_kg: Option<f64>,
}

impl Profile {
    /// Validates ranges and calendar date (age is checked with a reference date in `calculate_plan`).
    pub fn validate(&self) -> Result<(), PlanError> {
        parse_date_raw(&self.birth_date)?;
        if !in_range(self.height_cm, 100.0, 250.0) {
            return Err(PlanError::HeightOutOfRange);
        }
        if !self.pace_kg_per_week.is_finite() {
            return Err(PlanError::PaceOutOfRange);
        }
        if self.goal != Goal::Maintain
            && !(self.pace_kg_per_week > 0.0 && self.pace_kg_per_week <= 1.0)
        {
            return Err(PlanError::PaceOutOfRange);
        }
        if let Some(target_weight_kg) = self.target_weight_kg
            && !in_range(target_weight_kg, 30.0, 350.0)
        {
            return Err(PlanError::TargetWeightOutOfRange);
        }
        Ok(())
    }
}

/// One body measurement keyed by local date (`YYYY-MM-DD`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measurement {
    pub date: String,
    pub weight_kg: f64,
    #[serde(default)]
    pub waist_cm: Option<f64>,
    #[serde(default)]
    pub neck_cm: Option<f64>,
    #[serde(default)]
    pub hip_cm: Option<f64>,
}

impl Measurement {
    pub fn validate(&self) -> Result<(), PlanError> {
        parse_date_raw(&self.date)?;
        if !in_range(self.weight_kg, 30.0, 350.0) {
            return Err(PlanError::WeightOutOfRange);
        }
        if let Some(waist_cm) = self.waist_cm
            && !in_range(waist_cm, 40.0, 250.0)
        {
            return Err(PlanError::WaistOutOfRange);
        }
        if let Some(neck_cm) = self.neck_cm
            && !in_range(neck_cm, 20.0, 100.0)
        {
            return Err(PlanError::NeckOutOfRange);
        }
        if let Some(hip_cm) = self.hip_cm
            && !in_range(hip_cm, 50.0, 250.0)
        {
            return Err(PlanError::HipOutOfRange);
        }
        Ok(())
    }
}

/// Total calories logged on one local date (`YYYY-MM-DD`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyIntake {
    pub date: String,
    pub kcal: f64,
}

/// Output of the adaptive TDEE estimator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdaptiveTdee {
    /// Blended TDEE used by the plan; equals the formula when data is insufficient.
    pub tdee_kcal: f64,
    /// Observed TDEE clamped to [0.7, 1.3] x formula; `None` without enough data.
    pub observed_kcal: Option<f64>,
    /// Confidence in [0, 1].
    pub confidence: f64,
    /// Window length in days (14..=28) used for the estimate; 0 when insufficient.
    pub days_used: u32,
}

/// Daily grams range for one macronutrient. `min_g` is the start of the target zone
/// (equal to the goal for protein), `goal_g` the plan target and `max_g` the end of
/// the range (the reference for protein).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct MacroRange {
    #[serde(default)]
    pub min_g: f64,
    #[serde(default)]
    pub goal_g: f64,
    #[serde(default)]
    pub max_g: f64,
}

/// Macro ranges carried by `PersonalPlan`. All values are rounded to grams.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct MacroRanges {
    #[serde(default)]
    pub protein: MacroRange,
    #[serde(default)]
    pub fat: MacroRange,
    #[serde(default)]
    pub carbs: MacroRange,
}

/// Spanish status text for each macro at a given consumed amount.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroStatuses {
    #[serde(default)]
    pub protein: String,
    #[serde(default)]
    pub fat: String,
    #[serde(default)]
    pub carbs: String,
}

/// Reference weight and ranges computed by the single macro-rules function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MacroPlan {
    pub protein_reference_kg: f64,
    pub protein_reference_is_target: bool,
    pub ranges: MacroRanges,
}

/// Calculated personalized plan with the breakdown needed by the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersonalPlan {
    pub sex: Sex,
    pub goal: Goal,
    pub age_years: u32,
    pub weight_kg: f64,
    pub height_cm: f64,
    pub bmr_kcal: f64,
    pub activity_level: ActivityLevel,
    pub activity_factor: f64,
    /// TDEE actually used for the target (formula blended with observed when available).
    pub tdee_kcal: f64,
    /// TDEE from Mifflin-St Jeor times activity factor.
    #[serde(default)]
    pub tdee_formula: f64,
    /// Observed TDEE clamped to [0.7, 1.3] x formula; `None` when adaptive data is insufficient or off.
    #[serde(default)]
    pub tdee_observed: Option<f64>,
    /// Adaptive confidence in [0, 1]; 0 when adaptive data is unavailable or off.
    #[serde(default)]
    pub adaptive_confidence: f64,
    /// Number of days in the adaptive window; 0 when unavailable or off.
    #[serde(default)]
    pub adaptive_days: u32,
    /// Daily adjustment requested by the pace (magnitude, 0 for maintain).
    pub requested_daily_adjustment_kcal: f64,
    /// Target before deficit/surplus cap and before the safety floor.
    pub raw_target_kcal: f64,
    /// Signed final delta from TDEE before rounding (negative = deficit, positive = surplus).
    pub applied_daily_adjustment_kcal: f64,
    /// Final daily calorie target rounded to the nearest 10 kcal.
    pub target_kcal: f64,
    /// True when the cap and/or the safety floor changed the raw target.
    pub adjusted: bool,
    pub cap_applied: bool,
    pub floor_applied: bool,
    pub safety_floor_kcal: f64,
    /// Effective pace after caps/floor (kg per week, magnitude; 0 for maintain).
    pub effective_weekly_pace_kg: Option<f64>,
    /// Weeks to reach target weight when it moves in the goal direction; 0 if already reached.
    pub weeks_to_target: Option<f64>,
    pub bmi: f64,
    pub bmi_category: BmiCategory,
    pub waist_to_height_ratio: Option<f64>,
    pub waist_to_height_category: Option<WaistToHeightCategory>,
    pub body_fat_percent: Option<f64>,
    /// State of a gain goal with a target weight; `None` for gain without target or other goals.
    #[serde(default)]
    pub gain_phase: Option<GainPhase>,
    /// Mean weight of the measurements in the 7 days ending at the latest measurement.
    #[serde(default)]
    pub trend_weight_kg: f64,
    /// A requested deficit was dropped: minor, or underweight target.
    #[serde(default)]
    pub deficit_blocked: bool,
    /// Daily macro targets in grams.
    #[serde(default)]
    pub protein_g: f64,
    #[serde(default)]
    pub carbs_g: f64,
    #[serde(default)]
    pub fat_g: f64,
    /// Reference weight used for protein: min(latest weight, target weight).
    #[serde(default)]
    pub protein_reference_kg: f64,
    /// True when the protein reference weight comes from the target weight.
    #[serde(default)]
    pub protein_reference_is_target: bool,
    /// Ranges around the macro targets, in grams.
    #[serde(default)]
    pub macro_ranges: MacroRanges,
}

/// Summary of progress across measurements ordered by date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressSummary {
    pub first_measurement: Measurement,
    pub latest_measurement: Measurement,
    pub weight_change_kg: f64,
    pub waist_change_cm: Option<f64>,
    pub average_weekly_weight_change_kg: Option<f64>,
    /// Trend threshold: |average weekly change| > 0.05 kg/week; otherwise stable.
    pub trend: ProgressTrend,
    pub days_between: i64,
    pub measurements_count: usize,
}

/// Design choices, not clinical values: kg above a gain target before recomposition starts,
/// kg below it before returning to surplus, and the maximum recomposition deficit.
const GAIN_MAINTAIN_ABOVE_KG: f64 = 2.0;
const GAIN_SURPLUS_BELOW_KG: f64 = 1.0;
const RECOMPOSITION_MAX_DEFICIT: f64 = 0.20;
const PHASE_EPS: f64 = 1e-9;

/// Mean weight of measurements dated in the 7 days ending at `latest`'s date (that date
/// included: date > latest - 7). Falls back to `latest.weight_kg` with no usable data.
pub fn trend_weight_kg(measurements: &[Measurement], latest: &Measurement) -> f64 {
    let Ok(latest_date) = parse_date_raw(&latest.date) else {
        return latest.weight_kg;
    };
    let latest_day = days_from_civil(latest_date);
    let mut sum = 0.0;
    let mut count = 0usize;
    let mut saw_latest_day = false;
    for measurement in measurements {
        let Ok(date) = parse_date_raw(&measurement.date) else {
            continue;
        };
        let day = days_from_civil(date);
        if day <= latest_day - 7 || day > latest_day || !measurement.weight_kg.is_finite() {
            continue;
        }
        if day == latest_day {
            saw_latest_day = true;
        }
        sum += measurement.weight_kg;
        count += 1;
    }
    if !saw_latest_day && latest.weight_kg.is_finite() {
        sum += latest.weight_kg;
        count += 1;
    }
    if count == 0 {
        latest.weight_kg
    } else {
        sum / count as f64
    }
}

/// Next state of the gain-phase machine, applying transitions until stable.
pub fn next_gain_phase(
    previous: Option<GainPhase>,
    trend_kg: f64,
    target_kg: f64,
) -> GainPhase {
    fn step(phase: GainPhase, trend: f64, target: f64) -> GainPhase {
        match phase {
            GainPhase::Surplus => {
                if trend + PHASE_EPS >= target {
                    GainPhase::Maintain
                } else {
                    GainPhase::Surplus
                }
            }
            GainPhase::Maintain => {
                if trend < target - GAIN_SURPLUS_BELOW_KG - PHASE_EPS {
                    GainPhase::Surplus
                } else if trend > target + GAIN_MAINTAIN_ABOVE_KG + PHASE_EPS {
                    GainPhase::Recomposition
                } else {
                    GainPhase::Maintain
                }
            }
            GainPhase::Recomposition => {
                if trend <= target + PHASE_EPS {
                    GainPhase::Maintain
                } else {
                    GainPhase::Recomposition
                }
            }
        }
    }
    let mut phase = match previous {
        Some(phase) => phase,
        None if trend_kg < target_kg - PHASE_EPS => GainPhase::Surplus,
        None if trend_kg > target_kg + GAIN_MAINTAIN_ABOVE_KG + PHASE_EPS => {
            GainPhase::Recomposition
        }
        None => GainPhase::Maintain,
    };
    loop {
        let next = step(phase, trend_kg, target_kg);
        if next == phase {
            return phase;
        }
        phase = next;
    }
}

#[allow(clippy::too_many_arguments)]
fn recomposition_weeks_to_target(
    profile: &Profile,
    age: u32,
    measurements: &[Measurement],
    latest: &Measurement,
    intake: &[DailyIntake],
    today: &str,
    adaptive_enabled: bool,
    trend_kg: f64,
    target_kg: f64,
) -> Option<f64> {
    if trend_kg <= target_kg + PHASE_EPS {
        return Some(0.0);
    }
    let blocked = age < 18
        || target_kg / (profile.height_cm / 100.0).powi(2) < 18.5;
    if blocked {
        return None;
    }
    let mut synthetic_base: Vec<Measurement> = Vec::new();
    if adaptive_enabled {
        synthetic_base = measurements.to_vec();
        if !synthetic_base.iter().any(|m| m.date == latest.date) {
            synthetic_base.push(latest.clone());
        }
    }
    let mut current = trend_kg;
    let mut weeks = 0.0;
    while current > target_kg + PHASE_EPS {
        let next = (current - 0.1).max(target_kg);
        let bmr = bmr_kcal(profile.sex, current, profile.height_cm, age);
        let formula_tdee = tdee_kcal(bmr, profile.activity_level);
        let tdee = if adaptive_enabled {
            let mut synthetic = synthetic_base.clone();
            for measurement in &mut synthetic {
                if measurement.date == latest.date {
                    measurement.weight_kg = current;
                }
            }
            adaptive_tdee(formula_tdee, &synthetic, intake, today).tdee_kcal
        } else {
            formula_tdee
        };
        let over = current - target_kg;
        let cut = RECOMPOSITION_MAX_DEFICIT * (over / 7.0).clamp(0.5, 1.0);
        let raw_target = tdee - cut * tdee;
        let floor = profile.sex.safety_floor_kcal().max(bmr);
        let deficit = (tdee - raw_target.max(floor)).max(0.0);
        if deficit <= PHASE_EPS {
            return None;
        }
        weeks += (current - next) * 7700.0 / (deficit * 7.0);
        current = next;
    }
    Some(weeks)
}

/// Age in completed years at `today`, enforcing the 13..=100 range.
pub fn age_on(birth_date: &str, today: &str) -> Result<u32, PlanError> {
    let birth = parse_date_raw(birth_date)?;
    let today = parse_date_raw(today)?;
    let mut age = today.year - birth.year;
    if (today.month, today.day) < (birth.month, birth.day) {
        age -= 1;
    }
    if !(13..=100).contains(&age) {
        return Err(PlanError::AgeOutOfRange);
    }
    Ok(age as u32)
}

pub fn bmr_kcal(sex: Sex, weight_kg: f64, height_cm: f64, age_years: u32) -> f64 {
    let age = f64::from(age_years);
    match sex {
        Sex::Male => 10.0 * weight_kg + 6.25 * height_cm - 5.0 * age + 5.0,
        Sex::Female => 10.0 * weight_kg + 6.25 * height_cm - 5.0 * age - 161.0,
    }
}

pub fn tdee_kcal(bmr_kcal: f64, activity: ActivityLevel) -> f64 {
    bmr_kcal * activity.factor()
}

pub fn bmi(weight_kg: f64, height_cm: f64) -> Result<f64, PlanError> {
    if !in_range(weight_kg, 30.0, 350.0) {
        return Err(PlanError::WeightOutOfRange);
    }
    if !in_range(height_cm, 100.0, 250.0) {
        return Err(PlanError::HeightOutOfRange);
    }
    let height_m = height_cm / 100.0;
    Ok(weight_kg / (height_m * height_m))
}

pub fn bmi_category(bmi: f64) -> BmiCategory {
    if bmi < 18.5 {
        BmiCategory::Underweight
    } else if bmi < 25.0 {
        BmiCategory::Normal
    } else if bmi < 30.0 {
        BmiCategory::Overweight
    } else {
        BmiCategory::Obese
    }
}

pub fn waist_to_height_ratio(waist_cm: f64, height_cm: f64) -> Result<f64, PlanError> {
    if !in_range(waist_cm, 40.0, 250.0) {
        return Err(PlanError::WaistOutOfRange);
    }
    if !in_range(height_cm, 100.0, 250.0) {
        return Err(PlanError::HeightOutOfRange);
    }
    Ok(waist_cm / height_cm)
}

pub fn waist_to_height_category(ratio: f64) -> WaistToHeightCategory {
    if ratio <= 0.50 {
        WaistToHeightCategory::Healthy
    } else if ratio <= 0.60 {
        WaistToHeightCategory::Elevated
    } else {
        WaistToHeightCategory::High
    }
}

pub fn body_fat_percent(
    sex: Sex,
    height_cm: f64,
    neck_cm: f64,
    waist_cm: f64,
    hip_cm: Option<f64>,
) -> Option<f64> {
    if !height_cm.is_finite()
        || height_cm <= 0.0
        || !neck_cm.is_finite()
        || neck_cm <= 0.0
        || !waist_cm.is_finite()
        || waist_cm <= 0.0
    {
        return None;
    }
    let log_height = height_cm.log10();
    if !log_height.is_finite() {
        return None;
    }
    let denominator = match sex {
        Sex::Male => {
            let diff = waist_cm - neck_cm;
            if !diff.is_finite() || diff <= 0.0 {
                return None;
            }
            let log_diff = diff.log10();
            if !log_diff.is_finite() {
                return None;
            }
            1.0324 - 0.19077 * log_diff + 0.15456 * log_height
        }
        Sex::Female => {
            let hip_cm = hip_cm?;
            if !hip_cm.is_finite() || hip_cm <= 0.0 {
                return None;
            }
            let sum = waist_cm + hip_cm - neck_cm;
            if !sum.is_finite() || sum <= 0.0 {
                return None;
            }
            let log_sum = sum.log10();
            if !log_sum.is_finite() {
                return None;
            }
            1.29579 - 0.35004 * log_sum + 0.22100 * log_height
        }
    };
    if !denominator.is_finite() || denominator <= 0.0 {
        return None;
    }
    let value = 495.0 / denominator - 450.0;
    if value.is_finite() && value > 0.0 && value < 100.0 {
        Some(value)
    } else {
        None
    }
}

/// Estimates TDEE from logged intake and the linear-regression weight slope.
///
/// Window: the last 14 to 28 days ending at `today`. Requires at least 3 weigh-ins
/// on distinct dates and at least 10 days with logged intake >= 800 kcal. The
/// observed TDEE is clamped to [0.7, 1.3] x `formula_tdee` and blended
/// conservatively: `formula + 0.85 * confidence * (observed - formula)`.
pub fn adaptive_tdee(
    formula_tdee: f64,
    measurements: &[Measurement],
    intake: &[DailyIntake],
    today: &str,
) -> AdaptiveTdee {
    let fallback = AdaptiveTdee {
        tdee_kcal: formula_tdee,
        observed_kcal: None,
        confidence: 0.0,
        days_used: 0,
    };
    if !formula_tdee.is_finite() || formula_tdee <= 0.0 {
        return fallback;
    }
    let Ok(today_date) = parse_date_raw(today) else {
        return fallback;
    };
    let today_day = days_from_civil(today_date);
    let start28 = today_day - 27;

    let mut weights_by_day: std::collections::BTreeMap<i64, (f64, u32)> =
        std::collections::BTreeMap::new();
    let mut earliest: Option<i64> = None;
    for measurement in measurements {
        let Ok(date) = parse_date_raw(&measurement.date) else {
            continue;
        };
        let day = days_from_civil(date);
        if day < start28 || day > today_day {
            continue;
        }
        if !in_range(measurement.weight_kg, 30.0, 350.0) {
            continue;
        }
        let entry = weights_by_day.entry(day).or_insert((0.0, 0));
        entry.0 += measurement.weight_kg;
        entry.1 += 1;
        earliest = Some(earliest.map_or(day, |current| current.min(day)));
    }
    if weights_by_day.len() < 3 {
        return fallback;
    }

    let mut intake_by_day: std::collections::BTreeMap<i64, f64> =
        std::collections::BTreeMap::new();
    for entry in intake {
        let Ok(date) = parse_date_raw(&entry.date) else {
            continue;
        };
        if !entry.kcal.is_finite() {
            continue;
        }
        let day = days_from_civil(date);
        if day < start28 || day > today_day {
            continue;
        }
        *intake_by_day.entry(day).or_insert(0.0) += entry.kcal;
    }
    let valid_intake: Vec<(i64, f64)> = intake_by_day
        .into_iter()
        .filter(|(_, kcal)| *kcal >= 800.0)
        .collect();
    if valid_intake.len() < 10 {
        return fallback;
    }
    for (day, _) in &valid_intake {
        earliest = Some(earliest.map_or(*day, |current| current.min(*day)));
    }

    let earliest = earliest.unwrap_or(today_day);
    let window_days = (today_day - earliest + 1).clamp(14, 28);
    let window_start = today_day - window_days + 1;
    let points: Vec<(f64, f64)> = weights_by_day
        .iter()
        .filter(|(day, _)| **day >= window_start)
        .map(|(day, (sum, count))| ((day - window_start) as f64, sum / f64::from(*count)))
        .collect();
    let qualified: Vec<f64> = valid_intake
        .iter()
        .filter(|(day, _)| *day >= window_start)
        .map(|(_, kcal)| *kcal)
        .collect();
    if points.len() < 3 || qualified.len() < 10 {
        return fallback;
    }

    let n = points.len() as f64;
    let x_mean = points.iter().map(|(x, _)| *x).sum::<f64>() / n;
    let y_mean = points.iter().map(|(_, y)| *y).sum::<f64>() / n;
    let covariance: f64 = points
        .iter()
        .map(|(x, y)| (x - x_mean) * (y - y_mean))
        .sum();
    let variance: f64 = points.iter().map(|(x, _)| (x - x_mean).powi(2)).sum();
    if !variance.is_finite() || variance <= 0.0 {
        return fallback;
    }
    let slope_kg_per_day = covariance / variance;
    if !slope_kg_per_day.is_finite() {
        return fallback;
    }

    let mean_intake = qualified.iter().sum::<f64>() / qualified.len() as f64;
    let observed_raw = mean_intake - slope_kg_per_day * 7700.0;
    if !observed_raw.is_finite() {
        return fallback;
    }
    let observed = observed_raw.clamp(0.7 * formula_tdee, 1.3 * formula_tdee);
    let coverage = (qualified.len() as f64 / window_days as f64).clamp(0.0, 1.0);
    let confidence = ((qualified.len() as f64 / 28.0).min(1.0) * coverage).clamp(0.0, 1.0);
    let tdee = formula_tdee + 0.85 * confidence * (observed - formula_tdee);
    AdaptiveTdee {
        tdee_kcal: tdee,
        observed_kcal: Some(observed),
        confidence,
        days_used: window_days as u32,
    }
}

/// Design choices for the macro rules. Fat 20-35 % is a general-population
/// reference for adults, while the 2.4 g/kg protein reference is a sports
/// criterion, not a National Academies recommendation.
const PROTEIN_GOAL_G_PER_KG: f64 = 1.8;
const PROTEIN_REFERENCE_G_PER_KG: f64 = 2.4;
const FAT_MIN_FRACTION: f64 = 0.20;
const FAT_MINOR_MIN_FRACTION: f64 = 0.25;
const FAT_GOAL_FRACTION: f64 = 0.25;
const FAT_MAX_FRACTION: f64 = 0.35;
const CARBS_RANGE_FRACTION: f64 = 0.10;
const KCAL_PER_G_PROTEIN: f64 = 4.0;
const KCAL_PER_G_CARBS: f64 = 4.0;
const KCAL_PER_G_FAT: f64 = 9.0;

fn finite_non_negative(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

fn round_grams(value: f64) -> f64 {
    let rounded = finite_non_negative(value).round();
    if rounded.is_finite() {
        rounded
    } else {
        0.0
    }
}

/// Single source of macro targets, ranges and the protein reference weight.
/// `age_years < 18` raises the fat minimum from 20 % to 25 % of calories.
pub fn build_macro_plan(
    age_years: u32,
    latest_weight_kg: f64,
    target_weight_kg: Option<f64>,
    target_kcal: f64,
) -> MacroPlan {
    let latest = finite_non_negative(latest_weight_kg);
    let target = target_weight_kg.filter(|value| value.is_finite() && *value > 0.0);
    let reference_raw = target.map_or(latest, |value| value.min(latest));
    let protein_reference_kg = finite_non_negative(reference_raw);
    let protein_reference_is_target = target.is_some_and(|value| value <= latest);

    let kcal = finite_non_negative(target_kcal);
    let protein_goal = round_grams(PROTEIN_GOAL_G_PER_KG * protein_reference_kg);
    let protein_reference = round_grams(PROTEIN_REFERENCE_G_PER_KG * protein_reference_kg);
    let protein_range = MacroRange {
        min_g: protein_goal,
        goal_g: protein_goal,
        max_g: protein_reference.max(protein_goal),
    };

    let fat_min_fraction = if age_years < 18 {
        FAT_MINOR_MIN_FRACTION
    } else {
        FAT_MIN_FRACTION
    };
    let fat_min = round_grams(kcal * fat_min_fraction / KCAL_PER_G_FAT);
    let fat_goal = round_grams(kcal * FAT_GOAL_FRACTION / KCAL_PER_G_FAT);
    let fat_max = round_grams(kcal * FAT_MAX_FRACTION / KCAL_PER_G_FAT);
    let fat_range = MacroRange {
        min_g: fat_min.min(fat_goal),
        goal_g: fat_goal,
        max_g: fat_max.max(fat_goal),
    };

    let carbs_goal = round_grams(
        (kcal - protein_goal * KCAL_PER_G_PROTEIN - fat_goal * KCAL_PER_G_FAT)
            / KCAL_PER_G_CARBS,
    );
    let carbs_range = MacroRange {
        min_g: round_grams(carbs_goal * (1.0 - CARBS_RANGE_FRACTION)).min(carbs_goal),
        goal_g: carbs_goal,
        max_g: round_grams(carbs_goal * (1.0 + CARBS_RANGE_FRACTION)).max(carbs_goal),
    };

    MacroPlan {
        protein_reference_kg,
        protein_reference_is_target,
        ranges: MacroRanges {
            protein: protein_range,
            fat: fat_range,
            carbs: carbs_range,
        },
    }
}

fn format_whole_grams(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        return "0".into();
    }
    let rounded = value.round();
    if !rounded.is_finite() || rounded <= 0.0 {
        return "0".into();
    }
    if rounded >= 9_000_000_000_000_000_000.0 {
        return format!("{rounded:.0}");
    }
    let digits = (rounded as u64).to_string();
    let mut grouped = String::new();
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    grouped
}

fn protein_status(range: &MacroRange, consumed_g: f64) -> String {
    let consumed = round_grams(consumed_g);
    let goal = round_grams(range.goal_g);
    let reference = round_grams(range.max_g).max(goal);
    if consumed < goal {
        format!("faltan {} g", format_whole_grams(goal - consumed))
    } else if consumed <= reference {
        "meta cumplida".into()
    } else {
        format!(
            "{} g sobre la referencia",
            format_whole_grams(consumed - reference)
        )
    }
}

fn fat_status(range: &MacroRange, consumed_g: f64) -> String {
    let consumed = round_grams(consumed_g);
    let goal = round_grams(range.goal_g);
    let min = round_grams(range.min_g).min(goal);
    let max = round_grams(range.max_g).max(goal);
    if consumed < min {
        format!("faltan {} g", format_whole_grams(min - consumed))
    } else if consumed < goal {
        format!("quedan {} g", format_whole_grams(goal - consumed))
    } else if consumed <= max {
        "en tu rango".into()
    } else {
        format!(
            "{} g sobre tu rango",
            format_whole_grams(consumed - max)
        )
    }
}

fn carbs_status(range: &MacroRange, consumed_g: f64) -> String {
    let consumed = round_grams(consumed_g);
    let goal = round_grams(range.goal_g);
    let min = round_grams(range.min_g).min(goal);
    let max = round_grams(range.max_g).max(goal);
    if consumed < min {
        format!("quedan {} g", format_whole_grams(goal - consumed))
    } else if consumed <= max {
        "en tu rango".into()
    } else {
        format!(
            "{} g sobre tu rango",
            format_whole_grams(consumed - max)
        )
    }
}

/// Second pure macro function: status texts from already-consumed grams.
/// Consumed grams are rounded before comparing. Calories never affect the result.
pub fn macro_statuses(
    ranges: &MacroRanges,
    protein_g: f64,
    fat_g: f64,
    carbs_g: f64,
) -> MacroStatuses {
    MacroStatuses {
        protein: protein_status(&ranges.protein, protein_g),
        fat: fat_status(&ranges.fat, fat_g),
        carbs: carbs_status(&ranges.carbs, carbs_g),
    }
}

pub fn calculate_plan(
    profile: &Profile,
    measurement: &Measurement,
    today: &str,
) -> Result<PersonalPlan, PlanError> {
    calculate_plan_with_adaptive(profile, measurement, today, &[], &[], false, None)
}

/// Calculates the plan, optionally blending the adaptive observed TDEE when enabled.
pub fn calculate_plan_with_adaptive(
    profile: &Profile,
    measurement: &Measurement,
    today: &str,
    measurements: &[Measurement],
    intake: &[DailyIntake],
    adaptive_enabled: bool,
    previous_phase: Option<GainPhase>,
) -> Result<PersonalPlan, PlanError> {
    profile.validate()?;
    measurement.validate()?;
    let age = age_on(&profile.birth_date, today)?;

    let bmr = bmr_kcal(
        profile.sex,
        measurement.weight_kg,
        profile.height_cm,
        age,
    );
    let activity_factor = profile.activity_level.factor();
    let tdee_formula = tdee_kcal(bmr, profile.activity_level);
    let adaptive = if adaptive_enabled {
        adaptive_tdee(tdee_formula, measurements, intake, today)
    } else {
        AdaptiveTdee {
            tdee_kcal: tdee_formula,
            observed_kcal: None,
            confidence: 0.0,
            days_used: 0,
        }
    };
    let tdee = adaptive.tdee_kcal;
    let trend = trend_weight_kg(measurements, measurement);
    let gain_phase = if profile.goal == Goal::Gain {
        profile
            .target_weight_kg
            .map(|target| next_gain_phase(previous_phase, trend, target))
    } else {
        None
    };
    let recomposition = gain_phase == Some(GainPhase::Recomposition);
    let maintain_phase = gain_phase == Some(GainPhase::Maintain);
    let recomposition_cut = match (gain_phase, profile.target_weight_kg) {
        (Some(GainPhase::Recomposition), Some(target)) => {
            RECOMPOSITION_MAX_DEFICIT * ((trend - target) / 7.0).clamp(0.5, 1.0)
        }
        _ => 0.0,
    };
    // Never cut for minors or towards an underweight target.
    let deficit_blocked = (profile.goal == Goal::Lose || recomposition)
        && (age < 18
            || profile.target_weight_kg.is_some_and(|target| {
                target / (profile.height_cm / 100.0).powi(2) < 18.5
            }));
    let requested = match profile.goal {
        _ if deficit_blocked => 0.0,
        Goal::Maintain => 0.0,
        Goal::Gain if recomposition => recomposition_cut * tdee,
        Goal::Gain if maintain_phase => 0.0,
        Goal::Lose | Goal::Gain => profile.pace_kg_per_week * 7700.0 / 7.0,
    };
    let raw_target = match profile.goal {
        Goal::Lose => tdee - requested,
        Goal::Maintain => tdee,
        Goal::Gain => match gain_phase {
            Some(GainPhase::Recomposition) => tdee - requested,
            Some(GainPhase::Maintain) => tdee,
            _ => tdee + requested,
        },
    };

    let mut target = raw_target;
    let mut cap_applied = false;
    match profile.goal {
        Goal::Lose => {
            let max_deficit_tdee = 0.25 * tdee;
            // Safe-loss guard: at most 1% of body weight per week.
            let max_deficit_weight = 0.01 * measurement.weight_kg * 7700.0 / 7.0;
            let max_deficit = max_deficit_tdee.min(max_deficit_weight);
            if requested > max_deficit {
                target = tdee - max_deficit;
                cap_applied = true;
            }
        }
        Goal::Gain if gain_phase.is_none() || gain_phase == Some(GainPhase::Surplus) => {
            let max_surplus = 0.20 * tdee;
            if requested > max_surplus {
                target = tdee + max_surplus;
                cap_applied = true;
            }
        }
        Goal::Gain | Goal::Maintain => {}
    }

    // The BMR floor belongs to recomposition; maintain and surplus keep the safety floor.
    let safety_floor_kcal = if recomposition {
        profile.sex.safety_floor_kcal().max(bmr)
    } else {
        profile.sex.safety_floor_kcal()
    };
    let floor_applied = target < safety_floor_kcal;
    if floor_applied {
        target = safety_floor_kcal;
    }
    let adjusted = cap_applied || floor_applied;
    let applied_daily_adjustment_kcal = target - tdee;
    let mut target_kcal = (target / 10.0).round() * 10.0;
    if recomposition && target_kcal < safety_floor_kcal {
        target_kcal = (safety_floor_kcal / 10.0).ceil() * 10.0;
    }
    let effective_weekly_pace_kg = Some(match profile.goal {
        Goal::Lose => (-applied_daily_adjustment_kcal).max(0.0) * 7.0 / 7700.0,
        Goal::Gain if recomposition => {
            (-applied_daily_adjustment_kcal).max(0.0) * 7.0 / 7700.0
        }
        Goal::Gain if maintain_phase => 0.0,
        Goal::Gain => applied_daily_adjustment_kcal.max(0.0) * 7.0 / 7700.0,
        Goal::Maintain => 0.0,
    });
    let weeks_to_target = match profile.target_weight_kg {
        None => None,
        Some(target_weight) => match profile.goal {
            Goal::Maintain => {
                if (target_weight - measurement.weight_kg).abs() < 1e-9 {
                    Some(0.0)
                } else {
                    None
                }
            }
            Goal::Lose => {
                if target_weight >= measurement.weight_kg {
                    Some(0.0)
                } else {
                    let deficit = tdee - target;
                    if deficit > 0.0 {
                        Some(
                            (measurement.weight_kg - target_weight) * 7700.0 / (deficit * 7.0),
                        )
                    } else {
                        None
                    }
                }
            }
            Goal::Gain => match gain_phase {
                Some(GainPhase::Maintain) => Some(0.0),
                Some(GainPhase::Recomposition) => recomposition_weeks_to_target(
                    profile,
                    age,
                    measurements,
                    measurement,
                    intake,
                    today,
                    adaptive_enabled,
                    trend,
                    target_weight,
                ),
                _ => {
                    if target_weight <= trend + PHASE_EPS {
                        Some(0.0)
                    } else {
                        let surplus = target - tdee;
                        if surplus > 0.0 {
                            Some((target_weight - trend) * 7700.0 / (surplus * 7.0))
                        } else {
                            None
                        }
                    }
                }
            },
        },
    };

    let bmi_value = bmi(measurement.weight_kg, profile.height_cm)?;
    let bmi_category = bmi_category(bmi_value);
    let (waist_to_height_ratio, waist_to_height_category) = match measurement.waist_cm {
        Some(waist_cm) => {
            let ratio = waist_to_height_ratio(waist_cm, profile.height_cm)?;
            (Some(ratio), Some(waist_to_height_category(ratio)))
        }
        None => (None, None),
    };
    let body_fat_percent = match (measurement.waist_cm, measurement.neck_cm) {
        (Some(waist_cm), Some(neck_cm)) => body_fat_percent(
            profile.sex,
            profile.height_cm,
            neck_cm,
            waist_cm,
            measurement.hip_cm,
        ),
        _ => None,
    };

    let macro_plan = build_macro_plan(
        age,
        measurement.weight_kg,
        profile.target_weight_kg,
        target_kcal,
    );
    let protein_g = macro_plan.ranges.protein.goal_g;
    let fat_g = macro_plan.ranges.fat.goal_g;
    let carbs_g = macro_plan.ranges.carbs.goal_g;

    Ok(PersonalPlan {
        gain_phase,
        trend_weight_kg: trend,
        deficit_blocked,
        protein_g,
        carbs_g,
        fat_g,
        protein_reference_kg: macro_plan.protein_reference_kg,
        protein_reference_is_target: macro_plan.protein_reference_is_target,
        macro_ranges: macro_plan.ranges,
        sex: profile.sex,
        goal: profile.goal,
        age_years: age,
        weight_kg: measurement.weight_kg,
        height_cm: profile.height_cm,
        bmr_kcal: bmr,
        activity_level: profile.activity_level,
        activity_factor,
        tdee_kcal: tdee,
        tdee_formula,
        tdee_observed: adaptive.observed_kcal,
        adaptive_confidence: adaptive.confidence,
        adaptive_days: adaptive.days_used,
        requested_daily_adjustment_kcal: requested,
        raw_target_kcal: raw_target,
        applied_daily_adjustment_kcal,
        target_kcal,
        adjusted,
        cap_applied,
        floor_applied,
        safety_floor_kcal,
        effective_weekly_pace_kg,
        weeks_to_target,
        bmi: bmi_value,
        bmi_category,
        waist_to_height_ratio,
        waist_to_height_category,
        body_fat_percent,
    })
}

/// Summarizes measurements ordered by date. Empty input returns `Ok(None)`;
/// input is validated and sorted ascending by date. Averages use days between
/// first and latest (`None` when they are the same day, e.g. a single entry).
pub fn summarize_progress(
    measurements: &[Measurement],
) -> Result<Option<ProgressSummary>, PlanError> {
    if measurements.is_empty() {
        return Ok(None);
    }
    for measurement in measurements {
        measurement.validate()?;
    }
    let mut sorted = measurements.to_vec();
    sorted.sort_by(|a, b| a.date.cmp(&b.date));
    let first_measurement = sorted[0].clone();
    let latest_measurement = sorted[sorted.len() - 1].clone();

    let first_date = parse_date_raw(&first_measurement.date)?;
    let latest_date = parse_date_raw(&latest_measurement.date)?;
    let days_between = days_from_civil(latest_date) - days_from_civil(first_date);
    let weight_change_kg = latest_measurement.weight_kg - first_measurement.weight_kg;
    let waist_change_cm = match (first_measurement.waist_cm, latest_measurement.waist_cm) {
        (Some(first), Some(latest)) => Some(latest - first),
        _ => None,
    };
    let average_weekly_weight_change_kg = if days_between >= 1 {
        Some(weight_change_kg * 7.0 / days_between as f64)
    } else {
        None
    };
    let trend = match average_weekly_weight_change_kg {
        Some(average) if average > 0.05 => ProgressTrend::Gaining,
        Some(average) if average < -0.05 => ProgressTrend::Losing,
        _ => ProgressTrend::Stable,
    };

    Ok(Some(ProgressSummary {
        first_measurement,
        latest_measurement,
        weight_change_kg,
        waist_change_cm,
        average_weekly_weight_change_kg,
        trend,
        days_between,
        measurements_count: measurements.len(),
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Date {
    pub(crate) year: i32,
    pub(crate) month: u32,
    pub(crate) day: u32,
}

fn in_range(value: f64, min: f64, max: f64) -> bool {
    value.is_finite() && value >= min && value <= max
}

pub(crate) fn parse_date_raw(date: &str) -> Result<Date, PlanError> {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err(PlanError::InvalidDate(date.to_owned()));
    }
    let year = parse_digits(&bytes[0..4])
        .ok_or_else(|| PlanError::InvalidDate(date.to_owned()))?;
    let month = parse_digits(&bytes[5..7])
        .ok_or_else(|| PlanError::InvalidDate(date.to_owned()))?;
    let day = parse_digits(&bytes[8..10])
        .ok_or_else(|| PlanError::InvalidDate(date.to_owned()))?;
    if year == 0
        || !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year as i32, month)
    {
        return Err(PlanError::InvalidCalendarDate(date.to_owned()));
    }
    Ok(Date {
        year: year as i32,
        month,
        day,
    })
}

fn parse_digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0u32, |acc, &byte| {
        if byte.is_ascii_digit() {
            Some(acc * 10 + u32::from(byte - b'0'))
        } else {
            None
        }
    })
}

fn is_leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

pub(crate) fn days_from_civil(date: Date) -> i64 {
    let year = i64::from(date.year) - if date.month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (i64::from(date.month) + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + i64::from(date.day) - 1;
    let day_of_era =
        year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Inverse of `days_from_civil`: converts days since 1970-01-01 to a calendar date.
pub(crate) fn civil_from_days(days: i64) -> Date {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    Date {
        year: (year + if month <= 2 { 1 } else { 0 }) as i32,
        month: month as u32,
        day: day as u32,
    }
}

pub(crate) fn format_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_profile() -> Profile {
        Profile {
            sex: Sex::Male,
            birth_date: "1996-01-01".into(),
            height_cm: 180.0,
            activity_level: ActivityLevel::Moderate,
            goal: Goal::Maintain,
            pace_kg_per_week: 0.0,
            target_weight_kg: None,
        }
    }

    fn clean_measurement(date: &str, weight_kg: f64) -> Measurement {
        Measurement {
            date: date.into(),
            weight_kg,
            waist_cm: None,
            neck_cm: None,
            hip_cm: None,
        }
    }

    #[test]
    fn bmr_uses_mifflin_st_jeor_for_both_sexes() {
        assert!((bmr_kcal(Sex::Male, 80.0, 180.0, 30) - 1780.0).abs() < 1e-9);
        assert!((bmr_kcal(Sex::Female, 60.0, 165.0, 30) - 1320.25).abs() < 1e-9);
    }

    #[test]
    fn activity_factors_and_tdee() {
        let cases = [
            (ActivityLevel::Sedentary, 1200.0),
            (ActivityLevel::Light, 1375.0),
            (ActivityLevel::Moderate, 1550.0),
            (ActivityLevel::Active, 1725.0),
            (ActivityLevel::VeryActive, 1900.0),
        ];
        for (level, expected) in cases {
            assert!((level.factor() - expected / 1000.0).abs() < 1e-12);
            assert!((tdee_kcal(1000.0, level) - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn maintain_goal_ignores_pace_and_rounds_to_ten() {
        let mut profile = valid_profile();
        profile.pace_kg_per_week = 0.75;
        let plan = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 80.0),
            "2026-01-01",
        )
        .unwrap();

        assert_eq!(plan.age_years, 30);
        assert!((plan.bmr_kcal - 1780.0).abs() < 1e-9);
        assert!((plan.tdee_kcal - 2759.0).abs() < 1e-9);
        assert_eq!(plan.requested_daily_adjustment_kcal, 0.0);
        assert_eq!(plan.raw_target_kcal, 2759.0);
        assert_eq!(plan.target_kcal, 2760.0);
        assert_eq!(plan.applied_daily_adjustment_kcal, 0.0);
        assert!(!plan.adjusted);
        assert!(!plan.cap_applied);
        assert!(!plan.floor_applied);
        assert_eq!(plan.safety_floor_kcal, 1500.0);
        assert_eq!(plan.effective_weekly_pace_kg, Some(0.0));
        assert_eq!(plan.weeks_to_target, None);
        assert!((plan.bmi - 24.691358024691358).abs() < 1e-9);
        assert_eq!(plan.bmi_category, BmiCategory::Normal);
        assert_eq!(plan.waist_to_height_ratio, None);
        assert_eq!(plan.waist_to_height_category, None);
        assert_eq!(plan.body_fat_percent, None);
    }

    #[test]
    fn lose_goal_with_target_weight_reports_pace_and_weeks() {
        let mut profile = valid_profile();
        profile.goal = Goal::Lose;
        profile.pace_kg_per_week = 0.5;
        profile.target_weight_kg = Some(75.0);
        let plan = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 80.0),
            "2026-01-01",
        )
        .unwrap();

        assert!((plan.tdee_kcal - 2759.0).abs() < 1e-9);
        assert!((plan.requested_daily_adjustment_kcal - 550.0).abs() < 1e-9);
        assert!((plan.raw_target_kcal - 2209.0).abs() < 1e-9);
        assert_eq!(plan.target_kcal, 2210.0);
        assert!((plan.applied_daily_adjustment_kcal + 550.0).abs() < 1e-9);
        assert!(!plan.adjusted);
        assert!(!plan.cap_applied);
        assert!(!plan.floor_applied);
        assert!((plan.effective_weekly_pace_kg.unwrap() - 0.5).abs() < 1e-9);
        assert!((plan.weeks_to_target.unwrap() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn lose_goal_caps_deficit_at_quarter_of_tdee() {
        let mut profile = valid_profile();
        profile.activity_level = ActivityLevel::Sedentary;
        profile.goal = Goal::Lose;
        profile.pace_kg_per_week = 1.0;
        profile.target_weight_kg = Some(70.0);
        let plan = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 80.0),
            "2026-01-01",
        )
        .unwrap();

        assert!((plan.tdee_kcal - 2136.0).abs() < 1e-9);
        assert!((plan.requested_daily_adjustment_kcal - 1100.0).abs() < 1e-9);
        assert!((plan.raw_target_kcal - 1036.0).abs() < 1e-9);
        assert_eq!(plan.target_kcal, 1600.0);
        assert!((plan.applied_daily_adjustment_kcal + 534.0).abs() < 1e-9);
        assert!(plan.adjusted);
        assert!(plan.cap_applied);
        assert!(!plan.floor_applied);
        assert!((plan.effective_weekly_pace_kg.unwrap() - 0.48545454545454547).abs() < 1e-9);
        assert!((plan.weeks_to_target.unwrap() - 20.59925093632959).abs() < 1e-9);
    }

    #[test]
    fn safety_floor_applies_for_female_1200_and_marks_adjusted() {
        let mut profile = valid_profile();
        profile.sex = Sex::Female;
        profile.birth_date = "1966-01-01".into();
        profile.height_cm = 150.0;
        profile.activity_level = ActivityLevel::Sedentary;
        let plan = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 45.0),
            "2026-01-01",
        )
        .unwrap();

        assert!((plan.bmr_kcal - 926.5).abs() < 1e-9);
        assert!((plan.tdee_kcal - 1111.8).abs() < 1e-9);
        assert_eq!(plan.target_kcal, 1200.0);
        assert!((plan.applied_daily_adjustment_kcal - 88.2).abs() < 1e-9);
        assert!(plan.adjusted);
        assert!(!plan.cap_applied);
        assert!(plan.floor_applied);
        assert_eq!(plan.safety_floor_kcal, 1200.0);
    }

    #[test]
    fn safety_floor_applies_for_male_1500() {
        let mut profile = valid_profile();
        profile.birth_date = "1966-01-01".into();
        profile.height_cm = 150.0;
        profile.activity_level = ActivityLevel::Sedentary;
        let plan = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 45.0),
            "2026-01-01",
        )
        .unwrap();

        assert!((plan.tdee_kcal - 1311.0).abs() < 1e-9);
        assert_eq!(plan.target_kcal, 1500.0);
        assert!(plan.adjusted);
        assert!(!plan.cap_applied);
        assert!(plan.floor_applied);
        assert_eq!(plan.safety_floor_kcal, 1500.0);
    }

    #[test]
    fn gain_goal_caps_surplus_at_twenty_percent() {
        let mut profile = valid_profile();
        profile.birth_date = "1996-01-01".into();
        profile.height_cm = 175.0;
        profile.activity_level = ActivityLevel::Moderate;
        profile.goal = Goal::Gain;
        profile.pace_kg_per_week = 1.0;
        profile.target_weight_kg = Some(75.0);
        let plan = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 70.0),
            "2026-01-01",
        )
        .unwrap();

        assert!((plan.bmr_kcal - 1648.75).abs() < 1e-9);
        assert!((plan.tdee_kcal - 2555.5625).abs() < 1e-9);
        assert!((plan.requested_daily_adjustment_kcal - 1100.0).abs() < 1e-9);
        assert!((plan.raw_target_kcal - 3655.5625).abs() < 1e-9);
        assert!((plan.applied_daily_adjustment_kcal - 511.1125).abs() < 1e-9);
        assert_eq!(plan.target_kcal, 3070.0);
        assert!(plan.adjusted);
        assert!(plan.cap_applied);
        assert!(!plan.floor_applied);
        assert!((plan.effective_weekly_pace_kg.unwrap() - 0.46464772727272724).abs() < 1e-9);
        assert!((plan.weeks_to_target.unwrap() - 10.760840323803468).abs() < 1e-9);
    }

    fn gain_profile() -> Profile {
        let mut profile = valid_profile();
        profile.birth_date = "2003-01-01".into();
        profile.height_cm = 188.0;
        profile.activity_level = ActivityLevel::Moderate;
        profile.goal = Goal::Gain;
        profile.pace_kg_per_week = 0.5;
        profile.target_weight_kg = Some(75.0);
        profile
    }

    #[test]
    fn gain_phase_transition_table_has_exact_boundaries() {
        use GainPhase::*;
        // Initial state.
        for (trend, expected) in [
            (74.9, Surplus),
            (75.0, Maintain),
            (77.0, Maintain),
            (77.1, Recomposition),
        ] {
            assert_eq!(next_gain_phase(None, trend, 75.0), expected, "initial {trend}");
        }
        // Surplus: P >= O -> Maintain (then chained).
        assert_eq!(next_gain_phase(Some(Surplus), 74.9, 75.0), Surplus);
        assert_eq!(next_gain_phase(Some(Surplus), 75.0, 75.0), Maintain);
        assert_eq!(next_gain_phase(Some(Surplus), 77.1, 75.0), Recomposition);
        // Maintain: P < O - 1 -> Surplus; P > O + 2 -> Recomposition.
        assert_eq!(next_gain_phase(Some(Maintain), 73.9, 75.0), Surplus);
        assert_eq!(next_gain_phase(Some(Maintain), 74.0, 75.0), Maintain);
        assert_eq!(next_gain_phase(Some(Maintain), 77.0, 75.0), Maintain);
        assert_eq!(next_gain_phase(Some(Maintain), 77.1, 75.0), Recomposition);
        // Recomposition: P <= O -> Maintain, then chained if far below.
        assert_eq!(next_gain_phase(Some(Recomposition), 75.1, 75.0), Recomposition);
        assert_eq!(next_gain_phase(Some(Recomposition), 75.0, 75.0), Maintain);
        assert_eq!(next_gain_phase(Some(Recomposition), 74.0, 75.0), Maintain);
        assert_eq!(next_gain_phase(Some(Recomposition), 73.9, 75.0), Surplus);
        // Floating-point tolerance around exact boundaries.
        assert_eq!(next_gain_phase(Some(Surplus), 75.0 - 1e-10, 75.0), Maintain);
        assert_eq!(next_gain_phase(Some(Recomposition), 75.0 + 1e-10, 75.0), Maintain);
        assert_eq!(next_gain_phase(Some(Maintain), 74.0 - 1e-10, 75.0), Maintain);
        assert_eq!(next_gain_phase(Some(Maintain), 77.0 + 1e-10, 75.0), Maintain);
    }

    #[test]
    fn noisy_trend_around_each_boundary_transitions_at_most_once() {
        use GainPhase::*;
        let cases = [
            (Surplus, 75.0, vec![74.5, 75.5, 74.5, 75.5, 75.0, 74.9, 75.1]),
            (Maintain, 74.0, vec![74.5, 73.5, 74.5, 73.5, 74.0, 73.9, 74.1]),
            (Maintain, 77.0, vec![76.5, 77.5, 76.5, 77.5, 77.0, 77.1, 76.9]),
        ];
        for (start, anchor, noise) in cases {
            let mut phase = start;
            let mut changes = 0;
            for value in noise {
                let next = next_gain_phase(Some(phase), anchor + (value - anchor), 75.0);
                if next != phase {
                    changes += 1;
                }
                phase = next;
            }
            assert!(changes <= 1, "anchor {anchor}: {changes} changes");
        }
    }

    #[test]
    fn recomposition_deficit_uses_trend_over_target_with_half_floor() {
        let profile = gain_profile();
        for (weight, cut) in [
            (82.0, 0.20),
            (80.25, 0.15),
            (78.5, 0.10),
            (75.1, 0.10),
            (85.0, 0.20),
        ] {
            let measurement = clean_measurement("2026-01-01", weight);
            let plan = calculate_plan_with_adaptive(
                &profile,
                &measurement,
                "2026-01-01",
                &[],
                &[],
                false,
                Some(GainPhase::Recomposition),
            )
            .unwrap();
            assert_eq!(plan.gain_phase, Some(GainPhase::Recomposition), "{weight}");
            assert!(!plan.floor_applied, "{weight}");
            assert!((plan.trend_weight_kg - weight).abs() < 1e-9, "{weight}");
            let applied = -plan.applied_daily_adjustment_kcal / plan.tdee_kcal;
            assert!((applied - cut).abs() < 1e-9, "{weight}: {applied} != {cut}");
        }
    }

    #[test]
    fn gain_bmr_floor_only_applies_in_recomposition() {
        let mut profile = gain_profile();
        profile.activity_level = ActivityLevel::Sedentary;
        let measurement = clean_measurement("2026-01-01", 112.0);
        let recomp = calculate_plan_with_adaptive(
            &profile,
            &measurement,
            "2026-01-01",
            &[],
            &[],
            false,
            Some(GainPhase::Recomposition),
        )
        .unwrap();
        assert!(recomp.floor_applied);
        assert!(recomp.safety_floor_kcal >= recomp.bmr_kcal);
        assert!(recomp.target_kcal >= recomp.bmr_kcal);
        assert_eq!(recomp.target_kcal % 10.0, 0.0);
        // Rounding up never lands below the BMR for any tenth of kg.
        for tenth in 751..=1120 {
            let m = clean_measurement("2026-01-01", f64::from(tenth) / 10.0);
            let plan = calculate_plan_with_adaptive(
                &profile,
                &m,
                "2026-01-01",
                &[],
                &[],
                false,
                Some(GainPhase::Recomposition),
            )
            .unwrap();
            assert!(plan.gain_phase == Some(GainPhase::Recomposition));
        }
        // Maintain ignores the BMR floor and uses only the safety floor.
        let maintain = calculate_plan_with_adaptive(
            &profile,
            &clean_measurement("2026-01-01", 76.0),
            "2026-01-01",
            &[],
            &[],
            false,
            Some(GainPhase::Maintain),
        )
        .unwrap();
        assert_eq!(maintain.gain_phase, Some(GainPhase::Maintain));
        assert_eq!(maintain.target_kcal, (maintain.tdee_kcal / 10.0).round() * 10.0);
        assert_eq!(maintain.weeks_to_target, Some(0.0));
        assert!(!maintain.floor_applied);
    }

    #[test]
    fn recomposition_weeks_match_weekly_simulation_and_reach_maintain() {
        let mut profile = gain_profile();
        profile.target_weight_kg = Some(90.0);
        let mut measurement = clean_measurement("2026-01-01", 112.0);
        let plan = calculate_plan_with_adaptive(
            &profile,
            &measurement,
            "2026-01-01",
            &[],
            &[],
            false,
            None,
        )
        .unwrap();
        assert_eq!(plan.gain_phase, Some(GainPhase::Recomposition));
        let estimate = plan.weeks_to_target.expect("recomposition weeks should be shown");
        assert!(estimate.is_finite() && estimate > 0.0);

        let mut weight = 112.0_f64;
        let mut phase = plan.gain_phase;
        let mut weeks = 0u32;
        while phase != Some(GainPhase::Maintain) && weeks < 400 {
            measurement = clean_measurement("2026-01-01", weight);
            let current = calculate_plan_with_adaptive(
                &profile,
                &measurement,
                "2026-01-01",
                &[],
                &[],
                false,
                phase,
            )
            .unwrap();
            phase = current.gain_phase;
            if phase == Some(GainPhase::Maintain) {
                break;
            }
            let deficit = (-current.applied_daily_adjustment_kcal).max(0.0);
            if deficit <= 1e-9 {
                break;
            }
            weight -= deficit * 7.0 / 7700.0;
            weeks += 1;
        }
        assert_eq!(phase, Some(GainPhase::Maintain), "weight {weight}");
        assert!(weight <= 90.0 + 1e-6);
        assert!(weight > 90.0 - 0.20);
        let diff = (f64::from(weeks) - estimate).abs();
        assert!(diff <= 3.0, "simulation {weeks} weeks vs estimate {estimate}");
    }

    #[test]
    fn surplus_simulation_from_73_reaches_target_and_maintains() {
        let profile = gain_profile();
        let mut measurement = clean_measurement("2026-01-01", 73.0);
        let plan = calculate_plan_with_adaptive(
            &profile,
            &measurement,
            "2026-01-01",
            &[],
            &[],
            false,
            None,
        )
        .unwrap();
        assert_eq!(plan.gain_phase, Some(GainPhase::Surplus));
        let mut weight = 73.0_f64;
        let mut phase = plan.gain_phase;
        let mut weeks = 0u32;
        while phase != Some(GainPhase::Maintain) && weeks < 20 {
            measurement = clean_measurement("2026-01-01", weight);
            let current = calculate_plan_with_adaptive(
                &profile,
                &measurement,
                "2026-01-01",
                &[],
                &[],
                false,
                phase,
            )
            .unwrap();
            phase = current.gain_phase;
            if phase == Some(GainPhase::Maintain) {
                break;
            }
            let surplus = current.applied_daily_adjustment_kcal.max(0.0);
            assert!(surplus > 0.0);
            weight += surplus * 7.0 / 7700.0;
            weeks += 1;
        }
        assert_eq!(phase, Some(GainPhase::Maintain), "weight {weight}");
        assert!((75.0 - 1e-6..=75.6).contains(&weight), "weight {weight}");
    }

    #[test]
    fn trend_window_includes_exactly_seven_days_and_skips_gaps() {
        let latest = clean_measurement("2026-01-08", 80.0);
        // Jan 2..Jan 8 are the seven calendar days; Jan 1 and Jan 9 are out of the window.
        let measurements = vec![
            clean_measurement("2026-01-01", 50.0),
            clean_measurement("2026-01-02", 79.0),
            clean_measurement("2026-01-04", 78.0),
            clean_measurement("2026-01-08", 80.0),
            clean_measurement("2026-01-09", 60.0),
        ];
        let trend = trend_weight_kg(&measurements, &latest);
        assert!((trend - (79.0 + 78.0 + 80.0) / 3.0).abs() < 1e-9, "{trend}");

        // 8th day before latest is excluded.
        let with_eighth = vec![
            clean_measurement("2026-01-01", 100.0),
            clean_measurement("2026-01-08", 80.0),
        ];
        assert!((trend_weight_kg(&with_eighth, &latest) - 80.0).abs() < 1e-9);

        // One measurement is that weight.
        let single = vec![clean_measurement("2026-01-08", 80.0)];
        assert_eq!(trend_weight_kg(&single, &latest), 80.0);
        assert_eq!(trend_weight_kg(&[], &latest), 80.0);

        // Gaps of weeks only include what falls inside the window.
        let sparse = vec![
            clean_measurement("2025-12-01", 90.0),
            clean_measurement("2026-01-02", 81.0),
        ];
        assert!((trend_weight_kg(&sparse, &latest) - (81.0 + 80.0) / 2.0).abs() < 1e-9);
    }

    #[test]
    fn minors_and_underweight_targets_block_recomposition_deficit() {
        let profile = gain_profile();
        let measurement = clean_measurement("2026-01-01", 112.0);
        let minor_profile = {
            let mut p = profile.clone();
            p.birth_date = "2010-01-01".into();
            p
        };
        let minor = calculate_plan_with_adaptive(
            &minor_profile,
            &measurement,
            "2026-01-01",
            &[],
            &[],
            false,
            Some(GainPhase::Recomposition),
        )
        .unwrap();
        assert_eq!(minor.gain_phase, Some(GainPhase::Recomposition));
        assert!(minor.deficit_blocked);
        assert_eq!(minor.applied_daily_adjustment_kcal, 0.0);
        assert_eq!(minor.weeks_to_target, None);

        let underweight_profile = {
            let mut p = profile.clone();
            p.target_weight_kg = Some(60.0);
            p
        };
        let underweight = calculate_plan_with_adaptive(
            &underweight_profile,
            &measurement,
            "2026-01-01",
            &[],
            &[],
            false,
            Some(GainPhase::Recomposition),
        )
        .unwrap();
        assert_eq!(underweight.gain_phase, Some(GainPhase::Recomposition));
        assert!(underweight.deficit_blocked);
        assert_eq!(underweight.applied_daily_adjustment_kcal, 0.0);
        assert_eq!(underweight.weeks_to_target, None);

        // Maintain is not a deficit and never blocked.
        let maintain = calculate_plan_with_adaptive(
            &minor_profile,
            &clean_measurement("2026-01-01", 76.0),
            "2026-01-01",
            &[],
            &[],
            false,
            Some(GainPhase::Maintain),
        )
        .unwrap();
        assert_eq!(maintain.gain_phase, Some(GainPhase::Maintain));
        assert!(!maintain.deficit_blocked);
    }

    #[test]
    fn lose_goal_never_cuts_for_minors_or_underweight_targets() {
        let mut profile = valid_profile();
        profile.goal = Goal::Lose;
        profile.pace_kg_per_week = 0.5;
        let measurement = clean_measurement("2026-01-01", 80.0);

        profile.birth_date = "2010-01-01".into();
        let minor = calculate_plan(&profile, &measurement, "2026-01-01").unwrap();
        assert!(minor.deficit_blocked);
        assert_eq!(minor.applied_daily_adjustment_kcal, 0.0);

        profile.birth_date = "1996-01-01".into();
        profile.target_weight_kg = Some(55.0);
        let underweight = calculate_plan(&profile, &measurement, "2026-01-01").unwrap();
        assert!(underweight.deficit_blocked);
        assert_eq!(underweight.weeks_to_target, None);
    }

    #[test]
    fn gain_goal_within_cap_has_no_adjustment() {
        let mut profile = valid_profile();
        profile.height_cm = 175.0;
        profile.goal = Goal::Gain;
        profile.pace_kg_per_week = 0.25;
        let plan = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 70.0),
            "2026-01-01",
        )
        .unwrap();

        assert!((plan.tdee_kcal - 2555.5625).abs() < 1e-9);
        assert!((plan.requested_daily_adjustment_kcal - 275.0).abs() < 1e-9);
        assert!((plan.raw_target_kcal - 2830.5625).abs() < 1e-9);
        assert_eq!(plan.target_kcal, 2830.0);
        assert!((plan.applied_daily_adjustment_kcal - 275.0).abs() < 1e-9);
        assert!(!plan.adjusted);
        assert!(!plan.cap_applied);
        assert!(!plan.floor_applied);
        assert!((plan.effective_weekly_pace_kg.unwrap() - 0.25).abs() < 1e-9);
        assert_eq!(plan.weeks_to_target, None);
    }

    #[test]
    fn already_at_or_past_target_gives_zero_weeks() {
        let mut profile = valid_profile();
        profile.goal = Goal::Lose;
        profile.pace_kg_per_week = 0.5;

        profile.target_weight_kg = Some(80.0);
        let at_target = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 80.0),
            "2026-01-01",
        )
        .unwrap();
        assert_eq!(at_target.weeks_to_target, Some(0.0));

        profile.target_weight_kg = Some(85.0);
        let past_target = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 80.0),
            "2026-01-01",
        )
        .unwrap();
        assert_eq!(past_target.weeks_to_target, Some(0.0));

        profile.goal = Goal::Gain;
        profile.target_weight_kg = Some(80.0);
        let gain_at_target = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 80.0),
            "2026-01-01",
        )
        .unwrap();
        assert_eq!(gain_at_target.weeks_to_target, Some(0.0));

        profile.goal = Goal::Maintain;
        profile.target_weight_kg = Some(75.0);
        let maintain_mismatch = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 80.0),
            "2026-01-01",
        )
        .unwrap();
        assert_eq!(maintain_mismatch.weeks_to_target, None);
    }

    #[test]
    fn age_handles_leap_years_and_rejects_invalid_dates() {
        assert_eq!(age_on("2012-02-29", "2026-02-28").unwrap(), 13);
        assert_eq!(age_on("2012-02-29", "2026-03-01").unwrap(), 14);
        assert_eq!(age_on("2000-06-15", "2026-06-14").unwrap(), 25);
        assert_eq!(age_on("2000-06-15", "2026-06-15").unwrap(), 26);
        assert_eq!(age_on("2013-01-01", "2026-01-01").unwrap(), 13);
        assert_eq!(age_on("1926-01-01", "2026-01-01").unwrap(), 100);

        assert!(matches!(
            age_on("2011-02-29", "2026-03-01"),
            Err(PlanError::InvalidCalendarDate(_))
        ));
        assert!(matches!(
            age_on("2012-2-29", "2026-03-01"),
            Err(PlanError::InvalidDate(_))
        ));
        assert!(matches!(
            age_on("2020-01-01", "2026-01-01"),
            Err(PlanError::AgeOutOfRange)
        ));
        assert!(matches!(
            age_on("1920-01-01", "2026-01-01"),
            Err(PlanError::AgeOutOfRange)
        ));
    }

    #[test]
    fn bmi_and_waist_to_height_classify_boundaries() {
        assert!((bmi(80.0, 180.0).unwrap() - 24.691358024691358).abs() < 1e-9);
        assert_eq!(bmi_category(18.49), BmiCategory::Underweight);
        assert_eq!(bmi_category(18.5), BmiCategory::Normal);
        assert_eq!(bmi_category(24.999), BmiCategory::Normal);
        assert_eq!(bmi_category(25.0), BmiCategory::Overweight);
        assert_eq!(bmi_category(29.999), BmiCategory::Overweight);
        assert_eq!(bmi_category(30.0), BmiCategory::Obese);

        assert_eq!(waist_to_height_category(0.50), WaistToHeightCategory::Healthy);
        assert_eq!(waist_to_height_category(0.5001), WaistToHeightCategory::Elevated);
        assert_eq!(waist_to_height_category(0.60), WaistToHeightCategory::Elevated);
        assert_eq!(waist_to_height_category(0.6001), WaistToHeightCategory::High);
        assert!((waist_to_height_ratio(90.0, 180.0).unwrap() - 0.5).abs() < 1e-12);
        assert!(matches!(
            waist_to_height_ratio(39.0, 180.0),
            Err(PlanError::WaistOutOfRange)
        ));
    }

    #[test]
    fn body_fat_us_navy_male_female_and_invalid() {
        let male = body_fat_percent(Sex::Male, 180.0, 38.0, 90.0, None).unwrap();
        assert!((male - 19.811988411785478).abs() < 1e-9);

        let female = body_fat_percent(Sex::Female, 165.0, 32.0, 75.0, Some(100.0)).unwrap();
        assert!((female - 29.930133752743814).abs() < 1e-9);

        assert_eq!(body_fat_percent(Sex::Male, 180.0, 38.0, 38.0, None), None);
        assert_eq!(body_fat_percent(Sex::Male, 180.0, 38.0, 30.0, None), None);
        assert_eq!(body_fat_percent(Sex::Female, 165.0, 32.0, 75.0, None), None);
        assert_eq!(
            body_fat_percent(Sex::Female, 165.0, 40.0, 20.0, Some(15.0)),
            None
        );
        assert_eq!(body_fat_percent(Sex::Male, 0.0, 38.0, 90.0, None), None);
    }

    #[test]
    fn plan_includes_waist_ratio_and_body_fat_when_measurements_present() {
        let mut profile = valid_profile();
        profile.sex = Sex::Female;
        profile.height_cm = 165.0;
        let measurement = Measurement {
            date: "2026-01-01".into(),
            weight_kg: 60.0,
            waist_cm: Some(75.0),
            neck_cm: Some(32.0),
            hip_cm: Some(100.0),
        };
        let plan = calculate_plan(&profile, &measurement, "2026-01-01").unwrap();

        assert!((plan.waist_to_height_ratio.unwrap() - 0.45454545454545453).abs() < 1e-9);
        assert_eq!(plan.waist_to_height_category, Some(WaistToHeightCategory::Healthy));
        assert!((plan.bmi - 22.03856749311295).abs() < 1e-9);
        assert_eq!(plan.bmi_category, BmiCategory::Normal);
        assert!((plan.body_fat_percent.unwrap() - 29.930133752743814).abs() < 1e-9);
    }

    #[test]
    fn progress_summary_computes_trend_and_week_average() {
        let first = Measurement {
            date: "2026-01-01".into(),
            weight_kg: 80.0,
            waist_cm: Some(90.0),
            neck_cm: None,
            hip_cm: None,
        };
        let middle = Measurement {
            date: "2026-01-15".into(),
            weight_kg: 78.0,
            waist_cm: Some(86.0),
            neck_cm: None,
            hip_cm: None,
        };
        let latest = Measurement {
            date: "2026-02-12".into(),
            weight_kg: 75.0,
            waist_cm: Some(83.0),
            neck_cm: None,
            hip_cm: None,
        };
        let summary = summarize_progress(&[latest.clone(), first.clone(), middle])
            .unwrap()
            .unwrap();

        assert_eq!(summary.first_measurement, first);
        assert_eq!(summary.latest_measurement, latest);
        assert_eq!(summary.measurements_count, 3);
        assert_eq!(summary.days_between, 42);
        assert!((summary.weight_change_kg + 5.0).abs() < 1e-9);
        assert!((summary.waist_change_cm.unwrap() + 7.0).abs() < 1e-9);
        assert!((summary.average_weekly_weight_change_kg.unwrap() + 0.8333333333333334).abs() < 1e-9);
        assert_eq!(summary.trend, ProgressTrend::Losing);
    }

    #[test]
    fn progress_summary_handles_single_empty_and_other_trends() {
        let single = clean_measurement("2026-01-01", 80.0);
        assert_eq!(summarize_progress(&[]).unwrap(), None);
        let summary = summarize_progress(std::slice::from_ref(&single))
            .unwrap()
            .unwrap();
        assert_eq!(summary.weight_change_kg, 0.0);
        assert_eq!(summary.waist_change_cm, None);
        assert_eq!(summary.average_weekly_weight_change_kg, None);
        assert_eq!(summary.trend, ProgressTrend::Stable);
        assert_eq!(summary.days_between, 0);

        let one_week_later = clean_measurement("2026-01-08", 81.0);
        let gaining = summarize_progress(&[single.clone(), one_week_later])
            .unwrap()
            .unwrap();
        assert_eq!(gaining.trend, ProgressTrend::Gaining);
        assert!((gaining.average_weekly_weight_change_kg.unwrap() - 1.0).abs() < 1e-9);

        let stable = clean_measurement("2026-01-08", 80.01);
        let steady = summarize_progress(&[single, stable]).unwrap().unwrap();
        assert_eq!(steady.trend, ProgressTrend::Stable);
    }

    #[test]
    fn profile_and_measurement_validation_reject_bad_ranges_and_dates() {
        let mut profile = valid_profile();
        profile.height_cm = 99.0;
        assert_eq!(profile.validate(), Err(PlanError::HeightOutOfRange));
        profile.height_cm = 251.0;
        assert_eq!(profile.validate(), Err(PlanError::HeightOutOfRange));
        profile.height_cm = 180.0;

        profile.birth_date = "2025-02-29".into();
        assert!(matches!(
            profile.validate(),
            Err(PlanError::InvalidCalendarDate(_))
        ));
        profile.birth_date = "1995-13-01".into();
        assert!(matches!(
            profile.validate(),
            Err(PlanError::InvalidCalendarDate(_))
        ));
        profile.birth_date = "1995-5-10".into();
        assert!(matches!(profile.validate(), Err(PlanError::InvalidDate(_))));
        profile.birth_date = "1996-01-01".into();

        profile.goal = Goal::Lose;
        profile.pace_kg_per_week = 0.0;
        assert_eq!(profile.validate(), Err(PlanError::PaceOutOfRange));
        profile.pace_kg_per_week = 1.01;
        assert_eq!(profile.validate(), Err(PlanError::PaceOutOfRange));
        profile.pace_kg_per_week = -0.5;
        assert_eq!(profile.validate(), Err(PlanError::PaceOutOfRange));
        profile.pace_kg_per_week = f64::NAN;
        assert_eq!(profile.validate(), Err(PlanError::PaceOutOfRange));

        profile.pace_kg_per_week = 0.5;
        profile.target_weight_kg = Some(20.0);
        assert_eq!(profile.validate(), Err(PlanError::TargetWeightOutOfRange));
        profile.target_weight_kg = Some(400.0);
        assert_eq!(profile.validate(), Err(PlanError::TargetWeightOutOfRange));
        profile.target_weight_kg = None;

        profile.goal = Goal::Maintain;
        profile.pace_kg_per_week = 0.0;
        assert!(profile.validate().is_ok());
        profile.pace_kg_per_week = 2.0;
        assert!(profile.validate().is_ok());

        let mut measurement = clean_measurement("2026-01-01", 80.0);
        measurement.weight_kg = 29.0;
        assert_eq!(measurement.validate(), Err(PlanError::WeightOutOfRange));
        measurement.weight_kg = 351.0;
        assert_eq!(measurement.validate(), Err(PlanError::WeightOutOfRange));
        measurement.weight_kg = 80.0;

        measurement.waist_cm = Some(39.0);
        assert_eq!(measurement.validate(), Err(PlanError::WaistOutOfRange));
        measurement.waist_cm = Some(251.0);
        assert_eq!(measurement.validate(), Err(PlanError::WaistOutOfRange));
        measurement.waist_cm = Some(90.0);

        measurement.neck_cm = Some(19.5);
        assert_eq!(measurement.validate(), Err(PlanError::NeckOutOfRange));
        measurement.neck_cm = Some(101.0);
        assert_eq!(measurement.validate(), Err(PlanError::NeckOutOfRange));
        measurement.neck_cm = Some(38.0);

        measurement.hip_cm = Some(49.0);
        assert_eq!(measurement.validate(), Err(PlanError::HipOutOfRange));
        measurement.hip_cm = Some(251.0);
        assert_eq!(measurement.validate(), Err(PlanError::HipOutOfRange));
        measurement.hip_cm = Some(100.0);

        measurement.date = "2026-02-30".into();
        assert!(matches!(
            measurement.validate(),
            Err(PlanError::InvalidCalendarDate(_))
        ));
        measurement.date = "2026-02-29".into();
        assert!(matches!(
            measurement.validate(),
            Err(PlanError::InvalidCalendarDate(_))
        ));
    }

    #[test]
    fn calculate_plan_rejects_age_and_measurement_out_of_range() {
        let mut profile = valid_profile();
        profile.birth_date = "2020-01-01".into();
        assert_eq!(
            calculate_plan(
                &profile,
                &clean_measurement("2026-01-01", 80.0),
                "2026-01-01"
            ),
            Err(PlanError::AgeOutOfRange)
        );

        profile.birth_date = "1996-01-01".into();
        assert_eq!(
            calculate_plan(
                &profile,
                &clean_measurement("2026-01-01", 29.0),
                "2026-01-01"
            ),
            Err(PlanError::WeightOutOfRange)
        );

        assert!(matches!(
            calculate_plan(
                &profile,
                &clean_measurement("2026-01-01", 80.0),
                "2026-13-01"
            ),
            Err(PlanError::InvalidCalendarDate(_))
        ));
    }

    #[test]
    fn serde_uses_documented_lowercase_and_snake_case_shapes() {
        assert_eq!(serde_json::to_string(&Sex::Female).unwrap(), "\"female\"");
        assert_eq!(
            serde_json::to_string(&ActivityLevel::VeryActive).unwrap(),
            "\"very_active\""
        );
        assert_eq!(serde_json::to_string(&Goal::Lose).unwrap(), "\"lose\"");
        assert_eq!(
            serde_json::to_string(&BmiCategory::Underweight).unwrap(),
            "\"underweight\""
        );
        assert_eq!(
            serde_json::to_string(&WaistToHeightCategory::Elevated).unwrap(),
            "\"elevated\""
        );
        assert_eq!(
            serde_json::to_string(&ProgressTrend::Losing).unwrap(),
            "\"losing\""
        );

        let profile = valid_profile();
        let value = serde_json::to_value(&profile).unwrap();
        assert_eq!(value["sex"], "male");
        assert_eq!(value["birth_date"], "1996-01-01");
        assert_eq!(value["activity_level"], "moderate");
        assert_eq!(value["goal"], "maintain");

        let minimal_profile: Profile = serde_json::from_str(
            r#"{"sex":"female","birth_date":"1995-05-10","height_cm":165.0,"activity_level":"light","goal":"maintain"}"#,
        )
        .unwrap();
        assert_eq!(minimal_profile.pace_kg_per_week, 0.0);
        assert_eq!(minimal_profile.target_weight_kg, None);

        let measurement: Measurement = serde_json::from_str(
            r#"{"date":"2026-01-01","weight_kg":70.0}"#,
        )
        .unwrap();
        assert_eq!(measurement.waist_cm, None);
        assert_eq!(measurement.neck_cm, None);
        assert_eq!(measurement.hip_cm, None);

        assert!(serde_json::from_str::<Profile>(
            r#"{"sex":"female","birth_date":"1995-05-10","height_cm":165.0,"activity_level":"light","goal":"maintain","extra":1}"#
        )
        .is_err());
    }

    fn jan(day: u32) -> String {
        format!("2026-01-{day:02}")
    }

    fn daily_intakes(days: &[u32], kcal: f64) -> Vec<DailyIntake> {
        days.iter()
            .map(|day| DailyIntake {
                date: jan(*day),
                kcal,
            })
            .collect()
    }

    fn adaptive_measurements() -> Vec<Measurement> {
        vec![
            clean_measurement(&jan(1), 80.0),
            clean_measurement(&jan(15), 79.0),
            clean_measurement(&jan(28), 78.0),
        ]
    }

    #[test]
    fn adaptive_tdee_returns_formula_without_enough_data() {
        let today = jan(28);
        let none = adaptive_tdee(2500.0, &[], &[], &today);
        assert_eq!(
            none,
            AdaptiveTdee {
                tdee_kcal: 2500.0,
                observed_kcal: None,
                confidence: 0.0,
                days_used: 0,
            }
        );

        // Two distinct weigh-ins are not enough even with plenty of intake days.
        let two_weigh_ins = vec![
            clean_measurement(&jan(1), 80.0),
            clean_measurement(&jan(28), 78.0),
        ];
        let all_intake = daily_intakes(&(1..=28).collect::<Vec<_>>(), 2000.0);
        assert_eq!(
            adaptive_tdee(2500.0, &two_weigh_ins, &all_intake, &today).observed_kcal,
            None
        );

        // Nine valid intake days are one short of the minimum.
        let nine = daily_intakes(&(19..=27).collect::<Vec<_>>(), 2000.0);
        assert_eq!(
            adaptive_tdee(2500.0, &adaptive_measurements(), &nine, &today).observed_kcal,
            None
        );

        // Invalid formula or date never panics and falls back.
        assert_eq!(
            adaptive_tdee(f64::NAN, &adaptive_measurements(), &all_intake, &today).observed_kcal,
            None
        );
        assert_eq!(
            adaptive_tdee(2500.0, &adaptive_measurements(), &all_intake, "2026-02-30").observed_kcal,
            None
        );
    }

    #[test]
    fn adaptive_tdee_exact_minimum_data_matches_hand_computed_regression() {
        let today = jan(28);
        let weights = adaptive_measurements();
        let intake = daily_intakes(&(19..=28).collect::<Vec<_>>(), 2000.0);
        let result = adaptive_tdee(2500.0, &weights, &intake, &today);

        // Hand-computed slope from x = 0, 14, 27 and y = 80, 79, 78:
        // mean x = 41/3, mean y = 79, cov = -27, var = 3282/9, slope = -243/3282 kg/day.
        let slope = -243.0 / 3282.0;
        let observed = 2000.0 - slope * 7700.0;
        // valid = 10 of 28 days, coverage = 10/28.
        let confidence = (10.0 / 28.0) * (10.0 / 28.0);
        let tdee = 2500.0 + 0.85 * confidence * (observed - 2500.0);

        assert_eq!(result.days_used, 28);
        assert!((result.observed_kcal.unwrap() - observed).abs() < 1e-9);
        assert!((result.confidence - confidence).abs() < 1e-12);
        assert!((result.tdee_kcal - tdee).abs() < 1e-9);
    }

    #[test]
    fn adaptive_tdee_regression_matches_simple_hand_computed_slope() {
        let today = jan(28);
        // x = 0, 10, 20; y = 80, 79, 77 -> slope = -30 / 200 = -0.15 kg/day.
        let weights = vec![
            clean_measurement(&jan(1), 80.0),
            clean_measurement(&jan(11), 79.0),
            clean_measurement(&jan(21), 77.0),
        ];
        let intake = daily_intakes(&(19..=28).collect::<Vec<_>>(), 2200.0);
        let result = adaptive_tdee(3000.0, &weights, &intake, &today);
        let observed = 2200.0 - (-0.15) * 7700.0;
        assert_eq!(observed, 3355.0);
        assert!((result.observed_kcal.unwrap() - observed).abs() < 1e-9);
        assert_eq!(result.days_used, 28);
        let confidence = (10.0 / 28.0) * (10.0 / 28.0);
        assert!((result.confidence - confidence).abs() < 1e-12);
        assert!(
            (result.tdee_kcal - (3000.0 + 0.85 * confidence * (observed - 3000.0))).abs()
                < 1e-9
        );
    }

    #[test]
    fn adaptive_tdee_clamps_observed_at_both_bounds() {
        let today = jan(28);
        let intake = daily_intakes(&(19..=28).collect::<Vec<_>>(), 2000.0);

        // Gaining weight while "losing": raw observed falls below 0.7 x formula.
        let gaining = vec![
            clean_measurement(&jan(1), 80.0),
            clean_measurement(&jan(15), 81.0),
            clean_measurement(&jan(28), 82.0),
        ];
        let low = adaptive_tdee(2500.0, &gaining, &intake, &today);
        assert_eq!(low.observed_kcal, Some(1750.0));
        assert!(low.tdee_kcal >= 1750.0 && low.tdee_kcal <= 2500.0);

        // Very high intake and weight loss: raw observed exceeds 1.3 x formula.
        let high_intake = daily_intakes(&(19..=28).collect::<Vec<_>>(), 6000.0);
        let losing = vec![
            clean_measurement(&jan(1), 82.0),
            clean_measurement(&jan(15), 81.0),
            clean_measurement(&jan(28), 80.0),
        ];
        let high = adaptive_tdee(2500.0, &losing, &high_intake, &today);
        assert_eq!(high.observed_kcal, Some(3250.0));
        assert!(high.tdee_kcal >= 2500.0 && high.tdee_kcal <= 3250.0);
    }

    #[test]
    fn adaptive_tdee_survives_noisy_weights_outlier_and_water_spike() {
        let today = jan(28);
        let intake = daily_intakes(&(19..=28).collect::<Vec<_>>(), 2000.0);

        // Noisy daily weights around a slow downward trend.
        let noisy = vec![
            clean_measurement(&jan(1), 80.4),
            clean_measurement(&jan(5), 79.6),
            clean_measurement(&jan(10), 80.1),
            clean_measurement(&jan(15), 78.9),
            clean_measurement(&jan(21), 79.3),
            clean_measurement(&jan(28), 78.2),
        ];
        let noisy_result = adaptive_tdee(2500.0, &noisy, &intake, &today);
        let observed = noisy_result.observed_kcal.unwrap();
        assert!(observed.is_finite());
        assert!((1750.0..=3250.0).contains(&observed));

        // One crazy outlier weigh-in must stay bounded, never blow up.
        let outlier = vec![
            clean_measurement(&jan(1), 80.0),
            clean_measurement(&jan(15), 79.0),
            clean_measurement(&jan(28), 110.0),
        ];
        let outlier_result = adaptive_tdee(2500.0, &outlier, &intake, &today);
        let outlier_observed = outlier_result.observed_kcal.unwrap();
        assert!(outlier_observed.is_finite());
        assert!((1750.0..=3250.0).contains(&outlier_observed));

        // Water-weight spike (+1.5 kg for one day) stays bounded too.
        let spike = vec![
            clean_measurement(&jan(1), 80.0),
            clean_measurement(&jan(14), 81.5),
            clean_measurement(&jan(15), 79.0),
            clean_measurement(&jan(28), 78.0),
        ];
        let spike_result = adaptive_tdee(2500.0, &spike, &intake, &today);
        let spike_observed = spike_result.observed_kcal.unwrap();
        assert!(spike_observed.is_finite());
        assert!((1750.0..=3250.0).contains(&spike_observed));

        // Gaining weight while the goal is losing still yields a bounded, positive TDEE.
        let gaining = vec![
            clean_measurement(&jan(1), 80.0),
            clean_measurement(&jan(15), 81.0),
            clean_measurement(&jan(28), 82.5),
        ];
        let gain_result = adaptive_tdee(2500.0, &gaining, &intake, &today);
        assert_eq!(gain_result.observed_kcal, Some(1750.0));
        assert!(gain_result.tdee_kcal > 1750.0);
    }

    #[test]
    fn adaptive_tdee_handles_gaps_zero_days_and_ultra_high_intake() {
        let today = jan(28);
        let weights = adaptive_measurements();
        // Ten valid days with gaps: still meets the minimum and uses the full 28-day window.
        let gapped = daily_intakes(&[1, 2, 3, 6, 9, 12, 15, 18, 21, 24], 2000.0);
        let gapped_result = adaptive_tdee(2500.0, &weights, &gapped, &today);
        assert!(gapped_result.observed_kcal.is_some());
        assert_eq!(gapped_result.days_used, 28);

        // A zero-kcal day does not count as valid intake and does not dilute the mean.
        let contiguous = daily_intakes(&(19..=28).collect::<Vec<_>>(), 2000.0);
        let baseline = adaptive_tdee(2500.0, &weights, &contiguous, &today);
        let mut with_zero = contiguous.clone();
        with_zero.push(DailyIntake {
            date: jan(15),
            kcal: 0.0,
        });
        let zero_result = adaptive_tdee(2500.0, &weights, &with_zero, &today);
        assert_eq!(zero_result.observed_kcal, baseline.observed_kcal);
        assert_eq!(zero_result.confidence, baseline.confidence);
        assert_eq!(zero_result.days_used, baseline.days_used);

        // An ultra-high logged day is included, bounded by the upper clamp.
        let mut with_binge = contiguous.clone();
        with_binge.push(DailyIntake {
            date: jan(15),
            kcal: 6000.0,
        });
        let binge_result = adaptive_tdee(2500.0, &weights, &with_binge, &today);
        let binge_observed = binge_result.observed_kcal.unwrap();
        assert!(binge_observed > baseline.observed_kcal.unwrap());
        assert!(binge_observed <= 3250.0);
        assert!(binge_result.confidence > baseline.confidence);

        // Nine scattered days are still insufficient.
        let nine_gapped = daily_intakes(&[1, 2, 3, 6, 9, 12, 15, 18, 21], 2000.0);
        assert_eq!(
            adaptive_tdee(2500.0, &weights, &nine_gapped, &today).observed_kcal,
            None
        );
    }

    #[test]
    fn adaptive_tdee_handles_unsorted_duplicates_and_same_day_weigh_ins() {
        let today = jan(28);
        let weights = adaptive_measurements();
        let intake = daily_intakes(&(19..=28).collect::<Vec<_>>(), 2000.0);
        let sorted = adaptive_tdee(2500.0, &weights, &intake, &today);

        let mut unsorted_weights = weights.clone();
        unsorted_weights.reverse();
        let mut unsorted_intake = intake.clone();
        unsorted_intake.reverse();
        assert_eq!(
            adaptive_tdee(2500.0, &unsorted_weights, &unsorted_intake, &today),
            sorted
        );

        // Same-day multiple weigh-ins are averaged per date.
        let mut same_day = weights.clone();
        same_day.push(clean_measurement(&jan(1), 82.0));
        let explicit = vec![
            clean_measurement(&jan(1), 81.0),
            clean_measurement(&jan(15), 79.0),
            clean_measurement(&jan(28), 78.0),
        ];
        assert_eq!(
            adaptive_tdee(2500.0, &same_day, &intake, &today),
            adaptive_tdee(2500.0, &explicit, &intake, &today)
        );

        // Duplicate intake rows for the same date sum to the daily total.
        let mut duplicate_intake = intake.clone();
        let mut split_first = daily_intakes(&[19], 1000.0);
        split_first.extend(daily_intakes(&[19], 1000.0));
        duplicate_intake.retain(|entry| entry.date != jan(19));
        duplicate_intake.extend(split_first);
        assert_eq!(
            adaptive_tdee(2500.0, &weights, &duplicate_intake, &today),
            sorted
        );

        // Three weigh-ins on the same day are not three distinct weigh-ins.
        let all_same_day = vec![
            clean_measurement(&jan(15), 79.0),
            clean_measurement(&jan(15), 79.2),
            clean_measurement(&jan(15), 78.8),
        ];
        assert_eq!(
            adaptive_tdee(2500.0, &all_same_day, &intake, &today).observed_kcal,
            None
        );
    }

    #[test]
    fn adaptive_plan_equals_formula_plan_when_off_or_insufficient() {
        let mut profile = valid_profile();
        profile.goal = Goal::Lose;
        profile.pace_kg_per_week = 0.5;
        let today = jan(28);
        let latest = clean_measurement(&today, 78.0);
        let weights = adaptive_measurements();
        let intake = daily_intakes(&(19..=28).collect::<Vec<_>>(), 2000.0);
        let baseline = calculate_plan(&profile, &latest, &today).unwrap();

        // Adaptive enabled with enough data actually changes the plan.
        let adaptive =
            calculate_plan_with_adaptive(&profile, &latest, &today, &weights, &intake, true, None)
                .unwrap();
        assert_ne!(adaptive.tdee_kcal, baseline.tdee_kcal);
        assert_eq!(adaptive.tdee_formula, baseline.tdee_kcal);
        assert!(adaptive.tdee_observed.is_some());
        assert!(adaptive.adaptive_confidence > 0.0);
        assert_eq!(adaptive.adaptive_days, 28);
        assert_ne!(adaptive.target_kcal, baseline.target_kcal);

        // Switch off is field-by-field identical to the old calculate_plan output.
        let off =
            calculate_plan_with_adaptive(&profile, &latest, &today, &weights, &intake, false, None)
                .unwrap();
        assert_eq!(off, baseline);
        assert_eq!(off.tdee_observed, None);
        assert_eq!(off.adaptive_confidence, 0.0);
        assert_eq!(off.adaptive_days, 0);

        // Insufficient data with the switch on is also field-by-field identical.
        let insufficient =
            calculate_plan_with_adaptive(&profile, &latest, &today, &weights, &[], true, None).unwrap();
        assert_eq!(insufficient, baseline);
    }

    #[test]
    fn lose_goal_caps_deficit_at_one_percent_body_weight_per_week() {
        let mut profile = valid_profile();
        profile.sex = Sex::Female;
        profile.birth_date = "2006-01-01".into();
        profile.height_cm = 150.0;
        profile.activity_level = ActivityLevel::VeryActive;
        profile.goal = Goal::Lose;
        profile.pace_kg_per_week = 1.0;
        let today = "2026-01-01";
        let measurement = clean_measurement(today, 40.0);
        let plan = calculate_plan(&profile, &measurement, today).unwrap();

        // BMR = 1076.5, TDEE = 2045.35; 25% = 511.3375 > 1% body weight = 440 kcal/day.
        assert!((plan.tdee_kcal - 2045.35).abs() < 1e-9);
        assert!((plan.requested_daily_adjustment_kcal - 1100.0).abs() < 1e-9);
        assert!((plan.applied_daily_adjustment_kcal + 440.0).abs() < 1e-9);
        assert_eq!(plan.target_kcal, 1610.0);
        assert!(plan.adjusted);
        assert!(plan.cap_applied);
        assert!(!plan.floor_applied);
        assert!((plan.effective_weekly_pace_kg.unwrap() - 0.4).abs() < 1e-9);
    }

    #[test]
    fn old_plan_json_without_adaptive_fields_still_deserializes() {
        let plan = calculate_plan(
            &valid_profile(),
            &clean_measurement("2026-01-01", 80.0),
            "2026-01-01",
        )
        .unwrap();
        let mut value = serde_json::to_value(&plan).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("tdee_formula");
        object.remove("tdee_observed");
        object.remove("adaptive_confidence");
        object.remove("adaptive_days");
        let old: PersonalPlan = serde_json::from_value(value).unwrap();
        assert_eq!(old.tdee_formula, 0.0);
        assert_eq!(old.tdee_observed, None);
        assert_eq!(old.adaptive_confidence, 0.0);
        assert_eq!(old.adaptive_days, 0);
        assert_eq!(old.target_kcal, plan.target_kcal);
        assert_eq!(old.tdee_kcal, plan.tdee_kcal);
    }

    #[test]
    fn macro_ranges_match_control_case_and_ranges() {
        let macro_plan = build_macro_plan(30, 90.0, None, 2710.0);
        assert_eq!(macro_plan.protein_reference_kg, 90.0);
        assert!(!macro_plan.protein_reference_is_target);
        assert_eq!(macro_plan.ranges.protein.goal_g, 162.0);
        assert_eq!(macro_plan.ranges.protein.max_g, 216.0);
        assert_eq!(macro_plan.ranges.fat.min_g, 60.0);
        assert_eq!(macro_plan.ranges.fat.goal_g, 75.0);
        assert_eq!(macro_plan.ranges.fat.max_g, 105.0);
        assert_eq!(macro_plan.ranges.carbs.min_g, 312.0);
        assert_eq!(macro_plan.ranges.carbs.goal_g, 347.0);
        assert_eq!(macro_plan.ranges.carbs.max_g, 382.0);

        // R = min(latest weight, target weight).
        let with_target = build_macro_plan(30, 95.0, Some(90.0), 2710.0);
        assert_eq!(with_target.protein_reference_kg, 90.0);
        assert!(with_target.protein_reference_is_target);
        let heavier_target = build_macro_plan(30, 82.5, Some(95.0), 2710.0);
        assert_eq!(heavier_target.protein_reference_kg, 82.5);
        assert!(!heavier_target.protein_reference_is_target);
    }

    #[test]
    fn macro_statuses_cover_the_spec_cases() {
        let ranges = build_macro_plan(30, 90.0, None, 2710.0).ranges;
        let normal = macro_statuses(&ranges, 100.0, 50.0, 420.0);
        assert_eq!(normal.protein, "faltan 62 g");
        assert_eq!(normal.fat, "faltan 10 g");
        assert_eq!(normal.carbs, "38 g sobre tu rango");

        let over = macro_statuses(&ranges, 165.0, 105.0, 380.0);
        assert_eq!(over.protein, "meta cumplida");
        assert_eq!(over.fat, "en tu rango");
        assert_eq!(over.carbs, "en tu rango");
    }

    #[test]
    fn macro_status_boundaries_check_one_gram_either_side() {
        let ranges = build_macro_plan(30, 90.0, None, 2710.0).ranges;

        // Protein: goal 162, reference 216. At the reference still "meta cumplida".
        let protein_cases = [
            (161.0, "faltan 1 g"),
            (162.0, "meta cumplida"),
            (163.0, "meta cumplida"),
            (215.0, "meta cumplida"),
            (216.0, "meta cumplida"),
            (217.0, "1 g sobre la referencia"),
        ];
        for (grams, expected) in protein_cases {
            assert_eq!(macro_statuses(&ranges, grams, 0.0, 0.0).protein, expected, "protein {grams}");
        }

        // Fat: min 60, goal 75, max 105.
        let fat_cases = [
            (59.0, "faltan 1 g"),
            (60.0, "quedan 15 g"),
            (61.0, "quedan 14 g"),
            (74.0, "quedan 1 g"),
            (75.0, "en tu rango"),
            (76.0, "en tu rango"),
            (104.0, "en tu rango"),
            (105.0, "en tu rango"),
            (106.0, "1 g sobre tu rango"),
        ];
        for (grams, expected) in fat_cases {
            assert_eq!(macro_statuses(&ranges, 0.0, grams, 0.0).fat, expected, "fat {grams}");
        }

        // Carbs: start 312, goal 347, end 382.
        let carbs_cases = [
            (310.0, "quedan 37 g"),
            (311.0, "quedan 36 g"),
            (312.0, "en tu rango"),
            (313.0, "en tu rango"),
            (347.0, "en tu rango"),
            (381.0, "en tu rango"),
            (382.0, "en tu rango"),
            (383.0, "1 g sobre tu rango"),
        ];
        for (grams, expected) in carbs_cases {
            assert_eq!(macro_statuses(&ranges, 0.0, 0.0, grams).carbs, expected, "carbs {grams}");
        }
    }

    #[test]
    fn macro_status_rounds_consumed_grams_before_comparing() {
        let ranges = build_macro_plan(30, 90.0, None, 2710.0).ranges;
        // 161.6 rounds to 162: meta cumplida, not "faltan 1 g".
        assert_eq!(macro_statuses(&ranges, 161.6, 0.0, 0.0).protein, "meta cumplida");
        assert_eq!(macro_statuses(&ranges, 161.4, 0.0, 0.0).protein, "faltan 1 g");
        assert_eq!(macro_statuses(&ranges, 216.4, 0.0, 0.0).protein, "meta cumplida");
        assert_eq!(macro_statuses(&ranges, 216.6, 0.0, 0.0).protein, "1 g sobre la referencia");

        assert_eq!(macro_statuses(&ranges, 0.0, 59.6, 0.0).fat, "quedan 15 g");
        assert_eq!(macro_statuses(&ranges, 0.0, 74.6, 0.0).fat, "en tu rango");
        assert_eq!(macro_statuses(&ranges, 0.0, 105.4, 0.0).fat, "en tu rango");
        assert_eq!(macro_statuses(&ranges, 0.0, 105.6, 0.0).fat, "1 g sobre tu rango");

        assert_eq!(macro_statuses(&ranges, 0.0, 0.0, 311.4).carbs, "quedan 36 g");
        assert_eq!(macro_statuses(&ranges, 0.0, 0.0, 382.4).carbs, "en tu rango");
        assert_eq!(macro_statuses(&ranges, 0.0, 0.0, 382.6).carbs, "1 g sobre tu rango");
    }

    #[test]
    fn minors_fat_minimum_is_twenty_five_percent_and_still_reads_well() {
        let minor = build_macro_plan(17, 90.0, None, 2710.0).ranges;
        assert_eq!(minor.fat.min_g, 75.0);
        assert_eq!(minor.fat.goal_g, 75.0);
        assert_eq!(minor.fat.max_g, 105.0);
        assert_eq!(macro_statuses(&minor, 0.0, 50.0, 0.0).fat, "faltan 25 g");
        assert_eq!(macro_statuses(&minor, 0.0, 74.0, 0.0).fat, "faltan 1 g");
        assert_eq!(macro_statuses(&minor, 0.0, 75.0, 0.0).fat, "en tu rango");
        assert_eq!(macro_statuses(&minor, 0.0, 105.0, 0.0).fat, "en tu rango");
        assert_eq!(macro_statuses(&minor, 0.0, 106.0, 0.0).fat, "1 g sobre tu rango");

        let adult = build_macro_plan(18, 90.0, None, 2710.0).ranges;
        assert_eq!(adult.fat.min_g, 60.0);
        assert_eq!(adult.fat.goal_g, 75.0);
    }

    #[test]
    fn macro_status_does_not_change_with_calories() {
        let ranges = build_macro_plan(30, 90.0, None, 2710.0).ranges;
        let low_calorie = crate::domain::Nutrients {
            kcal: 2530.0,
            protein_g: 165.0,
            carbs_g: 380.0,
            fat_g: 105.0,
        };
        let high_calorie = crate::domain::Nutrients {
            kcal: 9999.0,
            ..low_calorie
        };
        let from_low = macro_statuses(
            &ranges,
            low_calorie.protein_g,
            low_calorie.fat_g,
            low_calorie.carbs_g,
        );
        let from_high = macro_statuses(
            &ranges,
            high_calorie.protein_g,
            high_calorie.fat_g,
            high_calorie.carbs_g,
        );
        assert_eq!(from_low, from_high);
        assert_eq!(from_low.protein, "meta cumplida");
        assert_eq!(from_low.fat, "en tu rango");
        assert_eq!(from_low.carbs, "en tu rango");
    }

    #[test]
    fn macro_rules_handle_zero_missing_and_non_finite_inputs() {
        let zero = build_macro_plan(30, 0.0, Some(0.0), 0.0);
        assert_eq!(zero.protein_reference_kg, 0.0);
        assert_eq!(zero.ranges.protein.goal_g, 0.0);
        assert_eq!(zero.ranges.fat.goal_g, 0.0);
        assert_eq!(zero.ranges.carbs.goal_g, 0.0);
        let statuses = macro_statuses(&zero.ranges, 0.0, 0.0, 0.0);
        assert!(!statuses.protein.is_empty());
        assert!(!statuses.fat.is_empty());
        assert!(!statuses.carbs.is_empty());

        let hostile = build_macro_plan(30, f64::NAN, Some(f64::INFINITY), f64::INFINITY);
        for value in [
            hostile.protein_reference_kg,
            hostile.ranges.protein.min_g,
            hostile.ranges.protein.goal_g,
            hostile.ranges.protein.max_g,
            hostile.ranges.fat.min_g,
            hostile.ranges.fat.goal_g,
            hostile.ranges.fat.max_g,
            hostile.ranges.carbs.min_g,
            hostile.ranges.carbs.goal_g,
            hostile.ranges.carbs.max_g,
        ] {
            assert!(value.is_finite() && value >= 0.0, "{value}");
        }
        let negative = build_macro_plan(30, -5.0, Some(-2.0), -100.0);
        assert_eq!(negative.ranges.protein.max_g, 0.0);
        assert_eq!(negative.ranges.fat.max_g, 0.0);
        assert_eq!(negative.ranges.carbs.max_g, 0.0);
        let hostile_status = macro_statuses(&hostile.ranges, f64::NAN, f64::NAN, f64::NAN);
        assert!(!hostile_status.protein.is_empty());
    }

    #[test]
    fn calculate_plan_keeps_previous_macro_targets() {
        let mut profile = valid_profile();
        profile.goal = Goal::Lose;
        profile.pace_kg_per_week = 0.5;
        profile.target_weight_kg = Some(75.0);
        let plan = calculate_plan(
            &profile,
            &clean_measurement("2026-01-01", 82.5),
            "2026-01-01",
        )
        .unwrap();
        let reference_kg = 75.0_f64.min(82.5);
        let protein_g = (1.8 * reference_kg).round();
        let fat_g = (0.25 * plan.target_kcal / 9.0).round();
        let carbs_g = ((plan.target_kcal - protein_g * 4.0 - fat_g * 9.0) / 4.0)
            .round()
            .max(0.0);
        assert_eq!(plan.protein_g, protein_g);
        assert_eq!(plan.fat_g, fat_g);
        assert_eq!(plan.carbs_g, carbs_g);
        assert_eq!(plan.protein_reference_kg, reference_kg);
        assert_eq!(plan.macro_ranges.protein.goal_g, protein_g);
        assert_eq!(plan.macro_ranges.fat.goal_g, fat_g);
        assert_eq!(plan.macro_ranges.carbs.goal_g, carbs_g);
    }

    #[test]
    fn old_plan_json_without_macro_ranges_still_deserializes() {
        let plan = calculate_plan(
            &valid_profile(),
            &clean_measurement("2026-01-01", 80.0),
            "2026-01-01",
        )
        .unwrap();
        let mut value = serde_json::to_value(&plan).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("protein_reference_kg");
        object.remove("protein_reference_is_target");
        object.remove("macro_ranges");
        let old: PersonalPlan = serde_json::from_value(value).unwrap();
        assert_eq!(old.protein_reference_kg, 0.0);
        assert!(!old.protein_reference_is_target);
        assert_eq!(old.macro_ranges, MacroRanges::default());
        assert_eq!(old.protein_g, plan.protein_g);
    }
}
