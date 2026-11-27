package me.rerere.rikkahub.utils

import java.awt.HeadlessException
import java.awt.Toolkit
import java.awt.datatransfer.DataFlavor
import java.awt.datatransfer.StringSelection

private const val TAG = "Clipboard"

// Windows 移植：android.content.ClipboardManager → AWT 系统剪贴板。
// 桌面壳（有 GUI）可用；headless（如单元测试 JVM）下读取返回空串、写入仅记日志。

/** Read clipboard data as text */
fun readClipboardText(): String {
    return runCatching {
        val clipboard = Toolkit.getDefaultToolkit().systemClipboard
        val data = clipboard.getContents(null) ?: return ""
        if (!data.isDataFlavorSupported(DataFlavor.stringFlavor)) return ""
        (data.getTransferData(DataFlavor.stringFlavor) as? String) ?: ""
    }.getOrElse {
        if (it is HeadlessException) {
            Log.w(TAG, "readClipboardText: clipboard unavailable (headless)")
        } else {
            Log.e(TAG, "readClipboardText", it)
        }
        ""
    }
}

/** Write text into clipboard */
fun writeClipboardText(text: String) {
    runCatching {
        val clipboard = Toolkit.getDefaultToolkit().systemClipboard
        clipboard.setContents(StringSelection(text), null)
        Log.i(TAG, "writeClipboardText: ${text.take(100)}")
    }.onFailure {
        if (it is HeadlessException) {
            Log.w(TAG, "writeClipboardText: clipboard unavailable (headless)")
        } else {
            Log.e(TAG, "writeClipboardText: ${text.take(100)}", it)
        }
    }
}
