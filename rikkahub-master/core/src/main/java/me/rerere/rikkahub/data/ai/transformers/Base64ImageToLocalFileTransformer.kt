package me.rerere.rikkahub.data.ai.transformers

import me.rerere.ai.ui.UIMessage
import me.rerere.rikkahub.data.files.FilesManager

/** Windows 移植：原 object 通过 Koin 拿 FilesManager，改成构造注入 */
class Base64ImageToLocalFileTransformer(
    private val filesManager: FilesManager,
) : OutputMessageTransformer {
    override suspend fun onGenerationFinish(
        ctx: TransformerContext,
        messages: List<UIMessage>,
    ): List<UIMessage> {
        return messages.map { message ->
            filesManager.convertBase64ImagePartToLocalFile(message)
        }
    }
}
