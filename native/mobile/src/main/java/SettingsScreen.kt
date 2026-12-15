package org.animehead.xiaowei

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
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

private val tabs = listOf("角色", "语音", "文字模型", "经典语音")
private val numbers = setOf("voice.waitSeconds", "voice.pauseMs", "voice.sensitivity")

// Never persist a draft in savedInstanceState. Rust returns only the presence of saved keys.
private class SettingsDraft(rows: List<JSONObject>) {
    val fields = rows.associateBy { it.getString("id") }
    val values = mutableStateMapOf<String, String>().apply {
        for ((id, field) in fields) put(id, field.getString("value"))
    }
    val removed = mutableStateMapOf<String, Boolean>()

    fun changed() = removed.containsValue(true) || fields.any { (id, field) ->
        field.optString("value") != values[id]
    }

    fun preset(chat: Boolean) {
        for ((id, field) in fields) {
            if (!field.isNull("preset") && id.startsWith("services.chat.") == chat)
                values[id] = field.getString("preset")
        }
    }

    fun urlChanged(service: String): Boolean {
        val id = "services.$service.url"
        return fields[id]?.getString("value") != values[id]?.trim()
    }

    fun losingKeys() = fields.any { (id, field) ->
        val service = id.substringAfter('.').substringBefore('.')
        field.optBoolean("saved") && (removed[service] == true ||
            (urlChanged(service) && values[id].isNullOrBlank()))
    }

    fun replacesVault() = removed.containsValue(true) ||
        values.any { (id, value) -> id.endsWith(".key") && value.isNotBlank() }

    fun json() = JSONObject(values.toMap()).put("removeKeys", JSONObject(removed.toMap()))
}

@Composable
internal fun SettingsScreen(
    rows: List<JSONObject>, portrait: Portrait?, busy: Boolean, keyError: Boolean,
    back: () -> Unit, importSkin: () -> Unit, reset: () -> Unit, save: (JSONObject) -> Unit
) {
    val draft = remember(rows) { SettingsDraft(rows) }
    var tab by remember { mutableIntStateOf(0) }
    var discard by remember { mutableStateOf(false) }
    var resetPrompt by remember { mutableStateOf(false) }
    var removePrompt by remember { mutableStateOf(false) }
    var vaultPrompt by remember { mutableStateOf(false) }
    fun exit() {
        if (!busy) {
            if (draft.changed()) discard = true else back()
        }
    }
    Page("设置", ::exit, {
        Button({
            when {
                keyError && draft.replacesVault() -> vaultPrompt = true
                draft.losingKeys() -> removePrompt = true
                else -> save(draft.json())
            }
        }, enabled = !busy) { Text("保存") }
    }) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp).background(pale, pill)
            .horizontalScroll(rememberScrollState()).padding(4.dp),
            horizontalArrangement = Arrangement.SpaceEvenly) {
            tabs.forEachIndexed { index, label ->
                val active = index == tab
                Text(label, Modifier.clip(pill).background(if (active) Color.White else Color.Transparent)
                    .clickable { tab = index }.padding(13.dp, 10.dp),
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
                        SettingsCard("通话") {
                            Fields(draft, "voice.engine", "voice.waitSeconds", "voice.startVoice")
                        }
                        if (draft.values["voice.engine"] == "seeduplex") {
                            SettingsCard("豆包实时语音") {
                                Fields(draft, "voice.seedVoice", "voice.seedWord", "services.seeduplex.key")
                            }
                        } else {
                            SettingsCard("唤醒与收音") {
                                Fields(draft, "voice.wakeWord", "voice.pauseMs", "voice.sensitivity", "voice.interrupt")
                                Text("请到「经典语音」配置语音识别与合成。", fontSize = 13.sp, color = grey)
                            }
                        }
                    }
                    2 -> {
                        Text("用于文字聊天和经典语音对话。", color = grey)
                        FilledTonalButton({ draft.preset(true) }) { Text("填入 DeepSeek 预设") }
                        SettingsCard("文字对话") {
                            Fields(draft, "services.chat.url", "services.chat.model", "services.chat.key")
                        }
                    }
                    3 -> {
                        Text("仅在经典模式中使用，识别和合成可分别设置。", color = grey)
                        FilledTonalButton({ draft.preset(false) }) { Text("填入硅基流动语音预设") }
                        SettingsCard("语音识别") {
                            Fields(draft, "services.asr.url", "services.asr.model", "services.asr.key")
                        }
                        SettingsCard("语音合成") {
                            Fields(draft, "services.tts.url", "services.tts.model", "services.tts.voice", "services.tts.key")
                        }
                    }
                }
                Spacer(Modifier.height(8.dp))
            }
        }
    }
    if (discard) Confirm("放弃修改？", "还有未保存的设置。", "放弃修改", { discard = false }, back)
    if (resetPrompt) Confirm("恢复小狗形象？", "再次使用当前形象需要重新导入文件。", "恢复",
        { resetPrompt = false }) { resetPrompt = false; reset() }
    if (removePrompt) Confirm("移除已保存的密钥？", "已选择移除密钥，或修改了接口地址而未填写新密钥。",
        "移除并保存", { removePrompt = false }) { removePrompt = false; save(draft.json()) }
    if (vaultPrompt) Confirm("替换无法解密的密钥？", "原有密钥目前无法读取。替换后，旧密钥可能无法恢复。请确认已经备份。",
        "确认替换", { vaultPrompt = false }) {
        vaultPrompt = false
        save(draft.json().put("replaceUnreadableKeys", true))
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
                OutlinedTextField(value, { draft.values[id] = it }, Modifier.fillMaxWidth(),
                    label = { Text(label) }, singleLine = id != "persona", enabled = !remove,
                    minLines = if (id == "persona") 4 else 1, maxLines = if (id == "persona") 9 else 1,
                    visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
                    keyboardOptions = KeyboardOptions(keyboardType = keyboard),
                    shape = RoundedCornerShape(14.dp))
                if (saved) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(when {
                            remove -> "保存后移除"
                            draft.urlChanged(service) -> "新地址需重填密钥"
                            value.isNotBlank() -> "保存后更新密钥"
                            else -> "已保存，留空保留"
                        }, Modifier.weight(1f), color = grey, fontSize = 13.sp)
                        TextButton({
                            draft.removed[service] = !remove
                            if (!remove) draft.values[id] = ""
                        }) { Text(if (remove) "撤销" else "移除密钥", color = danger) }
                    }
                }
            }
        }
    }
}
