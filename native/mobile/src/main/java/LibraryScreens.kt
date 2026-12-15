package org.animehead.xiaowei

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import org.json.JSONArray
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.*

internal val violet = Color(0xff6050d2)
internal val ink = Color(0xff29263f)
internal val grey = Color(0xff68667f)
internal val pale = Color(0xffeeebff)
internal val danger = Color(0xffb63652)
internal val pill = RoundedCornerShape(30.dp)
internal val card = RoundedCornerShape(21.dp)

@Composable
internal fun Page(
    title: String, back: () -> Unit,
    action: @Composable () -> Unit = {}, content: @Composable () -> Unit
) {
    BackHandler(onBack = back)
    Column(Modifier.widthIn(max = 760.dp).fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "返回") }
            Text(title, Modifier.weight(1f), fontSize = 21.sp, fontWeight = FontWeight.Bold)
            action()
        }
        content()
    }
}

@Composable
internal fun SectionTitle(text: String) {
    Text(text, Modifier.padding(start = 6.dp, top = 8.dp), color = grey,
        fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
}

@Composable
internal fun Confirm(title: String, message: String, label: String, close: () -> Unit, accept: () -> Unit) {
    AlertDialog(
        onDismissRequest = close, title = { Text(title) },
        text = { Text(message, Modifier.verticalScroll(rememberScrollState())) },
        dismissButton = { TextButton(close) { Text("取消") } },
        confirmButton = { TextButton(accept) { Text(label, color = danger) } }
    )
}

private data class Chat(val id: String?, val title: String, val time: Long, val epoch: Long? = null)

@Composable
private fun RenameChat(chat: Chat, busy: Boolean, dismiss: () -> Unit, submit: (String) -> Unit) {
    val initial = chat.title.lineSequence().joinToString(" ").trim()
    var value by remember(chat.id) { mutableStateOf(TextFieldValue(initial, TextRange(0, initial.length))) }
    val focus = remember { FocusRequester() }
    val title = value.text.trim()
    val length = title.codePointCount(0, title.length)
    val invalid = title.any { it.isISOControl() || it == '\u2028' || it == '\u2029' }
    val canSave = !busy && length in 1..48 && !invalid && title != chat.title
    AlertDialog(
        onDismissRequest = { if (!busy) dismiss() },
        title = { Text("重命名聊天") },
        text = {
            OutlinedTextField(value, { value = it }, Modifier.fillMaxWidth().focusRequester(focus),
                label = { Text("聊天名称") }, singleLine = true, enabled = !busy,
                isError = invalid || length !in 1..48,
                supportingText = { Text(when {
                    invalid -> "请输入单行名称"
                    length == 0 -> "聊天名称不能为空"
                    else -> "$length / 48"
                }) },
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { if (canSave) submit(title) }))
            LaunchedEffect(Unit) { focus.requestFocus() }
        },
        dismissButton = { TextButton(dismiss, enabled = !busy) { Text("取消") } },
        confirmButton = { TextButton({ submit(title) }, enabled = canSave) { Text("保存") } }
    )
}

@Composable
internal fun HistoryScreen(
    messages: List<JSONObject>, currentTitle: String, epoch: Long?, archives: List<JSONObject>, busy: Boolean,
    back: () -> Unit, change: (String, JSONObject) -> Unit
) {
    val date = remember { SimpleDateFormat("yyyy/MM/dd  HH:mm", Locale.getDefault()) }
    var deleting by remember { mutableStateOf<Chat?>(null) }
    // A successful mutation refreshes the list. Keep the draft open on failure.
    var renaming by remember(archives) { mutableStateOf<Chat?>(null) }
    val current = remember(messages, currentTitle, epoch) {
        val first = messages.firstOrNull { it.optString("role") == "user" } ?: messages.firstOrNull()
        first?.let { Chat(null, currentTitle.ifBlank { it.optString("text").take(96) }, messages.last().optLong("at"), epoch) }
    }
    val saved = remember(archives) {
        archives.map { Chat(it.getString("id"), it.optString("title"), it.optLong("at")) }
    }
    @Composable fun entry(item: Chat) {
        val isCurrent = item.id == null
        Row(Modifier.fillMaxWidth().background(if (isCurrent) pale else Color.White, card)
            .clickable(enabled = !busy, onClick = {
                if (isCurrent) back() else change("chat-open", params("id" to item.id!!))
            }).padding(16.dp, 12.dp, 6.dp, 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(item.title, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(date.format(Date(item.time)), color = grey, fontSize = 13.sp)
            }
            if (!isCurrent) IconButton({ renaming = item }, enabled = !busy) {
                Icon(Icons.Default.Edit, "重命名聊天", tint = violet)
            }
            val canDelete = !busy && (!isCurrent || item.epoch != null)
            IconButton({ deleting = item }, enabled = canDelete) {
                Icon(Icons.Default.Delete, if (isCurrent) "清空当前聊天" else "删除聊天", tint = if (canDelete) danger else grey)
            }
        }
    }
    Page("聊天记录", back, {
        Button({ change("chat-new", JSONObject()) }, enabled = !busy) {
            Icon(Icons.Default.Add, null, Modifier.size(18.dp))
            Text("新建聊天")
        }
    }) {
        LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (current != null) {
                item { SectionTitle("当前聊天") }
                item { entry(current) }
            }
            item { SectionTitle("历史聊天 · " + saved.size) }
            items(saved, key = { requireNotNull(it.id) }) { entry(it) }
            if (saved.isEmpty()) item {
                Text("新建聊天时，已有的对话会保留在这里。", Modifier.padding(8.dp), color = grey)
            }
        }
    }
    renaming?.let { target ->
        RenameChat(target, busy, { renaming = null }) { title ->
            change("chat-rename", params("id" to requireNotNull(target.id), "title" to title))
        }
    }
    deleting?.let { target ->
        val id = target.id
        Confirm(if (id == null) "清空当前聊天？" else "删除这段聊天？",
            "「" + target.title.take(42) + "」\n聊天内容将无法恢复，已保存的记忆会保留。",
            if (id == null) "清空" else "删除", { deleting = null }) {
            deleting = null
            if (id != null) change("chat-delete", params("id" to id))
            else target.epoch?.let { change("clear", params("chatEpoch" to it)) }
        }
    }
}

internal fun JSONArray.strings() = List(length()) { getString(it) }

@Composable
internal fun MemoryScreen(
    notes: List<String>, busy: Boolean, conflict: Boolean, preview: JSONObject?,
    back: () -> Unit, dismissPreview: () -> Unit,
    update: (String, JSONObject, () -> Unit) -> Unit
) {
    var editing by remember { mutableStateOf<String?>(null) }
    var deleting by remember { mutableStateOf<String?>(null) }
    Page("记忆", back, {
        Button({ editing = "" }, enabled = !busy) {
            Icon(Icons.Default.Add, null, Modifier.size(18.dp))
            Text("添加记忆")
        }
    }) {
        LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            item {
                Column(Modifier.fillMaxWidth().background(pale, card).padding(16.dp, 12.dp)) {
                    Text(if (conflict) "文件和应用中的记忆不一致" else "记忆.txt", fontWeight = FontWeight.Bold)
                    Text(if (conflict) "请核对文件内容，再决定是否使用文件中的记忆。"
                        else "用系统编辑器修改，每行一条。保存后回到热狗即可同步。",
                        color = grey, fontSize = 14.sp)
                    Row(Modifier.horizontalScroll(rememberScrollState())) {
                        TextButton({ update("memory-open", params("choice" to if (conflict) "resume" else "")) {} },
                            enabled = !busy) { Text(if (conflict) "继续编辑文件" else "用系统编辑器打开") }
                        if (conflict) TextButton({ update("memory-preview", JSONObject()) {} },
                            enabled = !busy) { Text("核对内容") }
                    }
                }
            }
            item { SectionTitle("已保存 · " + notes.size + " / 80") }
            if (notes.isEmpty()) item { Text("还没有记忆，可以添加昵称或喜好。", color = grey) }
            items(notes) { note ->
                Row(Modifier.fillMaxWidth().background(Color.White, card)
                    .clickable(enabled = !busy) { editing = note }.padding(16.dp, 8.dp, 4.dp, 8.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Text(note, Modifier.weight(1f))
                    IconButton({ editing = note }, enabled = !busy) { Icon(Icons.Default.Edit, "编辑记忆", tint = violet) }
                    IconButton({ deleting = note }, enabled = !busy) { Icon(Icons.Default.Delete, "删除记忆", tint = danger) }
                }
            }
        }
    }
    editing?.let { old ->
        var value by remember(old) { mutableStateOf(old) }
        val length = value.trim().let { it.codePointCount(0, it.length) }
        AlertDialog(onDismissRequest = { editing = null },
            title = { Text(if (old.isEmpty()) "添加记忆" else "编辑记忆") },
            text = {
                OutlinedTextField(value, { value = it }, minLines = 3, maxLines = 7,
                    supportingText = { Text("$length / 240") }, placeholder = { Text("记住我的喜好…") },
                    isError = length > 240)
            },
            dismissButton = { TextButton({ editing = null }) { Text("取消") } },
            confirmButton = {
                TextButton({
                    update(if (old.isEmpty()) "remember" else "memory-edit",
                        params("old" to old, "text" to value.trim())) { editing = null }
                }, enabled = !busy && length in 1..240 && value.trim() != old) { Text("保存") }
            })
    }
    deleting?.let { target ->
        Confirm("删除这条记忆？", target, "删除", { deleting = null }) {
            deleting = null
            update("forget", params("text" to target)) {}
        }
    }
    if (preview != null) {
        val edited = preview.getJSONArray("edited").strings()
        AlertDialog(onDismissRequest = dismissPreview, title = { Text("核对记忆") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    SectionTitle("当前记忆")
                    Text(notes.joinToString("\n").ifEmpty { "无" })
                    SectionTitle("文件内容")
                    Text(edited.joinToString("\n").ifEmpty { "文件为空，应用后将删除全部记忆。" })
                }
            },
            dismissButton = { TextButton(dismissPreview) { Text("取消") } },
            confirmButton = {
                TextButton({ update("memory-apply", preview, dismissPreview) }, enabled = !busy) {
                    Text(if (edited.isEmpty()) "清空记忆" else "用文件替换", color = danger)
                }
            })
    }
}
