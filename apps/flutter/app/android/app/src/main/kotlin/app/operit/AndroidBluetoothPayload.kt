package app.operit

import android.util.Base64
import java.nio.charset.StandardCharsets
import org.json.JSONObject

/** Decodes one Bluetooth payload, treating explicit JSON null like an omitted field. */
internal fun bluetoothPayloadBytes(params: JSONObject): ByteArray {
    val text = if (params.isNull("text")) "" else params.optString("text", "")
    val dataBase64 = if (params.isNull("dataBase64")) "" else params.optString("dataBase64", "")
    if (text.isNotEmpty() == dataBase64.isNotEmpty()) {
        throw IllegalArgumentException("Provide exactly one of text or dataBase64")
    }
    return if (text.isNotEmpty()) {
        text.toByteArray(StandardCharsets.UTF_8)
    } else {
        Base64.decode(dataBase64, Base64.DEFAULT)
    }
}
