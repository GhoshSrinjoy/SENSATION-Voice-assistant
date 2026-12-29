package io.github.ghoshsrinjoy.sensation

import android.app.Activity
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Build
import android.text.util.Linkify
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.webkit.WebView
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView

/** Something that somebody can choose by touching it, or by saying one of its [words]. */
class Choice(var label: String, val words: String, val color: Color = Color.PLAIN, val go: () -> Unit) {
    /** The colours have a contrast of at least seven to one, for eyes that see only a little. */
    enum class Color(val back: Int, val text: Int) {
        MAIN(0xFFFFC83D.toInt(), 0xFF10131A.toInt()),
        STOP(0xFFFF9A8B.toInt(), 0xFF10131A.toInt()),
        PLAIN(0xFF2A3140.toInt(), 0xFFF6F7FA.toInt()),
    }

    /** How well does this sentence choose it? Zero means not at all. "Camera and map" also has the word "map" in it. */
    fun fits(said: String): Int = longest(words, said)

    companion object {
        /** The length of the longest of these [words] that somebody has [said]. */
        fun longest(words: String, said: String): Int {
            val all = " ${said.lowercase().filter { it.isLetterOrDigit() || it == ' ' }} "
            return words.split('|').filter { it.isNotEmpty() && " $it " in all }.maxOfOrNull(String::length) ?: 0
        }
    }
}

/**
 * One page: what it is about at the top, and big buttons at the bottom of the screen, where a thumb finds them. The most
 * important one is the lowest. A long [document] of the app can stand in between.
 */
class Page(private val activity: Activity, title: String, text: String, val choices: List<Choice>, document: String? = null) : LinearLayout(activity) {
    private val side = pixels(20)
    val heading = label(title, 30f).apply {
        typeface = Typeface.DEFAULT_BOLD
        if (Build.VERSION.SDK_INT >= 28) isAccessibilityHeading = true
    }
    val body = label(text, 22f).apply { setLineSpacing(0f, 1.2f) }
    private val bar = ProgressBar(activity, null, android.R.attr.progressBarStyleHorizontal).apply {
        visibility = GONE
        progressTintList = ColorStateList.valueOf(Choice.Color.MAIN.back)
        indeterminateTintList = progressTintList
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO // the text says the same
    }

    private val trouble = label("", 20f).apply { visibility = GONE; setTextColor(Choice.Color.STOP.back) }
    private val buttons = choices.map(::button)

    /**
     * On a small screen or with big letters the buttons may take at most two thirds. The most important one is the last, so
     * that one is always there at first, and the others can be scrolled.
     */
    private val lower = object : ScrollView(activity) {
        override fun onMeasure(w: Int, h: Int) = super.onMeasure(w, MeasureSpec.makeMeasureSpec(resources.displayMetrics.heightPixels * 2 / 3, MeasureSpec.AT_MOST))
    }

    init {
        orientation = VERTICAL
        setBackgroundColor(BACK)
        if (Build.VERSION.SDK_INT >= 28) accessibilityPaneTitle = title
        val top = LinearLayout(activity).apply {
            orientation = VERTICAL
            setPadding(side, side, side, side)
            addView(heading)
            addView(trouble, LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = side }) // on a small screen the text may hide what is below it
            addView(body, LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = side })
            addView(bar, LayoutParams(MATCH_PARENT, pixels(12)).apply { topMargin = side })
        }
        if (document == null) {
            addView(ScrollView(activity).apply { addView(top); isFillViewport = true }, LayoutParams(MATCH_PARENT, 0, 1f))
        } else {
            addView(top)
            addView(WebView(activity).apply { setBackgroundColor(BACK); loadUrl("file:///android_asset/$document") }, LayoutParams(MATCH_PARENT, 0, 1f))
        }
        val bottom = LinearLayout(activity).apply { orientation = VERTICAL; setPadding(side, 0, side, side) }
        for (b in buttons) bottom.addView(b, LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = pixels(12) })
        addView(lower.apply { addView(bottom); post { scrollTo(0, bottom.height) } }, LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        setOnApplyWindowInsetsListener { v, insets ->
            if (Build.VERSION.SDK_INT >= 30) {
                insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()).let { v.setPadding(it.left, it.top, it.right, it.bottom) }
            } else {
                @Suppress("DEPRECATION")
                insets.run { v.setPadding(systemWindowInsetLeft, systemWindowInsetTop, systemWindowInsetRight, systemWindowInsetBottom) }
            }
            insets
        }
    }

    private fun label(words: String, size: Float) = TextView(activity).apply {
        if ("https:" in words) autoLinkMask = Linkify.WEB_URLS
        text = words
        setTextColor(Choice.Color.PLAIN.text)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
        setLinkTextColor(Choice.Color.MAIN.back)
    }

    private fun button(c: Choice) = Button(activity).apply {
        text = c.label
        isAllCaps = false
        gravity = Gravity.CENTER
        typeface = Typeface.DEFAULT_BOLD
        stateListAnimator = null
        setTextColor(c.color.text)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, if (c.color == Choice.Color.PLAIN) 22f else 28f)
        minimumHeight = pixels(if (c.color == Choice.Color.PLAIN) 68 else 116)
        setPadding(side, side / 2, side, side / 2)
        val shape = GradientDrawable().apply { cornerRadius = pixels(22).toFloat(); setColor(c.color.back) }
        background = RippleDrawable(ColorStateList.valueOf(0x40FFFFFF), shape, null)
        setOnClickListener { c.go() }
    }

    /** Shows how far something is, below zero if nobody can say it. Null hides it. */
    fun progress(percent: Int?) {
        bar.visibility = if (percent == null) GONE else VISIBLE
        bar.isIndeterminate = percent != null && percent < 0
        bar.progress = percent ?: 0
    }

    /** Shows why the phone does not speak. Touching it leads to the settings that can change that. */
    fun problem(text: String, go: () -> Unit) {
        trouble.text = text
        trouble.visibility = if (text.isEmpty()) GONE else VISIBLE
        trouble.setOnClickListener { go() }
    }

    fun name(button: Int, label: String) {
        if (buttons[button].text.toString() != label) buttons[button].text = label
    }

    /** A choice has a new name. A screen reader stays on its button and says it. */
    fun renew(c: Choice) = buttons[choices.indexOf(c)].run {
        text = c.label
        @Suppress("DEPRECATION") // the new ways are for changes that nobody has asked for
        announceForAccessibility(c.label)
    }

    /** Shows which button the volume buttons would choose now. A number without a button takes the mark away. */
    fun mark(button: Int) {
        buttons.forEachIndexed { i, b -> shape(b).setStroke(if (i == button) pixels(5) else 0, if (choices[i].color == Choice.Color.PLAIN) Choice.Color.MAIN.back else Choice.Color.PLAIN.text) }
        buttons.getOrNull(button)?.let { lower.smoothScrollTo(0, it.top - pixels(12)) }
    }

    private fun shape(b: Button) = (b.background as RippleDrawable).getDrawable(0) as GradientDrawable

    private fun pixels(dp: Int) = (dp * activity.resources.displayMetrics.density).toInt()

    companion object {
        val BACK = Color.rgb(0x10, 0x13, 0x1A)
    }
}
