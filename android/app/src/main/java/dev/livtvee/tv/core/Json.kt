package dev.livtvee.tv.core

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull

/** Lenient JSON: providers add fields and send nulls freely. */
val AppJson = Json {
    ignoreUnknownKeys = true
    coerceInputValues = true
    explicitNulls = false
    isLenient = true
}

/** Loose readers: provider JSON puts numbers, strings and booleans in any field. */
fun JsonElement?.looseString(): String? = when (this) {
    null, is JsonNull -> null
    is JsonPrimitive -> contentOrNull
    else -> null
}

fun JsonElement?.looseLong(): Long? = when (this) {
    null, is JsonNull -> null
    is JsonPrimitive -> longOrNull ?: content.trim().toLongOrNull() ?: content.trim().toDoubleOrNull()?.toLong()
    else -> null
}

fun JsonElement?.looseBool(): Boolean? = when (this) {
    null, is JsonNull -> null
    is JsonPrimitive -> booleanOrNull ?: when (content.trim().lowercase()) {
        "1", "true", "yes", "y" -> true
        "0", "false", "no", "n", "" -> false
        else -> null
    }
    else -> null
}
