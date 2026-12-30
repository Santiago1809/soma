package com.soma.calorias

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WidgetLayoutTest {
    private val texts = listOf("—", "0", "180", "1.135", "−1.234", "12.345", "−123.456")
    private val fontScales = listOf(0.85f, 1.0f, 1.15f, 1.3f, 1.5f, 1.75f, 2.0f)

    private val controlSnapshotJson = """
        {
          "date": "2026-12-18",
          "goal_kcal": 2710,
          "consumed_kcal": 2530,
          "remaining_kcal": 180,
          "updated_at_unix": 1700000000,
          "macro_ranges": {
            "protein": {"min_g": 162, "goal_g": 162, "max_g": 216},
            "fat": {"min_g": 60, "goal_g": 75, "max_g": 105},
            "carbs": {"min_g": 312, "goal_g": 347, "max_g": 382}
          },
          "macro_consumed": {"protein_g": 100, "fat_g": 50, "carbs_g": 420},
          "macro_statuses": {
            "protein": "faltan 62 g",
            "fat": "faltan 10 g",
            "carbs": "38 g sobre tu rango"
          },
          "zero_macro_statuses": {
            "protein": "faltan 162 g",
            "fat": "faltan 60 g",
            "carbs": "quedan 347 g"
          }
        }
    """.trimIndent()

    private fun plan(
        width: Float,
        height: Float,
        fontScale: Float,
        balance: String,
        hasMacros: Boolean = true,
        leftChars: Int = 15,
        statusChars: Int = 22,
    ): WidgetPlan {
        return WidgetLayoutPlanner.plan(
            widthDp = width,
            heightDp = height,
            fontScale = fontScale,
            balanceTextLength = balance.length,
            hasMacros = hasMacros,
            maxMacroLeftChars = leftChars,
            maxMacroStatusChars = statusChars,
        )
    }

    private fun variantRank(variant: WidgetVariant): Int = when (variant) {
        WidgetVariant.COMPACT -> 0
        WidgetVariant.TALL, WidgetVariant.WIDE -> 1
        WidgetVariant.FULL -> 2
        WidgetVariant.FULL_BAR -> 3
    }

    @Test
    fun everySizeAndFontScaleAndTextFitsItsEstimate() {
        var width = 40
        while (width <= 600) {
            var height = 40
            while (height <= 600) {
                for (fontScale in fontScales) {
                    for (text in texts) {
                        for (hasMacros in listOf(false, true)) {
                            val result = plan(width.toFloat(), height.toFloat(), fontScale, text, hasMacros)
                            assertTrue(
                                "overflow at ${width}x$height fs=$fontScale text=$text macros=$hasMacros: ${result.estimatedWidthDp}x${result.estimatedHeightDp}",
                                result.estimatedWidthDp <= width + 0.01f &&
                                    result.estimatedHeightDp <= height + 0.01f,
                            )
                            assertTrue(result.balanceTextSizeSp.isFinite() && result.balanceTextSizeSp >= 1f)
                        }
                    }
                }
                height += 20
            }
            width += 20
        }
    }

    @Test
    fun threeTiersMatchSmallMediumAndLargeCellSizes() {
        // Small: remaining calories
        assertEquals(WidgetVariant.COMPACT, plan(110f, 40f, 1f, "1.135").variant)
        assertEquals(WidgetVariant.TALL, plan(110f, 110f, 1f, "1.135").variant)
        assertEquals(WidgetVariant.WIDE, plan(250f, 40f, 1f, "1.135").variant)
        val realTwoByTwo = plan(178f, 222f, 1f, "2.000")
        assertEquals(WidgetVariant.TALL, realTwoByTwo.variant)
        assertTrue(realTwoByTwo.showLabel && realTwoByTwo.showAdd && realTwoByTwo.showUnit)
        assertFalse(realTwoByTwo.showMacros)

        // Medium (default 4x2): calorie gauge without macro bars
        val minFourByTwo = plan(250f, 110f, 1f, "1.135", hasMacros = true)
        assertEquals(WidgetVariant.FULL, minFourByTwo.variant)
        assertTrue(minFourByTwo.showLabel && minFourByTwo.showAdd)
        assertFalse(minFourByTwo.showMacros)
        assertTrue(minFourByTwo.gaugeWidthDp > 60f && minFourByTwo.gaugeHeightDp > 30f)

        val realFourByTwo = plan(368f, 222f, 1f, "2.000", hasMacros = true)
        assertEquals(WidgetVariant.FULL, realFourByTwo.variant)
        assertTrue(realFourByTwo.showLabel && realFourByTwo.showAdd)
        assertFalse(realFourByTwo.showMacros)

        // Large (4x3+): calorie gauge + three macro bars when plan macros exist
        val largeWithMacros = plan(330f, 290f, 1f, "180", hasMacros = true)
        assertEquals(WidgetVariant.FULL_BAR, largeWithMacros.variant)
        assertTrue(largeWithMacros.showMacros)
        assertEquals(MacroRowLayout.INLINE_STATUS, largeWithMacros.macroRowLayout)
        assertTrue(largeWithMacros.showAdd)

        // Large without plan / macro data: shows gauge without bars
        val largeWithoutMacros = plan(330f, 290f, 1f, "180", hasMacros = false)
        assertEquals(WidgetVariant.FULL_BAR, largeWithoutMacros.variant)
        assertFalse(largeWithoutMacros.showMacros)
        assertEquals(MacroRowLayout.HIDDEN, largeWithoutMacros.macroRowLayout)
    }

    @Test
    fun largeSizeStacksOrDropsMacrosCleanlyAcrossFontScalesOn394And427DpPhones() {
        // S52(h): Redmi Note 17 Pro Max 5G 1280x2772 at 520 dpi (~394 dp screen -> ~362 dp 4-col widget)
        // and 480 dpi (~427 dp screen -> ~395 dp 4-col widget), font scales 1.0, 1.3, 2.0,
        // three-digit macro values ("Proteína 165 g", "216 g sobre la referencia").
        for (widgetWidth in listOf(250f, 330f, 362f, 395f)) {
            for (widgetHeight in listOf(260f, 310f, 360f)) {
                for (fs in listOf(1.0f, 1.3f, 2.0f)) {
                    val p = plan(
                        width = widgetWidth,
                        height = widgetHeight,
                        fontScale = fs,
                        balance = "1.180",
                        hasMacros = true,
                        leftChars = "Proteína 999 g".length,
                        statusChars = "999 g sobre la referencia".length,
                    )
                    assertEquals(WidgetVariant.FULL_BAR, p.variant)
                    assertTrue(p.estimatedWidthDp <= widgetWidth + 0.01f)
                    assertTrue(p.estimatedHeightDp <= widgetHeight + 0.01f)
                    // The longest status at 2.0x is wider than a 250 dp widget: bars are dropped there.
                    if (widgetHeight >= 310f && (widgetWidth >= 330f || fs < 2.0f)) {
                        assertTrue("macros should fit at ${widgetWidth}x$widgetHeight fs=$fs", p.showMacros)
                    }
                }
            }
        }

        // Narrow large widget at 2.0x font scale switches from INLINE_STATUS to STACKED_STATUS
        // rather than colliding name+grams with status text on one line.
        val narrow2x = plan(
            width = 240f,
            height = 340f,
            fontScale = 2.0f,
            balance = "180",
            hasMacros = true,
            leftChars = "Proteína 999 g".length,
            statusChars = "999 g sobre tu rango".length,
        )
        assertTrue(narrow2x.showMacros)
        assertEquals(MacroRowLayout.STACKED_STATUS, narrow2x.macroRowLayout)
    }

    @Test
    fun macroBarsNeverSqueezeTheCalorieGauge() {
        // A 4x2 widget on a 427 dp phone is about 231 dp tall: it is the medium size.
        assertEquals(WidgetVariant.FULL, plan(395f, 231f, 1.3f, "530").variant)
        for (width in 200..700 step 10) {
            for (height in 230..700 step 10) {
                for (fontScale in listOf(0.85f, 1.0f, 1.3f, 1.5f, 2.0f)) {
                    val p = plan(width.toFloat(), height.toFloat(), fontScale, "−1.234")
                    if (p.showMacros) {
                        // 88 dp = side padding, "+" button and its margin.
                        val fillsWidth = p.gaugeWidthDp >= width - 88f - 0.1f
                        assertTrue("${width}x$height fs=$fontScale $p", fillsWidth || p.gaugeHeightDp >= 79.9f)
                    }
                }
            }
        }
    }

    @Test
    fun variantNeverShrinksWhenTheWidgetGrows() {
        val fonts = listOf(0.85f, 1.0f, 1.3f, 2.0f)
        for (text in texts) {
            for (fontScale in fonts) {
                for (width in 40..560 step 40) {
                    for (height in 40..560 step 40) {
                        val base = plan(width.toFloat(), height.toFloat(), fontScale, text)
                        val wider = plan((width + 40).toFloat(), height.toFloat(), fontScale, text)
                        val taller = plan(width.toFloat(), (height + 40).toFloat(), fontScale, text)
                        assertTrue(variantRank(wider.variant) >= variantRank(base.variant))
                        assertTrue(variantRank(taller.variant) >= variantRank(base.variant))
                    }
                }
            }
        }
    }

    @Test
    fun invalidSizesAndFontScalesFallBackSafely() {
        val reference = plan(250f, 110f, 1f, "1.135")
        assertEquals(reference, plan(0f, 0f, 1f, "1.135"))
        assertEquals(reference, plan(-10f, -20f, 1f, "1.135"))
        assertEquals(reference, plan(Float.NaN, Float.NaN, 1f, "1.135"))
        assertEquals(reference, plan(Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY, 1f, "1.135"))
        assertEquals(reference, plan(250f, 110f, 0f, "1.135"))
        assertEquals(reference, plan(250f, 110f, -2f, "1.135"))
        assertEquals(reference, plan(250f, 110f, Float.NaN, "1.135"))
        assertEquals(reference, plan(250f, 110f, Float.POSITIVE_INFINITY, "1.135"))
        assertEquals(WidgetVariant.FULL, reference.variant)
    }

    @Test
    fun chartMathFractionsAndFigureSizingAreSafeOnAdversarialInputs() {
        // S52(c): gauge scale 0..goal*1.25 -> goal mark at 0.80, 2530/2710 -> 0.74686
        assertEquals(0.8f, WidgetChartMath.gaugeGoalFraction(2710.0), 0.0001f)
        assertEquals(0.74686f, WidgetChartMath.gaugeFillFraction(2530.0, 2710.0), 0.0005f)
        assertEquals(0.92251f, WidgetChartMath.gaugeFillFraction(3125.0, 2710.0), 0.0005f)
        assertEquals(1.0f, WidgetChartMath.gaugeFillFraction(99999.0, 2710.0), 0.0001f)
        assertEquals(0.0f, WidgetChartMath.gaugeFillFraction(-50.0, 2710.0), 0.0001f)
        assertEquals(0.0f, WidgetChartMath.gaugeFillFraction(500.0, 0.0), 0.0001f)
        assertEquals(0.0f, WidgetChartMath.gaugeFillFraction(Double.NaN, 2710.0), 0.0001f)
        assertEquals(0.0f, WidgetChartMath.gaugeFillFraction(500.0, Double.POSITIVE_INFINITY), 0.0001f)
        assertEquals(0.0f, WidgetChartMath.gaugeGoalFraction(0.0), 0.0001f)
        assertEquals(0.0f, WidgetChartMath.gaugeGoalFraction(Double.NaN), 0.0001f)

        val underGeo = WidgetChartMath.gaugeGeometry(2530.0, 2710.0, 180.0, "180")
        assertFalse(underGeo.overGoal)
        assertEquals(30f, underGeo.figureFontUnits, 0.001f)

        val overGeo = WidgetChartMath.gaugeGeometry(3125.0, 2710.0, -415.0, "415")
        assertTrue(overGeo.overGoal)
        assertEquals(15f, WidgetChartMath.gaugeFigureUnits("12.345.678"), 0.001f)

        // Macro bar scale 0..limit*1.15 -> limit mark at 1/1.15 = 0.869565
        val proteinBar = WidgetChartMath.macroBarGeometry(100L, 162L, 162L, 216L)
        assertEquals(0.40258f, proteinBar.fillFraction, 0.0005f)
        assertEquals(0.65217f, proteinBar.goalFraction, 0.0005f)
        assertEquals(0.86957f, proteinBar.limitFraction, 0.0005f)

        val zeroBar = WidgetChartMath.macroBarGeometry(50L, 0L, 0L, 0L)
        assertEquals(0f, zeroBar.fillFraction, 0.0001f)
        assertEquals(0f, zeroBar.limitFraction, 0.0001f)
    }

    @Test
    fun bitmapsAreSharpAndStayWellBelowTheRemoteViewsMemoryLimit() {
        // Android rejects a RemoteViews whose bitmaps exceed 1.5 x screen pixels x 4 bytes.
        val screens = listOf(
            Triple(1280L * 2772L, 520f / 160f, 369f),
            Triple(1280L * 2772L, 480f / 160f, 395f),
            Triple(720L * 1600L, 2f, 328f),
        )
        for ((pixels, density, width) in screens) {
            val limit = pixels * 6L
            val large = plan(width, 360f, 1.0f, "1.180", hasMacros = true)
            assertTrue(large.showMacros)

            // No upscaling: the bitmap covers every physical pixel it is shown on.
            val gauge = WidgetChartMath.gaugeBitmapSize(large.gaugeWidthDp, large.gaugeHeightDp, density)
            assertTrue("$gauge", gauge.widthPx >= large.gaugeWidthDp * density - 1.5f)
            val bar = WidgetChartMath.barBitmapSize(large.barWidthDp, large.barHeightDp, density)
            assertTrue("$bar", bar.widthPx >= large.barWidthDp * density - 1.5f)

            for (count in 1..16) {
                val used = WidgetChartMath.bitmapDensity(density, count)
                val total = count * WidgetChartMath.bitmapBytesForPlan(large, used)
                assertTrue("$count sizes=$total limit=$limit", total * 10 < limit * 9)
            }
        }
    }

    @Test
    fun parseSummaryAndDisplayHandleControlOldStaleAndHostileSnapshots() {
        // Control snapshot today
        val summary = WidgetProvider.parseSummary(controlSnapshotJson)
        assertNotNull(summary)
        val todayDisplay = WidgetProvider.displayFor(summary, "2026-12-18")
        assertTrue(todayDisplay.hasData)
        assertFalse(todayDisplay.overGoal)
        assertEquals("180", todayDisplay.balance)
        assertEquals("180", todayDisplay.gaugeFigure)
        assertEquals("Te quedan hoy", todayDisplay.gaugeLabel)
        assertEquals(
            "Te quedan hoy: 180 kilocalorías. Llevas 2.530 de 2.710 kilocalorías.",
            todayDisplay.gaugeDescription,
        )
        assertEquals(3, todayDisplay.macros.size)
        assertEquals("Proteína", todayDisplay.macros[0].name)
        assertEquals("100 g", todayDisplay.macros[0].gramsText)
        assertEquals("faltan 62 g", todayDisplay.macros[0].statusText)
        assertEquals(
            "Proteína: 100 de 162 gramos; faltan 62 g. Meta 162 g, referencia 216 g.",
            todayDisplay.macros[0].contentDescription,
        )
        assertEquals("Carbos", todayDisplay.macros[1].name)
        assertEquals("420 g", todayDisplay.macros[1].gramsText)
        assertEquals("38 g sobre tu rango", todayDisplay.macros[1].statusText)
        assertEquals(
            "Carbos: 420 de 347 gramos; 38 g sobre tu rango. Meta 347 g, rango 312 a 382 g.",
            todayDisplay.macros[1].contentDescription,
        )
        assertEquals("Grasa", todayDisplay.macros[2].name)
        assertEquals("50 g", todayDisplay.macros[2].gramsText)
        assertEquals("faltan 10 g", todayDisplay.macros[2].statusText)
        assertEquals(
            "Grasa: 50 de 75 gramos; faltan 10 g. Meta 75 g, rango 60 a 105 g.",
            todayDisplay.macros[2].contentDescription,
        )

        // Snapshot from another day: consumed 0, remaining = goal, uses Rust-computed zero_macro_statuses
        val staleDisplay = WidgetProvider.displayFor(summary, "2026-12-19")
        assertFalse(staleDisplay.overGoal)
        assertEquals("2.710", staleDisplay.balance)
        assertEquals("2.710", staleDisplay.gaugeFigure)
        assertEquals(0.0, staleDisplay.effectiveConsumedKcal, 0.0)
        assertEquals(3, staleDisplay.macros.size)
        assertEquals("0 g", staleDisplay.macros[0].gramsText)
        assertEquals("faltan 162 g", staleDisplay.macros[0].statusText)
        assertEquals("0 g", staleDisplay.macros[1].gramsText)
        assertEquals("quedan 347 g", staleDisplay.macros[1].statusText)
        assertEquals("0 g", staleDisplay.macros[2].gramsText)
        assertEquals("faltan 60 g", staleDisplay.macros[2].statusText)

        // Over-goal snapshot: gauge label "Te pasaste", positive gaugeFigure "415", signed balance "−415"
        val overJson = controlSnapshotJson
            .replace("\"consumed_kcal\": 2530", "\"consumed_kcal\": 3125")
            .replace("\"remaining_kcal\": 180", "\"remaining_kcal\": -415")
        val overDisplay = WidgetProvider.displayFor(WidgetProvider.parseSummary(overJson), "2026-12-18")
        assertTrue(overDisplay.overGoal)
        assertEquals("−415", overDisplay.balance)
        assertEquals("415", overDisplay.gaugeFigure)
        assertEquals("Te pasaste", overDisplay.gaugeLabel)
        assertEquals("Te pasaste", overDisplay.shortLabel)
        assertEquals(
            "Te pasaste: 415 kilocalorías. Llevas 3.125 de 2.710 kilocalorías.",
            overDisplay.gaugeDescription,
        )

        // Old snapshot without macro fields: parses cleanly, macros list empty -> large shows gauge only
        val legacyJson = """{"date":"2026-12-18","goal_kcal":2000,"consumed_kcal":865,"remaining_kcal":1135,"updated_at_unix":123}"""
        val legacy = WidgetProvider.parseSummary(legacyJson)
        assertNotNull(legacy)
        assertNull(legacy!!.macros)
        val legacyDisplay = WidgetProvider.displayFor(legacy, "2026-12-18")
        assertTrue(legacyDisplay.macros.isEmpty())
        assertEquals("1.135", legacyDisplay.gaugeFigure)

        // Corrupt macro sub-object degrades gracefully to gauge-only instead of rejecting the snapshot
        val badMacrosJson = """{"date":"2026-12-18","goal_kcal":2000,"consumed_kcal":500,"remaining_kcal":1500,"updated_at_unix":123,"macro_ranges":{"protein":{"min_g":0,"goal_g":0,"max_g":0}}}"""
        val degraded = WidgetProvider.parseSummary(badMacrosJson)
        assertNotNull(degraded)
        assertNull(degraded!!.macros)

        // Hostile / damaged top-level JSON returns null -> fallbackDisplay ("—", "Abre sôma")
        val hostileInputs = listOf(
            "",
            "{",
            "null",
            """{"date":"2026-12-18","goal_kcal":0,"consumed_kcal":0,"remaining_kcal":0,"updated_at_unix":1}""",
            """{"date":"2026-12-18","goal_kcal":-2000,"consumed_kcal":0,"remaining_kcal":0,"updated_at_unix":1}""",
            """{"date":"2026-13-40","goal_kcal":2000,"consumed_kcal":0,"remaining_kcal":2000,"updated_at_unix":1}""",
            """{"date":null,"goal_kcal":2000,"consumed_kcal":0,"remaining_kcal":2000,"updated_at_unix":1}""",
            """{"date":"2026-12-18"}""",
        )
        for (raw in hostileInputs) {
            assertNull("expected null for $raw", WidgetProvider.parseSummary(raw))
        }
        val fallback = WidgetProvider.displayFor(null, "2026-12-18")
        assertFalse(fallback.hasData)
        assertEquals("—", fallback.balance)
        assertEquals("—", fallback.gaugeFigure)
        assertEquals("Abre sôma para ver tu saldo de calorías.", fallback.gaugeDescription)
    }

    @Test
    fun progressClampsAndIgnoresStaleOrInvalidSummaries() {
        assertEquals(0, WidgetProvider.progressPercent(0.0, 1000.0))
        assertEquals(0, WidgetProvider.progressPercent(-1.0, 1000.0))
        assertEquals(0, WidgetProvider.progressPercent(Double.NaN, 1000.0))
        assertEquals(0, WidgetProvider.progressPercent(2000.0, -1.0))
        assertEquals(0, WidgetProvider.progressPercent(2000.0, 0.0))
        assertEquals(50, WidgetProvider.progressPercent(2000.0, 1000.0))
        assertEquals(100, WidgetProvider.progressPercent(2000.0, 2500.0))
        assertEquals(100, WidgetProvider.progressPercent(1.0, 1_000_000.0))
    }
}
