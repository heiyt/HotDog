package org.animehead.xiaowei

import android.graphics.BitmapFactory
import android.util.Base64
import androidx.compose.animation.core.*
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntSize
import org.json.JSONObject
import kotlin.math.*

private fun JSONObject.bitmap(key: String): ImageBitmap {
    val bytes = Base64.decode(getString(key), Base64.DEFAULT)
    val image = requireNotNull(BitmapFactory.decodeByteArray(bytes, 0, bytes.size)) { "形象图片无效" }
    image.prepareToDraw()
    return image.asImageBitmap()
}

internal class Anchor(json: JSONObject, name: String) {
    val x: Float
    val y: Float
    val scale: Float
    init {
        val anchor = json.getJSONArray(name)
        x = anchor.getDouble(0).toFloat()
        y = anchor.getDouble(1).toFloat()
        scale = anchor.getDouble(2).toFloat()
    }
}

// Decode once, off the main thread. The dog has separate pieces. Imported
// characters have a single illustration plus the same eye and mouth anchors.
internal class Portrait(json: JSONObject) {
    val icon = json.bitmap("icon")
    val eyes = Anchor(json, "eyes")
    val mouth = Anchor(json, "mouth")
    val tail: ImageBitmap?
    val base: ImageBitmap?
    val head: ImageBitmap
    val left: ImageBitmap?
    val right: ImageBitmap?
    init {
        val layers = json.optJSONObject("layers")
        tail = layers?.bitmap("tail")
        base = layers?.bitmap("base")
        head = layers?.bitmap("head") ?: json.bitmap("png")
        left = layers?.bitmap("leftEar")
        right = layers?.bitmap("rightEar")
    }
}

@Composable
private fun clock(): State<Float> = rememberInfiniteTransition(label = "角色时钟").animateFloat(
    initialValue = 0f, targetValue = 120f,
    animationSpec = infiniteRepeatable(tween(120_000, easing = LinearEasing)), label = "呼吸节奏"
)

private fun wave(t: Float, cycle: Float) = sin(t * (2f * PI.toFloat() / cycle))

@Composable
internal fun Logo(portrait: Portrait?, modifier: Modifier) {
    if (portrait == null) return androidx.compose.foundation.layout.Spacer(modifier)
    val time = clock()
    Image(portrait.icon, null, modifier.graphicsLayer {
        rotationZ = 2.2f * wave(time.value, 6f)
        scaleX = 1f + 0.021f * wave(time.value, 4f)
        scaleY = scaleX
    })
}

private val cocoa = Color(0xff492628)
private val blush = Color(0xfffa7799)
private val gold = Color(0xffffb840)
private val outline = Stroke(4.4f, cap = StrokeCap.Round, join = StrokeJoin.Round)
private val full = IntSize(320, 320)
private val neck = Offset(160f, 210f)

private fun DrawScope.part(image: ImageBitmap) = drawImage(image, dstSize = full)

private inline fun DrawScope.at(anchor: Anchor, draw: DrawScope.() -> Unit) {
    withTransform({
        translate(anchor.x, anchor.y)
        scale(anchor.scale, anchor.scale, Offset.Zero)
    }, draw)
}

@Composable
internal fun Mascot(portrait: Portrait?, modifier: Modifier, mood: String = "neutral", level: Int = 0) {
    if (portrait == null) return androidx.compose.foundation.layout.Spacer(modifier)
    val time = clock()
    val amplitude = sqrt(level.coerceIn(0, 100) / 100f)
    val mouth = animateFloatAsState(amplitude, tween(if (level > 0) 60 else 115), label = "口型")
    val tilt = animateFloatAsState(when (mood) {
        "playful" -> -6f
        "thinking" -> 6f
        "comfort", "sad" -> 4f
        else -> 0f
    }, tween(320), label = "歪头")
    val joy = animateFloatAsState(if (mood == "happy" || mood == "playful") 1f else 0f,
        tween(240), label = "雀跃")
    val path = remember { Path() }

    // Subscribe to the clock only while drawing. No composition, PNG decode or JNI per frame.
    Canvas(modifier.semantics { contentDescription = "对话角色" }) {
        val t = time.value
        val breath = wave(t, 4f)
        val speech = mouth.value
        val bounce = joy.value * wave(t, 0.8f)
        val lift = -3.1f * breath - 3f * bounce - 2.7f * speech
        val wag = wave(t, 1.5f) * 6f + joy.value * wave(t, 0.5f) * 8f
        // A custom illustration includes paws and shadow. Keep the entire
        // silhouette upright even when the built-in dog's head would tilt.
        val single = portrait.base == null
        val turn = (1.5f * wave(t, 6f) + tilt.value + bounce * 1.3f) * if (single) .32f else 1f
        val ear = 1.9f * wave(t - 0.1f, 4f) + 3f * bounce + speech * 2f
        withTransform({ scale(size.width / 320f, size.height / 320f, Offset.Zero) }) {
            portrait.tail?.let { rotate(wag, Offset(216f, 264f)) { part(it) } }
            portrait.base?.let { part(it) }
            withTransform({ translate(0f, if (single) lift * .55f else lift); rotate(turn, neck) }) {
                part(portrait.head)
                portrait.left?.let { rotate(ear, Offset(86f, 82f)) { part(it) } }
                portrait.right?.let { rotate(-ear, Offset(234f, 82f)) { part(it) } }
                at(portrait.eyes) {
                    val blink = ((abs(t % 4f - 3.2f) - .024f) / .09f).coerceIn(0f, 1f)
                    val look = 2.4f * wave(t, 8f) + if (mood == "thinking") 2.5f else 0f
                    translate(-46f, 0f) { eye(path, mood, -1f, blink, look) }
                    translate(46f, 0f) { eye(path, mood, 1f, blink, look) }
                }
                at(portrait.mouth) { muzzle(path, mood, speech) }
            }
            cue(path, mood, t)
        }
    }
}

private fun DrawScope.eye(path: Path, mood: String, side: Float, blink: Float, look: Float) {
    val angle = side * when (mood) {
        "sad", "comfort" -> -6f
        "angry" -> 8f
        else -> 0f
    }
    val y = if (mood == "surprised") -35f else -30f
    path.reset()
    path.moveTo(-9f, y + angle)
    path.quadraticTo(0f, y - 5f, 9f, y - angle)
    drawPath(path, cocoa, style = outline)
    path.reset()
    when {
        mood == "happy" -> { path.moveTo(-13f, 4f); path.quadraticTo(0f, -14f, 13f, 4f) }
        mood == "playful" && side > 0 -> {
            path.moveTo(11f, -8f); path.lineTo(-9f, 0f); path.lineTo(11f, 6f)
        }
        mood == "sleepy" || mood == "blink" || blink < .12f -> {
            path.moveTo(-12f, -1f); path.quadraticTo(0f, 8f, 12f, -1f)
        }
        else -> {
            scale(1f, blink, Offset.Zero) {
                if (mood == "surprised") {
                    drawOval(Color.White, Offset(-18f, -21f), Size(36f, 42f))
                }
                translate(look, if (mood == "thinking") -3.5f else 0f) {
                    drawOval(cocoa, Offset(-14f, -17f), Size(28f, 34f))
                    drawOval(Color(0xff995634), Offset(-7f, 9f), Size(14f, 5f))
                    drawCircle(Color.White, 5f, Offset(-4.5f, -6.5f))
                    drawCircle(Color(0xfffff4de), 2.2f, Offset(5f, 3f))
                    if (mood == "sad") drawOval(Color(0xff96d5fc), Offset(-10f, 7f), Size(20f, 8f))
                }
            }
            return
        }
    }
    drawPath(path, cocoa, style = outline)
}

private fun DrawScope.muzzle(path: Path, mood: String, speech: Float) {
    val open = speech
    val smile = if (mood == "sad" || mood == "angry") -6f else 9f
    val drop = 33f * open
    val width = if (mood == "surprised") 10f else 19f
    path.reset()
    path.moveTo(-width, -2f)
    path.quadraticTo(-width / 2, smile, 0f, -2f)
    path.quadraticTo(width / 2, smile, width, -2f)
    if (open > .08f) {
        path.cubicTo(width, 7f + drop, -width, 7f + drop, -width, -2f)
        drawPath(path, cocoa)
        clipPath(path) {
            drawOval(Color(0xffff8995), Offset(-12f, 2f + .46f * drop), Size(24f, 16f))
        }
    }
    drawPath(path, cocoa, style = outline)
}

private fun DrawScope.cue(path: Path, mood: String, t: Float) {
    if (mood == "neutral") return
    val bob = wave(t, 2f)
    translate(279f, 58f + bob * 4f) {
        path.reset()
        when (mood) {
            "comfort", "sweet" -> {
                path.moveTo(0f, 14f)
                path.cubicTo(-35f, -5f, -10f, -24f, 0f, -9f)
                path.cubicTo(10f, -24f, 35f, -5f, 0f, 14f)
                drawPath(path, blush)
            }
            "happy", "playful" -> {
                path.moveTo(0f, -16f); path.lineTo(5f, -5f); path.lineTo(15f, 0f)
                path.lineTo(5f, 5f); path.lineTo(0f, 16f); path.lineTo(-5f, 5f)
                path.lineTo(-15f, 0f); path.lineTo(-5f, -5f); path.close()
                rotate(10f * bob, Offset.Zero) { drawPath(path, gold) }
                translate(-245f, 8f) { scale(.7f, .7f, Offset.Zero) { drawPath(path, gold) } }
            }
            "sleepy" -> {
                path.moveTo(-8f, -7f); path.lineTo(6f, -7f); path.lineTo(-8f, 7f); path.lineTo(6f, 7f)
                drawPath(path, violet, style = outline)
                translate(22f, -21f) { drawPath(path, violet, style = outline) }
            }
            "thinking" -> for (i in 0..2) {
                drawCircle(violet, 4f + i * 1.5f + wave(t - i * .25f, 1.5f),
                    Offset(i * 14f - 11f, -i * 12f + 5f))
            }
            "surprised", "angry" -> for (i in 0..2) {
                rotate(i * 32f, Offset.Zero) {
                    drawLine(if (mood == "angry") danger else gold, Offset(0f, -6f), Offset(0f, -23f),
                        strokeWidth = 5f, cap = StrokeCap.Round)
                }
            }
        }
    }
}
