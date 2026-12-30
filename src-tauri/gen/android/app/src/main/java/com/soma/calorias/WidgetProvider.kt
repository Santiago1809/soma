package com.soma.calorias

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Build
import android.os.Bundle
import android.os.FileObserver
import android.os.Handler
import android.os.Looper
import android.util.SizeF
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.widget.RemoteViews
import androidx.annotation.RequiresApi
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Locale
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.roundToLong
import kotlin.math.sin

/** Layout variant chosen by [WidgetLayoutPlanner]. */
enum class WidgetVariant {
    /** 2x1: remaining figure + kcal unit. */
    COMPACT,
    /** 2x2: short label, + button, remaining figure + kcal unit. */
    TALL,
    /** 4x1: remaining figure + kcal unit, short label, + button. */
    WIDE,
    /** Medium (default 4x2): label above semicircular calorie gauge + optional + button. */
    FULL,
    /** Large (4x3+): label above calorie gauge + three macro bars + optional + button. */
    FULL_BAR,
}

/** How each macro header row arranges name, grams and status text. */
enum class MacroRowLayout {
    /** Name + grams on the left, status text on the right, all on one line. */
    INLINE_STATUS,
    /** Name + grams on the first line, status text on its own line below. */
    STACKED_STATUS,
    /** Macro bars do not fit cleanly; show the gauge without bars. */
    HIDDEN,
}

/** Result of the single pure layout decision. */
data class WidgetPlan(
    val variant: WidgetVariant,
    val showLabel: Boolean,
    val showAdd: Boolean,
    val showUnit: Boolean,
    val showMacros: Boolean,
    val macroRowLayout: MacroRowLayout,
    val macroNameSp: Float,
    val macroStatusSp: Float,
    val balanceTextSizeSp: Float,
    val gaugeWidthDp: Float,
    val gaugeHeightDp: Float,
    val barWidthDp: Float,
    val barHeightDp: Float,
    val estimatedWidthDp: Float,
    val estimatedHeightDp: Float,
)

/** Pixel dimensions of one rendered bitmap. */
data class BitmapSizePx(
    val widthPx: Int,
    val heightPx: Int,
) {
    val bytesArgb8888: Long get() = widthPx.toLong() * heightPx.toLong() * 4L
}

/** Pure fractions for drawing the semicircular calorie gauge (S52(c): 0..1.25 * goal). */
data class GaugeGeometry(
    val fillFraction: Float,
    val goalFraction: Float,
    val overZoneStartFraction: Float,
    val overGoal: Boolean,
    val figureFontUnits: Float,
)

/** Pure fractions for drawing one macro bar (S52(c): 0..1.15 * limit). */
data class MacroBarGeometry(
    val fillFraction: Float,
    val zoneStartFraction: Float,
    val zoneEndFraction: Float,
    val goalFraction: Float,
    val limitFraction: Float,
)

/**
 * Pure S52 math for gauge/bar fractions, figure sizing inside the arc and
 * bounded bitmap pixel dimensions. No Android dependencies.
 */
object WidgetChartMath {
    const val GAUGE_SCALE_FACTOR = 1.25
    const val BAR_SCALE_FACTOR = 1.15
    const val GAUGE_VIEWBOX_WIDTH = 200f
    const val GAUGE_VIEWBOX_HEIGHT = 106f
    const val GAUGE_ASPECT = GAUGE_VIEWBOX_WIDTH / GAUGE_VIEWBOX_HEIGHT

    // Caps cover a full-width widget at 520 dpi without upscaling, so the figure stays sharp.
    const val MAX_GAUGE_WIDTH_PX = 840
    const val MAX_GAUGE_HEIGHT_PX = 446
    const val MAX_BAR_WIDTH_PX = 1280
    const val MAX_BAR_HEIGHT_PX = 40

    /**
     * Launchers normally report two to four sizes. Above that, bitmaps are drawn at a lower
     * density so the whole size map stays well below the system's RemoteViews memory limit.
     */
    const val MAX_FULL_DENSITY_SIZES = 4
    const val REDUCED_BITMAP_DENSITY = 1.5f
    const val MIN_BITMAP_PX = 8

    fun gaugeFillFraction(consumedKcal: Double, goalKcal: Double): Float {
        if (!goalKcal.isFinite() || goalKcal <= 0.0) return 0f
        val scale = goalKcal * GAUGE_SCALE_FACTOR
        if (!scale.isFinite() || scale <= 0.0) return 0f
        val consumed = if (consumedKcal.isFinite() && consumedKcal > 0.0) consumedKcal else 0.0
        val ratio = consumed / scale
        if (!ratio.isFinite()) return 0f
        return ratio.coerceIn(0.0, 1.0).toFloat()
    }

    fun gaugeGoalFraction(goalKcal: Double): Float {
        if (!goalKcal.isFinite() || goalKcal <= 0.0) return 0f
        return (1.0 / GAUGE_SCALE_FACTOR).toFloat()
    }

    /** Font size in the 200x106 gauge coordinate system so long figures never touch the arc. */
    fun gaugeFigureUnits(figure: String): Float {
        val len = max(5, figure.length)
        return 30f * 5f / len.toFloat()
    }

    fun gaugeGeometry(
        consumedKcal: Double,
        goalKcal: Double,
        remainingKcal: Double,
        figure: String,
    ): GaugeGeometry {
        val goalFrac = gaugeGoalFraction(goalKcal)
        val over = remainingKcal.isFinite() && remainingKcal < -0.5
        return GaugeGeometry(
            fillFraction = gaugeFillFraction(consumedKcal, goalKcal),
            goalFraction = goalFrac,
            overZoneStartFraction = if (goalFrac > 0f) goalFrac else 1f,
            overGoal = over,
            figureFontUnits = gaugeFigureUnits(figure),
        )
    }

    fun barFillFraction(consumedGrams: Long, limitGrams: Long): Float {
        if (limitGrams <= 0L) return 0f
        val scale = limitGrams.toDouble() * BAR_SCALE_FACTOR
        if (!scale.isFinite() || scale <= 0.0) return 0f
        val consumed = max(0L, consumedGrams).toDouble()
        return (consumed / scale).coerceIn(0.0, 1.0).toFloat()
    }

    fun barMarkFraction(markGrams: Long, limitGrams: Long): Float {
        if (limitGrams <= 0L) return 0f
        val scale = limitGrams.toDouble() * BAR_SCALE_FACTOR
        if (!scale.isFinite() || scale <= 0.0) return 0f
        val mark = max(0L, markGrams).toDouble()
        return (mark / scale).coerceIn(0.0, 1.0).toFloat()
    }

    fun macroBarGeometry(
        consumedGrams: Long,
        minGrams: Long,
        goalGrams: Long,
        maxGrams: Long,
    ): MacroBarGeometry {
        val safeGoal = max(0L, goalGrams)
        val safeMax = max(safeGoal, maxGrams)
        val safeMin = minGrams.coerceIn(0L, safeGoal)
        if (safeMax <= 0L) {
            return MacroBarGeometry(0f, 0f, 0f, 0f, 0f)
        }
        val zoneStart = barMarkFraction(safeMin, safeMax)
        val limit = barMarkFraction(safeMax, safeMax)
        return MacroBarGeometry(
            fillFraction = barFillFraction(consumedGrams, safeMax),
            zoneStartFraction = min(zoneStart, limit),
            zoneEndFraction = max(zoneStart, limit),
            goalFraction = barMarkFraction(safeGoal, safeMax),
            limitFraction = limit,
        )
    }

    fun bitmapDensity(density: Float, sizeCount: Int): Float =
        if (sizeCount > MAX_FULL_DENSITY_SIZES) min(density, REDUCED_BITMAP_DENSITY) else density

    fun gaugeBitmapSize(widthDp: Float, heightDp: Float, density: Float): BitmapSizePx {
        val safeDensity = if (density.isFinite() && density > 0f) density.coerceIn(0.75f, 4.5f) else 2.5f
        val wDp = if (widthDp.isFinite() && widthDp > 0f) widthDp else 120f
        val hDp = if (heightDp.isFinite() && heightDp > 0f) heightDp else (wDp / GAUGE_ASPECT)
        // Fit a 200:106 box inside wDp x hDp so strokes and text are never distorted.
        val fittedHeightDp = min(hDp, wDp / GAUGE_ASPECT)
        val fittedWidthDp = fittedHeightDp * GAUGE_ASPECT
        var widthPx = (fittedWidthDp * safeDensity).roundToInt().coerceAtLeast(MIN_BITMAP_PX)
        var heightPx = (fittedHeightDp * safeDensity).roundToInt().coerceAtLeast(MIN_BITMAP_PX)
        if (widthPx > MAX_GAUGE_WIDTH_PX) {
            widthPx = MAX_GAUGE_WIDTH_PX
            heightPx = (widthPx / GAUGE_ASPECT).roundToInt().coerceAtLeast(MIN_BITMAP_PX)
        }
        if (heightPx > MAX_GAUGE_HEIGHT_PX) {
            heightPx = MAX_GAUGE_HEIGHT_PX
            widthPx = (heightPx * GAUGE_ASPECT).roundToInt()
                .coerceIn(MIN_BITMAP_PX, MAX_GAUGE_WIDTH_PX)
        }
        return BitmapSizePx(widthPx, heightPx)
    }

    fun barBitmapSize(widthDp: Float, heightDp: Float, density: Float): BitmapSizePx {
        val safeDensity = if (density.isFinite() && density > 0f) density.coerceIn(0.75f, 4.5f) else 2.5f
        val wDp = if (widthDp.isFinite() && widthDp > 0f) widthDp else 200f
        val hDp = if (heightDp.isFinite() && heightDp > 0f) heightDp else 10f
        val widthPx = (wDp * safeDensity).roundToInt().coerceIn(MIN_BITMAP_PX, MAX_BAR_WIDTH_PX)
        val heightPx = (hDp * safeDensity).roundToInt().coerceIn(MIN_BITMAP_PX, MAX_BAR_HEIGHT_PX)
        return BitmapSizePx(widthPx, heightPx)
    }

    /** Total ARGB_8888 bitmap bytes attached to a single RemoteViews layout of [plan]. */
    fun bitmapBytesForPlan(plan: WidgetPlan, density: Float): Long {
        return when (plan.variant) {
            WidgetVariant.COMPACT,
            WidgetVariant.TALL,
            WidgetVariant.WIDE,
            -> 0L
            WidgetVariant.FULL ->
                gaugeBitmapSize(plan.gaugeWidthDp, plan.gaugeHeightDp, density).bytesArgb8888
            WidgetVariant.FULL_BAR -> {
                val gauge =
                    gaugeBitmapSize(plan.gaugeWidthDp, plan.gaugeHeightDp, density).bytesArgb8888
                val bars = if (plan.showMacros) {
                    3L * barBitmapSize(plan.barWidthDp, plan.barHeightDp, density).bytesArgb8888
                } else {
                    0L
                }
                gauge + bars
            }
        }
    }
}

/**
 * One pure decision from (width dp, height dp, font scale, text lengths, macro availability)
 * to a variant, visibility flags, font sizes and bitmap dimensions. No Android types are used
 * so it can be unit-tested directly on the JVM.
 */
object WidgetLayoutPlanner {
    const val FALLBACK_WIDTH_DP = 250f
    const val FALLBACK_HEIGHT_DP = 110f

    // Thresholds in dp:
    // - Small: width < 200 dp (2x1 COMPACT when height < 80 dp, 2x2 TALL when height >= 80 dp)
    //   or height < 80 dp (4x1 WIDE when width >= 200 dp).
    // - Medium: width >= 200 dp and 80 dp <= height < 260 dp (default 4x2 placement -> FULL gauge).
    // - Large: width >= 200 dp and height >= 260 dp (4x3+ -> FULL_BAR gauge + 3 macro bars).
    const val WIDE_THRESHOLD_DP = 200f
    const val TALL_THRESHOLD_DP = 80f
    const val LARGE_HEIGHT_THRESHOLD_DP = 260f

    private const val BALANCE_CHAR_WIDTH_EM = 0.58f
    private const val TEXT_CHAR_WIDTH_EM = 0.54f
    private const val MACRO_BOLD_CHAR_WIDTH_EM = 0.58f
    private const val BALANCE_LINE_HEIGHT = 1.18f
    private const val TEXT_LINE_HEIGHT = 1.24f
    private const val UNIT_TEXT_LENGTH = 4
    private const val UNIT_TEXT_SP = 14f
    private const val UNIT_MARGIN_DP = 5f
    private const val LABEL_TEXT_SP = 13f
    private const val FULL_LABEL_LENGTH = 13 // "Te quedan hoy"
    private const val SHORT_LABEL_LENGTH = 9 // "Te quedan"
    private const val ADD_SIZE_DP = 48f
    private const val ADD_MARGIN_DP = 8f
    private const val FULL_ADD_MARGIN_DP = 10f
    private const val FULL_PAD_H_DP = 30f // 16 + 14
    private const val FULL_PAD_V_DP = 20f // 10 + 10
    private const val LABEL_MARGIN_BOTTOM_DP = 4f
    private const val MIN_GAUGE_HEIGHT_DP = 46f

    /** Calories lead: macro bars are dropped before the gauge gets smaller than this. */
    private const val MIN_LARGE_GAUGE_HEIGHT_DP = 80f
    private const val MAX_MEDIUM_GAUGE_WIDTH_DP = 240f
    private const val MAX_LARGE_GAUGE_WIDTH_DP = 220f
    private const val MACROS_TOP_MARGIN_DP = 8f
    private const val MACRO_ROW_GAP_DP = 6f
    private const val MACRO_BAR_TOP_MARGIN_DP = 2f
    private const val MACRO_BAR_HEIGHT_DP = 10f
    private const val MACRO_STACKED_STATUS_GAP_DP = 1f
    private const val MACRO_INLINE_GAP_DP = 8f
    private const val DEFAULT_MACRO_LEFT_CHARS = 15 // "Proteína 999 g"
    private const val DEFAULT_MACRO_STATUS_CHARS = 22 // "999 g sobre la referencia"
    private const val MIN_READABLE_SP = 12f
    private const val MIN_MACRO_NAME_SP = 10f
    private const val MIN_MACRO_STATUS_SP = 9.5f
    private const val MIN_SP = 1f

    fun plan(
        widthDp: Float,
        heightDp: Float,
        fontScale: Float,
        balanceTextLength: Int,
        hasMacros: Boolean = false,
        maxMacroLeftChars: Int = DEFAULT_MACRO_LEFT_CHARS,
        maxMacroStatusChars: Int = DEFAULT_MACRO_STATUS_CHARS,
    ): WidgetPlan {
        val width = if (widthDp.isFinite() && widthDp > 0f) widthDp else FALLBACK_WIDTH_DP
        val height = if (heightDp.isFinite() && heightDp > 0f) heightDp else FALLBACK_HEIGHT_DP
        val scale = if (fontScale.isFinite() && fontScale > 0f) fontScale.coerceIn(0.5f, 4f) else 1f
        val balanceLength = balanceTextLength.coerceAtLeast(1)
        val leftChars = maxMacroLeftChars.coerceAtLeast(6)
        val statusChars = maxMacroStatusChars.coerceAtLeast(6)

        val wide = width >= WIDE_THRESHOLD_DP
        val tall = height >= TALL_THRESHOLD_DP
        val variant = when {
            wide && tall && height >= LARGE_HEIGHT_THRESHOLD_DP -> WidgetVariant.FULL_BAR
            wide && tall -> WidgetVariant.FULL
            wide -> WidgetVariant.WIDE
            tall -> WidgetVariant.TALL
            else -> WidgetVariant.COMPACT
        }

        return when (variant) {
            WidgetVariant.COMPACT,
            WidgetVariant.TALL,
            WidgetVariant.WIDE,
            -> planSmall(variant, width, height, scale, balanceLength)
            WidgetVariant.FULL ->
                planMediumGauge(width, height, scale)
            WidgetVariant.FULL_BAR ->
                planLargeGaugeAndMacros(width, height, scale, hasMacros, leftChars, statusChars)
        }
    }

    private data class SmallFlags(
        val showLabel: Boolean,
        val showAdd: Boolean,
        val showUnit: Boolean,
    )

    private fun planSmall(
        variant: WidgetVariant,
        width: Float,
        height: Float,
        scale: Float,
        balanceLength: Int,
    ): WidgetPlan {
        var flags = SmallFlags(
            showLabel = variant != WidgetVariant.COMPACT,
            showAdd = variant != WidgetVariant.COMPACT,
            showUnit = true,
        )
        var textSizeSp = when (variant) {
            WidgetVariant.COMPACT,
            WidgetVariant.WIDE,
            -> when {
                balanceLength <= 4 -> 28f
                balanceLength <= 7 -> 24f
                else -> 20f
            }
            else -> when {
                balanceLength <= 4 -> 40f
                balanceLength <= 7 -> 32f
                else -> 24f
            }
        }

        var guard = 0
        while (!smallFits(variant, flags, textSizeSp, scale, balanceLength, width, height) && guard < 500) {
            guard++
            when {
                flags.showLabel -> flags = flags.copy(showLabel = false)
                flags.showAdd -> flags = flags.copy(showAdd = false)
                textSizeSp > MIN_READABLE_SP -> textSizeSp = max(MIN_READABLE_SP, textSizeSp - 0.5f)
                flags.showUnit -> flags = flags.copy(showUnit = false)
                textSizeSp > MIN_SP -> textSizeSp = max(MIN_SP, textSizeSp - 0.25f)
                else -> break
            }
        }

        val (estimatedWidth, estimatedHeight) =
            measureSmall(variant, flags, textSizeSp, scale, balanceLength)
        return WidgetPlan(
            variant = variant,
            showLabel = flags.showLabel,
            showAdd = flags.showAdd,
            showUnit = flags.showUnit,
            showMacros = false,
            macroRowLayout = MacroRowLayout.HIDDEN,
            macroNameSp = 13f,
            macroStatusSp = 12f,
            balanceTextSizeSp = textSizeSp,
            gaugeWidthDp = 0f,
            gaugeHeightDp = 0f,
            barWidthDp = 0f,
            barHeightDp = 0f,
            estimatedWidthDp = estimatedWidth,
            estimatedHeightDp = estimatedHeight,
        )
    }

    private fun smallFits(
        variant: WidgetVariant,
        flags: SmallFlags,
        textSizeSp: Float,
        fontScale: Float,
        balanceLength: Int,
        width: Float,
        height: Float,
    ): Boolean {
        val (estimatedWidth, estimatedHeight) =
            measureSmall(variant, flags, textSizeSp, fontScale, balanceLength)
        return estimatedWidth <= width + 0.01f && estimatedHeight <= height + 0.01f
    }

    private fun measureSmall(
        variant: WidgetVariant,
        flags: SmallFlags,
        textSizeSp: Float,
        fontScale: Float,
        balanceLength: Int,
    ): Pair<Float, Float> {
        val balanceHeight = textSizeSp * fontScale * BALANCE_LINE_HEIGHT
        val balanceWidth = balanceLength * BALANCE_CHAR_WIDTH_EM * textSizeSp * fontScale
        val unitWidth = UNIT_TEXT_LENGTH * TEXT_CHAR_WIDTH_EM * UNIT_TEXT_SP * fontScale
        val unitHeight = UNIT_TEXT_SP * fontScale * TEXT_LINE_HEIGHT
        val balanceRowWidth =
            balanceWidth + if (flags.showUnit) UNIT_MARGIN_DP + unitWidth else 0f
        val balanceRowHeight = max(balanceHeight, if (flags.showUnit) unitHeight else 0f)
        val labelWidth = SHORT_LABEL_LENGTH * TEXT_CHAR_WIDTH_EM * LABEL_TEXT_SP * fontScale
        val labelHeight = LABEL_TEXT_SP * fontScale * TEXT_LINE_HEIGHT

        return when (variant) {
            WidgetVariant.COMPACT -> (24f + balanceRowWidth) to (12f + balanceRowHeight)
            WidgetVariant.TALL -> {
                val topRowHeight = max(
                    if (flags.showAdd) ADD_SIZE_DP else 0f,
                    if (flags.showLabel) labelHeight else 0f,
                )
                val topRowWidth =
                    (if (flags.showAdd) ADD_MARGIN_DP + ADD_SIZE_DP else 0f) +
                        (if (flags.showLabel) labelWidth else 0f)
                val w = 20f + max(balanceRowWidth, topRowWidth)
                val h = 16f + topRowHeight + (if (topRowHeight > 0f) 2f else 0f) + balanceRowHeight
                w to h
            }
            WidgetVariant.WIDE -> {
                val w = 24f +
                    balanceRowWidth +
                    (if (flags.showLabel) ADD_MARGIN_DP + labelWidth else 0f) +
                    (if (flags.showAdd) ADD_MARGIN_DP + ADD_SIZE_DP else 0f)
                val h = 8f + max(
                    balanceRowHeight,
                    max(
                        if (flags.showLabel) labelHeight else 0f,
                        if (flags.showAdd) ADD_SIZE_DP else 0f,
                    ),
                )
                w to h
            }
            else -> 0f to 0f
        }
    }

    private fun planMediumGauge(
        width: Float,
        height: Float,
        scale: Float,
    ): WidgetPlan {
        val innerWidth = max(40f, width - FULL_PAD_H_DP)
        val innerHeight = max(40f, height - FULL_PAD_V_DP)
        val labelHeight = LABEL_TEXT_SP * scale * TEXT_LINE_HEIGHT
        val labelWidth = FULL_LABEL_LENGTH * TEXT_CHAR_WIDTH_EM * LABEL_TEXT_SP * scale

        var showAdd = innerHeight >= ADD_SIZE_DP &&
            innerWidth >= (MIN_GAUGE_HEIGHT_DP * WidgetChartMath.GAUGE_ASPECT) + FULL_ADD_MARGIN_DP + ADD_SIZE_DP
        var leftWidth = innerWidth - if (showAdd) FULL_ADD_MARGIN_DP + ADD_SIZE_DP else 0f
        var showLabel =
            labelWidth <= leftWidth + 0.5f &&
                (innerHeight - labelHeight - LABEL_MARGIN_BOTTOM_DP) >= MIN_GAUGE_HEIGHT_DP

        // If the label couldn't fit solely because of the + button's width, keep + when gauge fits,
        // or drop label first (label is optional when fontScale is 2.0 on narrow/short cells).
        if (!showLabel && showAdd && labelWidth > leftWidth + 0.5f) {
            showLabel = false
        }

        var availGaugeHeight =
            innerHeight - if (showLabel) labelHeight + LABEL_MARGIN_BOTTOM_DP else 0f
        if (availGaugeHeight < 24f) {
            showLabel = false
            availGaugeHeight = innerHeight
        }
        if (leftWidth < 70f && showAdd) {
            showAdd = false
            leftWidth = innerWidth
        }

        val gaugeMaxW = min(leftWidth, MAX_MEDIUM_GAUGE_WIDTH_DP)
        val gaugeHeight = min(availGaugeHeight, gaugeMaxW / WidgetChartMath.GAUGE_ASPECT)
            .coerceAtLeast(16f)
        val gaugeWidth = (gaugeHeight * WidgetChartMath.GAUGE_ASPECT).coerceAtMost(leftWidth)

        val usedLeftWidth = max(gaugeWidth, if (showLabel) min(labelWidth, leftWidth) else 0f)
        val estimatedWidth = FULL_PAD_H_DP +
            usedLeftWidth +
            (if (showAdd) FULL_ADD_MARGIN_DP + ADD_SIZE_DP else 0f)
        val estimatedHeight = FULL_PAD_V_DP +
            max(
                (if (showLabel) labelHeight + LABEL_MARGIN_BOTTOM_DP else 0f) + gaugeHeight,
                if (showAdd) ADD_SIZE_DP else 0f,
            )

        return WidgetPlan(
            variant = WidgetVariant.FULL,
            showLabel = showLabel,
            showAdd = showAdd,
            showUnit = true,
            showMacros = false,
            macroRowLayout = MacroRowLayout.HIDDEN,
            macroNameSp = 13f,
            macroStatusSp = 12f,
            balanceTextSizeSp = 30f,
            gaugeWidthDp = gaugeWidth,
            gaugeHeightDp = gaugeHeight,
            barWidthDp = 0f,
            barHeightDp = 0f,
            estimatedWidthDp = min(width, estimatedWidth),
            estimatedHeightDp = min(height, estimatedHeight),
        )
    }

    private fun planLargeGaugeAndMacros(
        width: Float,
        height: Float,
        scale: Float,
        hasMacros: Boolean,
        maxMacroLeftChars: Int,
        maxMacroStatusChars: Int,
    ): WidgetPlan {
        val innerWidth = max(40f, width - FULL_PAD_H_DP)
        val innerHeight = max(80f, height - FULL_PAD_V_DP)

        if (!hasMacros) {
            val medium = planMediumGauge(width, height, scale)
            return medium.copy(variant = WidgetVariant.FULL_BAR)
        }

        // Scale down macro text sp slightly at huge system font scales (e.g. 2.0x) so that all
        // three rows + the gauge fit comfortably inside a 4x3 / 4x4 widget without clipping.
        var nameSp = (13f / max(1f, scale * 0.72f)).coerceIn(MIN_MACRO_NAME_SP, 13f)
        var statusSp = (12f / max(1f, scale * 0.72f)).coerceIn(MIN_MACRO_STATUS_SP, 12f)

        var chosenLayout = MacroRowLayout.HIDDEN
        var macrosHeight = 0f

        var attempt = 0
        while (attempt < 12) {
            attempt++
            val leftTextWidth = maxMacroLeftChars * MACRO_BOLD_CHAR_WIDTH_EM * nameSp * scale
            val statusTextWidth = maxMacroStatusChars * TEXT_CHAR_WIDTH_EM * statusSp * scale
            val inlineFitsWidth =
                (leftTextWidth + MACRO_INLINE_GAP_DP + statusTextWidth) <= innerWidth + 0.5f
            val stackedFitsWidth =
                leftTextWidth <= innerWidth + 0.5f && statusTextWidth <= innerWidth + 0.5f

            val line1Height = max(nameSp, statusSp) * scale * TEXT_LINE_HEIGHT
            val nameOnlyHeight = nameSp * scale * TEXT_LINE_HEIGHT
            val statusOnlyHeight = statusSp * scale * TEXT_LINE_HEIGHT

            val candidateLayout = when {
                inlineFitsWidth -> MacroRowLayout.INLINE_STATUS
                stackedFitsWidth -> MacroRowLayout.STACKED_STATUS
                else -> MacroRowLayout.HIDDEN
            }

            if (candidateLayout != MacroRowLayout.HIDDEN) {
                val singleRowHeight = when (candidateLayout) {
                    MacroRowLayout.INLINE_STATUS ->
                        line1Height + MACRO_BAR_TOP_MARGIN_DP + MACRO_BAR_HEIGHT_DP
                    MacroRowLayout.STACKED_STATUS ->
                        nameOnlyHeight + MACRO_STACKED_STATUS_GAP_DP + statusOnlyHeight +
                            MACRO_BAR_TOP_MARGIN_DP + MACRO_BAR_HEIGHT_DP
                    MacroRowLayout.HIDDEN -> 0f
                }
                val candidateMacrosHeight =
                    MACROS_TOP_MARGIN_DP + 3f * singleRowHeight + 2f * MACRO_ROW_GAP_DP
                val remainingTopHeight = innerHeight - candidateMacrosHeight
                if (remainingTopHeight >= MIN_LARGE_GAUGE_HEIGHT_DP) {
                    chosenLayout = candidateLayout
                    macrosHeight = candidateMacrosHeight
                    break
                }
            }

            if (nameSp > MIN_MACRO_NAME_SP || statusSp > MIN_MACRO_STATUS_SP) {
                nameSp = max(MIN_MACRO_NAME_SP, nameSp - 0.5f)
                statusSp = max(MIN_MACRO_STATUS_SP, statusSp - 0.5f)
            } else {
                break
            }
        }

        if (chosenLayout == MacroRowLayout.HIDDEN) {
            val fallback = planMediumGauge(width, height, scale)
            return fallback.copy(variant = WidgetVariant.FULL_BAR)
        }

        val topAvailHeight = max(MIN_GAUGE_HEIGHT_DP, innerHeight - macrosHeight)
        val labelHeight = LABEL_TEXT_SP * scale * TEXT_LINE_HEIGHT
        val labelWidth = FULL_LABEL_LENGTH * TEXT_CHAR_WIDTH_EM * LABEL_TEXT_SP * scale
        val showAdd = topAvailHeight >= ADD_SIZE_DP &&
            innerWidth >= (MIN_GAUGE_HEIGHT_DP * WidgetChartMath.GAUGE_ASPECT) + FULL_ADD_MARGIN_DP + ADD_SIZE_DP
        val topLeftWidth = innerWidth - if (showAdd) FULL_ADD_MARGIN_DP + ADD_SIZE_DP else 0f
        val showLabel = labelWidth <= topLeftWidth + 0.5f &&
            (topAvailHeight - labelHeight - LABEL_MARGIN_BOTTOM_DP) >= MIN_LARGE_GAUGE_HEIGHT_DP

        val gaugeAvailHeight =
            topAvailHeight - if (showLabel) labelHeight + LABEL_MARGIN_BOTTOM_DP else 0f
        val gaugeMaxW = min(topLeftWidth, MAX_LARGE_GAUGE_WIDTH_DP)
        val gaugeHeight = min(gaugeAvailHeight, gaugeMaxW / WidgetChartMath.GAUGE_ASPECT)
            .coerceAtLeast(24f)
        val gaugeWidth = (gaugeHeight * WidgetChartMath.GAUGE_ASPECT).coerceAtMost(topLeftWidth)

        val topUsedHeight = max(
            (if (showLabel) labelHeight + LABEL_MARGIN_BOTTOM_DP else 0f) + gaugeHeight,
            if (showAdd) ADD_SIZE_DP else 0f,
        )
        val estimatedHeight = FULL_PAD_V_DP + topUsedHeight + macrosHeight

        return WidgetPlan(
            variant = WidgetVariant.FULL_BAR,
            showLabel = showLabel,
            showAdd = showAdd,
            showUnit = true,
            showMacros = true,
            macroRowLayout = chosenLayout,
            macroNameSp = nameSp,
            macroStatusSp = statusSp,
            balanceTextSizeSp = 30f,
            gaugeWidthDp = gaugeWidth,
            gaugeHeightDp = gaugeHeight,
            barWidthDp = innerWidth,
            barHeightDp = MACRO_BAR_HEIGHT_DP,
            estimatedWidthDp = min(width, FULL_PAD_H_DP + innerWidth),
            estimatedHeightDp = min(height, estimatedHeight),
        )
    }
}

/**
 * Canvas renderer for the widget's semicircular calorie gauge and macro bars.
 * Colours match `design/soma.css`:
 * `--ground #0D0D0D`, `--surface #1A1A1A`, `--seam #2E2E2E`, `--orange #FF5C00`,
 * `--text #FFFFFF`, `--text-3 #A3A3A3`, `--danger #FF6B5E`, over-zone `#5A2723`,
 * macro target zone `#6B3315`.
 */
internal object WidgetCanvasRenderer {
    private const val COLOR_GROUND = 0xFF0D0D0D.toInt()
    private const val COLOR_SEAM = 0xFF2E2E2E.toInt()
    private const val COLOR_ORANGE = 0xFFFF5C00.toInt()
    private const val COLOR_TEXT = 0xFFFFFFFF.toInt()
    private const val COLOR_TEXT_3 = 0xFFA3A3A3.toInt()
    private const val COLOR_DANGER = 0xFFFF6B5E.toInt()
    private const val COLOR_OVER_TRACK = 0xFF5A2723.toInt()
    private const val COLOR_BAR_ZONE = 0xFF6B3315.toInt()

    fun drawGauge(
        size: BitmapSizePx,
        geometry: GaugeGeometry,
        figureText: String,
        showUnit: Boolean,
    ): Bitmap {
        val bitmap = Bitmap.createBitmap(size.widthPx, size.heightPx, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        // Map the 200x106 reference coordinate space uniformly into the bitmap.
        val scale = min(
            size.widthPx / WidgetChartMath.GAUGE_VIEWBOX_WIDTH,
            size.heightPx / WidgetChartMath.GAUGE_VIEWBOX_HEIGHT,
        )
        val offsetX = (size.widthPx - WidgetChartMath.GAUGE_VIEWBOX_WIDTH * scale) * 0.5f
        val offsetY = (size.heightPx - WidgetChartMath.GAUGE_VIEWBOX_HEIGHT * scale) * 0.5f
        canvas.save()
        canvas.translate(offsetX, offsetY)
        canvas.scale(scale, scale)

        val arcRect = RectF(14f, 14f, 186f, 186f) // center (100, 100), radius 86
        val arcPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 12f
            strokeCap = Paint.Cap.BUTT
        }

        // Base track (180 deg from left 180° clockwise to right 360°).
        arcPaint.color = COLOR_SEAM
        canvas.drawArc(arcRect, 180f, 180f, false, arcPaint)

        // Over-goal track band (0.8..1.0 => 144°..180° from left => start 324°, sweep 36°).
        if (geometry.goalFraction > 0f && geometry.overZoneStartFraction < 1f) {
            val startDeg = 180f + geometry.overZoneStartFraction * 180f
            val sweepDeg = (1f - geometry.overZoneStartFraction) * 180f
            arcPaint.color = COLOR_OVER_TRACK
            canvas.drawArc(arcRect, startDeg, sweepDeg, false, arcPaint)
        }

        // Consumed fill: orange normally, danger red ONLY when calories exceed goal.
        if (geometry.fillFraction > 0f) {
            arcPaint.color = if (geometry.overGoal) COLOR_DANGER else COLOR_ORANGE
            canvas.drawArc(arcRect, 180f, geometry.fillFraction * 180f, false, arcPaint)
        }

        // Goal tick mark at goalFraction (r = 75..97 from center (100, 100)).
        if (geometry.goalFraction > 0f) {
            val angleRad = PI - geometry.goalFraction * PI
            val cosA = cos(angleRad).toFloat()
            val sinA = sin(angleRad).toFloat()
            val goalPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                style = Paint.Style.STROKE
                strokeWidth = 3f
                color = if (geometry.overGoal) COLOR_GROUND else COLOR_DANGER
            }
            canvas.drawLine(
                100f + 75f * cosA,
                100f - 75f * sinA,
                100f + 97f * cosA,
                100f - 97f * sinA,
                goalPaint,
            )

            // Needle at fillFraction (r = 66..94 from center (100, 100)).
            val needleRad = PI - geometry.fillFraction * PI
            val cosN = cos(needleRad).toFloat()
            val sinN = sin(needleRad).toFloat()
            val needlePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                style = Paint.Style.STROKE
                strokeWidth = 4f
                strokeCap = Paint.Cap.ROUND
                color = COLOR_TEXT
            }
            canvas.drawLine(
                100f + 66f * cosN,
                100f - 66f * sinN,
                100f + 94f * cosN,
                100f - 94f * sinN,
                needlePaint,
            )
        }

        // Remaining/over figure drawn inside the inner bowl of the arc (max chord width ~116 units
        // at y=86, well inside r_inner=66) so system fontScale can NEVER push it onto the arc.
        val figurePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = COLOR_TEXT
            textAlign = Paint.Align.CENTER
            typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
            textSize = geometry.figureFontUnits
        }
        val maxInnerTextWidth = 108f
        val measured = figurePaint.measureText(figureText)
        if (measured > maxInnerTextWidth && measured > 0f) {
            figurePaint.textSize = geometry.figureFontUnits * (maxInnerTextWidth / measured)
        }
        canvas.drawText(figureText, 100f, 86f, figurePaint)

        if (showUnit) {
            val unitPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                color = COLOR_TEXT_3
                textAlign = Paint.Align.CENTER
                typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.NORMAL)
                textSize = 10f
            }
            canvas.drawText("kcal", 100f, 101f, unitPaint)
        }

        canvas.restore()
        return bitmap
    }

    fun drawMacroBar(
        size: BitmapSizePx,
        geometry: MacroBarGeometry,
    ): Bitmap {
        val bitmap = Bitmap.createBitmap(size.widthPx, size.heightPx, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val w = size.widthPx.toFloat()
        val h = size.heightPx.toFloat()
        val barTop = h * 0.20f
        val barBottom = h * 0.80f

        val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL
        }

        // Track
        fillPaint.color = COLOR_SEAM
        canvas.drawRect(0f, barTop, w, barBottom, fillPaint)

        // Target zone (#6B3315 — never red)
        if (geometry.zoneEndFraction > geometry.zoneStartFraction) {
            fillPaint.color = COLOR_BAR_ZONE
            canvas.drawRect(
                w * geometry.zoneStartFraction,
                barTop,
                w * geometry.zoneEndFraction,
                barBottom,
                fillPaint,
            )
        }

        // Consumed fill (#FF5C00 — never red, even when over range)
        if (geometry.fillFraction > 0f) {
            fillPaint.color = COLOR_ORANGE
            canvas.drawRect(0f, barTop, w * geometry.fillFraction, barBottom, fillPaint)
        }

        val strokePx = max(1.5f, h * 0.20f)
        if (geometry.goalFraction > 0f) {
            val goalX = (w * geometry.goalFraction).coerceIn(strokePx * 0.5f, w - strokePx * 0.5f)
            val goalPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                style = Paint.Style.STROKE
                strokeWidth = strokePx
                color = COLOR_TEXT
            }
            canvas.drawLine(goalX, 0f, goalX, h, goalPaint)
        }

        if (geometry.limitFraction > 0f) {
            val limitX = (w * geometry.limitFraction).coerceIn(strokePx * 0.5f, w - strokePx * 0.5f)
            val dash = max(2f, h * 0.22f)
            val limitPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                style = Paint.Style.STROKE
                strokeWidth = strokePx
                color = COLOR_TEXT_3
                pathEffect = DashPathEffect(floatArrayOf(dash, dash), 0f)
            }
            canvas.drawLine(limitX, 0f, limitX, h, limitPaint)
        }

        return bitmap
    }
}

/**
 * Native home-screen balance widget, resizable from 2x1 up to full-screen and
 * adapting its content across three tiers (S52(f)-(h)):
 * - Small (2x1, 2x2, 4x1): remaining calories text.
 * - Medium (default 4x2): semicircular calorie gauge with remaining/over calories.
 * - Large (4x3+): semicircular calorie gauge plus three macro bars with status text.
 */
class WidgetProvider : AppWidgetProvider() {

    override fun onUpdate(context: Context, appWidgetManager: AppWidgetManager, appWidgetIds: IntArray) {
        val appContext = context.applicationContext
        try {
            ensureObserver(appContext)
        } catch (_: Exception) {
        }
        for (appWidgetId in appWidgetIds) {
            updateWidget(appContext, appWidgetManager, appWidgetId)
        }
    }

    override fun onAppWidgetOptionsChanged(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetId: Int,
        newOptions: Bundle,
    ) {
        val appContext = context.applicationContext
        try {
            ensureObserver(appContext)
        } catch (_: Exception) {
        }
        updateWidget(appContext, appWidgetManager, appWidgetId)
    }

    companion object {
        const val WIDGET_FILE_NAME = "soma-widget.json"
        private const val MAX_SUMMARY_BYTES = 16384L
        private const val MAX_KCAL = 1_000_000.0
        private const val MAX_MACRO_G = 100_000L
        private const val MAX_STATUS_CHARS = 80
        private const val EXTRA_SHORTCUT = "soma_shortcut"
        private const val REQUEST_CODE_OPEN = 1001
        private const val REQUEST_CODE_ADD = 1002

        /** Android accepts at most 16 layouts in one size map. */
        private const val MAX_SIZE_VARIANTS = 16
        internal val CANONICAL_SIZES = listOf(
            109f to 39f,
            109f to 109f,
            249f to 39f,
            249f to 109f,
            249f to 269f,
        )

        private val observerLock = Any()

        @Volatile
        private var observer: FileObserver? = null

        internal data class MacroRangeData(
            val minG: Long,
            val goalG: Long,
            val maxG: Long,
        )

        internal data class MacroRangesData(
            val protein: MacroRangeData,
            val fat: MacroRangeData,
            val carbs: MacroRangeData,
        )

        internal data class MacroConsumedData(
            val proteinG: Long,
            val fatG: Long,
            val carbsG: Long,
        )

        internal data class MacroStatusesData(
            val protein: String,
            val fat: String,
            val carbs: String,
        )

        internal data class WidgetMacros(
            val ranges: MacroRangesData,
            val consumed: MacroConsumedData,
            val statuses: MacroStatusesData,
            val zeroStatuses: MacroStatusesData?,
        )

        internal data class WidgetSummary(
            val date: String,
            val goalKcal: Double,
            val consumedKcal: Double,
            val remainingKcal: Double,
            val macros: WidgetMacros? = null,
        )

        internal data class MacroRowDisplay(
            val name: String,
            val gramsText: String,
            val statusText: String,
            val contentDescription: String,
            val geometry: MacroBarGeometry,
        ) {
            val leftChars: Int get() = name.length + 1 + gramsText.length
        }

        internal data class WidgetDisplay(
            /** Signed balance text for small text-only sizes ("1.135", "−415", "—"). */
            val balance: String,
            /** Unsigned figure inside the gauge ("1.135", "415", "—"). */
            val gaugeFigure: String,
            /** Label above the gauge ("Te quedan hoy" or "Te pasaste"). */
            val gaugeLabel: String,
            /** Short label for 2x2 / 4x1 ("Te quedan" or "Te pasaste"). */
            val shortLabel: String,
            val subtitle: String,
            val overGoal: Boolean,
            val hasData: Boolean,
            val effectiveGoalKcal: Double,
            val effectiveConsumedKcal: Double,
            val effectiveRemainingKcal: Double,
            /** Complete sentence for the calorie gauge / small widget. */
            val gaugeDescription: String,
            val contentDescription: String,
            val balanceDescription: String,
            /** Three macro rows (Proteína, Carbos, Grasa) when plan macro data is available. */
            val macros: List<MacroRowDisplay>,
        )

        private fun updateWidget(context: Context, manager: AppWidgetManager, appWidgetId: Int) {
            try {
                manager.updateAppWidget(appWidgetId, viewsForWidget(context, manager, appWidgetId))
            } catch (_: Exception) {
                // A single bad update must never crash the launcher or the app.
            }
        }

        private fun viewsForWidget(
            context: Context,
            manager: AppWidgetManager,
            appWidgetId: Int,
        ): RemoteViews {
            val options = try {
                manager.getAppWidgetOptions(appWidgetId)
            } catch (_: Exception) {
                null
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                return buildSizeMap(context, launcherSizes(options))
            }
            val (widthDp, heightDp) = sizeFromOptions(context, options)
            return buildViewsForSize(context, widthDp, heightDp)
        }

        internal fun sizeFromOptions(context: Context, options: Bundle?): Pair<Float, Float> {
            if (options == null) {
                return WidgetLayoutPlanner.FALLBACK_WIDTH_DP to WidgetLayoutPlanner.FALLBACK_HEIGHT_DP
            }
            val minWidth = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 0).toFloat()
            val maxWidth = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH, 0).toFloat()
            val minHeight = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, 0).toFloat()
            val maxHeight = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 0).toFloat()
            val landscape =
                context.resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
            val width = if (landscape) maxWidth else minWidth
            val height = if (landscape) minHeight else maxHeight
            if (!width.isFinite() || !height.isFinite() || width <= 0f || height <= 0f) {
                return WidgetLayoutPlanner.FALLBACK_WIDTH_DP to WidgetLayoutPlanner.FALLBACK_HEIGHT_DP
            }
            return width to height
        }

        /**
         * Sizes the launcher really uses for this widget (one per orientation),
         * or the canonical cell sizes when it reports none.
         */
        @RequiresApi(Build.VERSION_CODES.S)
        internal fun launcherSizes(options: Bundle?): List<SizeF> {
            @Suppress("DEPRECATION")
            val reported = options
                ?.getParcelableArrayList<SizeF>(AppWidgetManager.OPTION_APPWIDGET_SIZES)
                .orEmpty()
                .filter { it.width > 0f && it.height > 0f }
                .distinct()
                .take(MAX_SIZE_VARIANTS)
            return reported.ifEmpty { CANONICAL_SIZES.map { (width, height) -> SizeF(width, height) } }
        }

        @RequiresApi(Build.VERSION_CODES.S)
        private fun buildSizeMap(context: Context, sizes: List<SizeF>): RemoteViews =
            RemoteViews(sizes.associateWith { buildViewsForSize(context, it.width, it.height, sizes.size) })

        fun updateAll(context: Context) {
            val appContext = context.applicationContext ?: return
            val manager = AppWidgetManager.getInstance(appContext) ?: return
            val component = ComponentName(appContext, WidgetProvider::class.java)
            val ids = try {
                manager.getAppWidgetIds(component)
            } catch (_: Exception) {
                return
            }
            if (ids == null || ids.isEmpty()) return
            for (id in ids) {
                updateWidget(appContext, manager, id)
            }
        }

        @Suppress("DEPRECATION")
        fun ensureObserver(context: Context) {
            if (observer != null) return
            synchronized(observerLock) {
                if (observer != null) return
                val appContext = context.applicationContext ?: context
                val dir = summaryDir(appContext)
                val watcher = object : FileObserver(
                    dir.absolutePath,
                    FileObserver.CLOSE_WRITE or FileObserver.MOVED_TO or FileObserver.CREATE,
                ) {
                    override fun onEvent(event: Int, path: String?) {
                        if (path != WIDGET_FILE_NAME) return
                        try {
                            Handler(Looper.getMainLooper()).post {
                                try {
                                    updateAll(appContext)
                                } catch (_: Exception) {
                                }
                            }
                        } catch (_: Exception) {
                        }
                    }
                }
                try {
                    watcher.startWatching()
                    observer = watcher
                } catch (_: Exception) {
                }
            }
        }

        fun buildViewsForSize(
            context: Context,
            widthDp: Float,
            heightDp: Float,
            sizeCount: Int = 1,
        ): RemoteViews {
            val summary = readSummary(context)
            val today = currentLocalDate()
            val display = displayFor(summary, today)
            val fontScale = context.resources.configuration.fontScale.let {
                if (it.isFinite() && it > 0f) it else 1f
            }
            val screenDensity = context.resources.displayMetrics.density.let {
                if (it.isFinite() && it > 0f) it else 2.5f
            }
            val density = WidgetChartMath.bitmapDensity(screenDensity, sizeCount)
            val maxLeftChars = display.macros.maxOfOrNull { it.leftChars } ?: 15
            val maxStatusChars = display.macros.maxOfOrNull { it.statusText.length } ?: 22
            val plan = WidgetLayoutPlanner.plan(
                widthDp = widthDp,
                heightDp = heightDp,
                fontScale = fontScale,
                balanceTextLength = display.balance.length,
                hasMacros = display.macros.size == 3,
                maxMacroLeftChars = maxLeftChars,
                maxMacroStatusChars = maxStatusChars,
            )

            val layoutId = when (plan.variant) {
                WidgetVariant.COMPACT -> R.layout.widget_compact
                WidgetVariant.TALL -> R.layout.widget_tall
                WidgetVariant.WIDE -> R.layout.widget_wide
                WidgetVariant.FULL -> R.layout.widget_balance
                WidgetVariant.FULL_BAR -> R.layout.widget_full_bar
            }
            val views = RemoteViews(context.packageName, layoutId)

            when (plan.variant) {
                WidgetVariant.COMPACT,
                WidgetVariant.TALL,
                WidgetVariant.WIDE,
                -> bindSmallViews(context, views, plan, display)
                WidgetVariant.FULL ->
                    bindMediumGaugeViews(context, views, plan, display, density)
                WidgetVariant.FULL_BAR ->
                    bindLargeGaugeAndMacrosViews(context, views, plan, display, density)
            }

            buildPendingIntent(context, add = false)?.let { pending ->
                views.setOnClickPendingIntent(R.id.widget_root, pending)
            }
            if (plan.showAdd) {
                buildPendingIntent(context, add = true)?.let { pending ->
                    views.setOnClickPendingIntent(R.id.widget_add, pending)
                }
            }
            return views
        }

        private fun bindSmallViews(
            context: Context,
            views: RemoteViews,
            plan: WidgetPlan,
            display: WidgetDisplay,
        ) {
            // Root stays clickable ("Abrir sôma"); widget_balance carries the single complete
            // calorie sentence while label and unit are decorative (importantForAccessibility="no")
            // so TalkBack never reads duplicate fragments.
            views.setContentDescription(
                R.id.widget_root,
                context.getString(R.string.widget_open_content_description),
            )
            // The label already says "Te pasaste"; without it the minus sign carries the state.
            views.setTextViewText(
                R.id.widget_balance,
                if (plan.showLabel) display.gaugeFigure else display.balance,
            )
            views.setTextViewTextSize(
                R.id.widget_balance,
                TypedValue.COMPLEX_UNIT_SP,
                plan.balanceTextSizeSp,
            )
            views.setTextColor(
                R.id.widget_balance,
                if (display.overGoal) 0xFFFF6B5E.toInt() else 0xFFFFFFFF.toInt(),
            )
            views.setContentDescription(R.id.widget_balance, display.gaugeDescription)
            views.setViewVisibility(
                R.id.widget_unit,
                if (plan.showUnit) View.VISIBLE else View.GONE,
            )

            if (plan.variant == WidgetVariant.TALL || plan.variant == WidgetVariant.WIDE) {
                views.setTextViewText(R.id.widget_label, display.shortLabel)
                views.setViewVisibility(
                    R.id.widget_label,
                    if (plan.showLabel) View.VISIBLE else View.GONE,
                )
                views.setViewVisibility(
                    R.id.widget_add,
                    if (plan.showAdd) View.VISIBLE else View.GONE,
                )
            }
            if (plan.variant == WidgetVariant.TALL && !plan.showLabel && !plan.showAdd) {
                views.setInt(R.id.widget_balance_row, "setGravity", Gravity.CENTER_VERTICAL)
            }
        }

        private fun bindMediumGaugeViews(
            context: Context,
            views: RemoteViews,
            plan: WidgetPlan,
            display: WidgetDisplay,
            density: Float,
        ) {
            views.setContentDescription(
                R.id.widget_root,
                context.getString(R.string.widget_open_content_description),
            )
            views.setTextViewText(R.id.widget_label, display.gaugeLabel)
            views.setViewVisibility(
                R.id.widget_label,
                if (plan.showLabel) View.VISIBLE else View.GONE,
            )
            views.setViewVisibility(
                R.id.widget_add,
                if (plan.showAdd) View.VISIBLE else View.GONE,
            )

            val geometry = WidgetChartMath.gaugeGeometry(
                consumedKcal = display.effectiveConsumedKcal,
                goalKcal = display.effectiveGoalKcal,
                remainingKcal = display.effectiveRemainingKcal,
                figure = display.gaugeFigure,
            )
            val bitmapSize = WidgetChartMath.gaugeBitmapSize(
                plan.gaugeWidthDp,
                plan.gaugeHeightDp,
                density,
            )
            val bitmap = WidgetCanvasRenderer.drawGauge(
                size = bitmapSize,
                geometry = geometry,
                figureText = display.gaugeFigure,
                showUnit = display.hasData,
            )
            // The view wraps the bitmap, so its density must map the pixels back to the planned dp.
            bitmap.density = (bitmapSize.widthPx * 160f / plan.gaugeWidthDp).roundToInt()
            views.setImageViewBitmap(R.id.widget_gauge, bitmap)
            views.setContentDescription(R.id.widget_gauge, display.gaugeDescription)
        }

        private data class MacroRowIds(
            val containerId: Int,
            val nameId: Int,
            val gramsId: Int,
            val inlineStatusId: Int,
            val belowStatusId: Int,
            val barId: Int,
        )

        private val MACRO_ROW_IDS = listOf(
            MacroRowIds(
                R.id.widget_macro_protein,
                R.id.widget_macro_protein_name,
                R.id.widget_macro_protein_grams,
                R.id.widget_macro_protein_status,
                R.id.widget_macro_protein_status_below,
                R.id.widget_macro_protein_bar,
            ),
            MacroRowIds(
                R.id.widget_macro_carbs,
                R.id.widget_macro_carbs_name,
                R.id.widget_macro_carbs_grams,
                R.id.widget_macro_carbs_status,
                R.id.widget_macro_carbs_status_below,
                R.id.widget_macro_carbs_bar,
            ),
            MacroRowIds(
                R.id.widget_macro_fat,
                R.id.widget_macro_fat_name,
                R.id.widget_macro_fat_grams,
                R.id.widget_macro_fat_status,
                R.id.widget_macro_fat_status_below,
                R.id.widget_macro_fat_bar,
            ),
        )

        private fun bindLargeGaugeAndMacrosViews(
            context: Context,
            views: RemoteViews,
            plan: WidgetPlan,
            display: WidgetDisplay,
            density: Float,
        ) {
            bindMediumGaugeViews(context, views, plan, display, density)

            if (!plan.showMacros || display.macros.size < 3) {
                views.setViewVisibility(R.id.widget_macros_block, View.GONE)
                return
            }

            views.setViewVisibility(R.id.widget_macros_block, View.VISIBLE)
            val stacked = plan.macroRowLayout == MacroRowLayout.STACKED_STATUS
            val barSize = WidgetChartMath.barBitmapSize(plan.barWidthDp, plan.barHeightDp, density)

            for (index in 0 until 3) {
                val ids = MACRO_ROW_IDS[index]
                val row = display.macros[index]
                views.setContentDescription(ids.containerId, row.contentDescription)
                views.setTextViewText(ids.nameId, row.name)
                views.setTextViewTextSize(ids.nameId, TypedValue.COMPLEX_UNIT_SP, plan.macroNameSp)
                views.setTextViewText(ids.gramsId, row.gramsText)
                views.setTextViewTextSize(ids.gramsId, TypedValue.COMPLEX_UNIT_SP, plan.macroNameSp)

                views.setTextViewText(ids.inlineStatusId, row.statusText)
                views.setTextViewTextSize(
                    ids.inlineStatusId,
                    TypedValue.COMPLEX_UNIT_SP,
                    plan.macroStatusSp,
                )
                views.setViewVisibility(
                    ids.inlineStatusId,
                    if (stacked) View.GONE else View.VISIBLE,
                )

                views.setTextViewText(ids.belowStatusId, row.statusText)
                views.setTextViewTextSize(
                    ids.belowStatusId,
                    TypedValue.COMPLEX_UNIT_SP,
                    plan.macroStatusSp,
                )
                views.setViewVisibility(
                    ids.belowStatusId,
                    if (stacked) View.VISIBLE else View.GONE,
                )

                val barBitmap = WidgetCanvasRenderer.drawMacroBar(barSize, row.geometry)
                views.setImageViewBitmap(ids.barId, barBitmap)
            }
        }

        private fun buildPendingIntent(context: Context, add: Boolean): PendingIntent? {
            return try {
                val intent = Intent(context, MainActivity::class.java).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                    if (add) putExtra(EXTRA_SHORTCUT, "add")
                }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                PendingIntent.getActivity(
                    context,
                    if (add) REQUEST_CODE_ADD else REQUEST_CODE_OPEN,
                    intent,
                    flags,
                )
            } catch (_: Exception) {
                null
            }
        }

        private fun summaryDir(context: Context): File {
            return File(context.applicationInfo.dataDir)
        }

        private fun readSummary(context: Context): WidgetSummary? {
            return try {
                readSummaryFrom(
                    File(summaryDir(context), WIDGET_FILE_NAME),
                    File(context.filesDir, WIDGET_FILE_NAME),
                )
            } catch (_: Exception) {
                null
            }
        }

        /**
         * Uses [primary] whenever it exists, even if it is corrupt or oversized
         * (which yields null instead of falling back to a stale [fallback]).
         * [fallback] is read only when [primary] is absent.
         */
        internal fun readSummaryFrom(primary: File, fallback: File): WidgetSummary? {
            val file = if (primary.isFile) primary else fallback
            return try {
                if (!file.isFile) return null
                val length = file.length()
                if (length <= 0L || length > MAX_SUMMARY_BYTES) return null
                parseSummary(file.readText())
            } catch (_: Exception) {
                null
            }
        }

        internal fun parseSummary(raw: String): WidgetSummary? {
            return try {
                val obj = JSONObject(raw)
                val date = stringOrNull(obj, "date") ?: return null
                if (!isValidDate(date)) return null
                val goal = numberOrNull(obj, "goal_kcal") ?: return null
                val consumed = numberOrNull(obj, "consumed_kcal") ?: return null
                val remaining = numberOrNull(obj, "remaining_kcal") ?: return null
                val updated = numberOrNull(obj, "updated_at_unix") ?: return null
                if (updated < 0.0) return null
                if (!isValidGoal(goal)) return null
                if (consumed < 0.0 || consumed > MAX_KCAL) return null
                if (abs(remaining) > MAX_KCAL) return null
                val macros = parseMacros(obj)
                WidgetSummary(date, goal, consumed, remaining, macros)
            } catch (_: Exception) {
                null
            }
        }

        private fun parseMacros(obj: JSONObject): WidgetMacros? {
            val rangesObj = objectOrNull(obj, "macro_ranges") ?: return null
            val consumedObj = objectOrNull(obj, "macro_consumed") ?: return null
            val statusesObj = objectOrNull(obj, "macro_statuses") ?: return null

            val proteinRange = parseMacroRange(objectOrNull(rangesObj, "protein")) ?: return null
            val fatRange = parseMacroRange(objectOrNull(rangesObj, "fat")) ?: return null
            val carbsRange = parseMacroRange(objectOrNull(rangesObj, "carbs")) ?: return null

            val proteinG = gramsOrNull(consumedObj, "protein_g") ?: return null
            val fatG = gramsOrNull(consumedObj, "fat_g") ?: return null
            val carbsG = gramsOrNull(consumedObj, "carbs_g") ?: return null

            val statuses = parseMacroStatuses(statusesObj) ?: return null
            val zeroStatuses = objectOrNull(obj, "zero_macro_statuses")?.let(::parseMacroStatuses)

            return WidgetMacros(
                ranges = MacroRangesData(proteinRange, fatRange, carbsRange),
                consumed = MacroConsumedData(proteinG, fatG, carbsG),
                statuses = statuses,
                zeroStatuses = zeroStatuses,
            )
        }

        private fun parseMacroRange(obj: JSONObject?): MacroRangeData? {
            if (obj == null) return null
            val minG = gramsOrNull(obj, "min_g") ?: return null
            val goalG = gramsOrNull(obj, "goal_g") ?: return null
            val maxG = gramsOrNull(obj, "max_g") ?: return null
            if (maxG <= 0L || goalG > maxG || minG > goalG) return null
            return MacroRangeData(minG, goalG, maxG)
        }

        private fun parseMacroStatuses(obj: JSONObject): MacroStatusesData? {
            val protein = statusOrNull(obj, "protein") ?: return null
            val fat = statusOrNull(obj, "fat") ?: return null
            val carbs = statusOrNull(obj, "carbs") ?: return null
            return MacroStatusesData(protein, fat, carbs)
        }

        private fun statusOrNull(obj: JSONObject, key: String): String? {
            val raw = stringOrNull(obj, key)?.trim() ?: return null
            if (raw.isEmpty() || raw.length > MAX_STATUS_CHARS) return null
            if (raw.any { it.isISOControl() }) return null
            return raw
        }

        private fun gramsOrNull(obj: JSONObject, key: String): Long? {
            val num = numberOrNull(obj, key) ?: return null
            if (num < 0.0 || num > MAX_MACRO_G.toDouble()) return null
            return num.roundToLong()
        }

        private fun objectOrNull(obj: JSONObject, key: String): JSONObject? {
            if (!obj.has(key) || obj.isNull(key)) return null
            return obj.opt(key) as? JSONObject
        }

        private fun numberOrNull(obj: JSONObject, key: String): Double? {
            if (!obj.has(key) || obj.isNull(key)) return null
            val raw = obj.opt(key)
            if (raw !is Number) return null
            val value = raw.toDouble()
            if (!value.isFinite()) return null
            return value
        }

        private fun stringOrNull(obj: JSONObject, key: String): String? {
            if (!obj.has(key) || obj.isNull(key)) return null
            val raw = obj.opt(key)
            return raw as? String
        }

        private fun isValidDate(value: String): Boolean {
            if (!Regex("^\\d{4}-\\d{2}-\\d{2}$").matches(value)) return false
            return try {
                val format = SimpleDateFormat("yyyy-MM-dd", Locale.US)
                format.isLenient = false
                val parsed = format.parse(value) ?: return false
                format.format(parsed) == value
            } catch (_: Exception) {
                false
            }
        }

        internal fun displayFor(summary: WidgetSummary?, today: String): WidgetDisplay {
            if (summary == null) return fallbackDisplay()
            val isStaleDay = summary.date != today
            if (!isValidGoal(summary.goalKcal)) return fallbackDisplay()
            if (!isStaleDay && (
                    summary.consumedKcal < 0.0 || summary.consumedKcal > MAX_KCAL ||
                        abs(summary.remainingKcal) > MAX_KCAL
                    )
            ) {
                return fallbackDisplay()
            }

            val effectiveGoal = summary.goalKcal
            val effectiveConsumed = if (isStaleDay) 0.0 else summary.consumedKcal
            val effectiveRemaining = if (isStaleDay) summary.goalKcal else summary.remainingKcal
            val over = effectiveRemaining.roundToLong() < 0L

            val goalText = formatKcal(effectiveGoal)
            val consumedText = formatKcal(effectiveConsumed)
            val signedBalanceText = formatKcal(effectiveRemaining)
            val absRemainingValue = abs(effectiveRemaining)
            val gaugeFigureText = formatKcal(absRemainingValue)
            val absRemainingUnit = kcalUnit(absRemainingValue)
            val goalUnit = kcalUnit(effectiveGoal)

            val gaugeLabel = if (over) "Te pasaste" else "Te quedan hoy"
            val shortLabel = if (over) "Te pasaste" else "Te quedan"
            val gaugeSentence = if (over) {
                "Te pasaste: $gaugeFigureText $absRemainingUnit. Llevas $consumedText de $goalText $goalUnit."
            } else {
                "Te quedan hoy: $gaugeFigureText $absRemainingUnit. Llevas $consumedText de $goalText $goalUnit."
            }

            val macroRows = buildMacroRowDisplays(summary.macros, isStaleDay)

            return WidgetDisplay(
                balance = signedBalanceText,
                gaugeFigure = gaugeFigureText,
                gaugeLabel = gaugeLabel,
                shortLabel = shortLabel,
                subtitle = "Llevas $consumedText de $goalText kcal",
                overGoal = over,
                hasData = true,
                effectiveGoalKcal = effectiveGoal,
                effectiveConsumedKcal = effectiveConsumed,
                effectiveRemainingKcal = effectiveRemaining,
                gaugeDescription = gaugeSentence,
                contentDescription = gaugeSentence,
                balanceDescription = gaugeSentence,
                macros = macroRows,
            )
        }

        private fun buildMacroRowDisplays(
            macros: WidgetMacros?,
            isStaleDay: Boolean,
        ): List<MacroRowDisplay> {
            if (macros == null) return emptyList()
            val statuses = if (isStaleDay) {
                macros.zeroStatuses ?: return emptyList()
            } else {
                macros.statuses
            }
            val consumed = if (isStaleDay) {
                MacroConsumedData(0L, 0L, 0L)
            } else {
                macros.consumed
            }
            return listOf(
                buildOneMacroRow(
                    name = "Proteína",
                    consumedG = consumed.proteinG,
                    range = macros.ranges.protein,
                    status = statuses.protein,
                    isReference = true,
                ),
                buildOneMacroRow(
                    name = "Carbos",
                    consumedG = consumed.carbsG,
                    range = macros.ranges.carbs,
                    status = statuses.carbs,
                    isReference = false,
                ),
                buildOneMacroRow(
                    name = "Grasa",
                    consumedG = consumed.fatG,
                    range = macros.ranges.fat,
                    status = statuses.fat,
                    isReference = false,
                ),
            )
        }

        private fun buildOneMacroRow(
            name: String,
            consumedG: Long,
            range: MacroRangeData,
            status: String,
            isReference: Boolean,
        ): MacroRowDisplay {
            val consumedFmt = formatWholeNumber(consumedG)
            val goalFmt = formatWholeNumber(range.goalG)
            val minFmt = formatWholeNumber(range.minG)
            val maxFmt = formatWholeNumber(range.maxG)
            val description = if (isReference) {
                "$name: $consumedFmt de $goalFmt gramos; $status. Meta $goalFmt g, referencia $maxFmt g."
            } else {
                "$name: $consumedFmt de $goalFmt gramos; $status. Meta $goalFmt g, rango $minFmt a $maxFmt g."
            }
            return MacroRowDisplay(
                name = name,
                gramsText = "$consumedFmt g",
                statusText = status,
                contentDescription = description,
                geometry = WidgetChartMath.macroBarGeometry(
                    consumedGrams = consumedG,
                    minGrams = range.minG,
                    goalGrams = range.goalG,
                    maxGrams = range.maxG,
                ),
            )
        }

        internal fun progressFor(summary: WidgetSummary?, today: String): Int {
            if (summary == null || summary.date != today) return 0
            return progressPercent(summary.goalKcal, summary.consumedKcal)
        }

        internal fun progressPercent(goalKcal: Double, consumedKcal: Double): Int {
            if (!isValidGoal(goalKcal) || consumedKcal < 0.0 || consumedKcal > MAX_KCAL) return 0
            val ratio = consumedKcal / goalKcal
            if (!ratio.isFinite()) return 0
            return (ratio.coerceIn(0.0, 1.0) * 100.0).roundToInt()
        }

        private fun isValidGoal(value: Double): Boolean {
            return value.isFinite() && value > 0.0 && value <= MAX_KCAL
        }

        private fun fallbackDisplay(): WidgetDisplay {
            val msg = "Abre sôma para ver tu saldo de calorías."
            return WidgetDisplay(
                balance = "—",
                gaugeFigure = "—",
                gaugeLabel = "Te quedan hoy",
                shortLabel = "Te quedan",
                subtitle = "Abre sôma",
                overGoal = false,
                hasData = false,
                effectiveGoalKcal = 0.0,
                effectiveConsumedKcal = 0.0,
                effectiveRemainingKcal = 0.0,
                gaugeDescription = msg,
                contentDescription = msg,
                balanceDescription = msg,
                macros = emptyList(),
            )
        }

        private fun kcalUnit(value: Double): String {
            val rounded = value.roundToLong()
            return if (rounded == 1L || rounded == -1L) "kilocaloría" else "kilocalorías"
        }

        internal fun formatWholeNumber(value: Long): String {
            val negative = value < 0L
            val digits = if (value == Long.MIN_VALUE) "9223372036854775808" else abs(value).toString()
            val out = StringBuilder(digits.length + 3)
            for (index in digits.indices) {
                if (index > 0 && (digits.length - index) % 3 == 0) out.append('.')
                out.append(digits[index])
            }
            return if (negative) "−$out" else out.toString()
        }

        internal fun formatKcal(value: Double): String {
            if (!value.isFinite() || abs(value) > 1_000_000_000.0) return "—"
            return formatWholeNumber(value.roundToLong())
        }

        private fun currentLocalDate(): String {
            return try {
                val calendar = Calendar.getInstance()
                val format = SimpleDateFormat("yyyy-MM-dd", Locale.US)
                format.format(calendar.time)
            } catch (_: Exception) {
                ""
            }
        }
    }
}
