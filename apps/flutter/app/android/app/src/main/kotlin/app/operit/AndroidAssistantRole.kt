package app.operit

import android.app.Activity
import android.app.role.RoleManager
import android.content.ComponentName
import android.content.Intent
import android.os.Build
import android.provider.Settings
import io.flutter.plugin.common.MethodChannel

/** Owns the user-confirmed default assistant selection for this installation. */
internal class AndroidAssistantRole(private val activity: Activity) {
    private var pending: MethodChannel.Result? = null

    /** Reads the system selection each time the authorization page refreshes. */
    fun status(): String {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val roles = activity.getSystemService(RoleManager::class.java)
            return when {
                roles == null || !roles.isRoleAvailable(RoleManager.ROLE_ASSISTANT) -> "Unavailable"
                roles.isRoleHeld(RoleManager.ROLE_ASSISTANT) -> "Satisfied"
                else -> "Missing"
            }
        }
        val assistant = Settings.Secure.getString(activity.contentResolver, "assistant")
            ?.let(ComponentName::unflattenFromString)
        return when {
            assistant?.packageName == activity.packageName -> "Satisfied"
            Intent(Settings.ACTION_VOICE_INPUT_SETTINGS).resolveActivity(activity.packageManager) == null -> "Unavailable"
            else -> "Missing"
        }
    }

    /** Opens the Android role prompt or the pre-Android 10 assistant picker. */
    fun request(result: MethodChannel.Result) {
        if (pending != null) {
            result.error("PERMISSION_REQUEST_ACTIVE", "Assistant selection is already open", null)
            return
        }
        try {
            val intent = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val roles = checkNotNull(activity.getSystemService(RoleManager::class.java))
                roles.createRequestRoleIntent(RoleManager.ROLE_ASSISTANT)
            } else {
                Intent(Settings.ACTION_VOICE_INPUT_SETTINGS)
            }
            pending = result
            activity.startActivityForResult(intent, REQUEST_CODE)
        } catch (error: Exception) {
            pending = null
            result.error("ASSISTANT_REQUEST_ERROR", error.message, null)
        }
    }

    /** Completes the prompt on either choice so Flutter can read the actual role holder. */
    fun onActivityResult(requestCode: Int): Boolean {
        if (requestCode != REQUEST_CODE) return false
        val result = pending
        pending = null
        result?.success(null)
        return true
    }

    private companion object {
        const val REQUEST_CODE = 2410
    }
}
