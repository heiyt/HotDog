package org.animehead.xiaowei

import android.Manifest
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.*
import androidx.compose.ui.unit.*
import org.json.JSONObject

private val tabs = listOf("角色", "语音", "文字", "声纹")
private val numbers = setOf("voice.waitSeconds", "voice.pauseMs", "voice.sensitivity")

// Never persist a draft in savedInstanceState. Rust returns only the presence of saved keys.
private class SettingsDraft(rows: List<JSONObject>) {
    val fields = rows.associateBy { it.getString("id") }
    val values = mutableStateMapOf<String, String>().apply {
        for ((id, field) in fields) put(id, field.getString("value"))
    }
    val removed = mutableStateMapOf<String, Boolean>()
    var profile by mutableStateOf<String?>(null)

    // Keep drafts across provider switches, including pending removals, until Save.
    val streaming get() = values["voice.asrProvider"] == "doubao"
    private val inactive get() = if (streaming) "asr" else "doubaoAsr"
    private val submitted get() = values.filterKeys { !it.startsWith("services.$inactive.") }
    private val removals get() = removed - inactive

    fun changed() = profile != null || removed.containsValue(true) || fields.any { (id, field) ->
        field.optString("value") != values[id]
    }

    fun preset(service: String) {
        for ((id, field) in fields) {
            if (!field.isNull("preset") && id.startsWith("services.$service."))
                values[id] = field.getString("preset")
        }
    }

    fun urlChanged(service: String): Boolean {
        val id = "services.$service.url"
        return fields[id]?.getString("value") != values[id]?.trim()
    }

    fun losingKeys() = fields.mapNotNull { (id, field) ->
        if (!field.optBoolean("saved")) return@mapNotNull null
        val service = id.substringAfter('.').substringBefore('.')
        if (service == inactive) return@mapNotNull null
        if (removed[service] == true || (urlChanged(service) && values[id].isNullOrBlank())) {
            when (service) {
                "asr" -> "普通语音识别"
                "seeduplex" -> "豆包实时语音"
                else -> field.getString("label").substringBefore(" · ").removeSuffix(" API Key")
            }
        } else null
    }

    fun replacesVault() = removals.containsValue(true) ||
        submitted.any { (id, value) -> id.endsWith(".key") && value.isNotBlank() }

    fun json() = JSONObject(submitted).apply {
        profile?.let { put("speakerProfile", it) }
        // Keep any typed replacement in memory for Undo, never submit it for a removed service.
        for ((service, remove) in removals) if (remove) put("services.$service.key", "")
        put("removeKeys", JSONObject(removals))
    }
}

@Composable
internal fun SettingsScreen(
    rows: List<JSONObject>, portrait: Portrait?, busy: Boolean, keyError: Boolean,
    back: () -> Unit, importSkin: () -> Unit, reset: () -> Unit, save: (JSONObject) -> Unit,
    enrolling: Boolean, enroll: ((String) -> Unit) -> Unit
) {
    val draft = remember(rows) { SettingsDraft(rows) }
    var tab by remember { mutableIntStateOf(0) }
    var discard by remember { mutableStateOf(false) }
    var resetPrompt by remember { mutableStateOf(false) }
    var removePrompt by remember { mutableStateOf(emptyList<String>()) }
    var vaultPrompt by remember { mutableStateOf(false) }
    fun exit() {
        if (!busy) {
            if (draft.changed()) discard = true else back()
        }
    }
    Page("设置", ::exit, {
        Button({
            val losingKeys = draft.losingKeys()
            when {
                keyError && draft.replacesVault() -> vaultPrompt = true
                losingKeys.isNotEmpty() -> removePrompt = losingKeys
                else -> save(draft.json())
            }
        }, enabled = !busy) { Text("保存设置") }
    }) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp).background(pale, pill).padding(4.dp),
            horizontalArrangement = Arrangement.SpaceEvenly) {
            tabs.forEachIndexed { index, label ->
                val active = index == tab
                Text(label, Modifier.weight(1f).clip(pill).background(if (active) Color.White else Color.Transparent)
                    .clickable(enabled = !busy) { tab = index }.padding(vertical = 11.dp), textAlign = TextAlign.Center,
                    color = if (active) violet else grey, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
            }
        }
        key(tab) {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (keyError) Text("原有密钥读取失败，请重新打开应用并检查手机解锁设置。", color = danger)
                when (tab) {
                    0 -> {
                        SettingsCard("应用内形象") {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Mascot(portrait, Modifier.size(84.dp))
                                Column(Modifier.weight(1f)) {
                                    Text("同时选择 character.json、body.svg 和 icon.svg。形象会立即更新。",
                                        fontSize = 13.sp, lineHeight = 19.sp, color = grey)
                                    Row(Modifier.horizontalScroll(rememberScrollState())) {
                                        TextButton(importSkin, enabled = !busy) { Text("导入形象") }
                                        TextButton({ resetPrompt = true }, enabled = !busy) { Text("恢复小狗") }
                                    }
                                }
                            }
                        }
                        SettingsCard("角色信息") {
                            Fields(draft, "name", "persona", "expressive")
                        }
                    }
                    1 -> {
                        SettingsCard("对话方式") {
                            Fields(draft, "voice.engine", "voice.waitSeconds")
                        }
                        if (draft.values["voice.engine"] == "seeduplex") SettingsCard("豆包实时语音") {
                            Text("豆包负责识别、对话和合成。切回经典模式可单独配置识别和合成。", fontSize = 13.sp, color = grey)
                            Fields(draft, "services.seeduplex.key", "voice.seedVoice", "voice.seedWord", "voice.startVoice")
                        } else {
                            RecognitionCard(draft)
                            SettingsCard("语音合成") {
                                FilledTonalButton({ draft.preset("tts") }) { Text("填入硅基流动合成预设") }
                                Fields(draft, "services.tts.url", "services.tts.model", "services.tts.key", "services.tts.voice")
                            }
                            SettingsCard("唤醒与收音") {
                                Fields(draft, "voice.wakeWord", "voice.pauseMs", "voice.sensitivity", "voice.interrupt")
                            }
                        }
                    }
                    2 -> {
                        SettingsCard("文字模型") {
                            Text("文字聊天和经典语音共用这个模型。", fontSize = 13.sp, color = grey)
                            FilledTonalButton({ draft.preset("chat") }) { Text("填入 DeepSeek 预设") }
                            Fields(draft, "services.chat.url", "services.chat.model", "services.chat.key")
                        }
                    }
                    3 -> SpeakerCard(draft, busy, enrolling, enroll)
                }
                Spacer(Modifier.height(8.dp))
            }
        }
    }
    if (discard) Confirm("放弃修改？", "还有未保存的设置。", "放弃修改", { discard = false }, back)
    if (resetPrompt) Confirm("恢复小狗形象？", "再次使用当前形象需要重新导入文件。", "恢复",
        { resetPrompt = false }) { resetPrompt = false; reset() }
    if (removePrompt.isNotEmpty()) Confirm("移除已保存的密钥？",
        "保存后将移除${removePrompt.joinToString("、")}的密钥。下次使用这些服务时需要重新填写。",
        "移除并保存", { removePrompt = emptyList() }) { removePrompt = emptyList(); save(draft.json()) }
    if (vaultPrompt) Confirm("替换无法解密的密钥？", "原有密钥目前无法读取。替换后，旧密钥可能无法恢复。请确认已经备份。",
        "确认替换", { vaultPrompt = false }) {
        vaultPrompt = false
        save(draft.json().put("replaceUnreadableKeys", true))
    }
}

@Composable
private fun SpeakerCard(draft: SettingsDraft, busy: Boolean, enrolling: Boolean, enroll: ((String) -> Unit) -> Unit) {
    val context = LocalContext.current
    val id = "voice.speakerFilter"
    val available = draft.profile?.isNotEmpty() ?: (draft.fields[id]?.optBoolean("enrolled") == true)
    val permission = rememberLauncherForActivityResult(RequestPermission()) { granted ->
        if (granted) enroll { profile ->
            draft.profile = profile
            draft.values[id] = "true"
        } else Toast.makeText(context, "请允许使用麦克风后再录入", Toast.LENGTH_SHORT).show()
    }
    SettingsCard("声纹筛选") {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("启用声纹筛选", Modifier.weight(1f))
            Switch(draft.values[id] == "true", { draft.values[id] = it.toString() }, enabled = available && !busy)
        }
        Text(when {
            enrolling -> "录入中，请连续说话 4 秒…"
            draft.profile == "" -> "待删除，取消设置可保留原声纹。"
            draft.profile != null -> "已录入，保存设置后生效。"
            available -> "已录入，可随时暂停筛选。"
            else -> "请在安静处录入自己的声音，点按后连续说话 4 秒。"
        }, color = grey, fontSize = 14.sp)
        Button({ permission.launch(Manifest.permission.RECORD_AUDIO) }, Modifier.fillMaxWidth(), enabled = !busy) {
            Text(if (available) "重新录入 · 4 秒" else "录入声纹 · 4 秒")
        }
        if (available) TextButton({
            draft.profile = ""
            draft.values[id] = "false"
        }, enabled = !busy) { Text("删除声纹", color = danger) }
    }
    SettingsCard("使用说明") {
        Text("两种语音模式都可用。仅在本机加密保存特征，不保留录音。筛选会增加约 0.7 秒延迟，可能误判，不能用于身份认证。", color = grey, fontSize = 14.sp)
    }
}

@Composable
private fun RecognitionCard(draft: SettingsDraft) {
    SettingsCard("语音识别") {
        Fields(draft, "voice.asrProvider")
        if (draft.streaming) {
            Text("豆包只负责实时转写。请填写流式语音识别 2.0（小时版）的 API Key。", fontSize = 13.sp, color = grey)
            Fields(draft, "services.doubaoAsr.key")
        } else {
            Text("停顿后上传录音片段，支持 OpenAI 兼容接口。", fontSize = 13.sp, color = grey)
            FilledTonalButton({ draft.preset("asr") }) { Text("填入硅基流动识别预设") }
            Fields(draft, "services.asr.url", "services.asr.model", "services.asr.key")
        }
        Text("只保存当前识别方式的修改，另一组配置和密钥保持不变。", fontSize = 13.sp, color = grey)
    }
}

@Composable
private fun SettingsCard(title: String, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().background(Color.White, card).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(title, fontWeight = FontWeight.Bold, fontSize = 17.sp)
        content()
    }
}

@Composable
private fun Fields(draft: SettingsDraft, vararg ids: String) {
    for (id in ids.filter { it in draft.fields }) key(id) {
        val field = draft.fields.getValue(id)
        val label = if (id == "voice.startVoice") "开机通知提醒进入语音"
                    else field.getString("label").substringAfter(" · ")
        val value = draft.values[id].orEmpty()
        when (field.getString("kind")) {
            "bool" -> Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(label, Modifier.weight(1f))
                Switch(value == "true", { draft.values[id] = it.toString() })
            }
            "select" -> {
                val options = field.getJSONArray("options")
                var expanded by remember { mutableStateOf(false) }
                val choices = remember(options) { List(options.length()) { options.getJSONArray(it) } }
                Box {
                    OutlinedButton({ expanded = true }, Modifier.fillMaxWidth(), shape = RoundedCornerShape(14.dp)) {
                        Text(label, color = grey)
                        Text(choices.firstOrNull { it.getString(0) == value }?.getString(1) ?: value,
                            Modifier.weight(1f).padding(start = 14.dp))
                        Icon(Icons.Default.ArrowDropDown, null)
                    }
                    DropdownMenu(expanded, { expanded = false }) {
                        choices.forEach { item ->
                            DropdownMenuItem(text = { Text(item.getString(1)) },
                                onClick = { draft.values[id] = item.getString(0); expanded = false })
                        }
                    }
                }
            }
            else -> {
                val secret = field.getString("kind") == "secret"
                val service = id.substringAfter('.').substringBefore('.')
                val saved = field.optBoolean("saved")
                val remove = secret && draft.removed[service] == true
                val keyboard = when {
                    secret -> KeyboardType.Password
                    id in numbers -> KeyboardType.Number
                    id.endsWith(".url") -> KeyboardType.Uri
                    else -> KeyboardType.Text
                }
                OutlinedTextField(if (remove) "" else value, { draft.values[id] = it }, Modifier.fillMaxWidth(),
                    label = { Text(label) }, singleLine = id != "persona", enabled = !remove,
                    minLines = if (id == "persona") 4 else 1, maxLines = if (id == "persona") 9 else 1,
                    visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
                    keyboardOptions = KeyboardOptions(keyboardType = keyboard),
                    shape = RoundedCornerShape(14.dp))
                if (saved) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(when {
                            remove -> "待移除，保存后生效"
                            draft.urlChanged(service) -> "新地址需重填密钥"
                            value.isNotBlank() -> "保存后更新密钥"
                            else -> "已保存，留空保留"
                        }, Modifier.weight(1f).padding(end = 8.dp), color = if (remove) danger else grey, fontSize = 13.sp)
                        val tint = if (remove) violet else danger
                        OutlinedButton(
                            onClick = { draft.removed[service] = !remove },
                            colors = ButtonDefaults.outlinedButtonColors(contentColor = tint),
                            border = BorderStroke(1.dp, tint.copy(alpha = .55f)),
                            contentPadding = PaddingValues(horizontal = 12.dp)
                        ) {
                            if (!remove) {
                                Icon(Icons.Default.Delete, null, Modifier.size(17.dp))
                                Spacer(Modifier.width(4.dp))
                            }
                            Text(if (remove) "撤销移除" else "移除密钥")
                        }
                    }
                }
            }
        }
    }
}
