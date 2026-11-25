package me.rerere.ai.util

import org.slf4j.LoggerFactory

/**
 * Windows 移植新增：替代 android.util.Log 的 slf4j 门面。
 * 保持 (tag, message[, throwable]) 签名，调用点无需改动。
 */
internal object Log {
    fun d(tag: String, message: String) {
        LoggerFactory.getLogger(tag).debug(message)
    }

    fun i(tag: String, message: String) {
        LoggerFactory.getLogger(tag).info(message)
    }

    fun w(tag: String, message: String) {
        LoggerFactory.getLogger(tag).warn(message)
    }

    fun w(tag: String, message: String, error: Throwable?) {
        LoggerFactory.getLogger(tag).warn(message, error)
    }

    fun e(tag: String, message: String) {
        LoggerFactory.getLogger(tag).error(message)
    }

    fun e(tag: String, message: String, error: Throwable?) {
        LoggerFactory.getLogger(tag).error(message, error)
    }
}
