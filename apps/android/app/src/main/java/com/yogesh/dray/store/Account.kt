package com.yogesh.dray.store

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Base64
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.yogesh.dray.net.http
import com.yogesh.dray.wire.DrayError
import com.yogesh.dray.wire.wireJson
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.net.URLEncoder
import java.security.MessageDigest
import java.security.SecureRandom

/** Who this phone is signed in to Dray as, from the site's `AppUser`. */
@Serializable
data class DrayUser(val id: String, val name: String = "", val email: String = "", val image: String? = null)

/** A server in one of the account's teams, as `/api/app/servers` lists it. */
@Serializable
data class TeamServer(
    val id: String,
    val name: String,
    val address: String? = null,
    val org: Org,
    val owner: Owner? = null,
) {
    @Serializable
    data class Org(val id: String = "", val name: String = "", val slug: String = "")

    @Serializable
    data class Owner(val id: String = "", val name: String = "", val image: String? = null)
}

/**
 * The phone's Dray account (#1742): signed in through the site in the system browser, which comes
 * back to `dray://auth/callback` with a one-time code the phone trades with its PKCE verifier. Its
 * credential is good for listing the account's team servers and asking a pass into one, and
 * nothing else: no session content ever goes through the site.
 */
class Account(private val context: Context, private val secrets: Secrets) {
    private val prefs = context.getSharedPreferences("account", Context.MODE_PRIVATE)

    var user by mutableStateOf(prefs.getString("user", null)?.let { runCatching { wireJson.decodeFromString(DrayUser.serializer(), it) }.getOrNull() })
        private set

    /** drayhq.com, or a debug build's `drayHq` intent extra for a local site. */
    val site: String get() = prefs.getString("site", null) ?: SITE

    fun useSite(url: String) = prefs.edit().putString("site", url.trimEnd('/')).apply()

    /** Opens the site's sign-in for `provider` (`github`, `google` or `email`) in the browser. */
    fun signIn(provider: String) {
        val verifier = random()
        val state = random()
        prefs.edit().putString("verifier", verifier).putString("state", state).apply()
        val challenge = Base64.encodeToString(
            MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray()),
            Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP,
        )
        val q = listOf(
            "provider" to provider, "state" to state, "challenge" to challenge,
            "redirect" to REDIRECT, "name" to android.os.Build.MODEL,
        ).joinToString("&") { (k, v) -> "$k=${URLEncoder.encode(v, "UTF-8")}" }
        val intent = Intent(Intent.ACTION_VIEW, Uri.parse("$site/api/app/authorize?$q")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(intent)
    }

    /** Whether a link is the site sending the browser back to this app. */
    fun isCallback(link: String): Boolean = link.startsWith(REDIRECT)

    /** Trades the code the site sent back for this phone's credential. Answers why not, or null. */
    suspend fun finish(link: String): String? {
        val uri = Uri.parse(link)
        uri.getQueryParameter("error")?.let { return if (it == "cancelled") null else it }
        val code = uri.getQueryParameter("code") ?: return "The site sent no code."
        if (uri.getQueryParameter("state") != prefs.getString("state", null)) return "That sign-in was started elsewhere. Try again."
        val verifier = prefs.getString("verifier", null) ?: return "Start the sign-in again."
        prefs.edit().remove("verifier").remove("state").apply()
        return runCatching {
            val body = post("/api/app/token", """{"code":${quote(code)},"verifier":${quote(verifier)}}""", null)
            val account = body["account"]?.jsonObject ?: throw DrayError("The site sent no account.")
            val token = account["token"]?.jsonPrimitive?.content ?: throw DrayError("The site sent no credential.")
            val user = wireJson.decodeFromJsonElement(DrayUser.serializer(), account["user"]!!)
            secrets.set(TOKEN, token)
            prefs.edit().putString("user", wireJson.encodeToString(DrayUser.serializer(), user)).apply()
            this.user = user
            null
        }.getOrElse { it.message ?: "Sign-in failed." }
    }

    fun signOut() {
        secrets.delete(TOKEN)
        prefs.edit().remove("user").apply()
        user = null
    }

    /** The team servers this account may use. Empty signed out; a 401 signs this phone out. */
    suspend fun servers(): List<TeamServer> {
        val token = secrets.get(TOKEN) ?: return emptyList()
        val body = withContext(Dispatchers.IO) {
            http.newCall(Request.Builder().url("$site/api/app/servers").header("Authorization", "Bearer $token").build()).execute().use { r ->
                if (r.code == 401) null else if (!r.isSuccessful) throw DrayError("$site answered ${r.code}") else (r.body?.string() ?: "")
            }
        } ?: return emptyList<TeamServer>().also { signOut() }
        val list = wireJson.parseToJsonElement(body).jsonObject["servers"] ?: return emptyList()
        return wireJson.decodeFromJsonElement(kotlinx.serialization.builtins.ListSerializer(TeamServer.serializer()), list)
    }

    /** A pass into one team server, for a device's first connect. */
    suspend fun pass(serverId: String): String {
        val token = secrets.get(TOKEN) ?: throw DrayError("Sign in to Dray to reach your team's servers.")
        val body = post("/api/app/servers/$serverId/pass", """{"device":${quote(android.os.Build.MODEL)}}""", token)
        return body["pass"]?.jsonPrimitive?.content ?: throw DrayError("You're no longer in this server's team.")
    }

    private suspend fun post(path: String, json: String, token: String?): JsonObject = withContext(Dispatchers.IO) {
        val request = Request.Builder().url("$site$path").post(json.toRequestBody("application/json".toMediaType()))
        token?.let { request.header("Authorization", "Bearer $it") }
        http.newCall(request.build()).execute().use { r ->
            val text = (r.body?.string() ?: "")
            if (r.code == 403) throw DrayError("You're no longer in this server's team.")
            if (!r.isSuccessful) throw DrayError("$site answered ${r.code}")
            wireJson.parseToJsonElement(text).jsonObject
        }
    }

    private fun quote(s: String) = kotlinx.serialization.json.JsonPrimitive(s).toString()

    private fun random(): String {
        val bytes = ByteArray(32).also { SecureRandom().nextBytes(it) }
        return Base64.encodeToString(bytes, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
    }

    companion object {
        const val SITE = "https://www.drayhq.com"
        const val REDIRECT = "dray://auth/callback"
        private const val TOKEN = "dray-account"
    }
}
