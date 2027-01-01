package io.github.varitras.denoncontrol.ui.more

import android.content.res.AssetManager
import org.json.JSONArray
import org.json.JSONObject

/** One paragraph of a licence list, with a [name] above it where a new part begins. */
data class LicenceEntry(
    val name: String?,
    /** `null` for a part that names no licence of its own. */
    val text: String?
)

/** The lists the build puts into the app. */
enum class LicenceList(private val file: String, private val parse: (String) -> List<LicenceEntry>) {
    Kotlin("app/cash/licensee/artifacts.json", ::kotlinLicences),
    Rust("rust-licences.txt", ::rustLicences);

    /** Not for the main thread. */
    fun read(assets: AssetManager): List<LicenceEntry> = parse(assets.open(file).bufferedReader().use { it.readText() })
}

internal fun kotlinLicences(list: String): List<LicenceEntry> {
    val parts = JSONArray(list)
    return List(parts.length(), parts::getJSONObject).map { part ->
        val name = part.text("name") ?: part.getString("artifactId")
        LicenceEntry("$name ${part.getString("version")}", licenceNames(part))
    }.distinct().sortedBy { it.name?.lowercase() }
}

private fun licenceNames(part: JSONObject): String? {
    val licences = listOf("spdxLicenses", "unknownLicenses").flatMap { kind ->
        val told = part.optJSONArray(kind) ?: JSONArray()
        List(told.length(), told::getJSONObject)
    }
    return licences.mapNotNull { it.text("name") ?: it.text("url") }.joinToString().ifEmpty { null }
}

private fun JSONObject.text(name: String): String? = if (isNull(name)) null else getString(name)

private const val HEADING_MARK = "=="

/** Characters. A line this long goes on in the next one; its authors broke it for a screen of 80. */
private const val FULL_LINE = 60

/** A paragraph as wide as there is room, its short lines as they are. */
private fun List<String>.flowing(): String = zipWithNext { line, _ ->
    line.trim() + if (line.length >= FULL_LINE) " " else "\n"
}.joinToString("") + lastOrNull().orEmpty().trim()

/** `== name ==` begins a licence. */
internal fun rustLicences(list: String): List<LicenceEntry> =
    list.lines().fold(mutableListOf(mutableListOf<String>())) { paragraphs, line ->
        if (line.isBlank()) paragraphs += mutableListOf<String>() else paragraphs.last() += line.trimEnd()
        paragraphs
    }.filter { it.isNotEmpty() }.map { lines ->
        val first = lines.first()
        val isHeading = first.startsWith(HEADING_MARK) && first.endsWith(HEADING_MARK) && first.any(Char::isLetter)
        val name = if (isHeading) first.trim('=', ' ') else null
        LicenceEntry(name, lines.drop(if (isHeading) 1 else 0).flowing())
    }
