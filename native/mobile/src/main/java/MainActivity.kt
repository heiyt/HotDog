package org.animehead.xiaowei

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts.*
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.core.content.edit
import androidx.core.view.WindowCompat
import kotlinx.coroutines.*
import org.json.*

internal fun params(vararg pairs: Pair<String, Any>) = JSONObject(pairs.toMap())
private fun JSONArray.objects() = List(length()) { getJSONObject(it) }

private fun Context.exchange(route: String, body: JSONObject = JSONObject()): Any {
    val bytes = params("route" to route, "data" to body).toString().toByteArray()
    val result = JSONObject(String(Bridge.request(applicationContext, filesDir.absolutePath, bytes)))
    if (result.has("error")) error(result.getString("error"))
    return result.get("data")
}

private fun ContentResolver.readSkin(files: List<Uri>): JSONObject {
    val names = mapOf("character.json" to "rig", "body.svg" to "body", "icon.svg" to "icon")
    val hint = "请选择 character.json、body.svg、icon.svg 三个文件"
    require(files.size == names.size) { hint }
    val skin = JSONObject()
    val buffer = ByteArray(131073)
    for (file in files) {
        val name = query(file, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
        val field = requireNotNull(names[name]) { hint }
        require(!skin.has(field)) { hint }
        val text = requireNotNull(openInputStream(file)) { "无法读取形象文件" }.use { stream ->
            var n = 0
            while (n < buffer.size) {
                val count = stream.read(buffer, n, buffer.size - n)
                if (count <= 0) break
                n += count
            }
            require(n < buffer.size) { "形象文件过大" }
            String(buffer, 0, n, Charsets.UTF_8)
        }
        skin.put(field, if (field == "rig") JSONObject(text) else text)
    }
    return skin
}

// All start/stop requests share a queue, including shutdown after the Activity goes away.
// Long-running chat requests use the normal IO pool so cancellation can always get through.
@OptIn(ExperimentalCoroutinesApi::class)
private val audioIO = Dispatchers.IO.limitedParallelism(1)
private val shutdownScope = CoroutineScope(SupervisorJob() + audioIO)

class MainActivity : ComponentActivity() {
    private var voice by mutableStateOf(false)
    private var wake by mutableIntStateOf(0)
    private var handledWake = 0
    private var foreground by mutableStateOf(false)
    private var enrolling by mutableStateOf(false)
    @Volatile private var epoch = 0L

    private suspend fun call(route: String, body: JSONObject = JSONObject()) =
        withContext(Dispatchers.IO) { exchange(route, body) }

    private fun notifyUser(message: String) {
        Toast.makeText(this, message, Toast.LENGTH_LONG).show()
    }

    private fun handleReminder(intent: Intent) {
        if (intent.component?.className == "$packageName.OpenVoice" &&
            intent.action == Bridge.WAIT && getSharedPreferences(Bridge.CHANNEL, 0).getBoolean("enabled", false)) {
            wake++
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleReminder(intent)
    }

    override fun onStart() {
        super.onStart()
        foreground = true
    }

    private fun leaveVoice() {
        if (!voice) return
        epoch++
        voice = false
        val app = applicationContext
        shutdownScope.launch { runCatching { app.exchange("stop") } }
    }

    override fun onStop() {
        foreground = false
        if (enrolling) {
            val app = applicationContext
            shutdownScope.launch { runCatching { app.exchange("speaker-cancel") } }
        }
        leaveVoice()
        super.onStop()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = true
            isAppearanceLightNavigationBars = true
        }
        if (savedInstanceState == null) handleReminder(intent)
        setContent {
            MaterialTheme(colorScheme = lightColorScheme(
                primary = violet, secondaryContainer = pale, onSecondaryContainer = violet,
                onSurface = ink, onBackground = ink, surface = Color.White, error = danger
            )) { CompositionLocalProvider(LocalContentColor provides ink) { Home() } }
        }
    }

    @Composable
    private fun Home() {
        val scope = rememberCoroutineScope()
        var data by remember { mutableStateOf(JSONObject()) }
        var screen by remember { mutableStateOf("") }
        var rows by remember { mutableStateOf(emptyList<JSONObject>()) }
        val turn = remember { TextTurn() }
        var busy by remember { mutableStateOf(false) }
        var conflict by remember { mutableStateOf(false) }
        var preview by remember { mutableStateOf<JSONObject?>(null) }
        var portrait by remember { mutableStateOf<Portrait?>(null) }
        var revision by remember { mutableIntStateOf(0) }
        var status by remember { mutableStateOf(VoiceState()) }
        var micEpoch by remember { mutableLongStateOf(-1L) }
        var direct by remember { mutableStateOf(false) }

        fun job(block: suspend () -> Unit) {
            scope.launch {
                try { block() }
                catch (e: CancellationException) { throw e }
                catch (e: Exception) { notifyUser(e.message ?: "操作失败") }
            }
        }
        fun operation(block: suspend () -> Unit) {
            if (busy || turn.busy) return
            busy = true
            job { try { block() } finally { busy = false } }
        }
        suspend fun refresh() { data = call("state") as JSONObject }
        fun back() {
            if (!busy) {
                screen = ""
                preview = null
                rows = emptyList()
            }
        }
        fun show(page: String) = operation {
            leaveVoice()
            refresh()
            rows = if (page == "memory") emptyList() else (call(page) as JSONArray).objects()
            screen = page
        }
        fun chatCommand(route: String, args: JSONObject) = operation {
            leaveVoice()
            data = call(route, args) as JSONObject
            if (route == "chat-delete" || route == "chat-rename" || route == "clear") {
                if (screen == "chats") rows = (call("chats") as JSONArray).objects()
            } else {
                screen = ""
                rows = emptyList()
            }
        }
        fun control(route: String, now: Boolean = false) {
            val generation = epoch
            job {
                if (!voice || !foreground || generation != epoch) return@job
                val result = withContext(audioIO) {
                    if (route == "start") {
                        var retries = 0
                        while (generation == epoch && VoiceState.releasing(exchange("status") as JSONObject)) {
                            if (++retries > 30) error("麦克风仍在释放，请稍后重试")
                            delay(60)
                        }
                    }
                    if (generation != epoch) null
                    else VoiceState.from(exchange(route, params("direct" to now)) as JSONObject)
                }
                if (result != null && generation == epoch) status = result
            }
        }
        val mic = rememberLauncherForActivityResult(RequestPermission()) { allowed ->
            if (micEpoch == epoch && voice && foreground) {
                if (allowed) control("start", direct) else notifyUser("请允许使用麦克风")
            }
        }
        val notifications = rememberLauncherForActivityResult(RequestPermission()) { allowed ->
            if (!allowed) notifyUser("开机提醒需要通知权限")
        }
        fun listen(now: Boolean) {
            if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
                control("start", now)
            } else {
                micEpoch = epoch
                direct = now
                mic.launch(Manifest.permission.RECORD_AUDIO)
            }
        }
        fun switch(on: Boolean) {
            if (on == voice || turn.busy || busy) return
            if (!on) {
                leaveVoice()
                operation { refresh() }
                return
            }
            val cfg = data.optJSONObject("voice") ?: return
            val key = if (cfg.optString("engine") == "seeduplex") "seedWord" else "wakeWord"
            epoch++
            status = VoiceState()
            voice = true
            if (!cfg.isNull(key) && cfg.optString(key).isNotBlank()) listen(false)
        }

        val importer = rememberLauncherForActivityResult(OpenMultipleDocuments()) { files ->
            if (files.isNotEmpty()) operation {
                val skin = withContext(Dispatchers.IO) { contentResolver.readSkin(files) }
                call("import", params("skin" to skin))
                revision++
                notifyUser("已更换形象")
            }
        }
        fun save(changes: JSONObject) = operation {
            val result = call("save", changes) as JSONObject
            val enabled = result.getJSONObject("voice").getBoolean("startVoice")
            getSharedPreferences(Bridge.CHANNEL, 0).edit { putBoolean("enabled", enabled) }
            data = result
            screen = ""
            rows = emptyList()
            notifyUser("已保存设置")
            if (enabled && Build.VERSION.SDK_INT >= 33 &&
                checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
        fun enroll(ready: (String) -> Unit) = operation {
            if (foreground && screen == "fields") {
                enrolling = true
                try {
                    val result = call("speaker-enroll") as JSONObject
                    if (foreground && screen == "fields") ready(result.getString("profile"))
                } finally { enrolling = false }
            }
        }
        fun memory(route: String, args: JSONObject, done: () -> Unit) = operation {
            val result = call(route, args) as JSONObject
            when (route) {
                "memory-preview" -> preview = result
                "memory-open" -> {
                    if (result.optBoolean("conflict")) {
                        conflict = true
                        notifyUser("记忆文件已有修改，请核对内容")
                    } else try {
                        startActivity(Intent(Intent.ACTION_EDIT).setDataAndType(Bridge.NOTES, "text/plain")
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION))
                    } catch (_: ActivityNotFoundException) {
                        notifyUser("未找到文本编辑器，可点击记忆直接编辑")
                    }
                }
                else -> {
                    data = result
                    if (route == "memory-apply") conflict = false
                }
            }
            done()
        }

        LaunchedEffect(revision) {
            try {
                portrait = withContext(Dispatchers.IO) {
                    val image = exchange("portrait") as JSONObject
                    if (!image.has("icon")) {
                        val icon = exchange("avatar", params("mood" to "icon")) as JSONObject
                        image.put("icon", icon.getString("png"))
                    }
                    Portrait(image)
                }
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) { notifyUser(e.message ?: "形象读取失败") }
        }
        LaunchedEffect(foreground, wake) {
            if (!foreground) return@LaunchedEffect
            val reminder = wake != handledWake
            handledWake = wake
            if (busy || turn.busy) return@LaunchedEffect
            try {
                conflict = try {
                    (call("memory-sync") as? JSONObject)?.optBoolean("conflict") == true
                } catch (e: CancellationException) { throw e }
                catch (e: Exception) { notifyUser(e.message ?: "记忆同步失败"); true }
                refresh()
                if (reminder && screen.isEmpty() && data.getJSONObject("voice").optBoolean("startVoice")) switch(true)
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) { notifyUser(e.message ?: "读取设置失败") }
        }
        LaunchedEffect(voice, foreground) {
            val generation = epoch
            try {
                while (voice && foreground && generation == epoch) {
                    val next = withContext(audioIO) { VoiceState.from(exchange("status") as JSONObject) }
                    if (generation != epoch) break
                    status = next
                    delay(if (next.active) 50L else 160L)
                }
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) { leaveVoice(); notifyUser(e.message ?: "语音异常") }
        }

        val messages = remember(data) { data.optJSONArray("messages")?.objects().orEmpty() }
        val notes = remember(data) { data.optJSONArray("memories")?.strings().orEmpty() }
        Box(Modifier.fillMaxSize().background(Color(0xfff7f7fd)).safeDrawingPadding().imePadding(),
            contentAlignment = Alignment.TopCenter) {
            when (screen) {
                "fields" -> SettingsScreen(rows, portrait, busy, data.optBoolean("keyError"), ::back,
                    { importer.launch(arrayOf("*/*")) }, { operation { call("reset"); revision++ } }, ::save,
                    enrolling, ::enroll)
                "chats" -> HistoryScreen(messages, data.optString("chatTitle"),
                    (data.opt("chatEpoch") as? Number)?.toLong(), rows, busy, ::back, ::chatCommand)
                "memory" -> MemoryScreen(notes, busy, conflict, preview, ::back, { preview = null }, ::memory)
                else -> ChatScreen(data.optString("name", "热狗"), data.optJSONObject("header"), portrait, messages, turn.pending,
                    voice, status, turn.draft, busy || turn.stopping || data.length() == 0, ::show,
                    { chatCommand("chat-new", JSONObject()) }, ::switch,
                    { if (status.active || status.starting) control("hangup") else listen(true) },
                    { turn.draft = it }, { job {
                        if (!busy && !voice) turn.sendOrCancel(::call, (data.opt("chatEpoch") as? Number)?.toLong()) { data = it }
                    } })
            }
        }
    }
}
