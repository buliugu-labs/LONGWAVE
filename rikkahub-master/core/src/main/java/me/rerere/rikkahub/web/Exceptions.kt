package me.rerere.rikkahub.web

import io.ktor.http.HttpStatusCode

/**
 * Windows 移植：原在 app 的 web/Exceptions.kt。
 * ChatService 会抛 BadRequestException/NotFoundException，随它一起迁入 core，
 * 之后 WebApi 层（也在 core 之外复用同一包名）照旧 catch 映射成 HTTP 状态。
 */
sealed class ApiException(
    override val message: String,
    val status: HttpStatusCode
) : RuntimeException(message)

class BadRequestException(message: String) : ApiException(message, HttpStatusCode.BadRequest)
class NotFoundException(message: String) : ApiException(message, HttpStatusCode.NotFound)
class UnauthorizedException(message: String) : ApiException(message, HttpStatusCode.Unauthorized)
class ForbiddenException(message: String) : ApiException(message, HttpStatusCode.Forbidden)
class ConflictException(message: String) : ApiException(message, HttpStatusCode.Conflict)
