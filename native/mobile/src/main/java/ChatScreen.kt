package org.animehead.xiaowei

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import org.json.JSONObject

internal data class VoiceState(
    val active: Boolean = false,
    val starting: Boolean = false,
    val waiting: Boolean = false,
    val phase: String = "",
    val mood: String = "neutral",
    val level: Int = 0,
    val summary: String = "待开始"
) {
    companion object {
        fun releasing(json: JSONObject) =
            json.optBoolean("running") && !json.optBoolean("active") && !json.optBoolean("waiting")

        fun from(json: JSONObject): VoiceState {
            if (releasing(json)) return VoiceState(phase = "正在切换语音", summary = "结束中")
            val active = json.optBoolean("active")
            val phase = json.optString("phase")
            val listening = phase == "我在听" || phase == "正在识别"
            val thinking = phase.startsWith("正在思考")
            val mood = when {
                !active || listening -> "neutral"
                thinking -> "thinking"
                else -> json.optString("mood", "neutral")
            }
            return VoiceState(active, json.optBoolean("starting"), json.optBoolean("waiting"),
                phase, mood, if (!active || listening || thinking) 0 else json.optInt("level"),
                json.optString("summary", "准备中"))
        }
    }
}

@Composable
internal fun ChatScreen(
    name: String, header: JSONObject?, portrait: Portrait?, messages: List<JSONObject>, pending: String,
    voice: Boolean, status: VoiceState, input: String, busy: Boolean,
    open: (String) -> Unit, newChat: () -> Unit, switch: (Boolean) -> Unit,
    toggleCall: () -> Unit, type: (String) -> Unit, send: () -> Unit
) {
    val enabled = !busy && pending.isEmpty()
    BackHandler(enabled = voice) { switch(false) }
    Column(Modifier.widthIn(max = 960.dp).fillMaxSize(),
        horizontalAlignment = Alignment.CenterHorizontally) {
        BoxWithConstraints(Modifier.fillMaxWidth().background(Color.White)) {
            val scale = LocalDensity.current.fontScale
            val compact = maxWidth < 360.dp || scale > 1.3f
            val tightHeader = maxWidth < 384.dp
            val stacked = maxWidth < 560.dp || scale > 1.3f
            val model = if (voice) header?.optString("voice", "语音") else header?.optString("chat", "文字")
            val phase = when {
                voice -> status.summary
                pending.isNotEmpty() -> "思考中"
                else -> header?.optString("idle", "准备中") ?: "准备中"
            }
            Row(Modifier.fillMaxWidth().padding(horizontal = if (maxWidth < 400.dp) 4.dp else 10.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Logo(portrait, Modifier.size(if (tightHeader) 32.dp else 40.dp))
                val brand: @Composable (Modifier) -> Unit = { modifier ->
                    Text(name, modifier, maxLines = 1, overflow = TextOverflow.Ellipsis,
                        fontSize = if (stacked) 17.sp else 19.sp, lineHeight = 22.sp, fontWeight = FontWeight.Bold)
                }
                val identity = Modifier.weight(1f).padding(start = if (tightHeader) 4.dp else 6.dp)
                if (stacked) {
                    Column(identity, verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        brand(Modifier)
                        StatusBadge(model.orEmpty(), phase, true)
                    }
                } else {
                    Row(identity, verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        brand(Modifier.widthIn(max = 142.dp))
                        StatusBadge(model.orEmpty(), phase, false)
                    }
                }
                IconButton({ open("chats") }, enabled = enabled) { Icon(Icons.AutoMirrored.Filled.List, "历史聊天") }
                if (!compact) IconButton(newChat, enabled = enabled) { Icon(Icons.Default.Add, "新建聊天") }
                TextButton({ open("memory") }, enabled = enabled, modifier = Modifier.width(48.dp),
                    contentPadding = PaddingValues(0.dp)) { Text("记忆", maxLines = 1) }
                IconButton({ open("fields") }, enabled = enabled) { Icon(Icons.Default.Settings, "设置") }
            }
        }
        Row(Modifier.padding(vertical = 6.dp).background(Color(0xffeae9f6), pill).padding(4.dp)) {
            for (tab in listOf("文字", "语音")) {
                val spoken = tab == "语音"
                val selected = voice == spoken
                Text(tab, Modifier.clip(pill).background(if (selected) Color.White else Color.Transparent)
                    .clickable(enabled = enabled) { switch(spoken) }.padding(28.dp, 8.dp),
                    color = if (selected) violet else grey, fontWeight = FontWeight.SemiBold)
            }
        }
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            if (voice || (messages.isEmpty() && pending.isEmpty())) {
                val wide = maxWidth >= 500.dp && maxWidth > maxHeight
                val edge = if (wide) minOf(maxHeight, maxWidth * .41f).coerceIn(96.dp, 270.dp)
                    else minOf(maxWidth * .78f, maxHeight * .53f).coerceIn(120.dp, if (voice) 290.dp else 230.dp)
                val face: @Composable () -> Unit = {
                    Box(Modifier.size(edge).background(Brush.radialGradient(listOf(pale, Color.Transparent)), CircleShape),
                        contentAlignment = Alignment.Center) {
                        Mascot(portrait, Modifier.fillMaxSize(), if (voice) status.mood else "neutral",
                            if (voice) status.level else 0)
                    }
                }
                val details: @Composable () -> Unit = {
                    if (voice) VoiceDetails(status, toggleCall) else Welcome(name, type)
                }
                if (wide) {
                    Row(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(18.dp)) {
                        face()
                        Box(Modifier.weight(1f, fill = false), contentAlignment = Alignment.Center) { details() }
                    }
                } else {
                    Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 14.dp, vertical = 6.dp),
                        horizontalAlignment = Alignment.CenterHorizontally) {
                        face()
                        details()
                    }
                }
            } else {
                MessageList(messages, pending)
            }
        }
        if (!voice) {
            Row(Modifier.widthIn(max = 720.dp).fillMaxWidth().padding(12.dp)
                .background(Color.White, pill).padding(6.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton({ switch(true) }, enabled = enabled) { Microphone(violet, "语音对话", 23.dp) }
                BasicTextField(value = input, onValueChange = { if (it.length <= 3000) type(it) },
                    modifier = Modifier.weight(1f), maxLines = 4, cursorBrush = SolidColor(violet),
                    textStyle = TextStyle(color = ink, fontSize = 16.sp),
                    decorationBox = { if (input.isEmpty()) Text("说点什么吧…", color = grey); it() })
                FilledIconButton(send, enabled = !busy && (pending.isNotEmpty() || input.isNotBlank())) {
                    if (pending.isEmpty()) Icon(Icons.AutoMirrored.Filled.Send, "发送")
                    else Icon(Icons.Default.Close, "停止生成")
                }
            }
        }
    }
}

@Composable
private fun StatusBadge(model: String, phase: String, compact: Boolean) {
    val dot = when (phase) {
        "待输入", "待唤醒", "聆听中" -> Color(0xff169977)
        "准备中", "连接中", "思考中", "识别中" -> Color(0xffdf8e2e)
        "正在说话" -> Color(0xff6959e5)
        "启动失败", "异常" -> Color(0xffc93653)
        else -> Color(0xff908ca5)
    }
    val font = if (compact) 11.sp else 12.sp
    Row(Modifier.widthIn(max = 178.dp).background(Color(0xfff5f5fa), pill)
        .padding(horizontal = if (compact) 4.dp else 10.dp, vertical = if (compact) 2.dp else 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(if (compact) 3.dp else 4.dp)) {
        Box(Modifier.size(6.dp).background(dot, CircleShape))
        Text(model, Modifier.weight(1f, fill = false), color = grey, fontSize = font, lineHeight = 15.sp,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text("· $phase", color = grey, fontSize = font, lineHeight = 15.sp, maxLines = 1)
    }
}

@Composable
private fun Microphone(color: Color, label: String, edge: Dp) {
    Canvas(Modifier.size(edge).semantics { contentDescription = label }) {
        val u = size.minDimension / 24f
        val stroke = Stroke(1.8f * u, cap = StrokeCap.Round)
        drawRoundRect(color, Offset(9*u, 2*u), Size(6*u, 13*u), CornerRadius(3*u), style = stroke)
        drawArc(color, 0f, 180f, false, Offset(5*u, 5*u), Size(14*u, 14*u), style = stroke)
        drawLine(color, Offset(12*u, 19*u), Offset(12*u, 22*u), stroke.width, StrokeCap.Round)
    }
}

@Composable
private fun Welcome(name: String, type: (String) -> Unit) {
    Column(horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text("嗨，我是$name", fontWeight = FontWeight.Bold, fontSize = 25.sp, textAlign = TextAlign.Center)
        Text("今天想聊点什么？", color = grey)
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (suggestion in listOf("讲个笑话", "随便聊聊", "讲个故事")) {
                Text(suggestion, Modifier.clip(pill).background(Color.White).clickable { type(suggestion) }
                    .padding(10.dp, 10.dp), color = ink, fontSize = 13.sp)
            }
        }
    }
}

@Composable
private fun VoiceDetails(status: VoiceState, toggleCall: () -> Unit) {
    val title = when {
        status.active -> "对话中"
        status.starting -> "正在连接"
        status.waiting && status.summary == "待唤醒" -> "等待唤醒"
        status.waiting -> "正在准备语音"
        else -> "语音对话"
    }
    val phase = when {
        status.phase.startsWith("等待唤醒 · ") -> "说「" + status.phase.substringAfter(" · ") + "」唤醒我"
        status.phase == title -> "…"
        status.phase.isBlank() -> "点击下方按钮开始对话"
        else -> status.phase
    }
    val end = status.active || status.starting
    Column(Modifier.widthIn(max = 380.dp), horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(title, fontWeight = FontWeight.Bold, fontSize = 25.sp)
        Text(phase, color = grey, textAlign = TextAlign.Center)
        Button(toggleCall, Modifier.size(70.dp), shape = CircleShape, contentPadding = PaddingValues(0.dp),
            colors = ButtonDefaults.buttonColors(containerColor = if (end) Color(0xffde5e76) else Color(0xff6959e5))) {
            if (end) Box(Modifier.size(20.dp).background(Color.White, RoundedCornerShape(4.dp))
                .semantics { contentDescription = "结束对话" })
            else Microphone(Color.White, "开始对话", 28.dp)
        }
        Text(if (end) "点击结束对话" else "点击开始对话", color = grey, fontSize = 13.sp)
    }
}

@Composable
private fun MessageList(messages: List<JSONObject>, pending: String) {
    val list = rememberLazyListState()
    LaunchedEffect(messages, pending) {
        val count = messages.size + if (pending.isNotEmpty()) 2 else 0
        if (count > 0) list.scrollToItem(count - 1)
    }
    LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp)) {
        items(messages) { Bubble(it.optString("text"), it.optString("role") == "user") }
        if (pending.isNotEmpty()) {
            item { Bubble(pending, true) }
            item { Bubble("正在思考…", false) }
        }
    }
}

@Composable
private fun Bubble(text: String, user: Boolean) {
    Box(Modifier.fillMaxWidth(), contentAlignment = if (user) Alignment.CenterEnd else Alignment.CenterStart) {
        Text(text, Modifier.widthIn(max = 420.dp).background(if (user) violet else Color.White,
            RoundedCornerShape(18.dp)).padding(14.dp), color = if (user) Color.White else ink)
    }
}
