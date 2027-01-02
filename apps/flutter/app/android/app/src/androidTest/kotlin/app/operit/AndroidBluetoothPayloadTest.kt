package app.operit

import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.fail
import org.junit.Test

class AndroidBluetoothPayloadTest {
    @Test
    fun explicitNullIsEquivalentToMissingFieldForText() {
        val expected = "你好".toByteArray(Charsets.UTF_8)
        for (json in listOf(
            "{\"text\":\"你好\"}",
            "{\"text\":\"你好\",\"dataBase64\":null}",
            "{\"text\":\"你好\",\"dataBase64\":\"\"}",
        )) {
            assertArrayEquals(expected, bluetoothPayloadBytes(JSONObject(json)))
        }
    }

    @Test
    fun explicitNullIsEquivalentToMissingFieldForBinary() {
        val expected = byteArrayOf(0x10, 0xff.toByte(), 0x20, 0xf0.toByte())
        for (json in listOf(
            "{\"dataBase64\":\"EP8g8A==\"}",
            "{\"text\":null,\"dataBase64\":\"EP8g8A==\"}",
            "{\"text\":\"\",\"dataBase64\":\"EP8g8A==\"}",
        )) {
            assertArrayEquals(expected, bluetoothPayloadBytes(JSONObject(json)))
        }
    }

    @Test
    fun literalNullTextIsNotDiscarded() {
        assertArrayEquals("null".toByteArray(), bluetoothPayloadBytes(JSONObject("{\"text\":\"null\",\"dataBase64\":null}")))
    }

    @Test
    fun rejectsMissingOrAmbiguousPayloads() {
        for (json in listOf(
            "{}",
            "{\"text\":null,\"dataBase64\":null}",
            "{\"text\":\"\",\"dataBase64\":\"\"}",
            "{\"text\":\"A\",\"dataBase64\":\"QQ==\"}",
            "{\"text\":\"A\",\"dataBase64\":\"null\"}",
            "{\"text\":null,\"dataBase64\":\"\"}",
        )) {
            try {
                bluetoothPayloadBytes(JSONObject(json))
                fail("Expected exactly-one validation: $json")
            } catch (error: IllegalArgumentException) {
                assertEquals("Provide exactly one of text or dataBase64", error.message)
            }
        }
    }
}
