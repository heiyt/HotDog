package org.animehead.xiaowei

import androidx.compose.runtime.*
import kotlinx.coroutines.CancellationException
import org.json.JSONObject
import java.util.UUID

// Accessed on the main thread. Native HTTP work can finish long after the
// matching turn was cancelled and a different chat has been opened.
internal class TextTurn {
    var draft by mutableStateOf("")
    var pending by mutableStateOf("")
        private set
    var stopping by mutableStateOf(false)
        private set
    val busy get() = pending.isNotEmpty() || stopping
    private var current: String? = null

    private fun finish() {
        current = null
        pending = ""
    }

    suspend fun sendOrCancel(
        call: suspend (String, JSONObject) -> Any, epoch: Long?, display: (JSONObject) -> Unit
    ) {
        if (stopping) return
        val active = current
        if (active != null) {
            stopping = true
            try {
                call("cancel", params("id" to active))
                if (current == active) {
                    if (draft.isEmpty()) draft = pending
                    finish()
                    display(call("state", JSONObject()) as JSONObject)
                }
            } finally {
                stopping = false
            }
            return
        }
        val text = draft.trim()
        if (text.isEmpty()) return
        val id = UUID.randomUUID().toString()
        current = id
        pending = text
        draft = ""
        try {
            val next = call("chat", params("text" to text, "id" to id).put("chatEpoch", epoch)) as JSONObject
            if (current == id) display(next)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            if (current == id) {
                if (draft.isEmpty()) draft = text
                if (!stopping) throw e
            }
        } finally {
            if (current == id) finish()
        }
    }
}
